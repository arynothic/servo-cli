//! Reflows a [`Document`] into styled terminal rows.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::highlight::{Token, highlight};
use crate::model::*;

/// What a span means. The front end decides how that looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Text,
    Heading(u8),
    Link,
    InlineCode,
    Key,
    Code(TokenRole),
    Border,
    Marker,
    Quote,
    Callout,
    Image,
    Control,
}

pub type TokenRole = Token;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub role: Role,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
}

impl Style {
    fn role(role: Role) -> Self {
        Self { role, ..Default::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    /// Index into [`Layout::targets`].
    pub target: Option<usize>,
}

impl Span {
    fn new(text: impl Into<String>, role: Role) -> Self {
        Self { text: text.into(), style: Style::role(role), target: None }
    }

    pub fn width(&self) -> usize {
        width(&self.text)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub spans: Vec<Span>,
}

impl Line {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }

    pub fn width(&self) -> usize {
        self.spans.iter().map(Span::width).sum()
    }

    fn push(&mut self, span: Span) {
        if span.text.is_empty() {
            return;
        }
        match self.spans.last_mut() {
            Some(last) if last.style == span.style && last.target == span.target => last.text.push_str(&span.text),
            _ => self.spans.push(span),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TargetKind {
    Link {
        href: String,
    },
    /// Path of block indices to a `Details`, for [`toggle_details`].
    Details {
        path: Vec<usize>,
    },
    Control {
        kind: ControlKind,
    },
}

/// Something the reader can activate.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub kind: TargetKind,
    pub el: Option<ElementId>,
    pub label: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeadingRef {
    pub level: u8,
    pub text: String,
    pub id: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeRef {
    pub first_line: usize,
    pub last_line: usize,
    pub lang: String,
    /// Exact source, with no borders, wrapping or line numbers.
    pub text: String,
}

/// Rows set aside for an inline picture.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageSlot {
    pub line: usize,
    pub column: usize,
    pub columns: usize,
    pub rows: usize,
    pub image: Image,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub width: usize,
    pub lines: Vec<Line>,
    pub headings: Vec<HeadingRef>,
    pub targets: Vec<Target>,
    pub codes: Vec<CodeRef>,
    pub images: Vec<ImageSlot>,
    /// Fragment ids of definition terms, such as API members.
    terms: Vec<(String, usize)>,
}

impl Layout {
    /// The row a `#fragment` link should jump to.
    pub fn anchor(&self, id: &str) -> Option<usize> {
        let heading = self.headings.iter().find(|h| h.id == id).map(|h| h.line);
        heading.or_else(|| self.terms.iter().find(|(term, _)| term == id).map(|(_, line)| *line))
    }
}

/// Reserve space for pictures, given the size of one terminal cell in CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageSpace {
    pub cell_width: f32,
    pub cell_height: f32,
    pub max_rows: usize,
}

#[derive(Clone, Debug)]
pub struct LayoutOptions {
    pub width: usize,
    /// Draw borders and markers with ASCII only.
    pub ascii: bool,
    /// Output has no color, so mark up inline code with backticks and headings with `#`.
    pub plain: bool,
    /// `None` shows `[image: alt]` placeholders.
    pub images: Option<ImageSpace>,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self { width: 80, ascii: false, plain: false, images: None }
    }
}

const TAB: usize = 4;
/// Below this, indentation is dropped in favour of text.
const MIN_TEXT: usize = 12;

pub fn width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Flip the `Details` block at `path`. Returns false if the path is stale.
pub fn toggle_details(blocks: &mut [Block], path: &[usize]) -> bool {
    let Some((&first, rest)) = path.split_first() else { return false };
    let children = match blocks.get_mut(first) {
        Some(Block::Details { open, .. }) if rest.is_empty() => {
            *open = !*open;
            return true;
        },
        Some(Block::Details { blocks, .. } | Block::Quote { blocks } | Block::Callout { blocks, .. }) => blocks,
        Some(Block::List { items, .. }) => {
            let Some((&item, rest)) = rest.split_first() else { return false };
            return items.get_mut(item).is_some_and(|i| toggle_details(&mut i.blocks, rest));
        },
        Some(Block::Definitions { items }) => {
            let Some((&item, rest)) = rest.split_first() else { return false };
            return items.get_mut(item).is_some_and(|i| toggle_details(&mut i.blocks, rest));
        },
        _ => return false,
    };
    toggle_details(children, rest)
}

pub fn layout(document: &Document, options: &LayoutOptions) -> Layout {
    let mut flow = Flow {
        out: Layout { width: options.width.max(1), ..Default::default() },
        options,
        prefixes: Vec::new(),
        path: Vec::new(),
    };
    flow.blocks(&document.blocks, true);
    while flow.out.lines.last().is_some_and(|l| l.text().trim().is_empty()) {
        flow.out.lines.pop();
    }
    flow.out
}

struct Prefix {
    first: Option<Span>,
    rest: Span,
}

/// A unit the wrapper never splits unless it is wider than the row.
#[derive(Default)]
struct Word {
    spans: Vec<Span>,
    /// The collapsed space before this word, styled like its surroundings.
    space: Option<Span>,
    /// Forced line break before this word.
    newline: bool,
}

impl Word {
    fn width(&self) -> usize {
        self.spans.iter().map(Span::width).sum()
    }
}

struct Flow<'a> {
    out: Layout,
    options: &'a LayoutOptions,
    prefixes: Vec<Prefix>,
    path: Vec<usize>,
}

impl Flow<'_> {
    fn pick(&self, unicode: &'static str, ascii: &'static str) -> &'static str {
        if self.options.ascii { ascii } else { unicode }
    }

