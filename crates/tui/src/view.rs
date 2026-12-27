//! Draws the app. Nothing here changes what the app does.

use std::io::Write;

use doc_model::Line as Row;
use doc_model::layout::width;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::{App, Capture, HintUse, Mode, Picker, PromptKind, Tab};
use crate::graphics::Protocol;
use crate::input::Input;
use crate::keymap::Action;
use crate::theme::Theme;

const SPINNER: [&str; 8] = ["⠋", "⠙", "⠸", "⠴", "⠦", "⠧", "⠇", "⠏"];
const ASCII_SPINNER: [&str; 4] = ["|", "/", "-", "\\"];

/// Draw everything. Returns where the text cursor belongs, if anywhere.
pub fn draw<W: Write>(app: &mut App<W>, buf: &mut Buffer) -> Option<Position> {
    let area = buf.area;
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let mut top = 0;
    if app.tabs.len() > 1 && area.height > 2 {
        tab_strip(app, buf, Rect { height: 1, ..area });
        top = 1;
    }
    app.painter.begin();
    let page = Rect { x: 0, y: top, width: area.width, height: area.height.saturating_sub(top + 1) };
    draw_page(app, buf, page);
    draw_pictures(app, buf, page);
    let status = Rect { x: 0, y: area.height - 1, width: area.width, height: 1 };
    let mut cursor = status_bar(app, buf, status);

    app.picker_rows = None;
    let (theme, ascii) = (app.theme, app.ascii);
    match &mut app.mode {
        Mode::Picker(picker) => {
            let (position, rows) = draw_picker(picker, theme, ascii, buf, page);
            cursor = Some(position);
            app.picker_rows = Some(rows);
        },
        Mode::Help { .. } => draw_help(app, buf, page),
        _ => {},
    }
    cursor
}

/// Write text at a position, cutting it at `limit`. Returns the next column.
fn put(buf: &mut Buffer, x: u16, y: u16, limit: u16, text: &str, style: Style) -> u16 {
    if x >= limit {
        return x;
    }
    buf.set_stringn(x, y, text, usize::from(limit - x), style).0
}

/// Shorten to `room` columns, marking the cut.
fn fit(text: &str, room: usize, ascii: bool) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let mark = if ascii { "~" } else { "…" };
    let mut out = String::new();
    let mut used = 1;
    for grapheme in text.graphemes(true) {
        used += width(grapheme);
        if used > room {
            break;
        }
        out.push_str(grapheme);
    }
    if room > 0 { out + mark } else { out }
}

fn tab_strip<W: Write>(app: &App<W>, buf: &mut Buffer, area: Rect) {
    buf.set_style(area, app.theme.muted());
    let each = (usize::from(area.width) / app.tabs.len()).clamp(4, 28);
    // Keep the active tab in view when there are more than fit.
    let fits = (usize::from(area.width) / each).max(1);
    let first = (app.active + 1).saturating_sub(fits);
    let mut x = area.x;
    for (i, tab) in app.tabs.iter().enumerate().skip(first).take(fits) {
        let style = if i == app.active { app.theme.bar() } else { app.theme.muted() };
        let label = format!(" {} {} ", i + 1, fit(&tab.title(), each.saturating_sub(5), app.ascii));
        x = put(buf, x, area.y, area.right(), &label, style);
    }
}

