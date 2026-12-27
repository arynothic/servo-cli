//! Phase 0 feasibility spike: loads one page and reports timings, memory, CPU,
//! and what `evaluate_javascript` and AccessKit each see.
//!
//! usage: spike [--a11y] [--no-paint] [--idle SECS] [--context-only] URL

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded};
use dpi::PhysicalSize;
use servo::{
    EventLoopWaker, JSValue, LoadStatus, Preferences, RenderingContext, Servo, ServoBuilder, SoftwareRenderingContext,
    WebView, WebViewBuilder, WebViewDelegate, accesskit,
};
use url::Url;

#[derive(Clone)]
struct Waker(Sender<()>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        // A full channel already guarantees a pending wakeup.
        let _ = self.0.try_send(());
    }
}

#[derive(Default)]
struct Delegate {
    paint: bool,
    frames: Cell<usize>,
    a11y_updates: Cell<usize>,
    a11y_nodes: RefCell<std::collections::HashMap<accesskit::NodeId, accesskit::Node>>,
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, webview: WebView) {
        self.frames.set(self.frames.get() + 1);
        if self.paint {
            webview.paint();
        }
    }
    fn notify_accessibility_tree_update(&self, _: WebView, update: accesskit::TreeUpdate) {
        self.a11y_updates.set(self.a11y_updates.get() + 1);
        self.a11y_nodes.borrow_mut().extend(update.nodes);
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        eprintln!("crashed: {reason}");
    }
}

/// Block on the waker (never polling faster than `tick`) until `done` or the deadline.
fn spin(servo: &Servo, wake: &Receiver<()>, limit: Duration, done: impl Fn() -> bool) -> (bool, u64) {
    let deadline = Instant::now() + limit;
    let mut wakeups = 0;
    loop {
        servo.spin_event_loop();
        if done() {
            return (true, wakeups);
        }
        let now = Instant::now();
        if now >= deadline {
            return (false, wakeups);
        }
        if wake.recv_timeout((deadline - now).min(Duration::from_millis(250))).is_ok() {
            wakeups += 1;
        }
    }
}

fn eval(servo: &Servo, wake: &Receiver<()>, webview: &WebView, script: &str) -> String {
    let slot = Rc::new(RefCell::new(None));
    let out = slot.clone();
    webview.evaluate_javascript(script, move |r| *out.borrow_mut() = Some(r));
    spin(servo, wake, Duration::from_secs(10), || slot.borrow().is_some());
    match slot.borrow_mut().take() {
        Some(Ok(JSValue::String(s))) => s,
        other => format!("{other:?}"),
    }
}

fn proc_status(key: &str) -> String {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix(key).map(|v| v.trim_matches([':', '\t', ' ']).to_owned()))
        .unwrap_or_default()
}

/// utime + stime of this process, in clock ticks (100 Hz on Linux).
fn cpu_ticks() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let fields: Vec<_> = stat.rsplit(')').next().unwrap_or("").split_whitespace().collect();
    fields.get(11..13).map_or(0, |f| f.iter().filter_map(|v| v.parse::<u64>().ok()).sum())
}

const EXTRACT: &str = r#"JSON.stringify({
  title: document.title, url: location.href,
  headings: document.querySelectorAll("h1,h2,h3,h4").length,
  links: document.querySelectorAll("a[href]").length,
  pre: Array.from(document.querySelectorAll("pre")).slice(0, 1).map(e => e.textContent),
  chars: (document.querySelector("main") || document.body).textContent.length,
  text: (document.querySelector("main p") || document.body).textContent.trim().slice(0, 80)
})"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let idle = args.iter().position(|a| a == "--idle").map_or(0, |i| args[i + 1].parse().unwrap());
    let start = Instant::now();
    let ms = || start.elapsed().as_millis();

    rustls::crypto::aws_lc_rs::default_provider().install_default().unwrap();
    let context = match SoftwareRenderingContext::new(PhysicalSize::new(1024, 768)) {
        Ok(context) => Rc::new(context),
        Err(error) => {
            println!("context FAILED: {error:?}");
            std::process::exit(2);
        },
    };
    context.make_current().unwrap();
    {
        use gleam::gl;
        let api = context.gleam_gl_api();
        println!(
            "context_ms {} renderer {:?} version {:?}",
            ms(),
            api.get_string(gl::RENDERER),
            api.get_string(gl::VERSION)
        );
    }
    if flag("--context-only") {
        return;
    }

    let mut prefs = Preferences::default();
    prefs.accessibility_enabled = flag("--a11y");
    prefs.layout_threads = 1;
    let (tx, wake) = bounded(1);
    let servo = ServoBuilder::default().preferences(prefs).event_loop_waker(Box::new(Waker(tx))).build();
    println!("servo_ms {} rss {}", ms(), proc_status("VmRSS"));

    let delegate = Rc::new(Delegate { paint: !flag("--no-paint"), ..Default::default() });
    let url = Url::parse(args.last().expect("URL")).expect("valid URL");
    let webview = WebViewBuilder::new(&servo, context).delegate(delegate.clone()).url(url).build();
    if flag("--a11y") {
        webview.set_accessibility_active(true);
    }
    let (ok, _) = spin(&servo, &wake, Duration::from_secs(30), || webview.load_status() == LoadStatus::Complete);
    println!("load_ms {} complete {ok}", ms());
    println!("at_load {}", eval(&servo, &wake, &webview, EXTRACT));
    spin(&servo, &wake, Duration::from_millis(1500), || false);
    let before = Instant::now();
    println!("settled {}", eval(&servo, &wake, &webview, EXTRACT));
    println!("eval_us {}", before.elapsed().as_micros());
    if flag("--a11y") {
        let nodes = delegate.a11y_nodes.borrow();
        let mut roles = std::collections::BTreeMap::<String, usize>::new();
        let mut chars = 0;
        for node in nodes.values() {
            *roles.entry(format!("{:?}", node.role())).or_default() += 1;
            chars += node.value().map_or(0, str::len);
        }
        println!(
            "a11y updates {} nodes {} value_chars {chars} roles {roles:?}",
            delegate.a11y_updates.get(),
            nodes.len()
        );
    }
    println!("rss {} threads {} frames {}", proc_status("VmRSS"), proc_status("Threads"), delegate.frames.get());
    if idle > 0 {
        let (t0, c0) = (Instant::now(), cpu_ticks());
        let (_, wakeups) = spin(&servo, &wake, Duration::from_secs(idle), || false);
        let cpu = (cpu_ticks() - c0) as f64 / t0.elapsed().as_secs_f64();
        println!("idle_cpu_percent {cpu:.2} wakeups {wakeups} rss {}", proc_status("VmRSS"));
    }
    let t = Instant::now();
    drop(webview);
    drop(servo);
    println!("shutdown_ms {} hwm {}", t.elapsed().as_millis(), proc_status("VmHWM"));
}