    fn available(&self) -> usize {
        let used: usize = self.prefixes.iter().map(|p| p.rest.width()).sum();
        self.out.width.saturating_sub(used).max(1)
    }

    /// Run `body` with a prefix on every row it emits.
    fn with_prefix(&mut self, first: Option<Span>, rest: Span, body: impl FnOnce(&mut Self)) {
        // In a tiny pane, deep nesting would leave no room for text: stop indenting.
        let fits = self.available() >= rest.width() + MIN_TEXT;
        if fits {
            self.prefixes.push(Prefix { first, rest });
            body(self);
            // An empty list item still shows its marker.
            if self.prefixes.last().is_some_and(|p| p.first.is_some()) {
                self.emit(Line::default());
            }
            self.prefixes.pop();
        } else {
            body(self);
        }
    }

    fn emit(&mut self, content: Line) {
        let mut line = Line::default();
        for prefix in &mut self.prefixes {
            line.push(prefix.first.take().unwrap_or_else(|| prefix.rest.clone()));
        }
        for span in content.spans {
            line.push(span);
        }
        self.out.lines.push(line);
    }

    fn gap(&mut self) {
        let pending_marker = self.prefixes.iter().any(|p| p.first.is_some());
        if self.out.lines.is_empty() || pending_marker {
            return;
        }
        let blank = self.prefixes.iter().map(|p| p.rest.text.as_str()).collect::<String>();
        // The rows of a picture are blank but are not a gap.
        let picture = self.out.images.last().is_some_and(|i| i.line + i.rows == self.out.lines.len());
        if picture || self.out.lines.last().is_some_and(|l| l.text().trim_end() != blank.trim_end()) {
            self.emit(Line::default());
        }
    }

    fn blocks(&mut self, blocks: &[Block], spaced: bool) {
        for (index, block) in blocks.iter().enumerate() {
            if index > 0 && spaced {
                self.gap();
            }
            self.path.push(index);
            self.block(block);
            self.path.pop();
        }
    }

