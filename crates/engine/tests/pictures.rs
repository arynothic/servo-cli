//! Captures, frames and forwarded input. One test, because a process can hold only one Servo.

use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use doc_model::layout::{ImageSpace, layout};
use doc_model::{Document, LayoutOptions};
use engine::{Command, Engine, Event, Extraction, MouseAction, Options, PageKey, Picture, WaitFor};
use url::Url;

/// The first value `pick` accepts.
fn wait<T>(events: &Receiver<Event>, what: &str, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut seen = Vec::new();
    while let Ok(event) = events.recv_deadline(deadline) {
        seen.push(format!("{event:.120?}"));
        if let Some(found) = pick(event) {
            return found;
        }
    }
    panic!("no {what}; saw {seen:#?}");
}

fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * picture.width + x) * 4) as usize;
    picture.rgba[at..at + 3].try_into().unwrap()
}

fn frame(events: &Receiver<Event>, what: &str, mut good: impl FnMut(&Picture) -> bool) -> Picture {
    wait(events, what, |event| match event {
        Event::Frame { picture, .. } if good(&picture) => Some(picture),
        _ => None,
    })
}

fn titled(events: &Receiver<Event>, title: &str) {
    wait(events, title, |event| match event {
        Event::Document { document, .. } if document.title.trim() == title => Some(()),
        _ => None,
    });
}

#[test]
fn captures_frames_and_input() {
    // SAFETY: the only test in this binary, before it starts any threads that read them.
    unsafe { engine::configure_gl_environment() };
    let (engine, events) = Engine::start(Options { viewport: (800, 600), load_images: true, ..Default::default() });
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pictures.html").canonicalize().unwrap();
    let url = Url::from_file_path(file).unwrap();
    engine.send(Command::Open { tab: 1, url, wait: WaitFor::Idle, extraction: Extraction::default() });
    let document: Document = wait(&events, "document", |event| match event {
        Event::Document { document, settled: true, .. } => Some(*document),
        _ => None,
    });
    let images = Some(ImageSpace { cell_width: 8.0, cell_height: 16.0, max_rows: 20 });
    let slots = layout(&document, &LayoutOptions { images, ..Default::default() }).images;
    let alts: Vec<&str> = slots.iter().map(|s| &*s.image.alt).collect();
    assert_eq!(alts, ["Red box", "canvas", "Blue square"]);

    // Without ever painting first, including elements far below the viewport.
    for slot in &slots {
        engine.send(Command::CaptureElement { tab: 1, el: slot.image.el.unwrap() });
    }
    for (slot, color) in slots.iter().zip([[255, 0, 0], [0, 170, 0], [0, 0, 255]]) {
        let started = Instant::now();
        let picture = wait(&events, "capture", |event| match event {
            Event::Element { el, picture, .. } if Some(el) == slot.image.el => Some(picture),
            _ => None,
        });
        let picture = picture.unwrap_or_else(|| panic!("no picture of {:?}", slot.image.alt));
        println!("{:?} {picture:?} {:?}", slot.image.alt, started.elapsed());
        assert_eq!((picture.width as f32, picture.height as f32), (slot.image.width, slot.image.height));
        assert_eq!(pixel(&picture, picture.width / 2, picture.height / 2), color, "{:?}", slot.image.alt);
    }

    // Pixel mode starts at the top, even after captures scrolled the page.
    engine.send(Command::SetPainting { tab: 1, on: true });
    let first = frame(&events, "frame of the red box", |p| (0..p.height).any(|y| pixel(p, 100, y) == [255, 0, 0]));
    assert_eq!((first.width, first.height), (800, 600));
    let red = |p: &Picture| (0..p.height).find(|y| pixel(p, 100, *y) == [255, 0, 0]);
    let top = red(&first).unwrap();

    engine.send(Command::Wheel { tab: 1, x: 100.0, y: 100.0, dx: 0.0, dy: 40.0 });
    frame(&events, "scrolled frame", |p| red(p).is_none_or(|y| y < top));
    engine.send(Command::Wheel { tab: 1, x: 100.0, y: 100.0, dx: 0.0, dy: -400.0 });
    frame(&events, "frame scrolled back", |p| red(p) == Some(top));

    // The button is below the 100 pixel box and a margin.
    let y = (top + 100 + 16 + 30) as f32;
    let press = |x: f32| {
        for action in [MouseAction::Move, MouseAction::Down, MouseAction::Up] {
            engine.send(Command::Mouse { tab: 1, x, y, action });
        }
    };
    press(100.0);
    titled(&events, "clicked");
    press(330.0);
    for c in "hi".chars() {
        engine.send(Command::Key { tab: 1, key: PageKey::Char(c), ctrl: false, alt: false, shift: false });
    }
    titled(&events, "typed hi");

    engine.send(Command::Resize { width: 500, height: 300 });
    frame(&events, "resized frame", |p| (p.width, p.height) == (500, 300));

    // Painting off means no more frames.
    engine.send(Command::SetPainting { tab: 1, on: false });
    std::thread::sleep(Duration::from_millis(300));
    while events.try_recv().is_ok() {}
    engine.send(Command::Wheel { tab: 1, x: 100.0, y: 100.0, dx: 0.0, dy: 100.0 });
    std::thread::sleep(Duration::from_millis(300));
    assert!(!events.try_iter().any(|e| matches!(e, Event::Frame { .. })));
}
