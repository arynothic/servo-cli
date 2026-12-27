//! Reader state and behaviour, independent of drawing.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crossterm::event::{Event as TermEvent, KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use doc_model::layout::{ImageSpace, TargetKind, layout, toggle_details};
use doc_model::model::{Block, ControlKind, ElementId, Inline, NavLink};
use doc_model::{Document, Layout, LayoutOptions, SafeText};
use engine::snapshot::Snapshots;
use engine::{Command, Engine, Event, Extraction, MouseAction, PageKey, Picture, TabId, WaitFor};
use percent_encoding::percent_decode_str;
use url::{Position, Url};

use crate::find::{Match, find};
use crate::graphics::{Canvas, Graphics, Painter, Protocol};
use crate::input::Input;
use crate::keymap::{Action, Key, Keymap, Lookup, Preset};
use crate::store::Store;
use crate::theme::Theme;
use crate::{Settings, ViewMode, clipboard, fuzzy};

const TOAST_TIME: Duration = Duration::from_millis(2500);
/// How long `g` waits for `gt` or `gg` before acting alone.
const SEQUENCE_TIME: Duration = Duration::from_millis(500);
const WHEEL_LINES: usize = 3;
const HINT_LETTERS: &[u8] = b"asdfghjklqwertyuiopzxcvbnm";

pub struct Tab {
    pub id: TabId,
    /// Known to the engine. Tabs showing only saved pages are not.
    live: bool,
    pub url: Option<Url>,
    pub document: Option<Document>,
    pub layout: Layout,
    pub scroll: usize,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub raw: bool,
    /// Showing a copy saved on an earlier visit.
    pub saved_copy: bool,
    pub find: Option<Find>,
    /// Index into `layout.targets`.
    pub focus: Option<usize>,
    /// The next document belongs to a new page, so do not keep the scroll position.
    arriving: bool,
    /// Pictures asked for, by element.
    pub pictures: HashMap<ElementId, Capture>,
    /// The page as Servo paints it, in pixel mode.
    pub frame: Option<Rc<Canvas>>,
    new_frame: Option<Picture>,
    fragment: Option<String>,
    /// Where the reader was on pages visited in this tab.
    positions: HashMap<String, usize>,
    recorded: Option<String>,
}

pub enum Capture {
    Asked,
    Failed,
    Ready(Rc<Canvas>),
}

