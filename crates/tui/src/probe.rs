//! Finds out what pictures this terminal can show.

use std::env;
use std::process::{Command, Stdio};

use crate::clipboard::Multiplexer;
use crate::graphics::{Graphics, Protocol};

/// Everything the decision depends on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Terminal name and version, from XTVERSION.
    pub name: String,
    pub sixel: bool,
    pub cell: Option<(u16, u16)>,
    pub term: String,
    pub term_program: String,
    /// Inside tmux: programs may talk to the outer terminal.
    pub passthrough: bool,
    pub tmux: bool,
    /// From the background color, if the terminal tells.
    pub light: Option<bool>,
}

/// Background color, then name and version, cell size and attributes. Every terminal answers the last one, so its
/// reply marks the end.
#[cfg(unix)]
const QUESTIONS: &[u8] = b"\x1b]11;?\x1b\\\x1b[>0q\x1b[16t\x1b[14t\x1b[c";
/// tmux answers these for the terminal around it. The rest comes from its own commands.
#[cfg(unix)]
const TMUX_QUESTIONS: &[u8] = b"\x1b]11;?\x1b\\\x1b[c";

/// `rgb:ffff/ffff/ffff`, with one to four digits per channel.
fn is_light(color: &str) -> Option<bool> {
    let channels = color.strip_prefix("rgb:").or_else(|| color.strip_prefix("rgba:"))?;
    let mut values = channels.split('/').map(|digits| {
        let value = u32::from_str_radix(digits, 16).ok().filter(|_| (1..=4).contains(&digits.len()))?;
        Some(value as f32 / ((1 << (4 * digits.len())) - 1) as f32)
    });
    let (red, green, blue) = (values.next()??, values.next()??, values.next()??);
    Some(0.299 * red + 0.587 * green + 0.114 * blue > 0.5)
}

/// Some terminals set `COLORFGBG`, such as `15;0`: foreground, then background.
fn light_from_variable(value: &str) -> Option<bool> {
    let background: u8 = value.rsplit(';').next()?.parse().ok()?;
    Some(matches!(background, 7 | 9..=15))
}

impl Facts {
    /// Read replies to `QUESTIONS`. Returns true once the last has arrived.
    #[cfg_attr(not(unix), allow(dead_code))]
    fn read(&mut self, replies: &str, size: Option<(u16, u16)>) -> bool {
        let mut done = false;
        for part in replies.split('\x1b') {
            if let Some(color) = part.strip_prefix("]11;") {
                self.light = is_light(color.split('\x07').next().unwrap_or_default());
            } else if let Some(name) = part.strip_prefix("P>|") {
                self.name = name.to_owned();
            } else if let Some(attributes) = part.strip_prefix("[?").and_then(|p| p.split_once('c')) {
                self.sixel = attributes.0.split(';').skip(1).any(|a| a == "4");
                done = true;
            } else if let Some((numbers, _)) = part.strip_prefix('[').and_then(|p| p.split_once('t')) {
                let numbers: Vec<u16> = numbers.split(';').filter_map(|n| n.parse().ok()).collect();
                match (&numbers[..], size) {
                    ([6, height, width], _) if *height > 0 && *width > 0 => self.cell = Some((*width, *height)),
                    ([4, height, width], Some((columns, rows))) if self.cell.is_none() && columns > 0 && rows > 0 => {
                        self.cell = Some((width / columns, height / rows)).filter(|(w, h)| *w > 0 && *h > 0);
                    },
                    _ => {},
                }
            }
        }
        done
    }

    fn protocol(&self) -> Option<Protocol> {
        let name = self.name.to_ascii_lowercase();
        let known = |what: &str| name.starts_with(what) || self.term.contains(what);
        // Other terminals speak Kitty's protocol without the placeholders used here.
        let kitty = known("kitty") || known("ghostty");
        if kitty && (!self.tmux || self.passthrough) {
            Some(Protocol::Kitty)
        } else if self.sixel {
            Some(Protocol::Sixel)
        } else if !self.tmux && (name.starts_with("iterm2") || self.term_program == "iTerm.app") {
            Some(Protocol::Iterm2)
        } else {
            None
        }
    }
}

/// Output of a tmux command.
pub fn tmux(arguments: &[&str]) -> Option<String> {
    let output = Command::new("tmux").args(arguments).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Ask tmux about the terminal around it.
fn ask_tmux(facts: &mut Facts) {
    let format =
        "#{client_cell_width} #{client_cell_height} #{client_termname} #{client_termtype} #{client_termfeatures}";
    let answer = tmux(&["display-message", "-p", format]).unwrap_or_default();
    let mut parts = answer.splitn(4, ' ');
    let mut number = || parts.next().and_then(|n| n.parse::<u16>().ok()).filter(|n| *n > 0);
    facts.cell = number().zip(number());
    facts.term = parts.next().unwrap_or_default().to_owned();
    let rest = parts.next().unwrap_or_default();
    facts.name = rest.to_owned();
    // tmux claims Sixel when it was built with it, even if the outer terminal has none.
    facts.sixel = rest.split([' ', ',']).any(|feature| feature == "sixel");
    let passthrough = tmux(&["show-options", "-Apv", "allow-passthrough"]).unwrap_or_default();
    facts.passthrough = matches!(&*passthrough, "on" | "all");
}

/// Send the questions and collect the replies. Must run before anything else reads input.
#[cfg(unix)]
fn ask_terminal(facts: &mut Facts, questions: &[u8], size: Option<(u16, u16)>) {
    use std::io::Write;
    use std::time::{Duration, Instant};

    let mut out = std::io::stdout();
    if out.write_all(questions).and_then(|()| out.flush()).is_err() {
        return;
    }
    // Long enough for a slow SSH link. Terminals normally answer within milliseconds.
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut replies = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now()).as_millis() as libc::c_int;
        let mut poll = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        let mut chunk = [0u8; 512];
        // SAFETY: `poll` and `chunk` are valid for the lengths given.
        let count = unsafe {
            if left <= 0 || libc::poll(&mut poll, 1, left) <= 0 {
                break;
            }
            libc::read(libc::STDIN_FILENO, chunk.as_mut_ptr().cast(), chunk.len())
        };
        if count <= 0 {
            break;
        }
        replies.extend_from_slice(&chunk[..count as usize]);
        if facts.read(&String::from_utf8_lossy(&replies), size) {
            break;
        }
    }
}

