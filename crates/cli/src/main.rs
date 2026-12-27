//! `sdoc`: read documentation in the terminal, rendered by Servo.

mod config;
mod dump;
mod target;

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use config::Config;
use engine::{Extraction, Options, WaitFor};
use url::Url;

/// Read documentation in the terminal, rendered by the Servo browser engine.
#[derive(Debug, Parser)]
#[command(name = "sdoc", version)]
struct Args {
    /// URL, host, file, directory, alias such as rs:Vec, or - for HTML on stdin
    target: String,

    /// Print the page and exit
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

fn run(args: Args) -> Result<(), String> {
    let config = Config::load()?;
    let (_page, url) = match args.target.as_str() {
        "-" => {
            let (page, url) = StdinPage::read()?;
            (Some(page), url)
        },
        input => (None, target::resolve(input, &config)?),
    };
    let options = Options {
        cache_dir: config::cache_dir(),
        storage_dir: config::data_dir().map(|d| d.join("storage")),
        offline: args.offline,
        javascript: !args.no_js,
        wasm: args.wasm,
        ..Default::default()
    };
    let wait = match args.wait_for.as_str() {
        "load" => WaitFor::Load,
        "idle" => WaitFor::Idle,
        selector => WaitFor::Selector(selector.to_owned()),
    };
    let width =
        args.width.or_else(|| crossterm::terminal::size().ok().map(|(w, _)| w.into()).filter(|w| *w > 0)).unwrap_or(80);
    let request = dump::Request {
        url,
        format: args.format,
        wait,
        extraction: Extraction { selector: args.selector, raw: args.raw },
        timeout: Duration::from_secs(args.timeout),
        width,
        ascii: args.ascii,
    };
    dump::run(request, options)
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
