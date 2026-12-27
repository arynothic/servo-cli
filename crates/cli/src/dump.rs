//! `--dump`: load one page, print it, exit.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use clap::ValueEnum;
use crossbeam_channel::RecvTimeoutError;
use doc_model::{Document, SafeText};
use engine::snapshot::Snapshots;
use engine::{Command, Engine, Event, Extraction, Options, WaitFor};
use url::Url;

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub enum Format {
    Markdown,
    #[default]
    Text,
    Json,
}

pub struct Request {
    pub url: Url,
    pub format: Format,
    pub wait: WaitFor,
    pub extraction: Extraction,
    pub timeout: Duration,
    pub width: usize,
    pub ascii: bool,
}

pub fn run(request: Request, options: Options) -> Result<(), String> {
    // Snapshots hold the default view of a page only.
    let plain_view = request.extraction == Extraction::default();
    let snapshots = options.cache_dir.as_deref().filter(|_| plain_view).map(Snapshots::new);
    if options.offline
        && let Some(document) = snapshots.as_ref().and_then(|s| s.load(&request.url))
    {
        return print(&request, &document);
    }
    let offline = options.offline;
    let document = fetch(&request, options)?;
    if !document.error.is_empty() {
        let hint = if offline { " (offline, and not saved from an earlier visit)" } else { "" };
        return Err(format!("{}: {}{hint}", request.url, document.error));
    }
    if document.blocks.is_empty() {
        return Err(match &request.extraction.selector {
            Some(selector) => format!("nothing on the page matches {selector}"),
            None => format!("{}: no readable content", request.url),
        });
    }
    if let Some(snapshots) = snapshots
        && let Err(error) = snapshots.save(&request.url, &document)
    {
        log::warn!("could not save a snapshot: {error}");
    }
    print(&request, &document)
}

fn fetch(request: &Request, options: Options) -> Result<Document, String> {
    let deadline = Instant::now() + request.timeout;
    let (engine, events) = Engine::start(options);
    engine.send(Command::Open {
        tab: 0,
        url: request.url.clone(),
        wait: request.wait.clone(),
        extraction: request.extraction.clone(),
    });
    loop {
        match events.recv_deadline(deadline) {
            Ok(Event::Document { document, settled: true, .. }) => return Ok(*document),
            Ok(Event::Fatal(message)) => return Err(message),
            Ok(Event::Failed { message, .. }) => return Err(format!("{}: {message}", request.url)),
            Ok(Event::Crashed { reason, .. }) => return Err(format!("{}: the page crashed: {reason}", request.url)),
            Ok(_) => {},
            Err(RecvTimeoutError::Timeout) => {
                let waited = match &request.wait {
                    WaitFor::Selector(selector) => format!(" waiting for {selector}"),
                    _ => String::new(),
                };
                return Err(format!("{}: timed out after {} s{waited}", request.url, request.timeout.as_secs()));
            },
            Err(RecvTimeoutError::Disconnected) => return Err("the engine stopped unexpectedly".into()),
        }
    }
}

fn print(request: &Request, document: &Document) -> Result<(), String> {
    let text = match request.format {
        Format::Markdown => document.to_markdown(),
        Format::Text => document.to_text(request.width, request.ascii),
        Format::Json => document.to_json() + "\n",
    };
    match io::stdout().lock().write_all(text.as_bytes()) {
        // `sdoc … | head` is normal use.
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(SafeText::single_line(&error.to_string()).into_string())
        },
        _ => Ok(()),
    }
}
