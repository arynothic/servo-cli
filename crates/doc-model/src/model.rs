//! The document AST. Field names are the wire format shared with `extract.js`.

use serde::{Deserialize, Serialize};

use crate::safe::SafeText;

/// Handle to a live DOM element, valid until the next extraction.
pub type ElementId = u32;

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub title: SafeText,
    pub url: SafeText,
    pub blocks: Vec<Block>,
    /// Links from the site's own sidebar or table of contents.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nav: Vec<NavLink>,
    /// Set when this is the engine's own error page: why the load failed.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub error: SafeText,
    /// The page's search box, if one was found.
    #[serde(skip_serializing)]
    pub search: Option<ElementId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavLink {
    pub text: SafeText,
    pub href: SafeText,
    pub depth: u8,
    #[serde(skip_serializing_if = "is_false")]
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Heading {
        level: u8,
        #[serde(default)]
        id: SafeText,
        content: Vec<Inline>,
    },
    Paragraph {
        content: Vec<Inline>,
    },
    Quote {
        blocks: Vec<Block>,
    },
    Callout {
        #[serde(default)]
        kind: SafeText,
        #[serde(default)]
        title: SafeText,
        blocks: Vec<Block>,
    },
    List {
        #[serde(default)]
        ordered: bool,
        #[serde(default = "one")]
        start: i64,
        items: Vec<ListItem>,
    },
    Definitions {
        items: Vec<Definition>,
    },
    Details {
        summary: Vec<Inline>,
        #[serde(default)]
        open: bool,
        #[serde(default, skip_serializing)]
        el: Option<ElementId>,
        blocks: Vec<Block>,
    },
    Table {
        #[serde(default)]
        header: Vec<Cell>,
        rows: Vec<Vec<Cell>>,
    },
    Code {
        #[serde(default)]
        lang: SafeText,
        text: SafeText,
    },
    Rule,
    Image(Image),
    Control(Control),
}

fn one() -> i64 {
    1
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Definition {
    #[serde(skip_serializing_if = "str::is_empty")]
    pub id: SafeText,
    pub term: Vec<Inline>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cell {
    pub content: Vec<Inline>,
    pub align: Align,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    pub alt: SafeText,
    pub src: SafeText,
    /// CSS pixel size from layout.
    pub width: f32,
    pub height: f32,
    #[serde(skip_serializing)]
    pub el: Option<ElementId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    #[default]
    Button,
    Input,
    Search,
    Checkbox,
    Select,
    /// One of several views; `value` is non-empty on the selected one.
    Tab,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub kind: ControlKind,
    pub label: SafeText,
    pub value: SafeText,
    #[serde(skip_serializing)]
    pub el: Option<ElementId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Emphasis {
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: SafeText,
        #[serde(flatten)]
        emphasis: Emphasis,
    },
    Code {
        text: SafeText,
    },
    Key {
        text: SafeText,
    },
    Link {
        href: SafeText,
        #[serde(default, skip_serializing)]
        el: Option<ElementId>,
        content: Vec<Inline>,
    },
    Image(Image),
    Control(Control),
    Break,
}

impl Inline {
    pub fn text(text: &str) -> Self {
        Inline::Text { text: text.into(), emphasis: Emphasis::default() }
    }
}

/// The readable text of a run of inlines, on one line.
pub fn plain(content: &[Inline]) -> String {
    fn walk(content: &[Inline], out: &mut String) {
        for inline in content {
            match inline {
                Inline::Text { text, .. } | Inline::Code { text } | Inline::Key { text } => out.push_str(text),
                Inline::Link { content, .. } => walk(content, out),
                Inline::Image(image) => out.push_str(&image.alt),
                Inline::Control(control) => out.push_str(&control.label),
                Inline::Break => out.push(' '),
            }
        }
    }
    let mut out = String::new();
    walk(content, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