pub struct Find {
    pub query: String,
    pub matches: Vec<Match>,
    pub current: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PromptKind {
    Open { new_tab: bool },
    Command,
    Find { from: usize },
    SiteSearch,
    Fill { el: ElementId, label: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Row(usize),
    Page(String),
    Bookmark(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    /// Shown dimmed on the right if there is room.
    pub detail: String,
    pub indent: usize,
    pub choice: Choice,
}

pub struct Picker {
    pub title: &'static str,
    pub items: Vec<Item>,
    pub filter: Input,
    pub shown: Vec<usize>,
    pub selected: usize,
}

impl Picker {
    fn new(title: &'static str, items: Vec<Item>, selected: usize) -> Self {
        let shown = (0..items.len()).collect();
        Self { title, items, filter: Input::default(), shown, selected }
    }

    fn refilter(&mut self) {
        self.shown = fuzzy::filter(&self.filter.text, self.items.iter().map(|i| i.text.as_str()));
        self.selected = 0;
    }

    fn step(&mut self, by: isize) {
        let last = self.shown.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(by).min(last);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HintUse {
    Follow,
    NewTab,
    CopyCode,
}

pub struct Hints {
    pub purpose: HintUse,
    /// Label and index into `layout.targets`, or `layout.codes` when copying.
    pub labels: Vec<(String, usize)>,
    pub typed: String,
}

pub enum Mode {
    Normal,
    Hint(Hints),
    Prompt(PromptKind, Input),
    Picker(Picker),
    Help {
        scroll: usize,
    },
    /// Keys go to the page.
    Interact,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    until: Instant,
}

pub struct App<W: Write> {
    settings: Settings,
    engine: Option<Engine>,
    events: Option<crossbeam_channel::Receiver<Event>>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    next_id: TabId,
    pub mode: Mode,
    pub keymap: Keymap,
    pub pending: Vec<Key>,
    pending_since: Instant,
    pub toast: Option<Toast>,
    pub theme: Theme,
    pub ascii: bool,
    pub mouse: bool,
    pub offline: bool,
    pub javascript: bool,
    /// Terminal size in cells.
    pub size: (u16, u16),
    history: Store,
    bookmarks: Store,
    snapshots: Option<Snapshots>,
    pub painter: Painter,
    pub view: ViewMode,
    /// Where leaving pixel mode returns to.
    text_view: ViewMode,
    images_loaded: bool,
    pub quit: bool,
    pub dirty: bool,
    /// Picker rows as last drawn: first row on screen and first item, for clicks.
    pub picker_rows: Option<(u16, usize, u16)>,
    /// Escape sequences go here.
    pub out: W,
}

impl<W: Write> App<W> {
    pub fn new(
        settings: Settings,
        keymap: Keymap,
        graphics: Graphics,
        view: ViewMode,
        size: (u16, u16),
        out: W,
    ) -> Self {
        let data = settings.data_dir.clone();
        let snapshots = settings.engine.cache_dir.as_deref().map(Snapshots::new);
        let mut app = Self {
            engine: None,
            events: None,
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            mode: Mode::Normal,
            keymap,
            pending: Vec::new(),
            pending_since: Instant::now(),
            toast: None,
            theme: settings.theme,
            ascii: settings.ascii,
            mouse: settings.mouse,
            offline: settings.engine.offline,
            javascript: settings.engine.javascript,
            size,
            history: Store::new(data.as_deref(), "history"),
            bookmarks: Store::new(data.as_deref(), "bookmarks"),
            snapshots,
            painter: Painter::new(graphics),
            view,
            text_view: if view == ViewMode::Reader { ViewMode::Reader } else { ViewMode::Hybrid },
            images_loaded: settings.engine.load_images,
            quit: false,
            dirty: true,
            picker_rows: None,
            out,
            settings,
        };
        app.add_tab();
        match app.settings.start.clone() {
            Some(url) => app.open(url),
            None => app.run(Action::Open),
        }
        app
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub fn events(&self) -> Option<&crossbeam_channel::Receiver<Event>> {
        self.events.as_ref()
    }

    /// Rows available for the page.
    pub fn page_rows(&self) -> usize {
        let chrome = 1 + u16::from(self.tabs.len() > 1);
        usize::from(self.size.1.saturating_sub(chrome)).max(1)
    }

    /// Left margin and text width.
    pub fn columns(&self) -> (u16, u16) {
        let width = self.size.0;
        let margin = if width >= 60 { 2 } else { 0 };
        // The last column holds the scroll bar.
        let room = width.saturating_sub(2 * margin).saturating_sub(u16::from(margin == 0)).max(1);
        (margin, room.min(self.settings.max_width.max(20)))
    }

    fn engine(&mut self) -> &Engine {
        // Started on first use: reading saved pages needs no browser engine.
        self.engine.get_or_insert_with(|| {
            let (engine, events) = Engine::start(self.settings.engine.clone());
            self.events = Some(events);
            engine
        })
    }

    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: false, until: Instant::now() + TOAST_TIME });
        self.dirty = true;
    }

    fn complain(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: true, until: Instant::now() + 2 * TOAST_TIME });
        self.dirty = true;
    }

    // ---- tabs and navigation ----------------------------------------------

    fn add_tab(&mut self) {
        let tab = Tab {
            id: self.next_id,
            live: false,
            url: None,
            document: None,
            layout: Layout::default(),
            scroll: 0,
            loading: false,
            back: false,
            forward: false,
            raw: self.settings.raw,
            saved_copy: false,
            find: None,
            focus: None,
            arriving: true,
            pictures: HashMap::new(),
            frame: None,
            new_frame: None,
            fragment: None,
            positions: HashMap::new(),
            recorded: None,
        };
        self.next_id += 1;
        let at = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.tabs.insert(at, tab);
        self.active = at;
        self.dirty = true;
    }

    fn close_tab(&mut self) {
        if self.tabs.len() == 1 {
            self.quit = true;
            return;
        }
        let tab = self.tabs.remove(self.active);
        if tab.live {
            self.engine().send(Command::Close(tab.id));
        }
        self.switch_to(self.active.min(self.tabs.len() - 1));
    }

    fn switch_to(&mut self, index: usize) {
        if self.view == ViewMode::Pixel && self.active < self.tabs.len() && self.tab().live {
            let tab = self.tab().id;
            self.engine().send(Command::SetPainting { tab, on: false });
        }
        self.active = index;
        let tab = self.tab();
        let (id, live) = (tab.id, tab.live);
        if live {
            self.engine().send(Command::Activate(id));
            if self.view == ViewMode::Pixel {
                self.engine().send(Command::SetPainting { tab: id, on: true });
            }
        }
        self.relayout();
        self.dirty = true;
    }

    pub fn open(&mut self, url: Url) {
        let saved = self.snapshots.as_ref().filter(|_| !self.tab().raw).and_then(|s| s.load(&url));
        let local = url.scheme() == "file" || url.host_str().is_some_and(|h| h == "localhost" || h == "127.0.0.1");
        let offline = self.offline && !local;
        let tab = self.tab_mut();
        tab.remember_position();
        tab.fragment = url.fragment().map(str::to_owned);
        tab.url = Some(url.clone());
        tab.arriving = true;
        tab.find = None;
        tab.focus = None;
        let had_copy = saved.is_some();
        if let Some(document) = saved {
            // Show the saved copy at once. The live page replaces it when it is ready.
            self.show(self.active, document, true);
        }
        if offline {
            let tab = self.tab_mut();
            tab.loading = false;
            if !had_copy {
                let page =
                    message_page("This page is not saved", "You are offline, and this page was not read before.", &[]);
                self.show(self.active, page, false);
            }
            return;
        }
        let tab = self.tab_mut();
        // Until the live page arrives, a document is still expected.
        tab.arriving = !had_copy;
        tab.loading = true;
        tab.live = true;
        let command = Command::Open {
            tab: tab.id,
            url,
            wait: WaitFor::Idle,
            extraction: Extraction { selector: None, raw: tab.raw },
        };
        self.engine().send(command);
        if self.view == ViewMode::Pixel {
            let id = self.tab().id;
            self.resize_page();
            self.engine().send(Command::SetPainting { tab: id, on: true });
        }
        self.dirty = true;
    }

    fn open_new_tab(&mut self, url: Url) {
        if self.view == ViewMode::Pixel && self.tab().live {
            let tab = self.tab().id;
            self.engine().send(Command::SetPainting { tab, on: false });
        }
        self.add_tab();
        self.open(url);
    }

    fn open_text(&mut self, text: &str, new_tab: bool) {
        match (self.settings.resolve)(text) {
            Ok(url) if new_tab => self.open_new_tab(url),
            Ok(url) => self.open(url),
            Err(error) => self.complain(SafeText::single_line(&error).into_string()),
        }
    }

    fn follow(&mut self, href: &str, el: Option<ElementId>, new_tab: bool) {
        let Ok(url) = Url::parse(href) else { return self.complain("This link has no address") };
        let current = self.tab().url.clone();
        let from_web = current.as_ref().is_some_and(|u| matches!(u.scheme(), "http" | "https"));
        match url.scheme() {
            "http" | "https" => {},
            // A web page must not be able to steer the reader to local files.
            "file" if !from_web => {},
            "javascript" => {
                if let Some(el) = el {
                    let id = self.tab().id;
                    self.engine().send(Command::Click { tab: id, el });
                }
                return;
            },
            scheme => {
                let message = format!("Not opening {scheme}: links");
                return self.complain(message);
            },
        }
        if new_tab {
            return self.open_new_tab(url);
        }
        let strip = |url: &Url| {
            let mut url = url.clone();
            url.set_fragment(None);
            url
        };
        if let Some(fragment) = url.fragment().filter(|_| current.as_ref().map(strip) == Some(strip(&url))) {
            return self.jump_to_fragment(&fragment.to_owned());
        }
        let same_site = current.is_some_and(|c| c.origin() == url.origin() && c.scheme() != "file");
        let tab = self.tab();
        match el {
            // Clicking lets single-page sites navigate without a full load.
            Some(el) if same_site && tab.live && !tab.saved_copy && !self.offline => {
                let id = tab.id;
                self.tab_mut().loading = true;
                self.engine().send(Command::Click { tab: id, el });
                self.dirty = true;
            },
            _ => self.open(url),
        }
    }

    fn jump_to_fragment(&mut self, fragment: &str) {
        let id = percent_decode_str(fragment).decode_utf8_lossy().into_owned();
        match self.tab().layout.anchor(&id) {
            Some(line) => self.scroll_to(line),
            None if id.is_empty() || id == "top" => self.scroll_to(0),
            None => self.complain(format!("No section named {}", SafeText::single_line(&id))),
        }
    }

    // ---- engine events ----------------------------------------------------

    pub fn engine_event(&mut self, event: Event) {
        self.dirty = true;
        let find_tab = |tabs: &[Tab], id: TabId| tabs.iter().position(|t| t.id == id);
        match event {
            Event::Fatal(message) => {
                for tab in &mut self.tabs {
                    tab.loading = false;
                }
                let page = message_page("The browser engine could not start", &message, &[]);
                self.show(self.active, page, false);
            },
            Event::Loading(id) => {
                if let Some(i) = find_tab(&self.tabs, id) {
                    self.tabs[i].loading = true;
                }
            },
            Event::Url { tab, url } => {
                let Some(i) = find_tab(&self.tabs, tab) else { return };
                let Ok(url) = Url::parse(&url) else { return };
                let tab = &mut self.tabs[i];
                if tab.url.as_ref() == Some(&url) || url.as_str() == "about:blank" {
                    return;
                }
                let same_page =
                    tab.url.as_ref().is_some_and(|old| old[..Position::AfterQuery] == url[..Position::AfterQuery]);
                if !same_page {
                    tab.remember_position();
                    tab.arriving = true;
                    tab.find = None;
                    tab.focus = None;
                }
                tab.fragment = url.fragment().map(str::to_owned);
                tab.url = Some(url);
            },
            Event::History { tab, back, forward } => {
                if let Some(i) = find_tab(&self.tabs, tab) {
                    (self.tabs[i].back, self.tabs[i].forward) = (back, forward);
                }
            },
            Event::Document { tab, document, settled } => {
                let Some(i) = find_tab(&self.tabs, tab) else { return };
                if document.blocks.is_empty() && !settled {
                    return;
                }
                self.tabs[i].loading = !settled;
                self.document(i, *document, settled);
            },
            Event::Failed { tab, message } => {
                let Some(i) = find_tab(&self.tabs, tab) else { return };
                self.tabs[i].loading = false;
                self.failed(i, &message);
            },
            Event::Crashed { tab, reason } => {
                let Some(i) = find_tab(&self.tabs, tab) else { return };
                self.tabs[i].loading = false;
                let reload = self.keymap.first_key(Action::Reload);
                (self.tabs[i].frame, self.tabs[i].new_frame) = (None, None);
                let page = message_page("This page crashed", &reason, &[format!("Press {reload} to load it again.")]);
                self.show(i, page, false);
            },
            Event::Stale(tab) => {
                if let Some(i) = find_tab(&self.tabs, tab) {
                    self.tabs[i].loading = false;
                    self.complain("The page changed. Try again.");
                    let extraction = Extraction { selector: None, raw: self.tabs[i].raw };
                    self.engine().send(Command::SetExtraction { tab, extraction });
                }
            },
            Event::SearchResults { tab, query, results } => {
                if self.tab().id != tab {
                    return;
                }
                self.tab_mut().loading = false;
                if results.is_empty() {
                    return self.say(format!("No results for {query}"));
                }
                self.mode = Mode::Picker(Picker::new("Search results", links_to_items(&results), 0));
            },
            Event::SearchUnavailable(tab) => {
                if self.tab().id == tab {
                    self.tab_mut().loading = false;
                    self.complain("This page has no search box I can use");
                }
            },
            Event::Element { tab, el, picture } => {
                let Some(i) = find_tab(&self.tabs, tab) else { return };
                let slot = self.tabs[i].layout.images.iter().find(|s| s.image.el == Some(el));
                let Some(slot) = slot else { return };
                let canvas = picture.and_then(|p| self.painter.canvas(&p, slot.columns as u16, slot.rows as u16));
                self.tabs[i].pictures.insert(el, canvas.map_or(Capture::Failed, Capture::Ready));
            },
            Event::Frame { tab, picture } => {
                if let Some(i) = find_tab(&self.tabs, tab).filter(|_| self.view == ViewMode::Pixel) {
                    self.tabs[i].new_frame = Some(picture);
                }
            },
        }
    }

    /// The engine thread ended. Without this its closed channel would wake us forever.
    pub fn engine_stopped(&mut self) {
        self.events = None;
        self.engine = None;
        for tab in &mut self.tabs {
            (tab.loading, tab.live) = (false, false);
        }
        self.dirty = true;
    }

    fn document(&mut self, index: usize, document: Document, settled: bool) {
        if !document.error.is_empty() {
            return self.failed(index, &document.error);
        }
        if document.blocks.is_empty() {
            let raw_key = self.keymap.first_key(Action::ToggleRaw);
            let page = message_page(
                "Nothing to read here",
                "The page loaded, but no text was found in it.",
                &[format!("Press {raw_key} to show the whole page.")],
            );
            return self.show(index, page, false);
        }
        let tab = &self.tabs[index];
        if let (true, false, Some(url)) = (settled, tab.raw, &tab.url) {
            if let Some(Err(error)) = self.snapshots.as_ref().map(|s| s.save(url, &document)) {
                log::warn!("could not save the page: {error}");
            }
            if tab.recorded.as_deref() != Some(url.as_str()) {
                let url = url.to_string();
                if let Err(error) = self.history.add(&url, &document.title) {
                    log::warn!("could not record history: {error}");
                }
                self.tabs[index].recorded = Some(url);
            }
        }
        self.show(index, document, false);
    }

    /// Keep showing a saved copy if there is one; otherwise explain.
    fn failed(&mut self, index: usize, message: &str) {
        let tab = &self.tabs[index];
        if tab.saved_copy {
            return self.complain(format!("Showing the saved copy: {message}"));
        }
        let mut hints = vec![format!("Press {} to try again.", self.keymap.first_key(Action::Reload))];
        if let Some(url) = &tab.url {
            hints.insert(0, url.to_string());
        }
        let page = message_page("Could not load this page", message, &hints);
        self.show(index, page, false);
    }

    fn show(&mut self, index: usize, document: Document, saved_copy: bool) {
        let options = self.layout_options(!saved_copy);
        let tab = &mut self.tabs[index];
        let place = if tab.arriving { None } else { Some(tab.place()) };
        tab.set_layout(layout(&document, &options));
        tab.document = Some(document);
        tab.saved_copy = saved_copy;
        if tab.focus.is_some_and(|f| f >= tab.layout.targets.len()) {
            tab.focus = None;
        }
        let rows = self.page_rows();
        let tab = &mut self.tabs[index];
        let line = match place {
            Some(place) => tab.find_place(place),
            None => {
                let key = tab.url.as_ref().map(Url::as_str).unwrap_or_default();
                let visited = tab.positions.get(key).copied();
                let fragment = tab.fragment.take().map(|f| percent_decode_str(&f).decode_utf8_lossy().into_owned());
                visited.or_else(|| tab.layout.anchor(&fragment?)).unwrap_or(0)
            },
        };
        tab.arriving = false;
        tab.scroll = line.min(tab.layout.lines.len().saturating_sub(rows));
        tab.refresh_find();
        // Labels point at the old layout.
        if index == self.active && matches!(self.mode, Mode::Hint(_)) {
            self.mode = Mode::Normal;
        }
        self.dirty = true;
    }

    fn layout_options(&self, live: bool) -> LayoutOptions {
        let show = live && self.view != ViewMode::Reader && self.images_loaded;
        let images = self.painter.graphics.protocol.filter(|_| show).map(|_| {
            let (width, height) = self.page_cell();
            let scale = self.painter.graphics.scale();
            ImageSpace {
                cell_width: width / scale,
                cell_height: height / scale,
                max_rows: (self.page_rows() * 3 / 4).max(4),
            }
        });
        LayoutOptions { width: self.columns().1.into(), ascii: self.ascii, plain: !self.theme.color, images }
    }

    // ---- pictures and pixel mode ------------------------------------------

    /// Pixels Servo paints per terminal cell.
    fn page_cell(&self) -> (f32, f32) {
        let graphics = self.painter.graphics;
        match graphics.protocol {
            Some(Protocol::HalfBlocks) | None => (8.0 * graphics.scale(), 16.0 * graphics.scale()),
            _ => (graphics.cell.0.into(), graphics.cell.1.into()),
        }
    }

    /// Pixel mode is on and there is something to show.
    pub fn pixels(&self) -> bool {
        self.view == ViewMode::Pixel && self.tab().frame.is_some()
    }

    fn resize_page(&mut self) {
        let (width, height) = if self.view == ViewMode::Pixel {
            let cell = self.page_cell();
            (u32::from(self.size.0) * cell.0 as u32, self.page_rows() as u32 * cell.1 as u32)
        } else {
            self.settings.engine.viewport
        };
        self.engine().send(Command::Resize { width, height });
    }

    pub fn set_view(&mut self, view: ViewMode) {
        if view == self.view {
            return;
        }
        if view != ViewMode::Reader && self.painter.graphics.protocol.is_none() {
            return self.complain("No way to show pictures here. Try --images halfblocks");
        }
        let was = std::mem::replace(&mut self.view, view);
        if view != ViewMode::Pixel {
            self.text_view = view;
        }
        let (id, live) = (self.tab().id, self.tab().live && !self.offline);
        let reload = view != ViewMode::Reader && !self.images_loaded;
        if reload {
            self.images_loaded = true;
            self.settings.engine.load_images = true;
        }
        if self.engine.is_some() {
            if reload {
                self.engine().send(Command::SetLoadImages(true));
            }
            if view == ViewMode::Pixel || was == ViewMode::Pixel {
                self.resize_page();
            }
            if live {
                self.engine().send(Command::SetPainting { tab: id, on: view == ViewMode::Pixel });
                if reload {
                    self.tab_mut().loading = true;
                    self.engine().send(Command::Reload(id));
                } else if view == ViewMode::Pixel {
                    let tab = self.tab();
                    let above = tab.layout.headings.iter().rfind(|h| h.line <= tab.scroll && !h.id.is_empty());
                    let id = above.filter(|_| tab.scroll > 0).map(|h| h.id.to_string()).unwrap_or_default();
                    let tab = tab.id;
                    self.engine().send(Command::ScrollTo { tab, id });
                }
            }
        }
        for tab in &mut self.tabs {
            (tab.frame, tab.new_frame) = (None, None);
        }
        if view == ViewMode::Pixel && !live {
            self.view = self.text_view;
            return self.complain("This needs the live page");
        }
        self.relayout();
    }

    /// Get ready to draw: take the newest frame and ask for pictures near the view.
    pub fn prepare(&mut self) {
        let (columns, rows) = (self.size.0, self.page_rows() as u16);
        let tab = &mut self.tabs[self.active];
        if let Some(picture) = tab.new_frame.take()
            && !tab.frame.as_ref().is_some_and(|f| f.shows(&picture))
        {
            tab.frame = self.painter.canvas(&picture, columns, rows);
            self.dirty = true;
        }
        let tab = self.tab();
        if self.view != ViewMode::Hybrid || !tab.live || tab.saved_copy || tab.loading || self.offline {
            return;
        }
        let screen = self.page_rows();
        let near = |slot: &doc_model::layout::ImageSlot, screens: usize| {
            slot.line < tab.scroll + screen * (screens + 1) && slot.line + slot.rows + screen * screens > tab.scroll
        };
        let mut wanted = Vec::new();
        let mut far = Vec::new();
        for slot in &tab.layout.images {
            let Some(el) = slot.image.el else { continue };
            if near(slot, 1) && !tab.pictures.contains_key(&el) {
                wanted.push(el);
            } else if !near(slot, 5) {
                far.push(el);
            }
        }
        let id = tab.id;
        for el in far {
            self.tab_mut().pictures.remove(&el);
        }
        for el in wanted {
            self.tab_mut().pictures.insert(el, Capture::Asked);
            self.engine().send(Command::CaptureElement { tab: id, el });
        }
    }

    /// Middle of a cell, in page pixels.
    fn page_point(&self, column: u16, row: u16) -> (f32, f32) {
        let (width, height) = self.page_cell();
        let top = u16::from(self.tabs.len() > 1);
        ((f32::from(column) + 0.5) * width, (f32::from(row.saturating_sub(top)) + 0.5) * height)
    }

    fn page_mouse(&mut self, column: u16, row: u16, action: MouseAction) {
        let top = u16::from(self.tabs.len() > 1);
        if row < top || usize::from(row - top) >= self.page_rows() {
            return;
        }
        let ((x, y), tab) = (self.page_point(column, row), self.tab().id);
        self.engine().send(Command::Mouse { tab, x, y, action });
    }

    fn page_wheel(&mut self, column: u16, row: u16, lines: isize) {
        let (x, y) = self.page_point(column, row);
        let dy = lines as f64 * f64::from(self.page_cell().1);
        let tab = self.tab().id;
        self.engine().send(Command::Wheel { tab, x, y, dx: 0.0, dy });
    }

    fn page_key(&mut self, key: Key) {
        use crossterm::event::KeyModifiers;
        let named = match key.code {
            KeyCode::Char(c) => PageKey::Char(c),
            KeyCode::Enter => PageKey::Named("Enter"),
            KeyCode::Tab | KeyCode::BackTab => PageKey::Named("Tab"),
            KeyCode::Backspace => PageKey::Named("Backspace"),
            KeyCode::Delete => PageKey::Named("Delete"),
            KeyCode::Left => PageKey::Named("ArrowLeft"),
            KeyCode::Right => PageKey::Named("ArrowRight"),
            KeyCode::Up => PageKey::Named("ArrowUp"),
            KeyCode::Down => PageKey::Named("ArrowDown"),
            KeyCode::Home => PageKey::Named("Home"),
            KeyCode::End => PageKey::Named("End"),
            KeyCode::PageUp => PageKey::Named("PageUp"),
            KeyCode::PageDown => PageKey::Named("PageDown"),
            _ => return,
        };
        let has = |m| key.modifiers.contains(m);
        let command = Command::Key {
            tab: self.tab().id,
            key: named,
            ctrl: has(KeyModifiers::CONTROL),
            alt: has(KeyModifiers::ALT),
            shift: has(KeyModifiers::SHIFT) || key.code == KeyCode::BackTab,
        };
        self.engine().send(command);
    }

    /// Actions that mean something else on the painted page. Returns true if handled.
    fn run_on_pixels(&mut self, action: Action) -> bool {
        let page = self.page_rows().saturating_sub(2).max(1) as isize;
        let (column, row) = (self.size.0 / 2, self.page_rows() as u16 / 2);
        let far = 1_000_000;
        let lines = match action {
            Action::LineDown => 2,
            Action::LineUp => -2,
            Action::HalfDown => page / 2,
            Action::HalfUp => -(page / 2),
            Action::PageDown => page,
            Action::PageUp => -page,
            Action::Top => -far,
            Action::Bottom => far,
            Action::FocusNext | Action::FocusPrev | Action::Activate => {
                let code = match action {
                    Action::FocusNext => KeyCode::Tab,
                    Action::FocusPrev => KeyCode::BackTab,
                    _ => KeyCode::Enter,
                };
                self.page_key(Key { code, modifiers: crossterm::event::KeyModifiers::NONE });
                return true;
            },
            Action::NextHeading
            | Action::PrevHeading
            | Action::Hint
            | Action::HintNewTab
            | Action::CopyCode
            | Action::Toc
            | Action::Find
            | Action::FindNext
            | Action::FindPrev => {
                // These work on text.
                self.set_view(self.text_view);
                return false;
            },
            _ => return false,
        };
        self.page_wheel(column, row, lines);
        true
    }

    /// Reflow for a new width, keeping the reader's place.
    fn relayout(&mut self) {
        let options = self.layout_options(!self.tab().saved_copy);
        let rows = self.page_rows();
        let tab = self.tab_mut();
        let Some(document) = &tab.document else { return };
        let place = tab.place();
        let new = layout(document, &options);
        tab.set_layout(new);
        tab.scroll = tab.find_place(place).min(tab.layout.lines.len().saturating_sub(rows));
        tab.refresh_find();
        self.dirty = true;
    }

    // ---- time -------------------------------------------------------------

    /// When something will change without input. `None` lets the reader sleep.
    pub fn next_wakeup(&self) -> Option<Instant> {
        let mut times = Vec::new();
        if let Some(toast) = &self.toast {
            times.push(toast.until);
        }
        if !self.pending.is_empty() {
            times.push(self.pending_since + SEQUENCE_TIME);
        }
        if self.painter.waiting() {
            times.push(Instant::now() + Duration::from_millis(15));
        }
        if self.tab().loading {
            times.push(Instant::now() + Duration::from_millis(120));
        }
        times.into_iter().min()
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        if self.toast.as_ref().is_some_and(|t| t.until <= now) {
            self.toast = None;
            self.dirty = true;
        }
        if !self.pending.is_empty() && self.pending_since + SEQUENCE_TIME <= now {
            let keys = std::mem::take(&mut self.pending);
            if let Lookup::Pending(Some(action)) = self.keymap.lookup(&keys) {
                self.run(action);
            }
            self.dirty = true;
        }
        if self.tab().loading || self.painter.waiting() {
            self.dirty = true;
        }
    }

    // ---- input ------------------------------------------------------------

    pub fn terminal_event(&mut self, event: TermEvent) {
        match event {
            TermEvent::Key(key) if key.kind != KeyEventKind::Release => {
                self.dirty = true;
                self.key(key.into());
            },
            TermEvent::Resize(width, height) => {
                self.size = (width, height);
                self.painter.forget_screen();
                self.relayout();
                if self.view == ViewMode::Pixel && self.engine.is_some() {
                    self.resize_page();
                }
                self.dirty = true;
            },
            TermEvent::Paste(text) => {
                match &mut self.mode {
                    Mode::Prompt(_, input) => input.insert(text.trim()),
                    Mode::Picker(picker) => {
                        picker.filter.insert(text.trim());
                        picker.refilter();
                    },
                    _ => {},
                }
                self.prompt_changed();
                self.dirty = true;
            },
            TermEvent::Mouse(mouse) if self.pixels() && matches!(self.mode, Mode::Normal | Mode::Interact) => {
                let (column, row) = (mouse.column, mouse.row);
                match mouse.kind {
                    MouseEventKind::ScrollDown => self.page_wheel(column, row, WHEEL_LINES as isize),
                    MouseEventKind::ScrollUp => self.page_wheel(column, row, -(WHEEL_LINES as isize)),
                    MouseEventKind::Down(MouseButton::Left) => {
                        self.page_mouse(column, row, MouseAction::Move);
                        self.page_mouse(column, row, MouseAction::Down);
                    },
                    MouseEventKind::Up(MouseButton::Left) => self.page_mouse(column, row, MouseAction::Up),
                    MouseEventKind::Moved | MouseEventKind::Drag(MouseButton::Left) => {
                        self.page_mouse(column, row, MouseAction::Move);
                    },
                    _ => {},
                }
            },
            TermEvent::Mouse(mouse) => match mouse.kind {
                MouseEventKind::ScrollDown => self.wheel(true),
                MouseEventKind::ScrollUp => self.wheel(false),
                MouseEventKind::Down(MouseButton::Left) => self.click(mouse.column, mouse.row),
                _ => {},
            },
            _ => {},
        }
    }

    fn wheel(&mut self, down: bool) {
        let by = if down { WHEEL_LINES as isize } else { -(WHEEL_LINES as isize) };
        match &mut self.mode {
            Mode::Picker(picker) => picker.step(by.signum()),
            Mode::Help { scroll } => *scroll = scroll.saturating_add_signed(by),
            _ => self.scroll_by(by),
        }
        self.dirty = true;
    }

    fn click(&mut self, column: u16, row: u16) {
        self.dirty = true;
        match &mut self.mode {
            Mode::Picker(picker) => {
                let Some((top, first, count)) = self.picker_rows else { return };
                if (top..top + count).contains(&row) {
                    let item = first + usize::from(row - top);
                    if item < picker.shown.len() {
                        picker.selected = item;
                        self.choose(false);
                    }
                } else {
                    self.mode = Mode::Normal;
                }
            },
            Mode::Normal => {
                let top = u16::from(self.tabs.len() > 1);
                let margin = self.columns().0;
                if row < top || column < margin || usize::from(row - top) >= self.page_rows() {
                    return;
                }
                let tab = self.tab();
                let Some(line) = tab.layout.lines.get(tab.scroll + usize::from(row - top)) else { return };
                let mut x = usize::from(margin);
                let hit = line.spans.iter().find(|span| {
                    let start = x;
                    x += span.width();
                    (start..x).contains(&usize::from(column))
                });
                if let Some(target) = hit.and_then(|s| s.target) {
                    self.tab_mut().focus = Some(target);
                    self.activate(target, false);
                }
            },
            _ => self.mode = Mode::Normal,
        }
    }

    fn key(&mut self, key: Key) {
        let cancel = key.code == KeyCode::Esc || key == "ctrl-c".parse().expect("valid key");
        match &mut self.mode {
            Mode::Normal => self.normal_key(key),
            Mode::Interact if cancel => self.mode = Mode::Normal,
            Mode::Interact => self.page_key(key),
            Mode::Help { scroll } => match key.code {
                KeyCode::Down | KeyCode::Char('j') => *scroll += 1,
                KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
                KeyCode::PageDown | KeyCode::Char(' ') => *scroll += 10,
                KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
                _ => self.mode = Mode::Normal,
            },
            Mode::Hint(hints) => match key.code {
                KeyCode::Char(c) if key.modifiers.is_empty() && c.is_ascii_alphabetic() => {
                    hints.typed.push(c.to_ascii_lowercase());
                    let typed = &hints.typed;
                    let left: Vec<&(String, usize)> =
                        hints.labels.iter().filter(|(l, _)| l.starts_with(typed)).collect();
                    match left[..] {
                        [] => self.mode = Mode::Normal,
                        [(label, index)] if label == typed => {
                            let (index, purpose) = (*index, hints.purpose);
                            self.mode = Mode::Normal;
                            match purpose {
                                HintUse::CopyCode => self.copy_code(index),
                                HintUse::Follow => self.activate(index, false),
                                HintUse::NewTab => self.activate(index, true),
                            }
                        },
                        _ => {},
                    }
                },
                KeyCode::Backspace if !hints.typed.is_empty() => drop(hints.typed.pop()),
                _ => self.mode = Mode::Normal,
            },
            Mode::Prompt(kind, input) => {
                if cancel || key.code == KeyCode::Backspace && input.text.is_empty() {
                    if let PromptKind::Find { from } = *kind {
                        let tab = self.tab_mut();
                        tab.find = None;
                        tab.scroll = from;
                    }
                    self.mode = Mode::Normal;
                } else if key.code == KeyCode::Enter {
                    self.submit();
                } else if input.key(key) {
                    self.prompt_changed();
                }
            },
            Mode::Picker(picker) => {
                let ctrl = key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL);
                match key.code {
                    _ if cancel => self.mode = Mode::Normal,
                    KeyCode::Enter => self.choose(key.modifiers.contains(crossterm::event::KeyModifiers::ALT)),
                    KeyCode::Char('t') if ctrl => self.choose(true),
                    KeyCode::Char('d') if ctrl => self.delete_choice(),
                    KeyCode::Down | KeyCode::Tab => picker.step(1),
                    KeyCode::Up | KeyCode::BackTab => picker.step(-1),
                    KeyCode::Char('n' | 'j') if ctrl => picker.step(1),
                    KeyCode::Char('p' | 'k') if ctrl => picker.step(-1),
                    KeyCode::PageDown => picker.step(10),
                    KeyCode::PageUp => picker.step(-10),
                    _ => {
                        if picker.filter.key(key) {
                            picker.refilter();
                        }
                    },
                }
            },
        }
    }

