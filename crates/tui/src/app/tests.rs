use std::sync::Arc;

use crossterm::event::{KeyEvent, KeyModifiers, MouseEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::*;
use crate::view;

const PAGE: &str = r##"{"title":"Guide\u001b]0;x\u0007","url":"https://a.test/guide","search":4,
"nav":[{"text":"Intro","href":"https://a.test/intro"},{"text":"Setup","href":"https://a.test/setup","depth":1}],
"blocks":[
 {"type":"heading","level":1,"id":"guide","content":[{"type":"text","text":"Guide"}]},
 {"type":"paragraph","content":[{"type":"text","text":"Read the "},{"type":"link","href":"https://a.test/intro","el":1,"content":[{"type":"text","text":"introduction"}]},{"type":"text","text":" or "},{"type":"link","href":"https://a.test/guide#setup","el":2,"content":[{"type":"text","text":"jump"}]},{"type":"text","text":"."}]},
 {"type":"code","lang":"sh","text":"echo one\n"},
 {"type":"code","lang":"sh","text":"echo two\n\techo three"},
 {"type":"details","summary":[{"type":"text","text":"More"}],"blocks":[{"type":"paragraph","content":[{"type":"text","text":"hidden words"}]}]},
 {"type":"list","items":[LIST]},
 {"type":"heading","level":2,"id":"setup","content":[{"type":"text","text":"Setup"}]},
 {"type":"paragraph","content":[{"type":"text","text":"Final needle here."}]},
 {"type":"list","items":[LIST]}
]}"##;

fn app(width: u16, height: u16, preset: Preset) -> App<Vec<u8>> {
    let settings = Settings {
        // Offline, so no test ever starts Servo.
        engine: engine::Options { offline: true, ..Default::default() },
        start: Some(Url::parse("https://a.test/guide").unwrap()),
        resolve: Arc::new(|text| Url::parse(text).map_err(|e| e.to_string())),
        theme: Theme { color: true, light: false },
        ascii: false,
        mouse: true,
        raw: false,
        max_width: 100,
        data_dir: None,
        mode: None,
        images: crate::Images::Off,
        background: crate::Background::Dark,
    };
    let graphics = Graphics {
        protocol: Some(Protocol::HalfBlocks),
        cell: (8, 16),
        truecolor: true,
        multiplexer: clipboard::Multiplexer::None,
    };
    let mut app =
        App::new(settings, Keymap::new(preset, []).unwrap(), graphics, ViewMode::Reader, (width, height), Vec::new());
    let item = r#"{"blocks":[{"type":"paragraph","content":[{"type":"text","text":"item"}]}]}"#;
    let page = PAGE.replace("LIST", &[item; 40].join(","));
    app.tab_mut().arriving = true;
    app.engine_event(Event::Document {
        tab: 0,
        document: Box::new(Document::from_json(&page).unwrap()),
        settled: true,
    });
    app
}

fn screen(app: &mut App<Vec<u8>>) -> String {
    let buf = buffer(app);
    let width = usize::from(buf.area.width.max(1));
    let rows = buf.content().chunks(width);
    rows.map(|row| row.iter().map(|c| c.symbol()).collect::<String>().trim_end().to_owned() + "\n").collect()
}

fn buffer(app: &mut App<Vec<u8>>) -> Buffer {
    let mut buf = Buffer::empty(Rect::new(0, 0, app.size.0, app.size.1));
    view::draw(app, &mut buf);
    buf
}

fn press(app: &mut App<Vec<u8>>, keys: &str) {
    for key in keys.split(' ') {
        let key: Key = key.parse().unwrap();
        app.terminal_event(TermEvent::Key(KeyEvent::new(key.code, key.modifiers)));
    }
}

fn write(app: &mut App<Vec<u8>>, text: &str) {
    for c in text.chars() {
        app.terminal_event(TermEvent::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));
    }
}

#[test]
fn every_screen_draws_at_every_size() {
    for width in [1, 2, 7, 20, 23, 50, 81, 200] {
        for height in [1, 2, 3, 8, 18, 60] {
            for keys in ["down", "f", "t", "?", ":", "/", "o", "G", "ctrl-h", "y", "tab tab tab enter"] {
                let mut app = app(width, height, Preset::Vim);
                press(&mut app, keys);
                screen(&mut app);
                app.terminal_event(TermEvent::Resize(height.max(3), width.min(50)));
                screen(&mut app);
            }
        }
    }
}

#[test]
fn small_pane_is_readable() {
    let mut app = app(50, 18, Preset::Vim);
    let text = screen(&mut app);
    let rows: Vec<&str> = text.lines().map(|l| l.trim_end_matches([' ', '▐'])).collect();
    assert_eq!(rows[..4], ["Guide", "═════", "", "Read the introduction or jump."], "{text}");
    assert!(text.contains("│ echo one"), "{text}");
    assert!(text.lines().last().unwrap().contains("Top"), "{text}");
    assert_eq!(text.lines().count(), 18);
}

