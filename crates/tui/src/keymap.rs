//! Key bindings: two presets, plus the user's changes.

use std::fmt;
use std::str::FromStr;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

macro_rules! actions {
    ($($variant:ident $name:literal $help:literal,)*) => {
        /// Everything a key can do.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Action { $($variant,)* }

        impl Action {
            pub const ALL: &[Action] = &[$(Action::$variant,)*];

            /// The name used in `config.toml`.
            pub fn name(self) -> &'static str {
                match self { $(Action::$variant => $name,)* }
            }

            pub fn help(self) -> &'static str {
                match self { $(Action::$variant => $help,)* }
            }
        }
    };
}

actions! {
    LineDown "line-down" "Scroll down",
    LineUp "line-up" "Scroll up",
    HalfDown "half-down" "Half a page down",
    HalfUp "half-up" "Half a page up",
    PageDown "page-down" "Page down",
    PageUp "page-up" "Page up",
    Top "top" "Go to the top",
    Bottom "bottom" "Go to the bottom",
    NextHeading "next-heading" "Next heading",
    PrevHeading "prev-heading" "Previous heading",
    Hint "hint" "Pick a link or button",
    HintNewTab "hint-new-tab" "Pick a link, open in a new tab",
    FocusNext "focus-next" "Next link or button",
    FocusPrev "focus-prev" "Previous link or button",
    Activate "activate" "Open the focused link or button",
    CopyCode "copy-code" "Copy a code block",
    CopyUrl "copy-url" "Copy the page address",
    Toc "toc" "Contents and site navigation",
    Find "find" "Find in page",
    FindNext "find-next" "Next match",
    FindPrev "find-prev" "Previous match",
    SiteSearch "site-search" "Search this site",
    Open "open" "Open an address or alias",
    EditUrl "edit-url" "Edit the current address",
    NewTab "new-tab" "New tab",
    CloseTab "close-tab" "Close tab",
    NextTab "next-tab" "Next tab",
    PrevTab "prev-tab" "Previous tab",
    Back "back" "Back",
    Forward "forward" "Forward",
    Reload "reload" "Reload",
    ToggleRaw "toggle-raw" "Show or hide page furniture",
    TogglePixels "toggle-pixels" "Show the page as the site draws it",
    Interact "interact" "Type into the drawn page (Esc stops)",
    History "history" "History",
    AddBookmark "add-bookmark" "Bookmark this page",
    Bookmarks "bookmarks" "Bookmarks",
    Command "command" "Command line",
    ToggleMouse "toggle-mouse" "Mouse on, or off to select text",
    Help "help" "This help",
    Cancel "cancel" "Clear matches and focus, or stop loading",
    Quit "quit" "Quit",
}

