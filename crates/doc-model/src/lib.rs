//! The semantic document model shared by every sdoc front end.
//!
//! Page content enters through [`Document::from_json`]. Every string in the model is a
//! [`SafeText`], which can only be built by sanitizing, so terminal escape sequences from
//! a page cannot reach stdout, the TUI or the clipboard.

pub mod highlight;
pub mod layout;
mod markdown;
pub mod model;
pub mod safe;

pub use layout::{Layout, LayoutOptions, Line, Role, Span, Style, Target, TargetKind};
pub use model::{Block, Document, Inline};
pub use safe::SafeText;

impl Document {
    /// Parse the JSON produced by the in-page extractor.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("the model has only string keys")
    }

    pub fn to_markdown(&self) -> String {
        markdown::render(self)
    }

    /// Plain reflowed text, without color or trailing spaces.
    pub fn to_text(&self, width: usize, ascii: bool) -> String {
        let options = LayoutOptions { width, ascii, plain: true, ..Default::default() };
        let mut out = String::new();
        for line in layout::layout(self, &options).lines {
            out.push_str(line.text().trim_end());
            out.push('\n');
        }
        out
    }
}
