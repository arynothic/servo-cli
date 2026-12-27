//! The interactive reader.

mod app;
mod clipboard;
mod find;
mod fuzzy;
mod input;
pub mod keymap;
mod store;
mod theme;
mod view;

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

use app::App;
use crossbeam_channel::{never, select, unbounded};
use crossterm::event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};
use keymap::Keymap;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
pub use theme::Theme;
use url::Url;

pub type Resolver = Arc<dyn Fn(&str) -> Result<Url, String>>;

pub struct Settings {
    pub engine: engine::Options,
    pub start: Option<Url>,
    /// Turns typed text into an address.
    pub resolve: Resolver,
    pub theme: Theme,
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

pub fn run(settings: Settings, keymap: Keymap) -> Result<(), String> {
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
    let result = event_loop(settings, keymap).map_err(|e| format!("terminal: {e}"));
    drop(screen);
    result
}

fn event_loop(settings: Settings, keymap: Keymap) -> io::Result<()> {
    let mut mouse = settings.mouse;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut app = App::new(settings, keymap, terminal::size()?, io::stdout());

    let (sender, input) = unbounded();
    std::thread::spawn(move || {
        while let Ok(event) = crossterm::event::read() {
            if sender.send(event).is_err() {
                break;
            }
        }
    });

    while !app.quit {
        if app.dirty {
            app.dirty = false;
            terminal.draw(|frame| {
                if let Some(position) = view::draw(&mut app, frame.buffer_mut()) {
                    frame.set_cursor_position(position);
                }
            })?;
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
        app.tick();
    }
    app.out.flush()
}
