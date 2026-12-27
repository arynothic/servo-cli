//! Servo embedding layer: one thread owns every Servo object, and the rest of the
//! program talks to it through [`Command`] and [`Event`].

mod gl;
mod prefs;
pub mod snapshot;
mod thread;

use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use doc_model::model::{ElementId, NavLink};
use doc_model::{Document, SafeText};
pub use gl::{GlReport, configure_gl_environment, probe_gl};
use url::Url;

/// Chosen by the caller; must be unique among open tabs.
pub type TabId = u32;

#[derive(Clone, Debug)]
pub struct Options {
    pub cache_dir: Option<PathBuf>,
    pub storage_dir: Option<PathBuf>,
    /// Size of the page viewport, in pixels. Wide enough for desktop layouts by default.
    pub viewport: (u32, u32),
    /// Block all requests except to this machine.
    pub offline: bool,
    pub javascript: bool,
    pub wasm: bool,
    /// Fetch pictures. Text-only reading skips them.
    pub load_images: bool,
    /// Device pixels per CSS pixel.
    pub scale: f32,
    pub dark: bool,
    pub js_heap_limit_mb: Option<u32>,
    pub http_cache_mb: u32,
    /// Report a document at the load event, before the page settles.
    pub early_documents: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            cache_dir: None,
            storage_dir: None,
            viewport: (1280, 900),
            offline: false,
            javascript: true,
            wasm: false,
            load_images: false,
            scale: 1.0,
            dark: false,
            js_heap_limit_mb: None,
            http_cache_mb: 100,
            early_documents: false,
        }
    }
}

/// When a page counts as ready to read.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum WaitFor {
    /// The load event.
    Load,
    /// The DOM has content and has stopped changing.
    #[default]
    Idle,
    /// An element matching this CSS selector exists.
    Selector(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extraction {
    /// Only matching elements.
    pub selector: Option<String>,
    /// Whole page, with navigation and other chrome.
    pub raw: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Move,
    Down,
    Up,
}

/// A key for the page, in pixel mode.
#[derive(Clone, Debug, PartialEq)]
pub enum PageKey {
    Char(char),
    /// A `KeyboardEvent.key` name such as `Enter` or `ArrowDown`.
    Named(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open {
        tab: TabId,
        url: Url,
        wait: WaitFor,
        extraction: Extraction,
    },
    /// Make this the visible tab. Others stop updating.
    Activate(TabId),
    Close(TabId),
    Back(TabId),
    Forward(TabId),
    Reload(TabId),
    Stop(TabId),
    SetExtraction {
        tab: TabId,
        extraction: Extraction,
    },
    Click {
        tab: TabId,
        el: ElementId,
    },
    Fill {
        tab: TabId,
        el: ElementId,
        text: String,
        submit: bool,
    },
    /// Type into the site's own search and report what it finds.
    Search {
        tab: TabId,
        query: String,
    },
    CaptureElement {
        tab: TabId,
        el: ElementId,
    },
    /// Start or stop sending [`Event::Frame`].
    SetPainting {
        tab: TabId,
        on: bool,
    },
    /// Whether later loads fetch and decode images. SVG and canvas count as images.
    SetLoadImages(bool),
    /// Scroll the page itself to the element with this id, or to the top.
    ScrollTo {
        tab: TabId,
        id: String,
    },
    /// Size of the painted area, in device pixels.
    Resize {
        width: u32,
        height: u32,
    },
    Mouse {
        tab: TabId,
        x: f32,
        y: f32,
        action: MouseAction,
    },
    /// Positive `dy` moves down the page.
    Wheel {
        tab: TabId,
        x: f32,
        y: f32,
        dx: f64,
        dy: f64,
    },
    Key {
        tab: TabId,
        key: PageKey,
        ctrl: bool,
        alt: bool,
        shift: bool,
    },
    ClearCache,
}

/// RGBA pixels, row by row.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The renderer could not start. No other event follows.
    Fatal(String),
    Loading(TabId),
    Url {
        tab: TabId,
        url: SafeText,
    },
    History {
        tab: TabId,
        back: bool,
        forward: bool,
    },
    /// `settled` is false for an early look at a page that is still loading.
    Document {
        tab: TabId,
        document: Box<Document>,
        settled: bool,
    },
    /// The page could not be read; loading may still have worked.
    Failed {
        tab: TabId,
        message: SafeText,
    },
    Crashed {
        tab: TabId,
        reason: SafeText,
    },
    /// An element from an older extraction no longer exists.
    Stale(TabId),
    SearchResults {
        tab: TabId,
        query: String,
        results: Vec<NavLink>,
    },
    SearchUnavailable(TabId),
    Element {
        tab: TabId,
        el: ElementId,
        picture: Option<Picture>,
    },
    Frame {
        tab: TabId,
        picture: Picture,
    },
}

/// Handle to the Servo thread. Dropping it shuts Servo down and waits for it.
pub struct Engine {
    commands: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start(options: Options) -> (Self, Receiver<Event>) {
        let (commands, command_receiver) = unbounded();
        let (event_sender, events) = unbounded();
        let thread = std::thread::Builder::new()
            .name("servo".into())
            // Layout and script recurse deeply on real pages.
            .stack_size(8 * 1024 * 1024)
            .spawn(move || thread::run(options, command_receiver, event_sender))
            .expect("spawning a thread");
        (Self { commands: Some(commands), thread: Some(thread) }, events)
    }

    pub fn send(&self, command: Command) {
        // Fails only after a fatal error, which was already reported as an event.
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Disconnecting is the shutdown signal.
        self.commands = None;
        let Some(thread) = self.thread.take() else { return };
        // A wedged engine must not keep the user's shell waiting.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !thread.is_finished() {
            if std::time::Instant::now() > deadline {
                log::error!("Servo did not shut down within 5 seconds");
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = thread.join();
    }
}