impl FromStr for Action {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        let found = Self::ALL.iter().find(|a| a.name() == name).copied();
        found.ok_or_else(|| format!("unknown action {name:?}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl From<KeyEvent> for Key {
    fn from(event: KeyEvent) -> Self {
        let mut modifiers = event.modifiers & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT);
        let mut code = event.code;
        if let KeyCode::Char(c) = code {
            // Terminals disagree on whether Shift is reported next to an uppercase letter.
            if modifiers.contains(KeyModifiers::SHIFT) && c.is_lowercase() {
                code = KeyCode::Char(c.to_ascii_uppercase());
            }
            modifiers.remove(KeyModifiers::SHIFT);
        }
        if code == KeyCode::BackTab {
            modifiers.remove(KeyModifiers::SHIFT);
        }
        Self { code, modifiers }
    }
}

const NAMED: &[(&str, KeyCode)] = &[
    ("up", KeyCode::Up),
    ("down", KeyCode::Down),
    ("left", KeyCode::Left),
    ("right", KeyCode::Right),
    ("home", KeyCode::Home),
    ("end", KeyCode::End),
    ("pageup", KeyCode::PageUp),
    ("pagedown", KeyCode::PageDown),
    ("enter", KeyCode::Enter),
    ("esc", KeyCode::Esc),
    ("tab", KeyCode::Tab),
    ("backtab", KeyCode::BackTab),
    ("backspace", KeyCode::Backspace),
    ("delete", KeyCode::Delete),
    ("insert", KeyCode::Insert),
    ("space", KeyCode::Char(' ')),
];

impl FromStr for Key {
    type Err = String;
    /// `j`, `G`, `ctrl-d`, `alt-left`, `f5`, `space`, `-`.
    fn from_str(text: &str) -> Result<Self, String> {
        let mut modifiers = KeyModifiers::NONE;
        let mut rest = text;
        loop {
            let lower = rest.to_ascii_lowercase();
            let (prefix, modifier) = if lower.starts_with("ctrl-") {
                (5, KeyModifiers::CONTROL)
            } else if lower.starts_with("alt-") {
                (4, KeyModifiers::ALT)
            } else if lower.starts_with("shift-") {
                (6, KeyModifiers::SHIFT)
            } else {
                break;
            };
            modifiers |= modifier;
            rest = &rest[prefix..];
        }
        let lower = rest.to_ascii_lowercase();
        let mut chars = rest.chars();
        let code = if let (Some(c), None) = (chars.next(), chars.next()) {
            KeyCode::Char(c)
        } else if let Some((_, code)) = NAMED.iter().find(|(name, _)| *name == lower) {
            *code
        } else if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n)) {
            KeyCode::F(n)
        } else {
            return Err(format!("unknown key {text:?}"));
        };
        Ok(KeyEvent::new(code, modifiers).into())
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (modifier, name) in
            [(KeyModifiers::CONTROL, "Ctrl-"), (KeyModifiers::ALT, "Alt-"), (KeyModifiers::SHIFT, "Shift-")]
        {
            if self.modifiers.contains(modifier) {
                f.write_str(name)?;
            }
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("Space"),
            KeyCode::Char(c) => write!(f, "{c}"),
            KeyCode::F(n) => write!(f, "F{n}"),
            KeyCode::BackTab => f.write_str("Shift-Tab"),
            code => match NAMED.iter().find(|(_, c)| *c == code) {
                Some((name, _)) => write!(f, "{}{}", name[..1].to_uppercase(), &name[1..]),
                None => write!(f, "{code:?}"),
            },
        }
    }
}

/// `gt` is two keys; `ctrl-d`, `f5` and `space` are one. A space separates keys that need it.
fn parse_sequence(text: &str) -> Result<Vec<Key>, String> {
    if let Ok(key) = text.parse() {
        return Ok(vec![key]);
    }
    if text.contains(' ') {
        return text.split_whitespace().map(str::parse).collect();
    }
    if text.is_empty() || text.contains('-') {
        return Err(format!("unknown key {text:?}"));
    }
    text.chars().map(|c| c.to_string().parse()).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Vim-style letters. Arrow keys work too.
    #[default]
    Vim,
    /// Arrows and familiar browser shortcuts, for people who do not use vim.
    Standard,
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Preset::Vim => "vim",
            Preset::Standard => "standard",
        }
    }
}

impl FromStr for Preset {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        match name {
            "vim" => Ok(Preset::Vim),
            "standard" => Ok(Preset::Standard),
            _ => Err(format!("unknown key preset {name:?} (vim or standard)")),
        }
    }
}

/// In both presets.
const COMMON: &[(&str, Action)] = &[
    ("down", Action::LineDown),
    ("up", Action::LineUp),
    ("pagedown", Action::PageDown),
    ("pageup", Action::PageUp),
    ("space", Action::PageDown),
    ("home", Action::Top),
    ("end", Action::Bottom),
    ("tab", Action::FocusNext),
    ("backtab", Action::FocusPrev),
    ("enter", Action::Activate),
    ("esc", Action::Cancel),
    ("alt-left", Action::Back),
    ("alt-right", Action::Forward),
    ("f1", Action::Help),
    ("f5", Action::Reload),
];

