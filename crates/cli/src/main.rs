//! `sdoc`: read documentation in the terminal, rendered by Servo.

mod config;
mod doctor;
mod dump;
mod target;

use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use config::Config;
use engine::{Extraction, Options, WaitFor};
use tui::keymap::{Keymap, Preset};
use url::Url;

/// Read documentation in the terminal, rendered by the Servo browser engine.
#[derive(Debug, Parser)]
#[command(name = "sdoc", version)]
struct Args {
    /// URL, host, file, directory, alias such as rs:Vec, or - for HTML on stdin
    target: Option<String>,

    /// Print the page and exit. Implied when output is not a terminal
    #[arg(long)]
    dump: bool,

    /// Output format for --dump
    #[arg(long, value_enum, default_value_t)]
    format: dump::Format,

    /// Print only elements matching this CSS selector
    #[arg(long, value_name = "CSS")]
    selector: Option<String>,

    /// When the page is ready: load, idle, or a CSS selector that must match
    #[arg(long, value_name = "WHEN", default_value = "idle")]
    wait_for: String,

    /// Give up after this many seconds
    #[arg(long, value_name = "SECS", default_value_t = 30)]
    timeout: u64,

    /// Text width for --dump (default: terminal width, or 80 when piped)
    #[arg(long, value_name = "COLUMNS")]
    width: Option<usize>,

    /// Use saved pages and make no network requests
    #[arg(long)]
    offline: bool,

    /// Do not run the page's JavaScript
    #[arg(long)]
    no_js: bool,

    /// Allow WebAssembly
    #[arg(long)]
    wasm: bool,

    /// Keep navigation, footers and other page furniture
    #[arg(long)]
    raw: bool,

    /// Draw boxes and markers with ASCII characters only
    #[arg(long)]
    ascii: bool,

    /// Use bold and underline instead of color
    #[arg(long)]
    no_color: bool,

    /// Key bindings: vim or standard
    #[arg(long, value_name = "PRESET")]
    keys: Option<Preset>,

    /// reader (text), hybrid (text with pictures) or pixel (the drawn page)
    #[arg(long)]
    mode: Option<tui::ViewMode>,

    /// auto, kitty, sixel, iterm2, halfblocks or off
    #[arg(long, value_name = "PROTOCOL")]
    images: Option<tui::Images>,

    /// Colors for a dark or light background: auto, dark or light
    #[arg(long)]
    theme: Option<tui::Background>,

    /// Check the renderer, terminal, fonts and directories, then exit
    #[arg(long)]
    doctor: bool,
}

/// HTML from stdin, kept in a file while Servo reads it.
struct StdinPage(PathBuf);

impl StdinPage {
    fn read() -> Result<(Self, Url), String> {
        let mut html = Vec::new();
        std::io::stdin().lock().read_to_end(&mut html).map_err(|e| format!("stdin: {e}"))?;
        let dir = std::env::temp_dir().join(format!("sdoc-stdin-{}", std::process::id()));
        create_private_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let page = Self(dir);
        let file = page.0.join("stdin.html");
        std::fs::write(&file, html).map_err(|e| format!("{}: {e}", file.display()))?;
        let url = Url::from_file_path(&file).map_err(|()| "temporary directory is not absolute".to_owned())?;
        Ok((page, url))
    }
}

impl Drop for StdinPage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Fails if the directory exists, so nobody can plant one in a shared /tmp.
fn create_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

fn env_flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

fn run(args: Args) -> Result<(), String> {
    if args.doctor {
        // Before the config is read, so a broken one can be reported.
        return doctor::run();
    }
    let config = Config::load()?;
    let ascii = args.ascii || config.ascii;
    let options = Options {
        cache_dir: config::cache_dir(),
        storage_dir: config::data_dir().map(|d| d.join("storage")),
        offline: args.offline,
        javascript: !args.no_js,
        wasm: args.wasm,
        ..Default::default()
    };
    let (_page, url) = match args.target.as_deref() {
        Some("-") => {
            let (page, url) = StdinPage::read()?;
            (Some(page), Some(url))
        },
        Some(input) => (None, Some(target::resolve(input, &config)?)),
        None => (None, None),
    };

    // A dumb terminal cannot move its cursor, so it gets the text.
    let dumb = std::env::var_os("TERM").is_none_or(|t| t == "dumb");
    let interactive = std::io::stdout().is_terminal() && !(dumb && cfg!(unix));
    if args.dump || args.selector.is_some() || !interactive {
        let url = url.ok_or("say what to print, for example: sdoc docs.rs/serde")?;
        let wait = match args.wait_for.as_str() {
            "load" => WaitFor::Load,
            "idle" => WaitFor::Idle,
            selector => WaitFor::Selector(selector.to_owned()),
        };
        let terminal_width = || crossterm::terminal::size().ok().map(|(w, _)| w.into()).filter(|w| *w > 0);
        let width = args.width.or_else(|| terminal_width().filter(|_| interactive || dumb)).unwrap_or(80);
        let request = dump::Request {
            url,
            format: args.format,
            wait,
            extraction: Extraction { selector: args.selector, raw: args.raw },
            timeout: Duration::from_secs(args.timeout),
            width,
            ascii,
        };
        return dump::run(request, options);
    }

    let preset = match (args.keys, &config.keymap) {
        (Some(preset), _) => preset,
        (None, Some(name)) => name.parse()?,
        (None, None) => Preset::default(),
    };
    let overrides = config.keys.iter().map(|(key, action)| (key.as_str(), action.as_str()));
    let keymap = Keymap::new(preset, overrides).map_err(|e| format!("config.toml, [keys]: {e}"))?;
    let mode = match (args.mode, &config.mode) {
        (None, Some(name)) => Some(name.parse()?),
        (mode, _) => mode,
    };
    let images = match (args.images, &config.images) {
        (Some(images), _) => images,
        (None, Some(name)) => name.parse()?,
        (None, None) => tui::Images::default(),
    };
    let background = match (args.theme, &config.theme) {
        (Some(theme), _) => theme,
        (None, Some(name)) => name.parse()?,
        (None, None) => tui::Background::default(),
    };
    let settings = tui::Settings {
        background,
        mode,
        images,
        engine: Options { early_documents: true, ..options },
        start: url,
        theme: tui::Theme { color: !(args.no_color || env_flag("NO_COLOR")), light: false },
        ascii,
        mouse: config.mouse.unwrap_or(true),
        raw: args.raw,
        max_width: config.max_width.unwrap_or(100),
        data_dir: config::data_dir(),
        resolve: Arc::new(move |text| target::resolve(text, &config)),
    };
    tui::run(settings, keymap)
}

fn main() -> ExitCode {
    // SAFETY: first statement of main, so there are no other threads.
    unsafe { engine::configure_gl_environment() };
    env_logger::Builder::from_env(env_logger::Env::new().filter("SDOC_LOG")).init();
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("sdoc: {message}");
            ExitCode::FAILURE
        },
    }
}