#[test]
fn no_control_characters_reach_the_screen() {
    let mut app = app(80, 24, Preset::Vim);
    assert!(!screen(&mut app).chars().any(|c| c.is_control() && c != '\n'));
}

#[test]
fn vim_scrolling_and_sequences() {
    let mut app = app(60, 20, Preset::Vim);
    press(&mut app, "j j j k");
    assert_eq!(app.tab().scroll, 2);
    press(&mut app, "G");
    let bottom = app.tab().scroll;
    assert_eq!(bottom + app.page_rows(), app.tab().layout.lines.len());
    press(&mut app, "g g");
    assert_eq!(app.tab().scroll, 0);
    press(&mut app, "]");
    let setup = app.tab().layout.anchor("setup").unwrap();
    assert_eq!(app.tab().scroll, setup);
    // `g` alone acts after a pause.
    press(&mut app, "g");
    assert_eq!(app.tab().scroll, setup);
    app.pending_since -= SEQUENCE_TIME;
    app.tick();
    assert_eq!(app.tab().scroll, 0);
}

#[test]
fn standard_keys_and_switching_presets() {
    let mut app = app(60, 20, Preset::Standard);
    press(&mut app, "j down down");
    assert_eq!(app.tab().scroll, 2);
    press(&mut app, "ctrl-f");
    assert!(matches!(app.mode, Mode::Prompt(PromptKind::Find { .. }, _)));
    press(&mut app, "esc ctrl-p");
    write(&mut app, "keys vim");
    press(&mut app, "enter j");
    assert_eq!(app.keymap.preset, Preset::Vim);
    assert_eq!(app.tab().scroll, 3);
}

#[test]
fn hints_follow_links() {
    let mut app = app(60, 20, Preset::Vim);
    press(&mut app, "f");
    let text = screen(&mut app);
    assert!(text.contains("Read the Antroduction or Sump."), "{text}");
    press(&mut app, "s");
    assert_eq!(app.tab().scroll, app.tab().layout.anchor("setup").unwrap());
}

#[test]
fn copying_code_is_exact() {
    let mut app = app(60, 24, Preset::Vim);
    press(&mut app, "y s");
    let sent = String::from_utf8(app.out.clone()).unwrap();
    // base64 of "echo two\n\techo three"
    assert!(sent.contains("\x1b]52;c;ZWNobyB0d28KCWVjaG8gdGhyZWU=\x07"), "{sent:?}");
    assert_eq!(app.toast.as_ref().unwrap().text, "Copied 2 lines");
}

#[test]
fn find_is_incremental_and_cancel_restores_the_place() {
    let mut app = app(60, 20, Preset::Vim);
    press(&mut app, "/");
    write(&mut app, "needle");
    let line = app.tab().find.as_ref().unwrap().matches[0][0].line;
    assert!(app.visible().contains(&line));
    press(&mut app, "esc");
    assert_eq!(app.tab().scroll, 0);
    press(&mut app, "/");
    write(&mut app, "echo");
    press(&mut app, "enter n n");
    let found = app.tab().find.as_ref().unwrap();
    assert_eq!((found.matches.len(), found.current), (3, 2));
    press(&mut app, "n N");
    assert_eq!(app.tab().find.as_ref().unwrap().current, 2);
}

#[test]
fn contents_filter_and_jump() {
    let mut app = app(50, 18, Preset::Vim);
    press(&mut app, "t");
    let text = screen(&mut app);
    assert!(text.contains("Contents") && text.contains("Setup") && text.contains("Intro"), "{text}");
    write(&mut app, "setu");
    press(&mut app, "enter");
    assert_eq!(app.tab().scroll, app.tab().layout.anchor("setup").unwrap());
}

#[test]
fn details_open_with_focus_and_enter() {
    let mut app = app(60, 40, Preset::Vim);
    assert!(!screen(&mut app).contains("hidden words"));
    press(&mut app, "tab tab tab enter");
    assert!(screen(&mut app).contains("hidden words"));
}

#[test]
fn mouse_clicks_and_wheel() {
    let mut app = app(60, 20, Preset::Vim);
    let mouse = |kind, column, row| TermEvent::Mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE });
    app.terminal_event(mouse(MouseEventKind::ScrollDown, 5, 5));
    assert_eq!(app.tab().scroll, WHEEL_LINES);
    app.terminal_event(mouse(MouseEventKind::ScrollUp, 5, 5));
    // "jump", two columns in for the margin.
    app.terminal_event(mouse(MouseEventKind::Down(MouseButton::Left), 28, 3));
    assert_eq!(app.tab().scroll, app.tab().layout.anchor("setup").unwrap());
}