    fn normal_key(&mut self, key: Key) {
        self.pending.push(key);
        self.pending_since = Instant::now();
        match self.keymap.lookup(&self.pending) {
            Lookup::Action(action) => {
                self.pending.clear();
                self.run(action);
            },
            Lookup::Pending(_) => {},
            Lookup::None => {
                let typed = std::mem::take(&mut self.pending);
                // `g` then `j`: do both instead of dropping the second.
                if typed.len() > 1 {
                    if let Lookup::Pending(Some(action)) = self.keymap.lookup(&typed[..typed.len() - 1]) {
                        self.run(action);
                    }
                    self.normal_key(key);
                }
            },
        }
    }

    pub fn run(&mut self, action: Action) {
        self.dirty = true;
        if self.pixels() && self.run_on_pixels(action) {
            return;
        }
        let page = self.page_rows().saturating_sub(2).max(1) as isize;
        match action {
            Action::LineDown => self.scroll_by(1),
            Action::LineUp => self.scroll_by(-1),
            Action::HalfDown => self.scroll_by(page / 2),
            Action::HalfUp => self.scroll_by(-(page / 2)),
            Action::PageDown => self.scroll_by(page),
            Action::PageUp => self.scroll_by(-page),
            Action::Top => self.scroll_to(0),
            Action::Bottom => self.scroll_to(usize::MAX),
            Action::NextHeading => {
                let tab = self.tab();
                match tab.layout.headings.iter().find(|h| h.line > tab.scroll) {
                    Some(heading) => self.scroll_to(heading.line),
                    None => self.scroll_to(usize::MAX),
                }
            },
            Action::PrevHeading => {
                let tab = self.tab();
                let line = tab.layout.headings.iter().rev().find(|h| h.line < tab.scroll).map_or(0, |h| h.line);
                self.scroll_to(line);
            },
            Action::Hint => self.start_hints(HintUse::Follow),
            Action::HintNewTab => self.start_hints(HintUse::NewTab),
            Action::FocusNext => self.move_focus(true),
            Action::FocusPrev => self.move_focus(false),
            Action::Activate => match self.tab().focus {
                Some(target) => self.activate(target, false),
                None => self.start_hints(HintUse::Follow),
            },
            Action::CopyCode => self.start_copy(),
            Action::CopyUrl => {
                if let Some(url) = self.tab().url.as_ref().map(Url::to_string) {
                    self.copy(&SafeText::single_line(&url), "address");
                }
            },
            Action::Toc => self.show_toc(),
            Action::Find => {
                let from = self.tab().scroll;
                self.mode = Mode::Prompt(PromptKind::Find { from }, Input::default());
            },
            Action::FindNext => self.step_find(true),
            Action::FindPrev => self.step_find(false),
            Action::SiteSearch => self.mode = Mode::Prompt(PromptKind::SiteSearch, Input::default()),
            Action::Open => self.mode = Mode::Prompt(PromptKind::Open { new_tab: false }, Input::default()),
            Action::NewTab => self.mode = Mode::Prompt(PromptKind::Open { new_tab: true }, Input::default()),
            Action::EditUrl => {
                let url = self.tab().url.as_ref().map(Url::to_string).unwrap_or_default();
                self.mode = Mode::Prompt(PromptKind::Open { new_tab: false }, Input::new(&url));
            },
            Action::CloseTab => self.close_tab(),
            Action::NextTab => self.switch_to((self.active + 1) % self.tabs.len()),
            Action::PrevTab => self.switch_to((self.active + self.tabs.len() - 1) % self.tabs.len()),
            Action::Back | Action::Forward => self.travel(action == Action::Back),
            Action::Reload => self.reload(),
            Action::ToggleRaw => self.toggle_raw(),
            Action::TogglePixels => {
                self.set_view(if self.view == ViewMode::Pixel { self.text_view } else { ViewMode::Pixel });
            },
            Action::Interact if self.pixels() => self.mode = Mode::Interact,
            Action::Interact => {
                let key = self.keymap.first_key(Action::TogglePixels);
                self.say(format!("Press {key} for the drawn page first"));
            },
            Action::History => {
                let items = self.history.entries().into_iter().map(|e| entry_item(e, Choice::Page)).collect();
                self.pick("History", items, "No history yet");
            },
            Action::Bookmarks => {
                let items = self.bookmarks.entries().into_iter().map(|e| entry_item(e, Choice::Bookmark)).collect();
                self.pick("Bookmarks (Ctrl-d deletes)", items, "No bookmarks yet");
            },
            Action::AddBookmark => self.add_bookmark(),
            Action::Command => self.mode = Mode::Prompt(PromptKind::Command, Input::default()),
            Action::ToggleMouse => {
                self.mouse = !self.mouse;
                self.say(if self.mouse { "Mouse on" } else { "Mouse off: select text with your terminal" });
            },
            Action::Help => self.mode = Mode::Help { scroll: 0 },
            Action::Cancel => {
                let tab = self.tab_mut();
                (tab.find, tab.focus) = (None, None);
                if tab.loading && tab.live {
                    let id = tab.id;
                    tab.loading = false;
                    self.engine().send(Command::Stop(id));
                }
                self.toast = None;
            },
            Action::Quit => self.quit = true,
        }
        self.dirty = true;
    }

