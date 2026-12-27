//! Maps what text means to how it looks.
//!
//! Uses the terminal's own 16 colors, so the reader matches the user's scheme and works
//! the same on 16-color, 256-color and truecolor terminals.

use doc_model::Role;
use doc_model::highlight::Token;
use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// False under `NO_COLOR`: bold, underline and reverse only.
    pub color: bool,
    pub light: bool,
}

impl Theme {
    fn fg(self, dark: Color, light: Color) -> Style {
        match (self.color, self.light) {
            (false, _) => Style::new(),
            (true, false) => Style::new().fg(dark),
            (true, true) => Style::new().fg(light),
        }
    }

    pub fn text(self, style: doc_model::Style) -> Style {
        let mut out = match style.role {
            Role::Text => Style::new(),
            Role::Heading(1) => self.fg(Color::LightMagenta, Color::Magenta),
            Role::Heading(2) => self.fg(Color::LightBlue, Color::Blue),
            Role::Heading(_) => self.fg(Color::LightCyan, Color::Cyan),
            Role::Link => self.fg(Color::LightBlue, Color::Blue).add_modifier(Modifier::UNDERLINED),
            Role::InlineCode => self.fg(Color::LightGreen, Color::Green),
            Role::Key => Style::new().add_modifier(Modifier::BOLD),
            Role::Code(token) => match token {
                Token::Plain => Style::new(),
                Token::Comment => self.muted().add_modifier(Modifier::ITALIC),
                Token::Str => self.fg(Color::Green, Color::Green),
                // Yellow is close to unreadable on white.
                Token::Number => self.fg(Color::Yellow, Color::Red),
                Token::Keyword => self.fg(Color::Magenta, Color::Magenta),
                Token::Type => self.fg(Color::Cyan, Color::Blue),
            },
            Role::Border | Role::Quote | Role::Image => self.muted(),
            Role::Marker => self.fg(Color::Yellow, Color::Red),
            Role::Callout => self.fg(Color::Yellow, Color::Red),
            Role::Control => self.fg(Color::LightCyan, Color::Cyan),
        };
        for (on, modifier) in
            [(style.bold, Modifier::BOLD), (style.italic, Modifier::ITALIC), (style.strike, Modifier::CROSSED_OUT)]
        {
            if on {
                out = out.add_modifier(modifier);
            }
        }
        out
    }

    pub fn muted(self) -> Style {
        self.fg(Color::DarkGray, Color::DarkGray)
    }

    pub fn bar(self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }

    pub fn accent(self) -> Style {
        self.fg(Color::LightCyan, Color::Blue).add_modifier(Modifier::BOLD)
    }

    pub fn error(self) -> Style {
        self.fg(Color::LightRed, Color::Red).add_modifier(Modifier::BOLD)
    }

    pub fn selected(self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }

    pub fn hint(self) -> Style {
        if self.color {
            Style::new().fg(Color::Black).bg(Color::Yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        }
    }

    pub fn found(self, current: bool) -> Style {
        match (self.color, current) {
            (true, true) => Style::new().fg(Color::Black).bg(Color::LightYellow).add_modifier(Modifier::BOLD),
            (true, false) => Style::new().fg(Color::Black).bg(Color::Cyan),
            (false, true) => Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            (false, false) => Style::new().add_modifier(Modifier::REVERSED),
        }
    }
}