    fn block(&mut self, block: &Block) {
        match block {
            Block::Heading { level, id, content } => self.heading(*level, id, content),
            Block::Paragraph { content } => self.paragraph(content, Style::default()),
            Block::Quote { blocks } => {
                let bar = Span::new(self.pick("│ ", "> "), Role::Quote);
                self.with_prefix(None, bar, |f| f.blocks(blocks, true));
            },
            Block::Callout { kind, title, blocks } => {
                let bar = Span::new(self.pick("┃ ", "| "), Role::Callout);
                let label = if title.trim().is_empty() { kind.to_uppercase() } else { title.to_string() };
                self.with_prefix(None, bar, |f| {
                    if !label.is_empty() {
                        let style = Style { bold: true, ..Style::role(Role::Callout) };
                        f.paragraph(&[Inline::text(&label)], style);
                    }
                    f.blocks(blocks, true);
                });
            },
            Block::List { ordered, start, items } => self.list(*ordered, *start, items),
            Block::Definitions { items } => {
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        self.gap();
                    }
                    if !item.id.is_empty() {
                        self.out.terms.push((item.id.to_string(), self.out.lines.len()));
                    }
                    self.paragraph(&item.term, Style { bold: true, ..Default::default() });
                    self.path.push(index);
                    self.with_prefix(None, Span::new("    ", Role::Text), |f| f.blocks(&item.blocks, true));
                    self.path.pop();
                }
            },
            Block::Details { summary, open, el, blocks } => {
                let marker = match open {
                    true => self.pick("▾ ", "- "),
                    false => self.pick("▸ ", "+ "),
                };
                let target = self.target(TargetKind::Details { path: self.path.clone() }, *el, plain(summary));
                let mut words = self.words(summary, Style { bold: true, ..Default::default() }, Some(target));
                if words.is_empty() {
                    words = self.words(&[Inline::text("Details")], Style::default(), Some(target));
                }
                let first = Span { target: Some(target), ..Span::new(marker, Role::Marker) };
                self.with_prefix(Some(first), Span::new("  ", Role::Text), |f| {
                    f.wrap(words);
                    if *open {
                        f.gap();
                        f.blocks(blocks, true);
                    }
                });
            },
            Block::Table { header, rows } => self.table(header, rows),
            Block::Code { lang, text } => self.code(lang, text),
            Block::Rule => {
                let rule = self.pick("─", "-").repeat(self.available());
                self.emit(Line { spans: vec![Span::new(rule, Role::Border)] });
            },
            Block::Image(image) => self.image(image),
            Block::Control(control) => {
                let words = self.words(&[Inline::Control(control.clone())], Style::default(), None);
                self.wrap(words);
            },
        }
    }

    fn heading(&mut self, level: u8, id: &str, content: &[Inline]) {
        let level = level.clamp(1, 6);
        let line = self.out.lines.len();
        self.out.headings.push(HeadingRef { level, text: plain(content), id: id.to_owned(), line });
        let style = Style { bold: true, ..Style::role(Role::Heading(level)) };
        let mut words = self.words(content, style, None);
        if self.options.plain {
            let space = words.first_mut();
            if let Some(word) = space {
                word.space = Some(Span::new(" ", Role::Text));
            }
            let marks = Word { spans: vec![Span::new("#".repeat(level.into()), Role::Marker)], ..Default::default() };
            words.insert(0, marks);
        }
        self.wrap(words);
        if !self.options.plain && level <= 2 {
            let rule = if level == 1 { self.pick("═", "=") } else { self.pick("─", "-") };
            let widest = self.out.lines[line..].iter().map(Line::width).max().unwrap_or(0);
            let length = widest.min(self.available());
            self.emit(Line { spans: vec![Span::new(rule.repeat(length), Role::Border)] });
        }
    }

    fn paragraph(&mut self, content: &[Inline], style: Style) {
        let words = self.words(content, style, None);
        self.wrap(words);
    }

    fn list(&mut self, ordered: bool, start: i64, items: &[ListItem]) {
        let tight = items.iter().all(|i| {
            i.blocks.iter().filter(|b| !matches!(b, Block::List { .. })).count() <= 1
                && i.blocks.iter().all(|b| matches!(b, Block::Paragraph { .. } | Block::List { .. }))
        });
        let last = start.saturating_add(items.len() as i64 - 1);
        let digits = start.to_string().len().max(last.to_string().len());
        for (index, item) in items.iter().enumerate() {
            if index > 0 && !tight {
                self.gap();
            }
            let marker = match item.checked {
                Some(true) => "[x] ".to_owned(),
                Some(false) => "[ ] ".to_owned(),
                None if ordered => format!("{:>digits$}. ", start.saturating_add(index as i64)),
                None => self.pick("• ", "* ").to_owned(),
            };
            let rest = Span::new(" ".repeat(width(&marker)), Role::Text);
            self.path.push(index);
            self.with_prefix(Some(Span::new(marker, Role::Marker)), rest, |f| f.blocks(&item.blocks, !tight));
            self.path.pop();
        }
    }

    fn code(&mut self, lang: &str, text: &str) {
        let source = text.strip_suffix('\n').unwrap_or(text);
        let first_line = self.out.lines.len();
        // A sliver of a pane has no room for a border.
        let bordered = self.available() >= 6;
        let bar = if bordered { self.pick("│ ", "| ") } else { "" };
        let bar_width = width(bar);
        let room = self.available().saturating_sub(bar_width).max(1);
        if !lang.is_empty() {
            let label = format!("{}{lang}", self.pick("╭ ", "+ "));
            self.emit(Line { spans: vec![Span::new(clip(&label, self.available()), Role::Border)] });
        }
        let mut row = Line::default();
        let mut column = 0;
        let mut source_column = 0;
        let start = |f: &mut Self, row: &mut Line, wrapped: bool| {
            let done = std::mem::take(row);
            f.emit(done);
            let mark = if wrapped && bordered { f.pick("┊ ", ": ") } else { bar };
            row.push(Span::new(mark, Role::Border));
        };
        row.push(Span::new(bar, Role::Border));
        for (token, piece) in highlight(lang, source) {
            for grapheme in piece.graphemes(true) {
                if grapheme == "\n" {
                    start(self, &mut row, false);
                    (column, source_column) = (0, 0);
                    continue;
                }
                let spaces;
                let shown = if grapheme == "\t" {
                    spaces = " ".repeat((TAB - source_column % TAB).min(room));
                    &spaces
                } else {
                    grapheme
                };
                let shown_width = width(shown);
                if column + shown_width > room && column > 0 {
                    start(self, &mut row, true);
                    column = 0;
                }
                row.push(Span::new(shown, Role::Code(token)));
                column += shown_width;
                source_column += shown_width;
            }
        }
        self.emit(row);
        self.out.codes.push(CodeRef {
            first_line,
            last_line: self.out.lines.len() - 1,
            lang: lang.to_owned(),
            text: source.to_owned(),
        });
    }

    fn image(&mut self, image: &Image) {
        let known_size = image.width >= 1.0 && image.height >= 1.0;
        if let Some(space) = self.options.images.filter(|_| known_size && image.el.is_some()) {
            let (cw, ch) = (space.cell_width.max(1.0), space.cell_height.max(1.0));
            let scale = (self.available() as f32 * cw / image.width)
                .min(space.max_rows.max(1) as f32 * ch / image.height)
                .min(1.0);
            let columns = ((image.width * scale / cw).ceil() as usize).clamp(1, self.available());
            let rows = ((image.height * scale / ch).ceil() as usize).clamp(1, space.max_rows.max(1));
            let column = self.prefixes.iter().map(|p| p.rest.width()).sum();
            self.out.images.push(ImageSlot { line: self.out.lines.len(), column, columns, rows, image: image.clone() });
            for _ in 0..rows {
                self.emit(Line::default());
            }
            return;
        }
        self.paragraph(&[Inline::Image(image.clone())], Style::default());
    }

    fn target(&mut self, kind: TargetKind, el: Option<ElementId>, label: String) -> usize {
        self.out.targets.push(Target { kind, el, label, line: self.out.lines.len() });
        self.out.targets.len() - 1
    }

    fn words(&mut self, content: &[Inline], style: Style, target: Option<usize>) -> Vec<Word> {
        let mut spans = Vec::new();
        self.flatten(content, style, target, &mut spans);
        split_words(spans)
    }

    /// Resolve inlines to styled spans; `"\n"` alone marks a forced break.
    fn flatten(&mut self, content: &[Inline], style: Style, target: Option<usize>, out: &mut Vec<Span>) {
        let span = |text: String, style: Style| Span { text, style, target };
        for inline in content {
            match inline {
                Inline::Text { text, emphasis } => {
                    let style = Style {
                        role: style.role,
                        bold: style.bold || emphasis.bold,
                        italic: style.italic || emphasis.italic,
                        strike: style.strike || emphasis.strike,
                    };
                    out.push(span(text.replace('\n', " "), style));
                },
                Inline::Code { text } | Inline::Key { text } => {
                    let role = match (inline, style.role) {
                        // Code inside a link or heading keeps the outer color.
                        (_, role @ (Role::Link | Role::Heading(_))) => role,
                        (Inline::Key { .. }, _) => Role::Key,
                        _ => Role::InlineCode,
                    };
                    let text = text.replace('\n', " ");
                    let text = if self.options.plain { format!("`{text}`") } else { text };
                    out.push(span(text, Style { role, ..style }));
                },
                Inline::Link { href, el, content } => {
                    let kind = TargetKind::Link { href: href.to_string() };
                    let id = self.target(kind, *el, plain(content));
                    let role = if matches!(style.role, Role::Heading(_)) { style.role } else { Role::Link };
                    self.flatten(content, Style { role, ..style }, Some(id), out);
                },
                Inline::Image(image) => {
                    let alt = image.alt.trim();
                    let text = if alt.is_empty() { "[image]".to_owned() } else { format!("[image: {alt}]") };
                    out.push(span(text.replace('\n', " "), Style::role(Role::Image)));
                },
                Inline::Control(control) => {
                    let id =
                        self.target(TargetKind::Control { kind: control.kind }, control.el, control.label.to_string());
                    let on = !control.value.is_empty();
                    let shown = if control.value.trim().is_empty() { &control.label } else { &control.value };
                    let text = match control.kind {
                        ControlKind::Button => format!("[ {shown} ]"),
                        ControlKind::Checkbox => format!("[{}] {}", if on { 'x' } else { ' ' }, control.label),
                        ControlKind::Tab if on => format!("[{} {}]", self.pick("●", "*"), control.label),
                        ControlKind::Tab => format!("[ {} ]", control.label),
                        ControlKind::Select => format!("[ {shown} {} ]", self.pick("▾", "v")),
                        ControlKind::Input | ControlKind::Search => format!("[ {shown} __ ]"),
                    };
                    let text = text.replace('\n', " ");
                    out.push(Span { text, style: Style::role(Role::Control), target: Some(id) });
                },
                Inline::Break => out.push(span("\n".to_owned(), style)),
            }
        }
    }

    fn wrap(&mut self, words: Vec<Word>) {
        let room = self.available();
        let base = self.out.lines.len();
        let rows = wrap_words(words, room);
        // Targets were recorded before wrapping; now their rows are known.
        for (offset, row) in rows.iter().enumerate().rev() {
            for target in row.spans.iter().filter_map(|s| s.target) {
                self.out.targets[target].line = base + offset;
            }
        }
        for row in rows {
            self.emit(row);
        }
    }

    fn table(&mut self, header: &[Cell], rows: &[Vec<Cell>]) {
        let columns = rows.iter().map(Vec::len).chain([header.len()]).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        // Lay cells out in reading order so targets are numbered top to bottom.
        let bold = Style { bold: true, ..Default::default() };
        let mut grid: Vec<Vec<Vec<Word>>> = Vec::new();
        if !header.is_empty() {
            grid.push(header.iter().map(|c| self.words(&c.content, bold, None)).collect());
        }
        for row in rows {
            grid.push(row.iter().map(|c| self.words(&c.content, Style::default(), None)).collect());
        }
        let mut natural = vec![1usize; columns];
        let mut smallest = vec![1usize; columns];
        for row in &grid {
            for (i, cell) in row.iter().enumerate() {
                natural[i] = natural[i].max(natural_width(cell));
                smallest[i] = smallest[i].max(cell.iter().map(Word::width).max().unwrap_or(1).min(20));
            }
        }
        // "│ a │ b │": three cells of chrome per column, plus one.
        let room = self.available().saturating_sub(3 * columns + 1);
        if columns > 1 && smallest.iter().sum::<usize>() > room {
            return self.stacked_table(header, grid);
        }
        let widths = fit_columns(&natural, &smallest, room.max(columns));
        let ascii = self.options.ascii;
        let rule = |left: &str, mid: &str, right: &str| {
            let bar = if ascii { "-" } else { "─" };
            let cells: Vec<_> = widths.iter().map(|w| bar.repeat(w + 2)).collect();
            let (left, mid, right) = if ascii { ("+", "+", "+") } else { (left, mid, right) };
            Line { spans: vec![Span::new(format!("{left}{}{right}", cells.join(mid)), Role::Border)] }
        };
        let side = self.pick("│", "|");
        let has_header = !header.is_empty();
        let multiline = grid.iter().skip(usize::from(has_header)).any(|row| {
            row.iter().enumerate().any(|(i, cell)| natural_width(cell) > widths[i] || cell.iter().any(|w| w.newline))
        });
        let count = grid.len();
        self.emit(rule("┌", "┬", "┐"));
        for (r, row) in grid.into_iter().enumerate() {
            let source = if has_header && r == 0 {
                Some(header)
            } else {
                rows.get(r - usize::from(has_header)).map(Vec::as_slice)
            };
            let mut cells: Vec<Vec<Line>> =
                row.into_iter().enumerate().map(|(i, words)| wrap_words(words, widths[i])).collect();
            cells.resize(columns, Vec::new());
            let height = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
            let base = self.out.lines.len();
            for y in 0..height {
                let mut line = Line::default();
                line.push(Span::new(side, Role::Border));
                for (i, cell) in cells.iter_mut().enumerate() {
                    let content = cell.get_mut(y).map(std::mem::take).unwrap_or_default();
                    let slack = widths[i].saturating_sub(content.width());
                    let align = source.and_then(|c| c.get(i)).map_or(Align::Left, |c| c.align);
                    let left = match align {
                        Align::Left => 0,
                        Align::Center => slack / 2,
                        Align::Right => slack,
                    };
                    line.push(Span::new(" ".repeat(left + 1), Role::Text));
                    for span in content.spans {
                        if let Some(target) = span.target {
                            let line = &mut self.out.targets[target].line;
                            *line = if y == 0 { base } else { (*line).max(base) };
                        }
                        line.push(span);
                    }
                    line.push(Span::new(" ".repeat(slack - left + 1), Role::Text));
                    line.push(Span::new(side, Role::Border));
                }
                self.emit(line);
            }
            if r + 1 < count && (multiline || has_header && r == 0) {
                self.emit(rule("├", "┼", "┤"));
            }
        }
        self.emit(rule("└", "┴", "┘"));
    }

    /// A table too wide for the pane, as one "column: value" group per row.
    fn stacked_table(&mut self, header: &[Cell], grid: Vec<Vec<Vec<Word>>>) {
        let names: Vec<String> = header.iter().map(|c| plain(&c.content)).collect();
        for (index, row) in grid.into_iter().skip(usize::from(!header.is_empty())).enumerate() {
            if index > 0 {
                let rule = self.pick("─", "-").repeat(self.available().min(8));
                self.emit(Line { spans: vec![Span::new(rule, Role::Border)] });
            }
            for (i, mut words) in row.into_iter().enumerate() {
                if words.is_empty() {
                    continue;
                }
                if let Some(name) = names.get(i).filter(|n| !n.is_empty()) {
                    words[0].space = Some(Span::new(" ", Role::Text));
                    let label = Span {
                        style: Style { bold: true, ..Default::default() },
                        text: format!("{name}:"),
                        target: None,
                    };
                    let mut all = split_words(vec![label]);
                    all.append(&mut words);
                    words = all;
                }
                self.wrap(words);
            }
        }
    }
}