    fn travel(&mut self, back: bool) {
        let tab = self.tab();
        let (id, possible) = (tab.id, tab.live && if back { tab.back } else { tab.forward });
        if !possible {
            return self.say(if back { "No earlier page" } else { "No later page" });
        }
        self.tab_mut().loading = true;
        self.engine().send(if back { Command::Back(id) } else { Command::Forward(id) });
    }

    fn reload(&mut self) {
        let tab = self.tab();
        let Some(url) = tab.url.clone() else { return };
        // An error page may have replaced the document, so load by address.
        if tab.live && !self.offline && tab.document.as_ref().is_some_and(|d| !d.url.is_empty()) {
            let id = tab.id;
            self.tab_mut().loading = true;
            self.engine().send(Command::Reload(id));
        } else {
            self.open(url);
        }
    }

    fn toggle_raw(&mut self) {
        let tab = self.tab_mut();
        tab.raw = !tab.raw;
        tab.arriving = true;
        let (id, raw, live, saved) = (tab.id, tab.raw, tab.live, tab.saved_copy);
        if live && !saved {
            self.engine().send(Command::SetExtraction { tab: id, extraction: Extraction { selector: None, raw } });
        }
        self.say(if raw { "Showing the whole page" } else { "Showing the article only" });
    }

    fn add_bookmark(&mut self) {
        let tab = self.tab();
        let Some(url) = tab.url.as_ref().map(Url::to_string) else { return };
        let title = tab.document.as_ref().map(|d| d.title.to_string()).unwrap_or_default();
        match self.bookmarks.add(&url, &title) {
            Ok(()) => self.say("Bookmarked"),
            Err(error) => self.complain(format!("Could not save the bookmark: {error}")),
        }
    }

