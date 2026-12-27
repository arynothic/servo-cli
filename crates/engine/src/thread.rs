//! The Servo thread: owns the engine, reacts to commands and page events, and sleeps
//! whenever there is nothing to do.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};
use std::rc::Rc;
use std::time::{Duration, Instant};

use content_security_policy::Destination;
use crossbeam_channel::{Receiver, Sender, bounded, never, select};
use doc_model::model::{ElementId, NavLink};
use doc_model::{Document, SafeText};
use dpi::PhysicalSize;
use euclid::{Box2D, Point2D, Scale};
use serde::Deserialize;
use servo::user_contents::UserStyleSheet;
use servo::{
    Code, ConsoleLogLevel, DeviceIntRect, DevicePoint, EventLoopWaker, InputEvent, JSValue, JavaScriptEvaluationError,
    Key, KeyState, KeyboardEvent, LoadStatus, Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent,
    MouseMoveEvent, NamedKey, RenderingContext, RgbaImage, Servo, ServoBuilder, SoftwareRenderingContext, Theme,
    TraversalId, UserContentManager, UserScript, WebResourceLoad, WebResourceResponse, WebView, WebViewBuilder,
    WebViewDelegate, WebViewPoint, WebViewRect, WheelDelta, WheelEvent, WheelMode,
};
use url::{Position, Url};

use crate::{Command, Event, Extraction, MouseAction, Options, PageKey, Picture, TabId, WaitFor, gl, prefs};

const EXTRACT: &str = include_str!("extract.js");
const OBSERVE: &str = include_str!("observe.js");
const SEARCH: &str = include_str!("search.js");

/// How often a loading page is checked for readiness.
const PROBE_INTERVAL: Duration = Duration::from_millis(40);
/// The DOM must be unchanged for this long to count as settled.
const QUIET_MS: f64 = 120.0;
/// Give an empty page this long to render something.
const EMPTY_LIMIT: Duration = Duration::from_secs(4);
/// Read a page that never stops changing after this long.
const SETTLE_LIMIT: Duration = Duration::from_secs(8);
/// Show a slow page's content before its last subresource arrives.
const EARLY_AFTER: Duration = Duration::from_millis(1500);
/// Time a single-page site gets to start changing after it changes its address.
const SOFT_NAVIGATION: Duration = Duration::from_millis(400);
const SEARCH_INTERVAL: Duration = Duration::from_millis(150);
const SEARCH_TICKS: u32 = 40;
/// Pixel mode frame cap: terminals cannot usefully draw faster.
const FRAME_INTERVAL: Duration = Duration::from_millis(50);
const CAPTURE_LIMIT: Duration = Duration::from_secs(6);

#[derive(Clone)]
struct Waker(Sender<()>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        // If the channel is full a wakeup is already pending.
        let _ = self.0.try_send(());
    }
}

/// What delegate and script callbacks tell the main loop.
enum Notice {
    Url(Url),
    /// Back or forward finished. A page kept in memory comes back without load events.
    Traversed,
    Load(LoadStatus),
    History {
        index: usize,
        count: usize,
    },
    Changed,
    Frame,
    Crashed(String),
    Probe {
        generation: u64,
        result: Option<Probe>,
    },
    Extracted {
        generation: u64,
        settled: bool,
        result: Result<String, String>,
    },
    Clicked {
        found: bool,
    },
    Search {
        result: Option<SearchReply>,
    },
    Located {
        el: ElementId,
        rect: Option<[f32; 4]>,
    },
    Captured {
        el: ElementId,
        picture: Option<Picture>,
    },
}

type Notices = Rc<RefCell<VecDeque<(TabId, Notice)>>>;

#[derive(Deserialize)]
struct Probe {
    quiet: f64,
    changes: f64,
    content: bool,
    selected: bool,
}

#[derive(Deserialize)]
struct SearchReply {
    state: String,
    results: Vec<NavLink>,
}

struct Delegate {
    tab: TabId,
    notices: Notices,
    token: Rc<str>,
    javascript: bool,
    load_images: Rc<Cell<bool>>,
}

