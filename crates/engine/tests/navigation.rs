//! One test, because a process can hold only one Servo.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use doc_model::{Document, Layout, LayoutOptions, TargetKind};
use engine::{Command, Engine, Event, Extraction, Options, WaitFor};
use url::Url;

fn serve() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            reader.read_line(&mut request).ok();
            let mut header = String::new();
            while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                header.clear();
            }
            let name = request.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
            let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name);
            let body = std::fs::read(file).unwrap_or_default();
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length:";
            let mut stream = reader.into_inner();
            write!(stream, "{head} {}\r\n\r\n", body.len()).ok();
            stream.write_all(&body).ok();
        }
    });
    port
}

/// Wait for a settled document whose first heading is `heading`.
fn expect(events: &Receiver<Event>, heading: &str) -> Document {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    while let Ok(event) = events.recv_deadline(deadline) {
        if let Event::Document { document, settled: true, .. } = &event {
            let first = layout(document).headings.first().map(|h| h.text.clone());
            if first.as_deref() == Some(heading) {
                return (**document).clone();
            }
        }
        seen.push(format!("{event:.200?}"));
    }
    panic!("no document titled {heading:?}; saw {seen:#?}");
}

fn layout(document: &Document) -> Layout {
    doc_model::layout::layout(document, &LayoutOptions::default())
}

fn click(engine: &Engine, document: &Document, label: &str) {
    let layout = layout(document);
    let found = layout.targets.iter().find(|t| matches!(t.kind, TargetKind::Link { .. }) && t.label == label);
    engine.send(Command::Click { tab: 1, el: found.unwrap().el.unwrap() });
}

#[test]
fn navigation_and_history() {
    // SAFETY: the only test in this binary, before it starts any threads that read them.
    unsafe { engine::configure_gl_environment() };
    let port = serve();
    let (engine, events) = Engine::start(Options::default());
    let url = Url::parse(&format!("http://127.0.0.1:{port}/static.html")).unwrap();
    engine.send(Command::Open { tab: 1, url, wait: WaitFor::Idle, extraction: Extraction::default() });
    let page = expect(&events, "Static fixture");

    // A full navigation, then one the page does itself with pushState.
    click(&engine, &page, "a link");
    let one = expect(&events, "Page one");
    click(&engine, &one, "next");
    expect(&events, "Page two");

    // Back into a page Servo kept in memory: no load events happen.
    engine.send(Command::Back(1));
    std::thread::sleep(Duration::from_millis(300));
    engine.send(Command::Back(1));
    let page = expect(&events, "Static fixture");
    engine.send(Command::Forward(1));
    engine.send(Command::Forward(1));
    expect(&events, "Page two");
    drop(page);

    let started = Instant::now();
    drop(engine);
    assert!(started.elapsed() < Duration::from_secs(2), "slow shutdown: {:?}", started.elapsed());
}