const VIM: &[(&str, Action)] = &[
    ("j", Action::LineDown),
    ("k", Action::LineUp),
    ("ctrl-d", Action::HalfDown),
    ("ctrl-u", Action::HalfUp),
    ("ctrl-f", Action::PageDown),
    ("ctrl-b", Action::PageUp),
    ("gg", Action::Top),
    ("g", Action::Top),
    ("G", Action::Bottom),
    ("]", Action::NextHeading),
    ("[", Action::PrevHeading),
    ("f", Action::Hint),
    ("F", Action::HintNewTab),
    ("y", Action::CopyCode),
    ("Y", Action::CopyUrl),
    ("t", Action::Toc),
    ("/", Action::Find),
    ("n", Action::FindNext),
    ("N", Action::FindPrev),
    ("s", Action::SiteSearch),
    ("o", Action::Open),
    ("O", Action::EditUrl),
    ("ctrl-t", Action::NewTab),
    ("ctrl-w", Action::CloseTab),
    ("gt", Action::NextTab),
    ("gT", Action::PrevTab),
    ("H", Action::Back),
    ("L", Action::Forward),
    ("r", Action::Reload),
    ("R", Action::ToggleRaw),
    ("p", Action::TogglePixels),
    ("i", Action::Interact),
    ("ctrl-h", Action::History),
    ("b", Action::AddBookmark),
    ("B", Action::Bookmarks),
    (":", Action::Command),
    ("m", Action::ToggleMouse),
    ("?", Action::Help),
    ("q", Action::Quit),
    ("ctrl-c", Action::Quit),
];

const STANDARD: &[(&str, Action)] = &[
    ("shift-down", Action::HalfDown),
    ("shift-up", Action::HalfUp),
    ("backspace", Action::Back),
    ("alt-down", Action::NextHeading),
    ("alt-up", Action::PrevHeading),
    ("ctrl-g", Action::Hint),
    ("ctrl-n", Action::HintNewTab),
    ("ctrl-y", Action::CopyCode),
    ("ctrl-u", Action::CopyUrl),
    ("ctrl-o", Action::Toc),
    ("ctrl-f", Action::Find),
    ("f3", Action::FindNext),
    ("shift-f3", Action::FindPrev),
    ("ctrl-k", Action::SiteSearch),
    ("ctrl-l", Action::Open),
    ("ctrl-e", Action::EditUrl),
    ("ctrl-t", Action::NewTab),
    ("ctrl-w", Action::CloseTab),
    ("ctrl-pagedown", Action::NextTab),
    ("ctrl-pageup", Action::PrevTab),
    ("ctrl-r", Action::Reload),
    ("f9", Action::ToggleRaw),
    ("f8", Action::TogglePixels),
    ("f7", Action::Interact),
    ("ctrl-h", Action::History),
    ("ctrl-d", Action::AddBookmark),
    ("ctrl-b", Action::Bookmarks),
    ("ctrl-p", Action::Command),
    ("f2", Action::ToggleMouse),
    ("ctrl-q", Action::Quit),
    ("ctrl-c", Action::Quit),
];

pub enum Lookup {
    Action(Action),
    /// A longer binding starts this way. Holds the action to run if nothing follows.
    Pending(Option<Action>),
    None,
}

#[derive(Clone, Debug)]
pub struct Keymap {
    pub preset: Preset,
    overrides: Vec<(Vec<Key>, Option<Action>)>,
    bindings: Vec<(Vec<Key>, Action)>,
}