impl Delegate {
    fn push(&self, notice: Notice) {
        self.notices.borrow_mut().push_back((self.tab, notice));
    }
}

impl WebViewDelegate for Delegate {
    fn notify_url_changed(&self, _: WebView, url: Url) {
        self.push(Notice::Url(url));
    }
    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        self.push(Notice::Load(status));
    }
    fn notify_history_changed(&self, _: WebView, entries: Vec<Url>, index: usize) {
        self.push(Notice::History { index, count: entries.len() });
    }
    fn notify_traversal_complete(&self, _: WebView, _: TraversalId) {
        self.push(Notice::Traversed);
    }
    fn notify_new_frame_ready(&self, _: WebView) {
        self.push(Notice::Frame);
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        self.push(Notice::Crashed(reason));
    }
    fn show_console_message(&self, _: WebView, _: ConsoleLogLevel, message: String) {
        if message.contains(&*self.token) {
            self.push(Notice::Changed);
        } else {
            log::debug!(target: "page", "{}", SafeText::single_line(&message));
        }
    }
    fn load_web_resource(&self, _: WebView, load: WebResourceLoad) {
        let blocked = match load.request().destination {
            // Never visible or audible here.
            Destination::Font | Destination::Audio | Destination::Video | Destination::Track => true,
            Destination::Image => !self.load_images.get(),
            Destination::Script => !self.javascript,
            _ => false,
        };
        if blocked {
            let url = load.request().url.clone().into_url();
            load.intercept(WebResourceResponse::new(url)).cancel();
        }
    }
}

/// Progress of the current page load.
struct Load {
    started: Instant,
    completed: Option<Instant>,
    /// Do not settle before this.
    not_before: Instant,
    head: bool,
    probing: bool,
    next_probe: Instant,
    settled: bool,
    showed_early: bool,
}

impl Load {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            completed: None,
            not_before: now,
            head: false,
            probing: false,
            next_probe: now,
            settled: false,
            showed_early: false,
        }
    }
}

struct Search {
    query: String,
    tick: u32,
    next: Instant,
    waiting: bool,
    last_count: usize,
    same: u32,
}

struct Tab {
    webview: WebView,
    wait: WaitFor,
    extraction: Extraction,
    load: Load,
    /// The address without its fragment.
    page: Option<String>,
    /// Bumped by each navigation, so answers about an older page are ignored.
    generation: u64,
    extracting: bool,
    extract_again: bool,
    last_document: u64,
    search: Option<Search>,
    painting: bool,
    frame_due: bool,
    captures: VecDeque<ElementId>,
    capturing: Option<(ElementId, Instant)>,
}

struct Main {
    // Declaration order is drop order: views, then content manager, then Servo.
    tabs: BTreeMap<TabId, Tab>,
    content: Rc<UserContentManager>,
    servo: Servo,
    context: Rc<SoftwareRenderingContext>,
    options: Options,
    token: Rc<str>,
    notices: Notices,
    events: Sender<Event>,
    active: Option<TabId>,
    load_images: Rc<Cell<bool>>,
    last_frame: Instant,
    closed: Cell<bool>,
}