fn draw_page<W: Write>(app: &App<W>, buf: &mut Buffer, area: Rect) {
    let tab = app.tab();
    let (margin, _) = app.columns();
    if app.pixels() {
        return;
    }
    if tab.document.is_none() {
        if tab.url.is_none() {
            welcome(app, buf, area);
        }
        return;
    }
    for (offset, y) in (area.y..area.bottom()).enumerate() {
        let index = tab.scroll + offset;
        let Some(row) = tab.layout.lines.get(index) else { break };
        let mut x = area.x + margin;
        for span in &row.spans {
            let mut style = app.theme.text(span.style);
            if span.target.is_some() && span.target == tab.focus {
                style = style.add_modifier(Modifier::REVERSED);
            }
            x = put(buf, x, y, area.right(), &span.text, style);
        }
        mark_matches(app, tab, row, index, buf, area.x + margin, y, area.right());
    }
    scroll_bar(app, tab, buf, area);
    if let Mode::Hint(hints) = &app.mode {
        for (label, index) in &hints.labels {
            let Some(rest) = label.strip_prefix(&hints.typed) else { continue };
            let (line, column) = match hints.purpose {
                HintUse::CopyCode => (tab.layout.codes[*index].first_line.max(tab.scroll), 0),
                _ => match first_cell(tab, *index, area.height) {
                    Some(at) => at,
                    None => continue,
                },
            };
            let y = area.y + (line - tab.scroll) as u16;
            if y < area.bottom() {
                put(buf, area.x + margin + column as u16, y, area.right(), &rest.to_uppercase(), app.theme.hint());
            }
        }
    }
}

fn draw_pictures<W: Write>(app: &mut App<W>, buf: &mut Buffer, area: Rect) {
    // These would be painted on top of a menu.
    let over_text = matches!(app.painter.graphics.protocol, Some(Protocol::Sixel | Protocol::Iterm2));
    if over_text && matches!(app.mode, Mode::Picker(_) | Mode::Help { .. }) {
        return;
    }
    let tab = &app.tabs[app.active];
    if app.pixels() {
        if let Some(frame) = tab.frame.clone() {
            app.painter.place(&frame, 0, area, buf);
        }
        return;
    }
    let (margin, width) = app.columns();
    let bottom = tab.scroll + usize::from(area.height);
    for slot in tab.layout.images.iter().filter(|s| s.line < bottom && s.line + s.rows > tab.scroll) {
        let first = tab.scroll.saturating_sub(slot.line);
        let x = area.x + margin + slot.column as u16;
        let y = area.y + (slot.line + first - tab.scroll) as u16;
        let place = Rect {
            x,
            y,
            width: (slot.columns as u16).min((area.x + margin + width).saturating_sub(x)),
            height: area.bottom().saturating_sub(y),
        };
        match slot.image.el.and_then(|el| tab.pictures.get(&el)) {
            Some(Capture::Ready(canvas)) => app.painter.place(canvas, first as u16, place, buf),
            // Captures take a moment; a label would only flicker.
            Some(Capture::Asked) => {},
            _ => {
                let alt = slot.image.alt.trim();
                let text = if alt.is_empty() { "[image]".to_owned() } else { format!("[image: {alt}]") };
                let text = fit(&text, usize::from((area.x + margin + width).saturating_sub(x)), app.ascii);
                put(buf, x, y, area.right(), &text, app.theme.muted());
            },
        }
    }
}

