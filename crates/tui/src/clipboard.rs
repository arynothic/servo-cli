//! Copying text, over SSH and inside multiplexers too.

use std::io::{self, Write};
use std::process::{Command, Stdio};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use doc_model::SafeText;

/// Many terminals drop larger OSC 52 payloads.
const OSC52_LIMIT: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Multiplexer {
    None,
    Tmux,
    Screen,
}

impl Multiplexer {
    pub fn detect() -> Self {
        if std::env::var_os("TMUX").is_some() {
            Self::Tmux
        } else if std::env::var_os("STY").is_some() {
            Self::Screen
        } else {
            Self::None
        }
    }

    /// Wrap an escape sequence so the outer terminal receives it.
    pub fn wrap(self, sequence: &str) -> String {
        match self {
            Self::None => sequence.to_owned(),
            Self::Tmux => format!("\x1bPtmux;{}\x1b\\", sequence.replace('\x1b', "\x1b\x1b")),
            Self::Screen => sequence
                .as_bytes()
                // Screen limits one device control string to 768 bytes. Payloads are ASCII.
                .chunks(700)
                .map(|chunk| format!("\x1bP{}\x1b\\", String::from_utf8_lossy(chunk)))
                .collect(),
        }
    }
}

/// The payload is base64 of sanitized text, so page content cannot end the sequence early.
pub fn osc52(text: &SafeText, multiplexer: Multiplexer) -> String {
    let sequence = format!("\x1b]52;c;{}\x07", STANDARD.encode(text.as_bytes()));
    match multiplexer {
        // tmux handles OSC 52 itself when `set-clipboard on`, and passes the wrapped form
        // through when `allow-passthrough on`. Sending both covers either setting.
        Multiplexer::Tmux => sequence.clone() + &multiplexer.wrap(&sequence),
        _ => multiplexer.wrap(&sequence),
    }
}

/// Copy through the terminal and, when running locally, the desktop's clipboard tool.
pub fn copy(text: &SafeText, out: &mut impl Write) -> io::Result<()> {
    let fits = text.len() <= OSC52_LIMIT;
    if fits {
        out.write_all(osc52(text, Multiplexer::detect()).as_bytes())?;
        out.flush()?;
    }
    let remote = std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some();
    // OSC 52 gives no reply, so use a local tool as well: not every terminal supports it.
    let tool = !remote && copy_with_tool(text);
    if fits || tool { Ok(()) } else { Err(io::Error::other("too large for this terminal's clipboard")) }
}

fn copy_with_tool(text: &str) -> bool {
    let has = |name| std::env::var_os(name).is_some();
    let command: &[&str] = if cfg!(target_os = "macos") {
        &["pbcopy"]
    } else if cfg!(windows) {
        &["clip.exe"]
    } else if has("WAYLAND_DISPLAY") {
        &["wl-copy"]
    } else if has("DISPLAY") {
        &["xclip", "-selection", "clipboard"]
    } else {
        return false;
    };
    let child = Command::new(command[0])
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    let written = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(text.as_bytes()).is_ok());
    // These tools stay alive to serve the clipboard: reap them off the UI thread.
    std::thread::spawn(move || child.wait());
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_text_cannot_escape_the_sequence() {
        let hostile = SafeText::new("a\x07\x1b]52;c;evil\x07\x1b\\");
        let sequence = osc52(&hostile, Multiplexer::None);
        assert_eq!(sequence.matches('\x1b').count(), 1);
        assert_eq!(sequence.matches('\x07').count(), 1);
        let payload = sequence.strip_prefix("\x1b]52;c;").unwrap().strip_suffix('\x07').unwrap();
        assert!(!STANDARD.decode(payload).unwrap().contains(&0x1b));
    }

    #[test]
    fn code_round_trips_exactly() {
        let code = "fn main() {\n\tlet  x = 1;\n}";
        let sequence = osc52(&SafeText::new(code), Multiplexer::None);
        let payload = sequence.strip_prefix("\x1b]52;c;").unwrap().strip_suffix('\x07').unwrap();
        assert_eq!(STANDARD.decode(payload).unwrap(), code.as_bytes());
    }

    #[test]
    fn tmux_passthrough_doubles_escapes() {
        assert_eq!(Multiplexer::Tmux.wrap("\x1b]x\x07"), "\x1bPtmux;\x1b\x1b]x\x07\x1b\\");
    }
}