pub fn run(options: Options, commands: Receiver<Command>, events: Sender<Event>) {
    // Err means a provider is already installed, which is just as good.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let context = match gl::create(options.viewport.0, options.viewport.1) {
        Ok(context) => Rc::new(context),
        Err(message) => {
            let _ = events.send(Event::Fatal(message));
            return;
        },
    };
    for dir in [&options.cache_dir, &options.storage_dir].into_iter().flatten() {
        if let Err(error) = std::fs::create_dir_all(dir) {
            log::warn!("cannot create {}: {error}", dir.display());
        }
    }
    let (wake_sender, wake) = bounded(1);
    let servo = ServoBuilder::default()
        .opts(prefs::opts(&options))
        .preferences(prefs::preferences(&options))
        .event_loop_waker(Box::new(Waker(wake_sender)))
        .build();
    if options.offline {
        servo.network_manager().set_online_state(false);
    }

    // Pages cannot guess the token, so they cannot fake change reports.
    let mut hasher = RandomState::new().build_hasher();
    Instant::now().hash(&mut hasher);
    let token: Rc<str> = format!("sdoc-{:016x}", hasher.finish()).into();
    let content = Rc::new(UserContentManager::new(&servo));
    let mut script = OBSERVE.replace("__SDOC_TOKEN__", &token);
    if !options.javascript {
        // Our own scripts are not subject to the page's policy; the page's are.
        script.push_str(
            ";(() => { const m = document.createElement('meta'); m.httpEquiv = 'Content-Security-Policy'; \
             m.content = \"script-src 'none'\"; (document.head || document.documentElement).append(m); })();",
        );
    }
    content.add_script(Rc::new(UserScript::new(script, None)));
    let calm = "*, *::before, *::after { animation: none !important; transition: none !important; }";
    let calm_url = Url::parse("about:sdoc-style").expect("constant URL");
    content.add_stylesheet(Rc::new(UserStyleSheet::new(calm.into(), calm_url)));

    let load_images = Rc::new(Cell::new(options.load_images));
    let mut main = Main {
        tabs: BTreeMap::new(),
        content,
        servo,
        context,
        options,
        token,
        notices: Default::default(),
        events,
        active: None,
        load_images,
        last_frame: Instant::now(),
        closed: Cell::new(false),
    };
    main.run(&commands, &wake);
    if main.options.cache_dir.is_some() && !main.options.offline {
        main.servo.network_manager().store_http_cache_to_disk();
    }
}

impl Main {
    fn run(&mut self, commands: &Receiver<Command>, wake: &Receiver<()>) {
        loop {
            self.servo.spin_event_loop();
            loop {
                let next = self.notices.borrow_mut().pop_front();
                let Some((tab, notice)) = next else { break };
                self.notice(tab, notice);
            }
            self.tick();
            if self.closed.get() {
                return;
            }
            // Callbacks may have queued more while handling the last batch.
            if !self.notices.borrow().is_empty() {
                continue;
            }
            let timer = match self.next_deadline() {
                Some(deadline) => crossbeam_channel::at(deadline),
                None => never(),
            };
            select! {
                recv(commands) -> command => match command {
                    Ok(command) => {
                        self.command(command);
                        while let Ok(command) = commands.try_recv() {
                            self.command(command);
                        }
                    },
                    Err(_) => return,
                },
                recv(wake) -> _ => {},
                recv(timer) -> _ => {},
            }
        }
    }

