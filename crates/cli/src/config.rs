//! `config.toml` and the directories sdoc uses.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

/// `{}` is replaced by what follows the colon: `py:pathlib`.
const BUILT_IN_ALIASES: &[(&str, &str)] = &[
    ("rs", "https://doc.rust-lang.org/std/?search={}"),
    ("crate", "https://docs.rs/{}"),
    ("mdn", "https://developer.mozilla.org/en-US/search?q={}"),
    ("py", "https://docs.python.org/3/library/{}.html"),
    ("go", "https://pkg.go.dev/{}"),
    ("node", "https://nodejs.org/api/{}.html"),
    ("npm", "https://www.npmjs.com/package/{}"),
    ("man", "https://man.archlinux.org/man/{}"),
];

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    aliases: BTreeMap<String, String>,
    /// `vim` or `standard`.
    pub keymap: Option<String>,
    /// Changes to the preset: key to action name.
    pub keys: BTreeMap<String, String>,
    /// Longest line of text, in columns.
    pub max_width: Option<u16>,
    pub mouse: Option<bool>,
    /// `reader`, `hybrid` or `pixel`.
    pub mode: Option<String>,
    /// Image protocol, as for `--images`.
    pub images: Option<String>,
    pub ascii: bool,
    /// `auto`, `dark` or `light`.
    pub theme: Option<String>,
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("sdoc/config.toml"))
    }

    pub fn load() -> Result<Self, String> {
        let Some(path) = Self::path() else { return Ok(Self::default()) };
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    /// The URL template for an alias. The user's own aliases win.
    pub fn alias(&self, name: &str) -> Option<&str> {
        let built_in = || BUILT_IN_ALIASES.iter().find(|(n, _)| *n == name).map(|(_, template)| *template);
        self.aliases.get(name).map(String::as_str).or_else(built_in)
    }
}

pub fn cache_dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("sdoc"))
}

pub fn data_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("sdoc"))
}
