//! One-line text editing for prompts.

use crossterm::event::{KeyCode, KeyModifiers};
use doc_model::SafeText;
use unicode_segmentation::UnicodeSegmentation;

use crate::keymap::Key;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub text: String,
    /// Byte offset, always on a grapheme boundary.
    pub cursor: usize,
}

impl Input {
    pub fn new(text: &str) -> Self {
        Self { text: text.to_owned(), cursor: text.len() }
    }

    pub fn insert(&mut self, text: &str) {
        // Pasted text can hold control characters too.
        let clean = SafeText::new(text).replace(['\n', '\t'], " ");
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }

    fn before(&self) -> usize {
        self.text[..self.cursor].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn after(&self) -> usize {
        self.text[self.cursor..].graphemes(true).next().map_or(self.cursor, |g| self.cursor + g.len())
    }

    /// Returns true if the key was used for editing.
    pub fn key(&mut self, key: Key) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('u') if ctrl => {
                self.text.drain(..self.cursor);
                self.cursor = 0;
            },
            KeyCode::Char('w') if ctrl => {
                let kept = self.text[..self.cursor].trim_end();
                let start = kept.rfind([' ', '/']).map_or(0, |i| i + 1);
                self.text.drain(start..self.cursor);
                self.cursor = start;
            },
            KeyCode::Home => self.cursor = 0,
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Char('e') if ctrl => self.cursor = self.text.len(),
            KeyCode::Left => self.cursor = self.before(),
            KeyCode::Right => self.cursor = self.after(),
            KeyCode::Char('h') if ctrl => {
                return self.key(Key { code: KeyCode::Backspace, modifiers: KeyModifiers::NONE });
            },
            KeyCode::Backspace => {
                let start = self.before();
                self.text.drain(start..self.cursor);
                self.cursor = start;
            },
            KeyCode::Delete => {
                let end = self.after();
                self.text.drain(self.cursor..end);
            },
            KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                self.insert(c.encode_utf8(&mut [0; 4]));
            },
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_respects_graphemes() {
        let mut input = Input::new("a👩‍💻é");
        let key = |code| Key { code, modifiers: KeyModifiers::NONE };
        input.key(key(KeyCode::Left));
        input.key(key(KeyCode::Backspace));
        assert_eq!((input.text.as_str(), input.cursor), ("aé", 1));
        input.insert("x\ny\x1b");
        assert_eq!(input.text, "ax y\u{241b}é");
        input.key(Key { code: KeyCode::Char('u'), modifiers: KeyModifiers::CONTROL });
        assert_eq!(input.text, "é");
    }
}
