//! Neutralizes terminal control sequences and deceptive Unicode in page content.

use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Deserializer, Serialize};

/// Text that is safe to write to a terminal. Contains no control characters except
/// `\n` and `\t`, and no BiDi override or invisible tag characters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct SafeText(String);

impl SafeText {
    pub fn new(raw: &str) -> Self {
        Self(sanitize(raw).into_owned())
    }

    /// Sanitized, with all whitespace runs (including newlines) collapsed to one space.
    /// Use for titles, labels and anything else drawn on a single row.
    pub fn single_line(raw: &str) -> Self {
        let clean = sanitize(raw);
        Self(clean.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl Deref for SafeText {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SafeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for SafeText {
    fn from(raw: &str) -> Self {
        Self::new(raw)
    }
}

impl<'de> Deserialize<'de> for SafeText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::new(&Cow::<str>::deserialize(deserializer)?))
    }
}

enum Action {
    Keep,
    Drop,
    Replace(char),
}

fn classify(c: char) -> Action {
    match c {
        '\n' | '\t' => Action::Keep,
        // C0 controls become their visible Control Pictures (ESC is shown as ␛), so
        // pages that document escape codes stay readable but inert.
        '\0'..='\x1f' => Action::Replace(char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}')),
        '\x7f' => Action::Replace('\u{2421}'),
        // C1 controls: 8-bit CSI, OSC, DCS, APC, PM and ST.
        '\u{80}'..='\u{9f}' => Action::Replace('\u{fffd}'),
        // BiDi embeddings, overrides and isolates can reorder what the user reads.
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => Action::Drop,
        // Invisible: zero-width space, word joiner, BOM, soft hyphen, tag characters,
        // interlinear annotations.
        '\u{200b}' | '\u{2060}' | '\u{feff}' | '\u{ad}' => Action::Drop,
        '\u{e0000}'..='\u{e007f}' | '\u{fff9}'..='\u{fffb}' => Action::Drop,
        '\u{2028}' | '\u{2029}' => Action::Replace('\n'),
        _ => Action::Keep,
    }
}

/// Make `raw` safe to print. Borrows when there is nothing to change.
pub fn sanitize(raw: &str) -> Cow<'_, str> {
    if raw.chars().all(|c| matches!(classify(c), Action::Keep)) {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            // CRLF and bare CR are both line endings.
            if chars.peek() != Some(&'\n') {
                out.push('\n');
            }
            continue;
        }
        match classify(c) {
            Action::Keep => out.push(c),
            Action::Drop => {},
            Action::Replace(with) => out.push(with),
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_inert(raw: &str) {
        let clean = sanitize(raw);
        assert!(
            clean.chars().all(|c| c == '\n' || c == '\t' || !c.is_control()),
            "control character survived in {clean:?}"
        );
    }

    #[test]
    fn title_spoofing() {
        let raw = "\x1b]0;root@prod\x07hello";
        assert_inert(raw);
        assert_eq!(sanitize(raw), "\u{241b}]0;root@prod\u{2407}hello");
    }

    #[test]
    fn cursor_repositioning_and_screen_clear() {
        for raw in ["\x1b[2J\x1b[H", "\x1b[10A", "\x1bc", "a\x08\x08b", "\u{9b}2J", "x\x0b\x0cy"] {
            assert_inert(raw);
        }
    }

    #[test]
    fn clipboard_hijack_in_every_encoding() {
        for raw in [
            "\x1b]52;c;cm0gLXJmIH4=\x07",
            "\x1b]52;c;cm0gLXJmIH4=\x1b\\",
            "\u{9d}52;c;cm0gLXJmIH4=\u{9c}",
            "\x1bPtmux;\x1b\x1b]52;c;eA==\x07\x1b\\",
        ] {
            assert_inert(raw);
        }
    }

    #[test]
    fn graphics_and_device_control_strings() {
        for raw in ["\x1b_Ga=T;AAAA\x1b\\", "\x1bPq#0\x1b\\", "\x1b^pm\x1b\\", "\u{90}q\u{9c}", "\u{9f}G\u{9c}"] {
            assert_inert(raw);
        }
    }

    #[test]
    fn bidi_and_invisible_characters_are_dropped() {
        assert_eq!(sanitize("a\u{202e}b\u{2066}c\u{2069}d\u{200b}e\u{e0041}"), "abcde");
    }

    #[test]
    fn line_endings_are_normalized() {
        assert_eq!(sanitize("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }

    #[test]
    fn ordinary_text_is_borrowed_unchanged() {
        let raw = "naïve 日本語 👩‍💻 עברית\n\tindent";
        assert!(matches!(sanitize(raw), Cow::Borrowed(s) if s == raw));
    }

    #[test]
    fn deserializing_sanitizes_json_escapes() {
        let text: SafeText = serde_json::from_str(r#""\u001b[31mred\u009b0m""#).unwrap();
        assert_eq!(&*text, "\u{241b}[31mred\u{fffd}0m");
    }

    #[test]
    fn single_line_cannot_break_out_of_its_row() {
        assert_eq!(&*SafeText::single_line("  a\r\n\tb \u{2028} c "), "a b c");
    }
}