    // ---- scrolling and focus ----------------------------------------------

    fn scroll_to(&mut self, line: usize) {
        let rows = self.page_rows();
        let tab = self.tab_mut();
        tab.scroll = line.min(tab.layout.lines.len().saturating_sub(rows));
    }

    fn scroll_by(&mut self, by: isize) {
        self.scroll_to(self.tab().scroll.saturating_add_signed(by));
    }

    /// Bring a row into view with some context, moving only if needed.
    fn reveal(&mut self, line: usize) {
        let rows = self.page_rows();
        let scroll = self.tab().scroll;
        if line < scroll || line >= scroll + rows {
            self.scroll_to(line.saturating_sub(rows / 3));
        }
    }

    fn visible(&self) -> std::ops::Range<usize> {
        let tab = self.tab();
        tab.scroll..(tab.scroll + self.page_rows()).min(tab.layout.lines.len())
    }

    fn visible_targets(&self) -> Vec<usize> {
        let mut found = Vec::new();
        for line in &self.tab().layout.lines[self.visible()] {
            for target in line.spans.iter().filter_map(|s| s.target) {
                if !found.contains(&target) {
                    found.push(target);
                }
            }
        }
        found
    }

    fn move_focus(&mut self, forward: bool) {
        let visible = self.visible_targets();
        let tab = self.tab();
        let count = tab.layout.targets.len();
        if count == 0 {
            return self.say("No links on this page");
        }
        let next = match tab.focus {
            Some(at) if visible.contains(&at) => (at + if forward { 1 } else { count - 1 }) % count,
            _ => {
                let near = if forward { visible.first() } else { visible.last() };
                let after = tab.layout.targets.iter().position(|t| t.line >= tab.scroll);
                near.copied().or(after).unwrap_or(0)
            },
        };
        let line = tab.layout.targets[next].line;
        self.tab_mut().focus = Some(next);
        self.reveal(line);
    }