/// What was found, for the reader and for `--doctor`.
pub struct Terminal {
    pub graphics: Graphics,
    pub facts: Facts,
}

/// Look at the terminal. Needs raw mode when `ask` is set.
pub fn detect(ask: bool) -> Terminal {
    let var = |name| env::var(name).unwrap_or_default();
    let multiplexer = Multiplexer::detect();
    let mut facts = Facts {
        term: var("TERM"),
        term_program: var("TERM_PROGRAM"),
        tmux: multiplexer == Multiplexer::Tmux,
        ..Default::default()
    };
    let window = crossterm::terminal::window_size().ok();
    #[cfg(unix)]
    if ask && facts.term != "linux" && multiplexer != Multiplexer::Screen {
        let questions = if facts.tmux { TMUX_QUESTIONS } else { QUESTIONS };
        ask_terminal(&mut facts, questions, window.as_ref().map(|w| (w.columns, w.rows)));
    }
    if facts.tmux {
        ask_tmux(&mut facts);
    }
    facts.light = facts.light.or_else(|| light_from_variable(&var("COLORFGBG")));
    let from_window = window
        .filter(|w| w.columns > 0 && w.rows > 0)
        .map(|w| (w.width / w.columns, w.height / w.rows))
        .filter(|(width, height)| *width > 0 && *height > 0);
    let graphics = Graphics {
        protocol: facts.protocol(),
        cell: facts.cell.or(from_window).unwrap_or((8, 16)),
        truecolor: matches!(&*var("COLORTERM"), "truecolor" | "24bit"),
        multiplexer,
    };
    log::info!("{facts:?} -> {graphics:?}");
    Terminal { graphics, facts }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(replies: &str) -> Facts {
        let mut facts = Facts::default();
        assert!(facts.read(replies, Some((80, 24))));
        facts
    }

    #[test]
    fn known_terminals() {
        let foot = facts("\x1bP>|foot(1.25.0)\x1b\\\x1b[6;20;10t\x1b[4;480;800t\x1b[?62;4;22;28;29;52c");
        assert_eq!((foot.protocol(), foot.cell), (Some(Protocol::Sixel), Some((10, 20))));
        let kitty = facts("\x1bP>|kitty(0.42.0)\x1b\\\x1b[6;36;18t\x1b[?62;52;c");
        assert_eq!(kitty.protocol(), Some(Protocol::Kitty));
        assert_eq!(facts("\x1bP>|ghostty 1.2.0\x1b\\\x1b[?62;22c").protocol(), Some(Protocol::Kitty));
        assert_eq!(facts("\x1bP>|iTerm2 3.6\x1b\\\x1b[?62;c").protocol(), Some(Protocol::Iterm2));
        // WezTerm lacks placeholders but has Sixel.
        assert_eq!(facts("\x1bP>|WezTerm 2025\x1b\\\x1b[?65;4;6;18;22c").protocol(), Some(Protocol::Sixel));
        assert_eq!(facts("\x1b[?6c").protocol(), None);
        // The first number is the terminal class, not a feature.
        assert_eq!(facts("\x1b[?4;6c").protocol(), None);
    }

    #[test]
    fn background_color() {
        let reply = |color: &str| facts(&format!("\x1b]11;{color}\x1b[?62c")).light;
        assert_eq!(reply("rgb:ffff/ffff/ffff\x1b\\"), Some(true));
        assert_eq!(reply("rgb:1a1a/1b1b/2626\x07"), Some(false));
        assert_eq!(reply("rgb:fd/f6/e3\x07"), Some(true));
        assert_eq!(reply("nonsense\x07"), None);
        assert_eq!(reply("rgb:/ff/ff\x07"), None);
        assert_eq!(light_from_variable("0;15"), Some(true));
        assert_eq!(light_from_variable("15;default;0"), Some(false));
        assert_eq!(light_from_variable(""), None);
    }

    #[test]
    fn cell_size_falls_back_to_the_window_size() {
        assert_eq!(facts("\x1b[4;480;800t\x1b[?62c").cell, Some((10, 20)));
        assert_eq!(facts("\x1b[6;0;0t\x1b[?62c").cell, None);
    }

    #[test]
    fn incomplete_replies_keep_waiting() {
        assert!(!Facts::default().read("\x1bP>|foot(1.25.0)\x1b\\\x1b[6;20;10t\x1b[?62;4", None));
    }

    #[test]
    fn tmux_needs_passthrough_for_kitty() {
        let mut facts = Facts { tmux: true, term: "xterm-kitty".into(), ..Default::default() };
        assert_eq!(facts.protocol(), None);
        facts.passthrough = true;
        assert_eq!(facts.protocol(), Some(Protocol::Kitty));
    }
}