    fn send(&self, event: Event) {
        if self.events.send(event).is_err() {
            self.closed.set(true);
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let mut deadlines = Vec::new();
        for (id, tab) in &self.tabs {
            if !tab.load.settled && !tab.load.probing && (tab.load.head || tab.load.completed.is_some()) {
                deadlines.push(tab.load.next_probe);
            }
            if let Some(search) = tab.search.as_ref().filter(|s| !s.waiting) {
                deadlines.push(search.next);
            }
            if tab.wants_paint() && self.active == Some(*id) {
                deadlines.push(self.last_frame + FRAME_INTERVAL);
            }
            if let Some((_, started)) = tab.capturing {
                deadlines.push(started + CAPTURE_LIMIT);
            }
        }
        deadlines.into_iter().min()
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Open { tab, url, wait, extraction } => self.open(tab, url, wait, extraction),
            Command::Activate(tab) => self.activate(tab),
            Command::Close(tab) => {
                self.tabs.remove(&tab);
                if self.active == Some(tab) {
                    self.active = None;
                }
            },
            Command::Back(tab) => self.with(tab, |t| drop(t.webview.can_go_back().then(|| t.webview.go_back(1)))),
            Command::Forward(tab) => {
                self.with(tab, |t| drop(t.webview.can_go_forward().then(|| t.webview.go_forward(1))))
            },
            Command::Reload(tab) => self.with(tab, |t| t.webview.reload()),
            Command::Stop(tab) => self.with(tab, |t| t.webview.stop()),
            Command::SetExtraction { tab, extraction } => {
                self.with(tab, |t| {
                    t.extraction = extraction;
                    t.last_document = 0;
                });
                self.extract(tab, true);
            },
            Command::Click { tab, el } => {
                // Links that ask for a new window would otherwise do nothing.
                let script = format!(
                    "(() => {{ const e = (window.__sdocElements || [])[{el}]; if (!e || !e.isConnected) return false; \
                     if (e.target && e.target !== '_self') e.target = '_self'; e.click(); return true; }})()"
                );
                self.evaluate(tab, &script, |result| Notice::Clicked {
                    found: matches!(result, Ok(JSValue::Boolean(true))),
                });
            },
            Command::Fill { tab, el, text, submit } => {
                let text = serde_json::to_string(&text).expect("strings serialize");
                let script = format!(
                    "(() => {{ const e = (window.__sdocElements || [])[{el}]; if (!e || !e.isConnected) return false; \
                     e.focus(); const p = e instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement; \
                     Object.getOwnPropertyDescriptor(p.prototype, 'value').set.call(e, {text}); \
                     e.dispatchEvent(new InputEvent('input', {{ bubbles: true, composed: true }})); \
                     e.dispatchEvent(new Event('change', {{ bubbles: true }})); \
                     if ({submit}) {{ const k = {{ key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }}; \
                       if (e.dispatchEvent(new KeyboardEvent('keydown', k)) && e.form) e.form.requestSubmit(); }} \
                     return true; }})()"
                );
                self.evaluate(tab, &script, |result| Notice::Clicked {
                    found: matches!(result, Ok(JSValue::Boolean(true))),
                });
            },
            Command::Search { tab, query } => self.with(tab, |t| {
                t.search =
                    Some(Search { query, tick: 0, next: Instant::now(), waiting: false, last_count: 0, same: 0 });
            }),
            Command::CaptureElement { tab, el } => {
                self.with(tab, |t| t.captures.push_back(el));
                self.next_capture(tab);
            },
            Command::SetPainting { tab, on } => self.with(tab, |t| (t.painting, t.frame_due) = (on, on)),
            Command::SetLoadImages(on) => self.load_images.set(on),
            Command::ScrollTo { tab, id } => self.with(tab, |t| {
                let id = serde_json::to_string(&id).expect("strings serialize");
                let script = format!(
                    "(() => {{ const e = document.getElementById({id}); \
                     if (e) e.scrollIntoView({{ behavior: 'instant' }}); else scrollTo(0, 0); }})()"
                );
                t.webview.evaluate_javascript(script, |_| {});
            }),
            Command::Resize { width, height } => {
                let size = PhysicalSize::new(width.max(1), height.max(1));
                self.options.viewport = (size.width, size.height);
                // All views share one rendering context, so resizing one resizes it for all.
                if let Some(tab) = self.active.and_then(|id| self.tabs.get(&id)) {
                    tab.webview.resize(size);
                }
            },
            Command::Mouse { tab, x, y, action } => self.with(tab, |t| {
                let point = WebViewPoint::Device(DevicePoint::new(x, y));
                let button =
                    |action| InputEvent::MouseButton(MouseButtonEvent::new(action, MouseButton::Primary, point));
                t.webview.notify_input_event(match action {
                    MouseAction::Move => InputEvent::MouseMove(MouseMoveEvent::new(point)),
                    MouseAction::Down => button(MouseButtonAction::Down),
                    MouseAction::Up => button(MouseButtonAction::Up),
                });
            }),
            Command::Wheel { tab, x, y, dx, dy } => self.with(tab, |t| {
                // Servo's deltas are positive toward the start of the page.
                let delta = WheelDelta { x: -dx, y: -dy, z: 0.0, mode: WheelMode::DeltaPixel };
                let point = WebViewPoint::Device(DevicePoint::new(x, y));
                t.webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(delta, point, Modifiers::empty())));
            }),
            Command::Key { tab, key, ctrl, alt, shift } => {
                let key = match key {
                    PageKey::Char(c) => Key::Character(c.to_string()),
                    PageKey::Named(name) => match name.parse::<NamedKey>() {
                        Ok(named) => Key::Named(named),
                        Err(_) => return,
                    },
                };
                let mut modifiers = Modifiers::empty();
                modifiers.set(Modifiers::CONTROL, ctrl);
                modifiers.set(Modifiers::ALT, alt);
                modifiers.set(Modifiers::SHIFT, shift);
                self.with(tab, |t| {
                    for state in [KeyState::Down, KeyState::Up] {
                        let event = KeyboardEvent::new_without_event(
                            state,
                            key.clone(),
                            Code::Unidentified,
                            Location::Standard,
                            modifiers,
                            false,
                            false,
                        );
                        t.webview.notify_input_event(InputEvent::Keyboard(event));
                    }
                });
            },
            Command::ClearCache => self.servo.network_manager().clear_cache(),
        }
    }

    fn with(&mut self, tab: TabId, action: impl FnOnce(&mut Tab)) {
        if let Some(tab) = self.tabs.get_mut(&tab) {
            action(tab);
        }
    }

    fn open(&mut self, id: TabId, url: Url, wait: WaitFor, extraction: Extraction) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.wait = wait;
            tab.extraction = extraction;
            tab.webview.load(url);
            tab.begin_load();
            self.send(Event::Loading(id));
            return;
        }
        let delegate = Rc::new(Delegate {
            tab: id,
            notices: self.notices.clone(),
            token: self.token.clone(),
            javascript: self.options.javascript,
            load_images: self.load_images.clone(),
        });
        let webview = WebViewBuilder::new(&self.servo, self.context.clone())
            .delegate(delegate)
            .user_content_manager(self.content.clone())
            .url(url)
            .build();
        webview.set_hidpi_scale_factor(Scale::new(self.options.scale));
        webview.notify_theme_change(if self.options.dark { Theme::Dark } else { Theme::Light });
        let tab = Tab {
            webview,
            wait,
            extraction,
            load: Load::new(),
            page: None,
            generation: 0,
            extracting: false,
            extract_again: false,
            last_document: 0,
            search: None,
            painting: false,
            frame_due: false,
            captures: VecDeque::new(),
            capturing: None,
        };
        self.tabs.insert(id, tab);
        self.activate(id);
        self.send(Event::Loading(id));
    }

    fn activate(&mut self, id: TabId) {
        for (other, tab) in &self.tabs {
            if *other == id {
                tab.webview.show();
                tab.webview.set_focused(true);
            } else {
                tab.webview.hide();
            }
        }
        self.active = Some(id);
        self.with(id, |t| t.frame_due = t.painting);
    }

    /// Run a script in the page and queue `answer`'s notice when it finishes.
    fn evaluate(
        &self,
        tab: TabId,
        script: &str,
        answer: impl FnOnce(Result<JSValue, JavaScriptEvaluationError>) -> Notice + 'static,
    ) {
        let Some(view) = self.tabs.get(&tab) else { return };
        let notices = self.notices.clone();
        view.webview.evaluate_javascript(script, move |result| {
            notices.borrow_mut().push_back((tab, answer(result)));
        });
    }

    fn extract(&mut self, id: TabId, settled: bool) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        if tab.extracting {
            tab.extract_again = true;
            return;
        }
        tab.extracting = true;
        let generation = tab.generation;
        let options = serde_json::json!({ "selector": tab.extraction.selector, "raw": tab.extraction.raw });
        self.evaluate(id, &format!("({EXTRACT})({options})"), move |result| {
            let result = match result {
                Ok(JSValue::String(json)) => Ok(json),
                Ok(other) => Err(format!("the page returned {other:?}")),
                Err(JavaScriptEvaluationError::EvaluationFailure(Some(info))) => Err(info.message),
                Err(error) => Err(format!("{error:?}")),
            };
            Notice::Extracted { generation, settled, result }
        });
    }

    fn notice(&mut self, id: TabId, notice: Notice) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        match notice {
            Notice::Traversed => {
                if tab.load.settled {
                    tab.settle_again(Duration::ZERO);
                }
            },
            Notice::Url(url) => {
                let page = Some(url[..Position::AfterQuery].to_owned());
                let moved = tab.page.is_some() && tab.page != page;
                tab.page = page;
                if moved && tab.load.settled {
                    // The page changed its own address. New content usually follows shortly.
                    tab.settle_again(SOFT_NAVIGATION);
                }
                self.send(Event::Url { tab: id, url: SafeText::single_line(url.as_str()) });
            },
            Notice::Load(LoadStatus::Started) => {
                tab.begin_load();
                self.send(Event::Loading(id));
            },
            Notice::Load(LoadStatus::HeadParsed) => {
                // A load the page or history started may not have reported `Started`.
                if tab.load.completed.is_some() {
                    tab.begin_load();
                    self.events.send(Event::Loading(id)).ok();
                }
                tab.load.head = true;
                tab.load.next_probe = Instant::now() + PROBE_INTERVAL;
            },
            Notice::Load(LoadStatus::Complete | LoadStatus::Stopped) => {
                let now = Instant::now();
                tab.load.completed = Some(now);
                tab.load.next_probe = now;
                if self.options.early_documents {
                    self.extract(id, false);
                }
            },
            Notice::History { index, count } => {
                self.send(Event::History { tab: id, back: index > 0, forward: index + 1 < count });
            },
            Notice::Changed => {
                if tab.load.settled {
                    self.extract(id, true);
                }
            },
            Notice::Frame => tab.frame_due = true,
            Notice::Crashed(reason) => {
                tab.load.settled = true;
                self.send(Event::Crashed { tab: id, reason: SafeText::single_line(&reason) });
            },
            Notice::Probe { generation, result } => {
                tab.load.probing = false;
                tab.load.next_probe = Instant::now() + PROBE_INTERVAL;
                if generation == tab.generation && !tab.load.settled {
                    self.probed(id, result);
                }
            },
            Notice::Extracted { generation, settled, result } => {
                tab.extracting = false;
                let again = std::mem::take(&mut tab.extract_again);
                if generation == tab.generation {
                    self.extracted(id, settled, result);
                }
                if again {
                    self.extract(id, true);
                }
            },
            Notice::Clicked { found } => {
                if !found {
                    self.send(Event::Stale(id));
                }
            },
            Notice::Search { result } => self.searched(id, result),
            Notice::Located { el, rect } => self.located(id, el, rect),
            Notice::Captured { el, picture } => {
                // Ignore a screenshot that arrives after its time limit.
                if tab.capturing.is_some_and(|(current, _)| current == el) {
                    tab.capturing = None;
                    self.send(Event::Element { tab: id, el, picture });
                    self.next_capture(id);
                }
            },
        }
    }

    fn probed(&mut self, id: TabId, probe: Option<Probe>) {
        let early_documents = self.options.early_documents;
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        let load = &mut tab.load;
        let Some(probe) = probe else {
            // The document is being replaced. Stop asking if that never finishes.
            if load.completed.is_some_and(|c| c.elapsed() > SETTLE_LIMIT) {
                load.settled = true;
                let message = "The page could not be read.".into();
                self.send(Event::Failed { tab: id, message });
            }
            return;
        };
        let since_complete = load.completed.map(|c| c.elapsed());
        let ready = match &tab.wait {
            WaitFor::Load => since_complete.is_some(),
            WaitFor::Selector(_) => probe.selected,
            WaitFor::Idle => since_complete.is_some_and(|elapsed| {
                Instant::now() >= load.not_before && probe.quiet >= QUIET_MS && (probe.content || elapsed > EMPTY_LIMIT)
                    || elapsed > SETTLE_LIMIT
            }),
        };
        if ready {
            load.settled = true;
            log::debug!("settled after {:?}, {} changes", load.started.elapsed(), probe.changes);
            self.extract(id, true);
        } else if early_documents && !load.showed_early && probe.content && load.started.elapsed() > EARLY_AFTER {
            load.showed_early = true;
            self.extract(id, false);
        }
    }

    fn extracted(&mut self, id: TabId, settled: bool, result: Result<String, String>) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        let json = match result {
            Ok(json) => json,
            Err(message) => {
                log::warn!("extraction failed: {message}");
                if settled {
                    self.send(Event::Failed { tab: id, message: SafeText::single_line(&message) });
                }
                return;
            },
        };
        let mut hasher = DefaultHasher::new();
        (settled, &json).hash(&mut hasher);
        let hash = hasher.finish();
        if tab.last_document == hash {
            return;
        }
        tab.last_document = hash;
        match Document::from_json(&json) {
            Ok(document) => self.send(Event::Document { tab: id, document: Box::new(document), settled }),
            Err(error) => {
                let message = SafeText::single_line(&format!("unexpected page structure: {error}"));
                self.send(Event::Failed { tab: id, message });
            },
        }
    }

    fn searched(&mut self, id: TabId, reply: Option<SearchReply>) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        let Some(search) = &mut tab.search else { return };
        search.waiting = false;
        search.tick += 1;
        search.next = Instant::now() + SEARCH_INTERVAL;
        let (state, results) = reply.map_or((String::new(), Vec::new()), |r| (r.state, r.results));
        // Results stream in: wait until three looks agree.
        search.same = if results.len() == search.last_count { search.same + 1 } else { 0 };
        search.last_count = results.len();
        let stable = !results.is_empty() && search.same >= 2;
        if stable {
            let query = std::mem::take(&mut search.query);
            tab.search = None;
            self.send(Event::SearchResults { tab: id, query, results });
        } else if state == "submitted" {
            // The results are a page of their own, which will load like any other.
            tab.search = None;
        } else if state == "missing" {
            tab.search = None;
            self.send(Event::SearchUnavailable(id));
        } else if search.tick >= SEARCH_TICKS {
            let query = std::mem::take(&mut search.query);
            tab.search = None;
            self.send(Event::SearchResults { tab: id, query, results });
        }
    }

    fn next_capture(&mut self, id: TabId) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        if tab.capturing.is_some() {
            return;
        }
        let Some(el) = tab.captures.pop_front() else {
            // Put the page back where it was before the first capture.
            let script = "if (window.__sdocScroll) { const [left, top] = window.__sdocScroll; \
                          delete window.__sdocScroll; scrollTo({ left, top, behavior: 'instant' }); }";
            tab.webview.evaluate_javascript(script, |_| {});
            return;
        };
        tab.capturing = Some((el, Instant::now()));
        // Screenshots cover the viewport only, so bring the element into it.
        let script = format!(
            "(() => {{ const e = (window.__sdocElements || [])[{el}]; if (!e || !e.isConnected) return null; \
             window.__sdocScroll ??= [scrollX, scrollY]; e.scrollIntoView({{ block: 'center', behavior: 'instant' }}); const r = e.getBoundingClientRect(); \
             const x = Math.max(0, r.left), y = Math.max(0, r.top); \
             return [x, y, Math.min(innerWidth, r.right), Math.min(innerHeight, r.bottom)]; }})()"
        );
        self.evaluate(id, &script, move |result| {
            let rect = match result {
                Ok(JSValue::Array(values)) => {
                    let numbers: Vec<f32> = values
                        .iter()
                        .filter_map(|v| if let JSValue::Number(n) = v { Some(*n as f32) } else { None })
                        .collect();
                    <[f32; 4]>::try_from(numbers).ok()
                },
                _ => None,
            };
            Notice::Located { el, rect }
        });
    }

    fn located(&mut self, id: TabId, el: ElementId, rect: Option<[f32; 4]>) {
        let Some(tab) = self.tabs.get(&id) else { return };
        let notices = self.notices.clone();
        let done = move |picture| notices.borrow_mut().push_back((id, Notice::Captured { el, picture }));
        match rect {
            Some([left, top, right, bottom]) if right - left >= 1.0 && bottom - top >= 1.0 => {
                // Servo cuts fractions off, which would include a line from outside the element.
                let corner = Point2D::new(left.round(), top.round());
                let area = Box2D::new(corner, corner + Point2D::new(right - left, bottom - top).round().to_vector());
                tab.webview
                    .take_screenshot(Some(WebViewRect::Page(area)), move |result| done(result.ok().map(picture)));
            },
            _ => done(None),
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let ids: Vec<TabId> = self.tabs.keys().copied().collect();
        for id in ids {
            self.tick_probe(id, now);
            self.tick_search(id, now);
            self.tick_frame(id, now);
            let expired =
                self.tabs.get(&id).and_then(|t| t.capturing).filter(|(_, started)| now >= *started + CAPTURE_LIMIT);
            if let Some((el, _)) = expired {
                self.notice(id, Notice::Captured { el, picture: None });
            }
        }
    }

    fn tick_probe(&mut self, id: TabId, now: Instant) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        let load = &mut tab.load;
        if load.settled || load.probing || now < load.next_probe || !(load.head || load.completed.is_some()) {
            return;
        }
        load.probing = true;
        let generation = tab.generation;
        let selector = match &tab.wait {
            WaitFor::Selector(selector) => serde_json::to_string(selector).expect("strings serialize"),
            _ => "null".into(),
        };
        let script = format!(
            "(() => {{ const s = window.__sdocState, q = {selector}; let found = false; \
             try {{ found = !!q && !!document.querySelector(q); }} catch {{}} \
             return JSON.stringify({{ quiet: s ? performance.now() - s.last : 1e9, changes: s ? s.changes : 0, \
             content: !!document.querySelector('h1,h2,h3,p,pre,li,td,dt'), selected: found }}); }})()"
        );
        self.evaluate(id, &script, move |result| {
            let result = match result {
                Ok(JSValue::String(json)) => serde_json::from_str(&json).ok(),
                _ => None,
            };
            Notice::Probe { generation, result }
        });
    }

    fn tick_search(&mut self, id: TabId, now: Instant) {
        let Some(search) = self.tabs.get_mut(&id).and_then(|t| t.search.as_mut()) else { return };
        if search.waiting || now < search.next {
            return;
        }
        search.waiting = true;
        let query = serde_json::to_string(&search.query).expect("strings serialize");
        let script = format!("({SEARCH})({query}, {})", search.tick);
        self.evaluate(id, &script, |result| {
            let result = match result {
                Ok(JSValue::String(json)) => serde_json::from_str(&json).ok(),
                other => {
                    log::debug!("search script: {other:?}");
                    None
                },
            };
            Notice::Search { result }
        });
    }

    fn tick_frame(&mut self, id: TabId, now: Instant) {
        if self.active != Some(id) || now < self.last_frame + FRAME_INTERVAL {
            return;
        }
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        if !tab.wants_paint() {
            return;
        }
        tab.frame_due = false;
        self.last_frame = now;
        let painting = tab.painting;
        // Servo takes requested screenshots while it paints.
        tab.webview.paint();
        if !painting {
            self.context.present();
            return;
        }
        let size = self.context.size();
        let whole = DeviceIntRect::from_size(euclid::Size2D::new(size.width as i32, size.height as i32));
        let image = self.context.read_to_image(whole);
        self.context.present();
        if let Some(image) = image {
            self.send(Event::Frame { tab: id, picture: picture(image) });
        }
    }
}

impl Tab {
    fn wants_paint(&self) -> bool {
        self.frame_due && (self.painting || self.capturing.is_some())
    }

    /// Read the page again once it is quiet, without a new load.
    fn settle_again(&mut self, wait: Duration) {
        self.begin_load();
        let now = Instant::now();
        self.load.completed = Some(now);
        self.load.not_before = now + wait;
    }

    fn begin_load(&mut self) {
        self.load = Load::new();
        self.generation += 1;
        self.last_document = 0;
        self.captures.clear();
        self.capturing = None;
        self.extracting = false;
        self.extract_again = false;
    }
}

fn picture(image: RgbaImage) -> Picture {
    Picture { width: image.width(), height: image.height(), rgba: image.into_raw() }
}