    fn start_hints(&mut self, purpose: HintUse) {
        let mut targets = self.visible_targets();
        if purpose == HintUse::NewTab {
            let all = &self.tab().layout.targets;
            targets.retain(|t| matches!(all[*t].kind, TargetKind::Link { .. }));
        }
        if targets.is_empty() {
            return self.say("No links in view");
        }
        let labels = hint_labels(targets.len()).into_iter().zip(targets).collect();
        self.mode = Mode::Hint(Hints { purpose, labels, typed: String::new() });
    }

    fn activate(&mut self, index: usize, new_tab: bool) {
        let tab = self.tab();
        let Some(target) = tab.layout.targets.get(index).cloned() else { return };
        let (id, live) = (tab.id, tab.live && !tab.saved_copy);
        match target.kind {
            TargetKind::Link { href } => self.follow(&href, target.el, new_tab),
            TargetKind::Details { path } => {
                let options = self.layout_options(!self.tab().saved_copy);
                let tab = self.tab_mut();
                if let Some(document) = &mut tab.document
                    && toggle_details(&mut document.blocks, &path)
                {
                    let new = layout(document, &options);
                    tab.set_layout(new);
                    tab.refresh_find();
                }
                // Keep the page in step: some load their content when opened.
                if let (true, Some(el)) = (live, target.el) {
                    self.engine().send(Command::Click { tab: id, el });
                }
                self.scroll_by(0);
            },
            TargetKind::Control { kind } => {
                let (true, Some(el)) = (live, target.el) else {
                    return self.complain("This needs the live page");
                };
                match kind {
                    ControlKind::Input | ControlKind::Search => {
                        self.mode = Mode::Prompt(PromptKind::Fill { el, label: target.label }, Input::default());
                    },
                    ControlKind::Select => self.say("Drop-down lists are not supported yet"),
                    ControlKind::Button | ControlKind::Checkbox | ControlKind::Tab => {
                        self.engine().send(Command::Click { tab: id, el });
                    },
                }
            },
        }
        self.dirty = true;
    }

