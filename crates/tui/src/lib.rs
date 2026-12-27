//! The interactive reader.

mod app;
mod clipboard;
mod doctor;
mod find;
mod fuzzy;
mod graphics;
mod input;
pub mod keymap;
mod probe;
mod store;
mod theme;
mod view;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use app::App;
use crossbeam_channel::{never, select, unbounded};
use crossterm::event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture};
use crossterm::terminal::{
    self, BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::{cursor, execute};
pub use doctor::terminal_report;
use graphics::{Graphics, Protocol};
use keymap::Keymap;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
pub use theme::Theme;
use url::Url;

pub type Resolver = Arc<dyn Fn(&str) -> Result<Url, String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    /// Text only. Pictures are not even downloaded.
    Reader,
    /// Text with pictures between.
    Hybrid,
    /// The page as Servo paints it.
    Pixel,
}

impl std::str::FromStr for ViewMode {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        match name {
            "reader" => Ok(Self::Reader),
            "hybrid" => Ok(Self::Hybrid),
            "pixel" => Ok(Self::Pixel),
            _ => Err(format!("unknown mode {name:?} (reader, hybrid or pixel)")),
        }
    }
}

/// Which colors stay readable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// Ask the terminal; dark if it does not say.
    #[default]
    Auto,
    Dark,
    Light,
}

impl std::str::FromStr for Background {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        match name {
            "auto" => Ok(Self::Auto),
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            _ => Err(format!("unknown theme {name:?} (auto, dark or light)")),
        }
    }
}

/// How to show pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Images {
    #[default]
    Auto,
    Off,
    Use(Protocol),
}

impl std::str::FromStr for Images {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        let all = [Protocol::Kitty, Protocol::Sixel, Protocol::Iterm2, Protocol::HalfBlocks];
        match name {
            "auto" => Ok(Self::Auto),
            "off" => Ok(Self::Off),
            _ => all.into_iter().find(|p| p.name() == name).map(Self::Use).ok_or_else(|| {
                format!("unknown image protocol {name:?} (auto, kitty, sixel, iterm2, halfblocks or off)")
            }),
        }
    }
}

/// Settle what the user asked for with what the terminal has.
fn choose_view(
    mode: Option<ViewMode>,
    images: Images,
    found: Option<Protocol>,
    color: bool,
) -> (ViewMode, Option<Protocol>) {
    let protocol = match images {
        Images::Off => None,
        Images::Use(protocol) => Some(protocol),
        // Half blocks need color to mean anything.
        Images::Auto => found.or(color.then_some(Protocol::HalfBlocks)),
    };
    // Half blocks are too coarse to be worth showing unasked.
    let good = protocol.is_some_and(|p| p != Protocol::HalfBlocks) && color || matches!(images, Images::Use(_));
    let view = mode.unwrap_or(if good { ViewMode::Hybrid } else { ViewMode::Reader });
    (if protocol.is_some() { view } else { ViewMode::Reader }, protocol)
}

pub struct Settings {
    /// `None` shows pictures if the terminal does so well.
    pub mode: Option<ViewMode>,
    pub images: Images,
    pub engine: engine::Options,
    pub start: Option<Url>,
    /// Turns typed text into an address.
    pub resolve: Resolver,
    /// `light` is ignored when `background` is `Auto`.
    pub theme: Theme,
    pub background: Background,
    pub ascii: bool,
    pub mouse: bool,
    pub raw: bool,
    /// Longest text line, in columns.
    pub max_width: u16,
    /// Where history and bookmarks live. `None` keeps nothing.
    pub data_dir: Option<PathBuf>,
}

/// Puts the terminal back however the reader ends.
struct Screen;

impl Screen {
    fn enter(mouse: bool) -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Self;
        execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
        if mouse {
            execute!(io::stdout(), EnableMouseCapture)?;
        }
        Ok(screen)
    }

    fn restore() {
        let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste, LeaveAlternateScreen, cursor::Show);
        let _ = terminal::disable_raw_mode();
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        Self::restore();
    }
}

/// Sends stderr to a file while the reader owns the screen: graphics drivers and engine
/// threads write there without asking.
#[cfg(unix)]
struct QuietStderr {
    saved: libc::c_int,
}

#[cfg(unix)]
impl QuietStderr {
    fn new(log: Option<PathBuf>) -> Option<Self> {
        use std::os::fd::AsRawFd;
        let open = |path: PathBuf| std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(path).ok();
        let file = log.and_then(open).or_else(|| std::fs::OpenOptions::new().write(true).open("/dev/null").ok())?;
        // SAFETY: dup and dup2 on descriptors this process owns.
        unsafe {
            let saved = libc::dup(libc::STDERR_FILENO);
            if saved < 0 {
                return None;
            }
            libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO);
            Some(Self { saved })
        }
    }
}