impl Keymap {
    /// `overrides` maps key text to an action name, or to `none` to unbind it.
    pub fn new<'a>(preset: Preset, overrides: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Self, String> {
        let overrides = overrides
            .into_iter()
            .map(|(keys, action)| {
                let action = if action == "none" { None } else { Some(action.parse()?) };
                Ok((parse_sequence(keys)?, action))
            })
            .collect::<Result<_, String>>()?;
        let mut map = Self { preset, overrides, bindings: Vec::new() };
        map.set_preset(preset);
        Ok(map)
    }

    pub fn set_preset(&mut self, preset: Preset) {
        self.preset = preset;
        let own = match preset {
            Preset::Vim => VIM,
            Preset::Standard => STANDARD,
        };
        self.bindings = own
            .iter()
            .chain(COMMON)
            .map(|(keys, action)| (parse_sequence(keys).expect("built-in bindings parse"), *action))
            .collect();
        for (keys, action) in &self.overrides {
            self.bindings.retain(|(bound, _)| bound != keys);
            if let Some(action) = action {
                self.bindings.insert(0, (keys.clone(), *action));
            }
        }
    }

    pub fn lookup(&self, typed: &[Key]) -> Lookup {
        let exact = self.bindings.iter().find(|(keys, _)| keys == typed).map(|(_, action)| *action);
        let longer = self.bindings.iter().any(|(keys, _)| keys.len() > typed.len() && keys.starts_with(typed));
        match (longer, exact) {
            (true, exact) => Lookup::Pending(exact),
            (false, Some(action)) => Lookup::Action(action),
            (false, None) => Lookup::None,
        }
    }

    /// The keys for an action, for help text.
    pub fn keys(&self, action: Action) -> Vec<String> {
        let bound = self.bindings.iter().filter(|(_, a)| *a == action);
        let mut keys: Vec<String> = bound.map(|(keys, _)| keys.iter().map(Key::to_string).collect()).collect();
        if keys.contains(&"gg".to_owned()) {
            keys.retain(|k| k != "g");
        }
        keys
    }

    pub fn first_key(&self, action: Action) -> String {
        self.keys(action).into_iter().next().unwrap_or_else(|| ":".to_owned() + action.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Vec<Key> {
        parse_sequence(text).unwrap()
    }

    fn action(map: &Keymap, text: &str) -> Option<Action> {
        match map.lookup(&keys(text)) {
            Lookup::Action(action) => Some(action),
            Lookup::Pending(action) => action,
            Lookup::None => None,
        }
    }

    #[test]
    fn every_action_is_reachable_in_both_presets() {
        for preset in [Preset::Vim, Preset::Standard] {
            let map = Keymap::new(preset, []).unwrap();
            for action in Action::ALL {
                assert!(!map.keys(*action).is_empty(), "{} has no key in {}", action.name(), preset.name());
                assert_eq!(action.name().parse::<Action>().unwrap(), *action);
            }
        }
    }

    #[test]
    fn no_preset_binds_a_key_twice() {
        for own in [VIM, STANDARD] {
            let all: Vec<_> = own.iter().chain(COMMON).map(|(k, _)| k).collect();
            for (i, key) in all.iter().enumerate() {
                assert!(!all[i + 1..].contains(key), "{key} is bound twice");
            }
        }
    }

    #[test]
    fn g_waits_for_a_second_key() {
        let map = Keymap::new(Preset::Vim, []).unwrap();
        assert!(matches!(map.lookup(&keys("g")), Lookup::Pending(Some(Action::Top))));
        assert_eq!(action(&map, "gt"), Some(Action::NextTab));
        assert_eq!(action(&map, "gT"), Some(Action::PrevTab));
        assert!(matches!(map.lookup(&keys("gx")), Lookup::None));
    }

    #[test]
    fn standard_preset_leaves_plain_letters_alone() {
        let map = Keymap::new(Preset::Standard, []).unwrap();
        for c in 'a'..='z' {
            assert_eq!(action(&map, &c.to_string()), None, "{c}");
        }
        assert_eq!(action(&map, "down"), Some(Action::LineDown));
    }

    #[test]
    fn overrides_survive_a_preset_change() {
        let mut map = Keymap::new(Preset::Vim, [("ctrl-x", "quit"), ("q", "none"), ("j", "bottom")]).unwrap();
        for preset in [Preset::Vim, Preset::Standard] {
            map.set_preset(preset);
            assert_eq!(action(&map, "ctrl-x"), Some(Action::Quit));
            assert_eq!(action(&map, "q"), None);
            assert_eq!(action(&map, "j"), Some(Action::Bottom));
        }
        assert!(Keymap::new(Preset::Vim, [("j", "fly")]).is_err());
        assert!(Keymap::new(Preset::Vim, [("ctrl-nope", "quit")]).is_err());
    }

    #[test]
    fn shifted_letters_match_however_they_are_reported() {
        let with_shift: Key = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT).into();
        let without: Key = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::NONE).into();
        let lowercase: Key = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::SHIFT).into();
        assert_eq!(with_shift, without);
        assert_eq!(lowercase, without);
    }
}