#[test]
fn tabs() {
    let mut app = app(60, 20, Preset::Vim);
    press(&mut app, "j j ctrl-t");
    write(&mut app, "https://b.test/");
    press(&mut app, "enter");
    assert_eq!((app.tabs.len(), app.active), (2, 1));
    let text = screen(&mut app);
    assert!(text.starts_with(" 1 Guide") && text.contains("This page is not saved"), "{text}");
    press(&mut app, "g t");
    assert_eq!((app.active, app.tab().scroll), (0, 2));
    press(&mut app, "g T ctrl-w");
    assert_eq!((app.tabs.len(), app.quit), (1, false));
    press(&mut app, "q");
    assert!(app.quit);
}

#[test]
fn resizing_keeps_the_section_in_view() {
    let mut app = app(100, 20, Preset::Vim);
    press(&mut app, "]");
    app.terminal_event(TermEvent::Resize(30, 20));
    assert_eq!(app.tab().scroll, app.tab().layout.anchor("setup").unwrap());
}

#[test]
fn a_refreshed_page_keeps_the_place_but_a_new_page_starts_at_the_top() {
    let mut app = app(60, 20, Preset::Vim);
    press(&mut app, "]");
    let place = app.tab().scroll;
    let document = Box::new(app.tab().document.clone().unwrap());
    app.engine_event(Event::Document { tab: 0, document: document.clone(), settled: true });
    assert_eq!(app.tab().scroll, place);
    app.engine_event(Event::Url { tab: 0, url: "https://a.test/other".into() });
    app.engine_event(Event::Document { tab: 0, document: document.clone(), settled: true });
    assert_eq!(app.tab().scroll, 0);
    // Going back returns to where the reader was.
    app.engine_event(Event::Url { tab: 0, url: "https://a.test/guide".into() });
    app.engine_event(Event::Document { tab: 0, document, settled: true });
    assert_eq!(app.tab().scroll, place);
}

#[test]
fn web_pages_cannot_open_local_files_or_run_scripts() {
    let mut app = app(60, 20, Preset::Vim);
    for href in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "vscode://x"] {
        app.follow(href, None, false);
        assert_eq!(app.tab().url.as_ref().unwrap().as_str(), "https://a.test/guide", "{href}");
    }
}

#[test]
fn no_color_uses_no_color() {
    let mut app = app(60, 20, Preset::Vim);
    app.theme.color = false;
    app.relayout();
    for keys in ["tab", "f", "esc", "t", "esc", "?", "esc", "/"] {
        press(&mut app, keys);
        for cell in buffer(&mut app).content() {
            assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset));
        }
    }
}

#[test]
fn idle_reader_sets_no_timer() {
    let mut app = app(60, 20, Preset::Vim);
    assert!(app.next_wakeup().is_none());
    press(&mut app, "m");
    assert!(app.next_wakeup().is_some(), "a message is showing");
}

#[test]
fn labels_are_unique_and_prefix_free() {
    for count in [1, 26, 27, 700] {
        let labels = hint_labels(count);
        let unique: std::collections::HashSet<_> = labels.iter().collect();
        assert_eq!(unique.len(), count);
        assert!(labels.iter().all(|l| l.len() == labels[0].len()));
    }
}

#[test]
fn views_need_pictures_and_a_live_page() {
    let mut app = app(60, 20, Preset::Vim);
    // This tab never reached the engine.
    press(&mut app, "p");
    assert_eq!(app.view, ViewMode::Reader);
    assert!(app.toast.as_ref().unwrap().error);
    app.painter.graphics.protocol = None;
    press(&mut app, ":");
    write(&mut app, "mode hybrid");
    press(&mut app, "enter");
    assert_eq!(app.view, ViewMode::Reader);
}

#[test]
fn pictures_are_drawn_where_they_belong() {
    let mut app = app(60, 20, Preset::Vim);
    (app.view, app.images_loaded) = (ViewMode::Hybrid, true);
    let json = r#"{"url":"https://a.test/guide","blocks":[
        {"type":"image","alt":"Diagram","width":80,"height":64,"el":7},
        {"type":"paragraph","content":[{"type":"text","text":"after"}]}]}"#;
    let document = Box::new(Document::from_json(json).unwrap());
    app.engine_event(Event::Document { tab: 0, document, settled: true });
    let slot = app.tab().layout.images[0].clone();
    assert_eq!((slot.line, slot.columns, slot.rows), (0, 10, 4));
    let answer = |picture| Event::Element { tab: 0, el: 7, picture };
    app.engine_event(answer(None));
    assert!(screen(&mut app).starts_with("  [image: Diagram]\n"));
    let red = [255, 0, 0, 255].repeat(80 * 64);
    app.engine_event(answer(Some(Picture { width: 80, height: 64, rgba: red })));
    let text = screen(&mut app);
    assert!(text.starts_with(&"  ▀▀▀▀▀▀▀▀▀▀\n".repeat(4)), "{text}");
    assert_eq!(text.lines().nth(5).unwrap().trim(), "after");
}