#[cfg(unix)]
impl Drop for QuietStderr {
    fn drop(&mut self) {
        // SAFETY: `saved` came from dup above and is closed only here.
        unsafe {
            libc::dup2(self.saved, libc::STDERR_FILENO);
            libc::close(self.saved);
        }
    }
}

pub fn run(mut settings: Settings, keymap: Keymap) -> Result<(), String> {
    #[cfg(unix)]
    let _stderr = {
        let dir = settings.engine.cache_dir.clone();
        if let Some(dir) = &dir {
            let _ = std::fs::create_dir_all(dir);
        }
        QuietStderr::new(dir.map(|d| d.join("log")))
    };
    let default_hook = std::panic::take_hook();
    let main_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        // Servo's threads may panic and recover; only ours ends the reader.
        if std::thread::current().id() == main_thread {
            Screen::restore();
        }
        default_hook(info);
    }));
    let screen = Screen::enter(settings.mouse).map_err(|e| format!("terminal: {e}"))?;
    let ask = settings.images != Images::Off || settings.background == Background::Auto;
    let probe::Terminal { mut graphics, facts } = probe::detect(ask);
    let light = match settings.background {
        Background::Auto => facts.light,
        fixed => Some(fixed == Background::Light),
    };
    settings.theme.light = light == Some(true);
    // Sites with a dark design should match the terminal. If unsure, let them be light.
    settings.engine.dark = light == Some(false);
    let (view, protocol) = choose_view(settings.mode, settings.images, graphics.protocol, settings.theme.color);
    graphics.protocol = protocol;
    let scale = graphics.scale();
    settings.engine.load_images = view != ViewMode::Reader;
    settings.engine.scale = scale;
    let (width, height) = settings.engine.viewport;
    settings.engine.viewport = (width * scale as u32, height * scale as u32);
    let result = event_loop(settings, keymap, graphics, view).map_err(|e| format!("terminal: {e}"));
    drop(screen);
    result
}

fn event_loop(settings: Settings, keymap: Keymap, graphics: Graphics, view: ViewMode) -> io::Result<()> {
    let mut mouse = settings.mouse;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut app = App::new(settings, keymap, graphics, view, terminal::size()?, io::stdout());

    let (sender, input) = unbounded();
    std::thread::spawn(move || {
        while let Ok(event) = crossterm::event::read() {
            if sender.send(event).is_err() {
                break;
            }
        }
    });

    while !app.quit {
        app.prepare();
        if app.dirty {
            app.dirty = false;
            execute!(app.out, BeginSynchronizedUpdate)?;
            terminal.try_draw(|frame| {
                if let Some(position) = view::draw(&mut app, frame.buffer_mut()) {
                    frame.set_cursor_position(position);
                }
                app.painter.before_text(&mut app.out)
            })?;
            app.painter.after_text(&mut app.out)?;
            execute!(app.out, EndSynchronizedUpdate)?;
        }
        if app.mouse != mouse {
            mouse = app.mouse;
            if mouse { execute!(app.out, EnableMouseCapture)? } else { execute!(app.out, DisableMouseCapture)? }
        }
        let engine_events = app.events().cloned().unwrap_or_else(never);
        let timer = app.next_wakeup().map_or_else(never, crossbeam_channel::at);
        select! {
            recv(input) -> event => match event {
                Ok(event) => app.terminal_event(event),
                // The terminal is gone.
                Err(_) => break,
            },
            recv(engine_events) -> event => match event {
                Ok(event) => app.engine_event(event),
                Err(_) => app.engine_stopped(),
            },
            recv(timer) -> _ => {},
        }
        // Handle a burst (a held key, a fast wheel) before drawing once.
        while let Ok(event) = input.try_recv() {
            app.terminal_event(event);
            if app.quit {
                break;
            }
        }
        // Only the newest frame matters, so take all that are waiting.
        while let Some(event) = app.events().and_then(|e| e.try_recv().ok()) {
            app.engine_event(event);
        }
        app.tick();
    }
    app.painter.clean_up(&mut app.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_need_a_good_protocol_or_a_request() {
        use {Images::*, Protocol::*, ViewMode::*};
        assert_eq!(choose_view(None, Auto, Some(Sixel), true), (Hybrid, Some(Sixel)));
        assert_eq!(choose_view(None, Auto, None, true), (Reader, Some(HalfBlocks)));
        assert_eq!(choose_view(None, Auto, None, false), (Reader, None));
        assert_eq!(choose_view(None, Auto, Some(Sixel), false), (Reader, Some(Sixel)));
        assert_eq!(choose_view(None, Use(HalfBlocks), None, true), (Hybrid, Some(HalfBlocks)));
        assert_eq!(choose_view(Some(Pixel), Auto, None, true), (Pixel, Some(HalfBlocks)));
        assert_eq!(choose_view(Some(Pixel), Off, Some(Kitty), true), (Reader, None));
        assert_eq!(choose_view(Some(Reader), Auto, Some(Kitty), true), (Reader, Some(Kitty)));
    }
}