/// Row and column of the first visible cell of a target.
fn first_cell(tab: &Tab, target: usize, height: u16) -> Option<(usize, usize)> {
    let rows = tab.layout.lines.iter().enumerate().skip(tab.scroll).take(height.into());
    for (index, row) in rows {
        let mut column = 0;
        for span in &row.spans {
            if span.target == Some(target) {
                return Some((index, column));
            }
            column += span.width();
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn mark_matches<W: Write>(
    app: &App<W>,
    tab: &Tab,
    row: &Row,
    index: usize,
    buf: &mut Buffer,
    left: u16,
    y: u16,
    right: u16,
) {
    let Some(find) = &tab.find else { return };
    // Matches are in row order, so skip straight to this row's.
    let from = find.matches.partition_point(|m| m.last().is_none_or(|s| s.line < index));
    let mut text = None;
    for (offset, found) in find.matches[from..].iter().enumerate() {
        if found[0].line > index {
            break;
        }
        for segment in found.iter().filter(|s| s.line == index) {
            let text = text.get_or_insert_with(|| row.text());
            let start = left + width(&text[..segment.start]) as u16;
            let end = (start + width(&text[segment.start..segment.end]) as u16).min(right);
            if start < end {
                let area = Rect { x: start, y, width: end - start, height: 1 };
                buf.set_style(area, app.theme.found(from + offset == find.current));
            }
        }
    }
}

fn scroll_bar<W: Write>(app: &App<W>, tab: &Tab, buf: &mut Buffer, area: Rect) {
    let (lines, rows) = (tab.layout.lines.len(), usize::from(area.height));
    if rows == 0 || lines <= rows || area.width < 20 {
        return;
    }
    let size = (rows * rows / lines).max(1);
    let start = tab.scroll * (rows - size) / (lines - rows);
    let symbol = if app.ascii { "#" } else { "▐" };
    for y in start..start + size {
        put(buf, area.right() - 1, area.y + y as u16, area.right(), symbol, app.theme.muted());
    }
}

fn welcome<W: Write>(app: &App<W>, buf: &mut Buffer, area: Rect) {
    let key = |action| app.keymap.first_key(action);
    let lines = [
        ("sdoc".to_owned(), app.theme.accent()),
        (String::new(), Style::new()),
        ("Type an address, a file, or an alias:".to_owned(), Style::new()),
        ("  docs.rs/serde   localhost:3000   ./target/doc".to_owned(), app.theme.muted()),
        ("  rs:Vec   mdn:fetch   py:pathlib".to_owned(), app.theme.muted()),
        (String::new(), Style::new()),
        (
            format!(
                "{} history   {} bookmarks   {} help",
                key(Action::History),
                key(Action::Bookmarks),
                key(Action::Help)
            ),
            app.theme.muted(),
        ),
    ];
    for (i, (text, style)) in lines.iter().enumerate().take(area.height.into()) {
        put(buf, area.x + 2.min(area.width), area.y + i as u16, area.right(), text, *style);
    }
}

fn status_bar<W: Write>(app: &App<W>, buf: &mut Buffer, area: Rect) -> Option<Position> {
    let theme = app.theme;
    if let Mode::Prompt(kind, input) = &app.mode {
        let label = match kind {
            PromptKind::Open { new_tab: false } => "Open: ".to_owned(),
            PromptKind::Open { new_tab: true } => "New tab: ".to_owned(),
            PromptKind::Command => ":".to_owned(),
            PromptKind::Find { .. } => "/".to_owned(),
            PromptKind::SiteSearch => "Search site: ".to_owned(),
            PromptKind::Fill { label, .. } => format!("{}: ", fit(label, 20, app.ascii)),
        };
        let count = match (&kind, &app.tab().find) {
            (PromptKind::Find { .. }, Some(find)) if find.matches.is_empty() => "no matches".to_owned(),
            (PromptKind::Find { .. }, Some(find)) => format!("{}/{}", find.current + 1, find.matches.len()),
            _ => String::new(),
        };
        let right = area.right().saturating_sub(count.len() as u16);
        put(buf, right, area.y, area.right(), &count, theme.muted());
        let x = put(buf, area.x, area.y, right, &label, theme.accent());
        return Some(draw_input(input, buf, x, area.y, right.saturating_sub(1)));
    }

    buf.set_style(area, theme.bar());
    let bar = theme.bar();
    let tab = app.tab();
    let lines = tab.layout.lines.len();
    let rows = app.page_rows();
    let position = match lines.checked_sub(rows) {
        None | Some(0) => "All".to_owned(),
        Some(_) if tab.scroll == 0 => "Top".to_owned(),
        Some(last) if tab.scroll >= last => "End".to_owned(),
        Some(last) => format!("{}%", tab.scroll * 100 / last),
    };
    let mut right = vec![if app.pixels() { "pixels".to_owned() } else { position }];
    if let Some(find) = tab.find.as_ref().filter(|f| !f.matches.is_empty()) {
        right.push(format!("{}/{}", find.current + 1, find.matches.len()));
    }
    if !app.mouse {
        right.push("no mouse".into());
    }
    if tab.raw {
        right.push("raw".into());
    }
    if !app.javascript {
        right.push("no js".into());
    }
    if app.offline {
        right.push("offline".into());
    }
    if tab.saved_copy {
        right.push("saved copy".into());
    }
    if !app.pending.is_empty() {
        right.push(app.pending.iter().map(ToString::to_string).collect());
    }
    // The least important details go first when space is short.
    let room = usize::from(area.width);
    let mut details = String::new();
    for part in &right {
        let next = format!(" {part} {details}");
        if width(&next) > room / 2 {
            break;
        }
        details = next;
    }
    let edge = area.right().saturating_sub(width(&details) as u16);
    put(buf, edge, area.y, area.right(), &details, bar);

    let mut x = put(buf, area.x, area.y, edge, " ", bar);
    if tab.loading {
        let step =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() / 120);
        let frames: &[&str] = if app.ascii { &ASCII_SPINNER } else { &SPINNER };
        let frame = frames[(step % frames.len() as u128) as usize];
        x = put(buf, x, area.y, edge, &format!("{frame} "), bar);
    }
    let left = usize::from(edge.saturating_sub(x));
    if let Mode::Hint(hints) = &app.mode {
        let text = match hints.purpose {
            HintUse::CopyCode => "Copy which block?",
            HintUse::NewTab => "Open which link in a new tab?",
            HintUse::Follow => "Go to which link?",
        };
        put(buf, x, area.y, edge, &fit(text, left, app.ascii), bar);
    } else if matches!(app.mode, Mode::Interact) {
        put(buf, x, area.y, edge, &fit("Keys go to the page. Esc stops.", left, app.ascii), bar);
    } else if let Some(toast) = &app.toast {
        let style = if toast.error { bar.add_modifier(Modifier::BOLD) } else { bar };
        put(buf, x, area.y, edge, &fit(&toast.text, left, app.ascii), style);
    } else {
        let title = tab.title();
        let url = tab.url.as_ref().map(|u| u.as_str().to_owned()).unwrap_or_default();
        // Show the address too when both fit.
        let text = if url.is_empty() || title == url || width(&title) + width(&url) + 3 > left {
            title
        } else {
            format!("{title} | {url}")
        };
        put(buf, x, area.y, edge, &fit(&text, left, app.ascii), bar);
    }
    None
}

/// Draw editable text, scrolled so the cursor shows.
fn draw_input(input: &Input, buf: &mut Buffer, x: u16, y: u16, right: u16) -> Position {
    let room = usize::from(right.saturating_sub(x));
    let mut start = 0;
    while width(&input.text[start..input.cursor]) > room {
        start += input.text[start..].graphemes(true).next().map_or(1, str::len);
    }
    put(buf, x, y, right, &input.text[start..], Style::new());
    Position { x: x + width(&input.text[start..input.cursor]) as u16, y }
}

/// Clear a centred box and draw its border and title. Returns the inside.
fn overlay(title: &str, wanted: (u16, u16), theme: Theme, ascii: bool, buf: &mut Buffer, area: Rect) -> Rect {
    let width_ = wanted.0.min(area.width);
    let height = wanted.1.min(area.height);
    let outer =
        Rect { x: area.x + (area.width - width_) / 2, y: area.y + (area.height - height) / 2, width: width_, height };
    for position in outer.positions() {
        buf[position].reset();
    }
    // In a tiny pane every row counts, so drop the border.
    if outer.width < 24 || outer.height < 8 {
        return outer;
    }
    let (h, v, corners) = if ascii { ("-", "|", ["+"; 4]) } else { ("─", "│", ["╭", "╮", "╰", "╯"]) };
    let line = h.repeat(usize::from(outer.width - 2));
    let border = theme.muted();
    put(buf, outer.x, outer.y, outer.right(), &format!("{}{line}{}", corners[0], corners[1]), border);
    put(buf, outer.x, outer.bottom() - 1, outer.right(), &format!("{}{line}{}", corners[2], corners[3]), border);
    for y in outer.y + 1..outer.bottom() - 1 {
        put(buf, outer.x, y, outer.right(), v, border);
        put(buf, outer.right() - 1, y, outer.right(), v, border);
    }
    let title = format!(" {} ", fit(title, usize::from(outer.width - 6), ascii));
    put(buf, outer.x + 2, outer.y, outer.right() - 1, &title, theme.accent());
    Rect { x: outer.x + 2, y: outer.y + 1, width: outer.width - 4, height: outer.height - 2 }
}

fn draw_picker(
    picker: &Picker,
    theme: Theme,
    ascii: bool,
    buf: &mut Buffer,
    area: Rect,
) -> (Position, (u16, usize, u16)) {
    let wanted = (area.width.saturating_sub(4).clamp(1, 90), area.height.saturating_sub(2).max(1));
    let inner = overlay(picker.title, wanted, theme, ascii, buf, area);
    let count = format!("{}/{}", picker.shown.len(), picker.items.len());
    let right = inner.right().saturating_sub(count.len() as u16 + 1);
    let x = put(buf, inner.x, inner.y, right, "> ", theme.accent());
    let cursor = draw_input(&picker.filter, buf, x, inner.y, right.saturating_sub(1));
    put(buf, right + 1, inner.y, inner.right(), &count, theme.muted());

    let list = Rect { y: inner.y + 1, height: inner.height.saturating_sub(1), ..inner };
    let rows = usize::from(list.height).max(1);
    let first = picker.selected.saturating_sub(rows / 2).min(picker.shown.len().saturating_sub(rows));
    let filtering = !picker.filter.text.trim().is_empty();
    for (offset, index) in picker.shown.iter().skip(first).take(list.height.into()).enumerate() {
        let item = &picker.items[*index];
        let y = list.y + offset as u16;
        let style = if first + offset == picker.selected { theme.selected() } else { Style::new() };
        buf.set_style(Rect { y, height: 1, ..list }, style);
        let detail_width = width(&item.detail) as u16;
        let edge = if detail_width > 0 && list.width > 40 { list.right() - detail_width - 1 } else { list.right() };
        // Indentation means nothing once filtering has reordered the list.
        let indent = if filtering { 0 } else { (item.indent * 2).min(usize::from(list.width) / 3) };
        let room = usize::from(edge - list.x).saturating_sub(indent);
        put(buf, list.x + indent as u16, y, edge, &fit(&item.text, room, ascii), style);
        if edge < list.right() {
            put(buf, edge + 1, y, list.right(), &item.detail, style.patch(theme.muted()));
        }
    }
    (cursor, (list.y, first, list.height))
}

fn draw_help<W: Write>(app: &mut App<W>, buf: &mut Buffer, area: Rect) {
    let mut rows: Vec<(String, String)> =
        Action::ALL.iter().map(|a| (app.keymap.keys(*a).join(", "), a.help().to_owned())).collect();
    rows.push((String::new(), String::new()));
    for (command, help) in [
        (":open ADDRESS", "Open an address or alias"),
        (":keys vim|standard", "Switch key bindings"),
        (":dump md|text|json", "Save this page in the current directory"),
        (":mode reader|hybrid|pixel", "Text, text with pictures, or the drawn page"),
        (":offline", "Saved pages only, or back online"),
        (":cache clear", "Delete saved pages"),
    ] {
        rows.push((command.into(), help.into()));
    }
    let title = format!("Keys: {}", app.keymap.preset.name());
    let wanted = (area.width.saturating_sub(4).clamp(1, 76), (rows.len() as u16 + 2).min(area.height));
    let inner = overlay(&title, wanted, app.theme, app.ascii, buf, area);
    let Mode::Help { scroll } = &mut app.mode else { return };
    *scroll = (*scroll).min(rows.len().saturating_sub(inner.height.into()));
    let keys_width = (inner.width / 3).clamp(8, 24);
    for (offset, (keys, help)) in rows.iter().skip(*scroll).take(inner.height.into()).enumerate() {
        let y = inner.y + offset as u16;
        let edge = inner.x + keys_width;
        put(buf, inner.x, y, edge, &fit(keys, usize::from(keys_width) - 1, app.ascii), app.theme.accent());
        let room = usize::from(inner.right().saturating_sub(edge));
        put(buf, edge, y, inner.right(), &fit(help, room, app.ascii), Style::new());
    }
}