fn clip(text: &str, room: usize) -> String {
    let mut used = 0;
    text.graphemes(true)
        .take_while(|g| {
            used += width(g);
            used <= room
        })
        .collect()
}

fn natural_width(words: &[Word]) -> usize {
    let (mut widest, mut current) = (0, 0);
    for word in words {
        if word.newline {
            current = 0;
        }
        current += word.width() + usize::from(word.space.is_some() && current > 0);
        widest = widest.max(current);
    }
    widest
}

/// Shrink the widest columns first until the row fits, never below a column's minimum.
fn fit_columns(natural: &[usize], smallest: &[usize], room: usize) -> Vec<usize> {
    let mut widths = natural.to_vec();
    while widths.iter().sum::<usize>() > room {
        let widest = (0..widths.len()).filter(|&i| widths[i] > smallest[i].max(1)).max_by_key(|&i| widths[i]);
        // Every column is at its minimum: take from the widest anyway.
        let Some(i) = widest.or_else(|| (0..widths.len()).filter(|&i| widths[i] > 1).max_by_key(|&i| widths[i])) else {
            break;
        };
        let excess = widths.iter().sum::<usize>() - room;
        let next = widths.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, w)| *w).max().unwrap_or(0);
        let floor = if widest.is_some() { smallest[i].max(1) } else { 1 };
        let step = widths[i].saturating_sub(next).clamp(1, excess).min(widths[i] - floor);
        widths[i] -= step;
    }
    widths
}