    // ---- copying ----------------------------------------------------------

    fn start_copy(&mut self) {
        let visible = self.visible();
        let codes = &self.tab().layout.codes;
        let shown: Vec<usize> = (0..codes.len())
            .filter(|&i| codes[i].first_line < visible.end && codes[i].last_line >= visible.start)
            .collect();
        match shown[..] {
            [] => self.say("No code in view"),
            [only] => self.copy_code(only),
            _ => {
                let labels = hint_labels(shown.len()).into_iter().zip(shown).collect();
                self.mode = Mode::Hint(Hints { purpose: HintUse::CopyCode, labels, typed: String::new() });
            },
        }
    }

    fn copy_code(&mut self, index: usize) {
        let Some(code) = self.tab().layout.codes.get(index) else { return };
        let text = SafeText::new(&code.text);
        let lines = text.lines().count();
        self.copy(&text, &format!("{lines} {}", if lines == 1 { "line" } else { "lines" }));
    }

    fn copy(&mut self, text: &SafeText, what: &str) {
        match clipboard::copy(text, &mut self.out) {
            Ok(()) => self.say(format!("Copied {what}")),
            Err(error) => self.complain(format!("Could not copy: {error}")),
        }
    }

    // ---- prompts and pickers ----------------------------------------------

    fn prompt_changed(&mut self) {
        let Mode::Prompt(PromptKind::Find { from }, input) = &self.mode else { return };
        let (from, query) = (*from, input.text.clone());
        let tab = self.tab_mut();
        let matches = find(&tab.layout.lines, &query);
        let current = matches.iter().position(|m| m[0].line >= from).unwrap_or(0);
        let line = matches.get(current).map(|m| m[0].line);
        tab.find = (!query.is_empty()).then_some(Find { query, matches, current });
        tab.scroll = from;
        if let Some(line) = line {
            self.reveal(line);
        }
    }

    fn step_find(&mut self, forward: bool) {
        let Some(find) = &mut self.tab_mut().find else { return self.say("Nothing to find yet") };
        let count = find.matches.len();
        if count == 0 {
            return self.say("No matches");
        }
        find.current = (find.current + if forward { 1 } else { count - 1 }) % count;
        let line = find.matches[find.current][0].line;
        self.reveal(line);
    }

    fn submit(&mut self) {
        let Mode::Prompt(kind, input) = std::mem::replace(&mut self.mode, Mode::Normal) else { return };
        let text = input.text.trim().to_owned();
        match kind {
            PromptKind::Find { .. } => {
                if self.tab().find.as_ref().is_some_and(|f| f.matches.is_empty()) {
                    self.tab_mut().find = None;
                    self.say(format!("Not found: {text}"));
                }
            },
            _ if text.is_empty() => {},
            PromptKind::Open { new_tab } => self.open_text(&text, new_tab),
            PromptKind::Command => self.command(&text),
            PromptKind::SiteSearch => {
                let tab = self.tab();
                if !tab.live || tab.saved_copy || self.offline {
                    return self.complain("Site search needs the live page");
                }
                let id = tab.id;
                self.tab_mut().loading = true;
                self.engine().send(Command::Search { tab: id, query: text });
            },
            PromptKind::Fill { el, .. } => {
                let id = self.tab().id;
                self.engine().send(Command::Fill { tab: id, el, text, submit: true });
            },
        }
    }

    fn command(&mut self, line: &str) {
        let (name, argument) = line.split_once(' ').map_or((line, ""), |(n, a)| (n, a.trim()));
        match (name, argument) {
            ("q" | "quit" | "q!" | "qa", _) => self.quit = true,
            ("h" | "help", _) => self.run(Action::Help),
            ("o" | "open" | "e", url) if !url.is_empty() => self.open_text(url, false),
            ("t" | "tabnew", url) if !url.is_empty() => self.open_text(url, true),
            ("offline", _) => {
                self.offline = !self.offline;
                self.say(if self.offline { "Offline: showing saved pages only" } else { "Online" });
            },
            ("cache", "clear") => {
                if self.engine.is_some() {
                    self.engine().send(Command::ClearCache);
                }
                match self.snapshots.as_ref().map(Snapshots::clear) {
                    Some(Err(error)) => self.complain(format!("Could not clear the cache: {error}")),
                    _ => self.say("Cache cleared"),
                }
            },
            ("keys", preset) => match preset.parse::<Preset>() {
                Ok(preset) => {
                    self.keymap.set_preset(preset);
                    let help = self.keymap.first_key(Action::Help);
                    self.say(format!(
                        "{} keys. {help} lists them.",
                        if preset == Preset::Vim { "Vim" } else { "Standard" }
                    ));
                },
                Err(_) => self.complain("Usage: :keys vim or :keys standard"),
            },
            ("dump", format) => self.dump(format),
            ("mode", mode) => match mode.parse::<ViewMode>() {
                Ok(mode) => self.set_view(mode),
                Err(_) => self.complain("Usage: :mode reader, :mode hybrid or :mode pixel"),
            },
            (name, "") => match name.parse::<Action>() {
                Ok(action) => self.run(action),
                Err(_) => self.complain(format!("Unknown command: {name}")),
            },
            _ => self.complain(format!("Unknown command: {line}")),
        }
    }