fn split_words(spans: Vec<Span>) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut word = Word::default();
    let mut flush = |word: &mut Word| {
        if !word.spans.is_empty() {
            words.push(std::mem::take(word));
        }
    };
    for span in spans {
        if span.text == "\n" {
            flush(&mut word);
            word.newline = true;
            word.space = None;
            continue;
        }
        for grapheme in span.text.graphemes(true) {
            let piece = || Span { text: grapheme.to_owned(), style: span.style, target: span.target };
            if grapheme.chars().all(|c| c.is_whitespace() && c != '\u{a0}' && c != '\u{202f}') {
                flush(&mut word);
                if !word.newline {
                    // Trailing space of a link should not look like part of the link.
                    word.space.get_or_insert(Span { text: " ".to_owned(), ..piece() });
                }
                continue;
            }
            // Wide scripts (CJK) may break between any two characters.
            let wide = width(grapheme) > 1;
            if wide {
                flush(&mut word);
            }
            match word.spans.last_mut() {
                Some(last) if last.style == span.style && last.target == span.target => last.text.push_str(grapheme),
                _ => word.spans.push(piece()),
            }
            if wide {
                flush(&mut word);
            }
        }
    }
    flush(&mut word);
    words
}

fn wrap_words(words: Vec<Word>, room: usize) -> Vec<Line> {
    let room = room.max(1);
    let mut lines = Vec::new();
    let mut line = Line::default();
    let mut used = 0;
    for (index, word) in words.into_iter().enumerate() {
        if word.newline && index > 0 {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        let word_width = word.width();
        let space = usize::from(word.space.is_some() && used > 0);
        if used > 0 && used + space + word_width > room {
            lines.push(std::mem::take(&mut line));
            used = 0;
        } else if space == 1 {
            let mut gap = word.space.unwrap_or_default();
            // Only underline or color the space when it sits inside one link or code run.
            let joins = line.spans.last().is_some_and(|l| l.style == gap.style && l.target == gap.target)
                && word.spans[0].target == gap.target
                && word.spans[0].style == gap.style;
            if !joins {
                (gap.style, gap.target) = (Style::default(), None);
            }
            line.push(gap);
            used += 1;
        }
        if word_width <= room {
            for span in word.spans {
                line.push(span);
            }
            used += word_width;
            continue;
        }
        for span in word.spans {
            for grapheme in span.text.graphemes(true) {
                let w = width(grapheme);
                if used > 0 && used + w > room {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                }
                line.push(Span { text: grapheme.to_owned(), style: span.style, target: span.target });
                used += w;
            }
        }
    }
    if !line.spans.is_empty() {
        lines.push(line);
    }
    lines
}