    /// Save the page as a file in the current directory, never replacing one.
    fn dump(&mut self, format: &str) {
        let Some(document) = &self.tab().document else { return self.complain("Nothing to save") };
        let (extension, text) = match format {
            "" | "md" | "markdown" => ("md", document.to_markdown()),
            "txt" | "text" => ("txt", document.to_text(80, self.ascii)),
            "json" => ("json", document.to_json()),
            _ => return self.complain("Usage: :dump md, :dump text or :dump json"),
        };
        let words = document.title.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' });
        let slug = words.collect::<String>().split_whitespace().take(8).collect::<Vec<_>>().join("-");
        let slug = if slug.is_empty() { "page".to_owned() } else { slug };
        let result = (1..1000).find_map(|n| {
            let name = if n == 1 { format!("{slug}.{extension}") } else { format!("{slug}-{n}.{extension}") };
            let path = PathBuf::from(name);
            match std::fs::File::create_new(&path) {
                Ok(mut file) => Some(file.write_all(text.as_bytes()).map(|()| path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(error)),
            }
        });
        match result {
            Some(Ok(path)) => self.say(format!("Saved {}", path.display())),
            Some(Err(error)) => self.complain(format!("Could not save: {error}")),
            None => self.complain("Could not find a free file name"),
        }
    }

    fn pick(&mut self, title: &'static str, items: Vec<Item>, empty: &str) {
        if items.is_empty() {
            self.say(empty);
        } else {
            self.mode = Mode::Picker(Picker::new(title, items, 0));
        }
    }

    fn show_toc(&mut self) {
        let tab = self.tab();
        let Some(document) = &tab.document else { return };
        let mut items: Vec<Item> = tab
            .layout
            .headings
            .iter()
            .filter(|h| h.level <= 4 && !h.text.is_empty())
            .map(|h| Item {
                text: h.text.clone(),
                detail: String::new(),
                indent: usize::from(h.level - 1),
                choice: Choice::Row(h.line),
            })
            .collect();
        let current = tab.layout.headings.iter().filter(|h| h.level <= 4 && !h.text.is_empty());
        let selected = current.take_while(|h| h.line <= tab.scroll).count().saturating_sub(1);
        items.extend(links_to_items(&document.nav).into_iter().map(|item| Item { detail: "site".into(), ..item }));
        if items.is_empty() {
            return self.say("This page has no headings");
        }
        self.mode = Mode::Picker(Picker::new("Contents", items, selected));
    }

    fn choose(&mut self, new_tab: bool) {
        let Mode::Picker(picker) = std::mem::replace(&mut self.mode, Mode::Normal) else { return };
        let Some(item) = picker.shown.get(picker.selected).map(|i| &picker.items[*i]) else { return };
        match &item.choice {
            Choice::Row(line) => self.scroll_to(*line),
            Choice::Page(url) | Choice::Bookmark(url) => self.follow_saved(url, new_tab),
        }
    }

    /// Open an address from a list. Unlike page links, history may hold local files.
    fn follow_saved(&mut self, href: &str, new_tab: bool) {
        let from_file = href.starts_with("file:");
        match Url::parse(href) {
            Ok(url) if from_file && !new_tab => self.open(url),
            Ok(url) if from_file => self.open_new_tab(url),
            _ => self.follow(href, None, new_tab),
        }
    }

    fn delete_choice(&mut self) {
        let Mode::Picker(picker) = &mut self.mode else { return };
        let Some(&index) = picker.shown.get(picker.selected) else { return };
        let Choice::Bookmark(url) = picker.items[index].choice.clone() else { return };
        let keep = picker.selected;
        picker.items.remove(index);
        picker.refilter();
        picker.step(keep as isize);
        match self.bookmarks.remove(&url) {
            Ok(()) => self.say("Bookmark deleted"),
            Err(error) => self.complain(format!("Could not delete the bookmark: {error}")),
        }
    }
}

/// A reading position that survives reflow: a heading and how far past it.
struct Place {
    heading: Option<usize>,
    fraction: f64,
}

impl Tab {
    pub fn title(&self) -> String {
        let title = self.document.as_ref().map(|d| d.title.trim()).filter(|t| !t.is_empty());
        let url = || self.url.as_ref().map_or("New tab".to_owned(), Url::to_string);
        SafeText::single_line(&title.map_or_else(url, str::to_owned)).into_string()
    }

    /// Pictures stay valid only while the same elements have the same size.
    fn set_layout(&mut self, layout: Layout) {
        let key = |l: &Layout| l.images.iter().map(|s| (s.image.el, s.columns, s.rows)).collect::<Vec<_>>();
        if self.arriving || key(&self.layout) != key(&layout) {
            self.pictures.clear();
        }
        self.layout = layout;
    }

    fn remember_position(&mut self) {
        if let (Some(url), true) = (&self.url, self.document.is_some()) {
            self.positions.insert(url.to_string(), self.scroll);
        }
    }

    fn bounds(&self, heading: Option<usize>) -> (usize, usize) {
        let line = |i: usize| self.layout.headings.get(i).map(|h| h.line);
        let start = heading.and_then(line).unwrap_or(0);
        let end = line(heading.map_or(0, |h| h + 1)).unwrap_or(self.layout.lines.len());
        (start, end.max(start + 1))
    }

    fn place(&self) -> Place {
        let heading = self.layout.headings.iter().rposition(|h| h.line <= self.scroll);
        let (start, end) = self.bounds(heading);
        Place { heading, fraction: (self.scroll - start) as f64 / (end - start) as f64 }
    }

    fn find_place(&self, place: Place) -> usize {
        let (start, end) = self.bounds(place.heading.filter(|h| *h < self.layout.headings.len()));
        start + (place.fraction * (end - start) as f64).round() as usize
    }

    fn refresh_find(&mut self) {
        if let Some(found) = &mut self.find {
            found.matches = find(&self.layout.lines, &found.query);
            found.current = found.current.min(found.matches.len().saturating_sub(1));
        }
    }
}

fn entry_item(entry: crate::store::Entry, choice: fn(String) -> Choice) -> Item {
    let title = if entry.title.is_empty() { entry.url.clone() } else { entry.title };
    Item { text: format!("{title}  {}", entry.url), detail: String::new(), indent: 0, choice: choice(entry.url) }
}

fn links_to_items(links: &[NavLink]) -> Vec<Item> {
    links
        .iter()
        .map(|link| Item {
            text: SafeText::single_line(&link.text).into_string(),
            detail: String::new(),
            indent: link.depth.into(),
            choice: Choice::Page(link.href.to_string()),
        })
        .collect()
}

/// Equal-length labels, so no label is the start of another.
fn hint_labels(count: usize) -> Vec<String> {
    let base = HINT_LETTERS.len();
    let mut length = 1;
    while base.pow(length) < count {
        length += 1;
    }
    (0..count)
        .map(|mut n| {
            let mut label = vec![0; length as usize];
            for slot in label.iter_mut().rev() {
                *slot = HINT_LETTERS[n % base];
                n /= base;
            }
            String::from_utf8(label).expect("ASCII letters")
        })
        .collect()
}

/// A page made by the reader itself. It has no `url`, which marks it as not the site's.
fn message_page(title: &str, message: &str, hints: &[String]) -> Document {
    let paragraph = |text: &str| Block::Paragraph { content: vec![Inline::text(text)] };
    let mut blocks =
        vec![Block::Heading { level: 1, id: "".into(), content: vec![Inline::text(title)] }, paragraph(message)];
    blocks.extend(hints.iter().map(|h| paragraph(h)));
    Document { title: title.into(), blocks, ..Default::default() }
}

#[cfg(test)]
mod tests;
