//! Pictures in the terminal: scaling, and encoding for each graphics protocol.

/// Row and column marks for Kitty placeholders, in order, from Kitty's `rowcolumn-diacritics.txt`.
#[rustfmt::skip]
const MARKS: [char; 297] = [
    '\u{0305}', '\u{030D}', '\u{030E}', '\u{0310}', '\u{0312}', '\u{033D}', '\u{033E}', '\u{033F}', '\u{0346}',
    '\u{034A}', '\u{034B}', '\u{034C}', '\u{0350}', '\u{0351}', '\u{0352}', '\u{0357}', '\u{035B}', '\u{0363}',
    '\u{0364}', '\u{0365}', '\u{0366}', '\u{0367}', '\u{0368}', '\u{0369}', '\u{036A}', '\u{036B}', '\u{036C}',
    '\u{036D}', '\u{036E}', '\u{036F}', '\u{0483}', '\u{0484}', '\u{0485}', '\u{0486}', '\u{0487}', '\u{0592}',
    '\u{0593}', '\u{0594}', '\u{0595}', '\u{0597}', '\u{0598}', '\u{0599}', '\u{059C}', '\u{059D}', '\u{059E}',
    '\u{059F}', '\u{05A0}', '\u{05A1}', '\u{05A8}', '\u{05A9}', '\u{05AB}', '\u{05AC}', '\u{05AF}', '\u{05C4}',
    '\u{0610}', '\u{0611}', '\u{0612}', '\u{0613}', '\u{0614}', '\u{0615}', '\u{0616}', '\u{0617}', '\u{0657}',
    '\u{0658}', '\u{0659}', '\u{065A}', '\u{065B}', '\u{065D}', '\u{065E}', '\u{06D6}', '\u{06D7}', '\u{06D8}',
    '\u{06D9}', '\u{06DA}', '\u{06DB}', '\u{06DC}', '\u{06DF}', '\u{06E0}', '\u{06E1}', '\u{06E2}', '\u{06E4}',
    '\u{06E7}', '\u{06E8}', '\u{06EB}', '\u{06EC}', '\u{0730}', '\u{0732}', '\u{0733}', '\u{0735}', '\u{0736}',
    '\u{073A}', '\u{073D}', '\u{073F}', '\u{0740}', '\u{0741}', '\u{0743}', '\u{0745}', '\u{0747}', '\u{0749}',
    '\u{074A}', '\u{07EB}', '\u{07EC}', '\u{07ED}', '\u{07EE}', '\u{07EF}', '\u{07F0}', '\u{07F1}', '\u{07F3}',
    '\u{0816}', '\u{0817}', '\u{0818}', '\u{0819}', '\u{081B}', '\u{081C}', '\u{081D}', '\u{081E}', '\u{081F}',
    '\u{0820}', '\u{0821}', '\u{0822}', '\u{0823}', '\u{0825}', '\u{0826}', '\u{0827}', '\u{0829}', '\u{082A}',
    '\u{082B}', '\u{082C}', '\u{082D}', '\u{0951}', '\u{0953}', '\u{0954}', '\u{0F82}', '\u{0F83}', '\u{0F86}',
    '\u{0F87}', '\u{135D}', '\u{135E}', '\u{135F}', '\u{17DD}', '\u{193A}', '\u{1A17}', '\u{1A75}', '\u{1A76}',
    '\u{1A77}', '\u{1A78}', '\u{1A79}', '\u{1A7A}', '\u{1A7B}', '\u{1A7C}', '\u{1B6B}', '\u{1B6D}', '\u{1B6E}',
    '\u{1B6F}', '\u{1B70}', '\u{1B71}', '\u{1B72}', '\u{1B73}', '\u{1CD0}', '\u{1CD1}', '\u{1CD2}', '\u{1CDA}',
    '\u{1CDB}', '\u{1CE0}', '\u{1DC0}', '\u{1DC1}', '\u{1DC3}', '\u{1DC4}', '\u{1DC5}', '\u{1DC6}', '\u{1DC7}',
    '\u{1DC8}', '\u{1DC9}', '\u{1DCB}', '\u{1DCC}', '\u{1DD1}', '\u{1DD2}', '\u{1DD3}', '\u{1DD4}', '\u{1DD5}',
    '\u{1DD6}', '\u{1DD7}', '\u{1DD8}', '\u{1DD9}', '\u{1DDA}', '\u{1DDB}', '\u{1DDC}', '\u{1DDD}', '\u{1DDE}',
    '\u{1DDF}', '\u{1DE0}', '\u{1DE1}', '\u{1DE2}', '\u{1DE3}', '\u{1DE4}', '\u{1DE5}', '\u{1DE6}', '\u{1DFE}',
    '\u{20D0}', '\u{20D1}', '\u{20D4}', '\u{20D5}', '\u{20D6}', '\u{20D7}', '\u{20DB}', '\u{20DC}', '\u{20E1}',
    '\u{20E7}', '\u{20E9}', '\u{20F0}', '\u{2CEF}', '\u{2CF0}', '\u{2CF1}', '\u{2DE0}', '\u{2DE1}', '\u{2DE2}',
    '\u{2DE3}', '\u{2DE4}', '\u{2DE5}', '\u{2DE6}', '\u{2DE7}', '\u{2DE8}', '\u{2DE9}', '\u{2DEA}', '\u{2DEB}',
    '\u{2DEC}', '\u{2DED}', '\u{2DEE}', '\u{2DEF}', '\u{2DF0}', '\u{2DF1}', '\u{2DF2}', '\u{2DF3}', '\u{2DF4}',
    '\u{2DF5}', '\u{2DF6}', '\u{2DF7}', '\u{2DF8}', '\u{2DF9}', '\u{2DFA}', '\u{2DFB}', '\u{2DFC}', '\u{2DFD}',
    '\u{2DFE}', '\u{2DFF}', '\u{A66F}', '\u{A67C}', '\u{A67D}', '\u{A6F0}', '\u{A6F1}', '\u{A8E0}', '\u{A8E1}',
    '\u{A8E2}', '\u{A8E3}', '\u{A8E4}', '\u{A8E5}', '\u{A8E6}', '\u{A8E7}', '\u{A8E8}', '\u{A8E9}', '\u{A8EA}',
    '\u{A8EB}', '\u{A8EC}', '\u{A8ED}', '\u{A8EE}', '\u{A8EF}', '\u{A8F0}', '\u{A8F1}', '\u{AAB0}', '\u{AAB2}',
    '\u{AAB3}', '\u{AAB7}', '\u{AAB8}', '\u{AABE}', '\u{AABF}', '\u{AAC1}', '\u{FE20}', '\u{FE21}', '\u{FE22}',
    '\u{FE23}', '\u{FE24}', '\u{FE25}', '\u{FE26}', '\u{10A0F}', '\u{10A38}', '\u{1D185}', '\u{1D186}', '\u{1D187}',
    '\u{1D188}', '\u{1D189}', '\u{1D1AA}', '\u{1D1AB}', '\u{1D1AC}', '\u{1D1AD}', '\u{1D242}', '\u{1D243}', '\u{1D244}',
];

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use engine::Picture;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use crate::clipboard::Multiplexer;

const PLACEHOLDER: char = '\u{10EEEE}';
/// Kitty images kept in the terminal, so scrolling back needs no new transfer.
const KITTY_KEPT: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// Placed with Unicode placeholders, so pictures move with text and work in tmux.
    Kitty,
    Sixel,
    Iterm2,
    /// Two colored pixels per cell.
    HalfBlocks,
}

impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Sixel => "sixel",
            Self::Iterm2 => "iterm2",
            Self::HalfBlocks => "halfblocks",
        }
    }
}

/// What this terminal can show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Graphics {
    pub protocol: Option<Protocol>,
    /// One cell, in device pixels.
    pub cell: (u16, u16),
    pub truecolor: bool,
    pub multiplexer: Multiplexer,
}

impl Graphics {
    /// Device pixels per CSS pixel, so page text is about as large as terminal text.
    pub fn scale(self) -> f32 {
        (f32::from(self.cell.1) / 18.0).round().clamp(1.0, 4.0)
    }

    /// Pixels a picture has per cell once it is ready to show.
    fn dots(self) -> (u32, u32) {
        match self.protocol {
            Some(Protocol::HalfBlocks) | None => (1, 2),
            _ => (self.cell.0.max(1).into(), self.cell.1.max(1).into()),
        }
    }
}

/// A picture scaled to a whole number of cells.
pub struct Canvas {
    id: u64,
    pub columns: u16,
    pub rows: u16,
    picture: Picture,
}

/// Average the source pixels under each target pixel. Transparent pixels add no color.
fn resize(from: &Picture, width: u32, height: u32) -> Picture {
    if (from.width, from.height) == (width, height) {
        return from.clone();
    }
    let span = |i: u32, to: u32, of: u32| {
        let start = (u64::from(i) * u64::from(of) / u64::from(to)) as u32;
        let end = (u64::from(i + 1) * u64::from(of)).div_ceil(u64::from(to)) as u32;
        (start.min(of - 1), end.clamp(start + 1, of))
    };
    let columns: Vec<(u32, u32)> = (0..width).map(|x| span(x, width, from.width)).collect();
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let (top, bottom) = span(y, height, from.height);
        for &(left, right) in &columns {
            let mut sum = [0u32; 4];
            for row in top..bottom {
                let start = ((row * from.width + left) * 4) as usize;
                for pixel in from.rgba[start..start + ((right - left) * 4) as usize].chunks_exact(4) {
                    let alpha = u32::from(pixel[3]);
                    for (total, value) in sum.iter_mut().zip(&pixel[..3]) {
                        *total += u32::from(*value) * alpha / 255;
                    }
                    sum[3] += alpha;
                }
            }
            let count = (bottom - top) * (right - left);
            let color = |total: u32| (total * 255).checked_div(sum[3]).unwrap_or(0).min(255) as u8;
            rgba.extend([color(sum[0]), color(sum[1]), color(sum[2]), (sum[3] / count) as u8]);
        }
    }
    Picture { width, height, rgba }
}

fn png(picture: &Picture) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let written = encoder.write_header().and_then(|mut w| w.write_image_data(&picture.rgba));
    if let Err(error) = written {
        log::warn!("could not encode a picture: {error}");
    }
    out
}

/// Pick up to 255 colors by splitting the most spread-out group at its median. Colors are
/// counted at 5 bits per channel. Returns the colors and an index for each 15-bit color.
fn palette(picture: &Picture) -> (Vec<[u8; 3]>, Vec<u8>) {
    const SIZE: usize = 1 << 15;
    let key = |p: &[u8]| usize::from(p[0] >> 3) << 10 | usize::from(p[1] >> 3) << 5 | usize::from(p[2] >> 3);
    let mut counts = vec![0u32; SIZE];
    let mut sums = vec![[0u32; 3]; SIZE];
    for pixel in picture.rgba.chunks_exact(4).filter(|p| p[3] >= 128) {
        let at = key(pixel);
        counts[at] += 1;
        for (sum, value) in sums[at].iter_mut().zip(pixel) {
            *sum += u32::from(*value);
        }
    }
    let channel = |color: usize, c: usize| (color >> (10 - 5 * c)) & 31;
    let spread = |group: &[usize]| {
        let range = |c: usize| {
            let values = group.iter().map(|color| channel(*color, c));
            values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
        };
        (0..3).map(|c| (range(c), c)).max().unwrap_or((0, 0))
    };
    let first: Vec<usize> = (0..SIZE).filter(|c| counts[*c] > 0).collect();
    let mut groups = vec![(spread(&first), first)];
    while groups.len() < 255 {
        let widest = (0..groups.len()).max_by_key(|i| groups[*i].0.0).expect("never empty");
        let ((range, by), _) = groups[widest];
        if range == 0 {
            break;
        }
        let (_, mut group) = groups.swap_remove(widest);
        group.sort_unstable_by_key(|color| channel(*color, by));
        let half = group.iter().map(|c| u64::from(counts[*c])).sum::<u64>() / 2;
        let mut seen = 0;
        let middle = group.iter().position(|c| {
            seen += u64::from(counts[*c]);
            seen > half
        });
        let rest = group.split_off(middle.unwrap_or(0).clamp(1, group.len() - 1));
        groups.push((spread(&group), group));
        groups.push((spread(&rest), rest));
    }
    let mut index = vec![0; SIZE];
    let mut colors = Vec::new();
    for (_, group) in groups.iter().filter(|(_, g)| !g.is_empty()) {
        let count: u64 = group.iter().map(|c| u64::from(counts[*c])).sum();
        let mean = |i: usize| (group.iter().map(|c| u64::from(sums[*c][i])).sum::<u64>() / count) as u8;
        for color in group {
            index[*color] = colors.len() as u8;
        }
        colors.push([mean(0), mean(1), mean(2)]);
    }
    (colors, index)
}

fn sixel(picture: &Picture) -> String {
    let (colors, index) = palette(picture);
    let width = picture.width as usize;
    // Background mode 1: pixels never drawn stay transparent.
    let mut out = format!("\x1bP0;1;0q\"1;1;{};{}", picture.width, picture.height);
    for (i, color) in colors.iter().enumerate() {
        let percent = color.map(|v| (u32::from(v) * 100 + 127) / 255);
        let _ = write!(out, "#{i};2;{};{};{}", percent[0], percent[1], percent[2]);
    }
    const NONE: u16 = 256;
    let pixels: Vec<u16> = picture
        .rgba
        .chunks_exact(4)
        .map(|p| {
            let key = usize::from(p[0] >> 3) << 10 | usize::from(p[1] >> 3) << 5 | usize::from(p[2] >> 3);
            if p[3] >= 128 { index[key].into() } else { NONE }
        })
        .collect();
    let mut bits = vec![0u8; width * colors.len()];
    for band in pixels.chunks(width * 6) {
        // First and last column of each color in this band.
        let mut used: Vec<Option<(usize, usize)>> = vec![None; colors.len()];
        for (row, line) in band.chunks_exact(width).enumerate() {
            for (x, color) in line.iter().enumerate().filter(|(_, c)| **c != NONE) {
                let color = usize::from(*color);
                bits[color * width + x] |= 1 << row;
                let (first, last) = used[color].unwrap_or((x, x));
                used[color] = Some((first.min(x), last.max(x)));
            }
        }
        for (color, range) in used.iter().enumerate() {
            let Some((first, last)) = *range else { continue };
            let _ = write!(out, "#{color}");
            let line = &mut bits[color * width..(color + 1) * width];
            run_length(&mut out, 0, first);
            for run in line[first..=last].chunk_by(|a, b| a == b) {
                run_length(&mut out, run[0], run.len());
            }
            line[first..=last].fill(0);
            out.push('$');
        }
        out.push('-');
    }
    out + "\x1b\\"
}

fn run_length(out: &mut String, bits: u8, count: usize) {
    let c = char::from(63 + bits);
    if count > 3 {
        let _ = write!(out, "!{count}{c}");
    } else {
        out.extend(std::iter::repeat_n(c, count));
    }
}

fn iterm2(picture: &Picture, columns: u16, rows: u16) -> String {
    let data = STANDARD.encode(png(picture));
    format!("\x1b]1337;File=inline=1;width={columns};height={rows};preserveAspectRatio=0:{data}\x07")
}

/// Send a picture for later display by placeholders.
fn kitty_send(id: u8, canvas: &Canvas, multiplexer: Multiplexer) -> String {
    let data = STANDARD.encode(png(&canvas.picture));
    let mut out = String::new();
    let mut chunks = data.as_bytes().chunks(4096).peekable();
    let mut first = true;
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        let head = if std::mem::take(&mut first) {
            format!("a=T,U=1,q=2,f=100,i={id},c={},r={},m={more}", canvas.columns, canvas.rows)
        } else {
            format!("q=2,m={more}")
        };
        out += &multiplexer.wrap(&format!("\x1b_G{head};{}\x1b\\", std::str::from_utf8(chunk).expect("base64")));
    }
    out
}

fn kitty_delete(id: u8, multiplexer: Multiplexer) -> String {
    multiplexer.wrap(&format!("\x1b_Ga=d,d=I,q=2,i={id}\x1b\\"))
}

/// Nearest color of the 256-color cube, for terminals without truecolor.
fn indexed(rgb: [u8; 3]) -> Color {
    let step = |v: u8| if v < 48 { 0 } else { (u16::from(v).saturating_sub(35) / 40) as u8 };
    let [r, g, b] = rgb.map(step);
    Color::Indexed(16 + 36 * r + 6 * g + b)
}

/// A picture drawn over the text layer, for protocols the terminal does not tie to cells.
#[derive(Clone, PartialEq)]
struct Overlay {
    canvas: u64,
    area: Rect,
    first_row: u16,
}

/// Shows canvases and remembers what the terminal already has.
pub struct Painter {
    pub graphics: Graphics,
    next: u64,
    /// Canvas, image id and the frame it was last used in.
    kitty: Vec<(u64, u8, u64)>,
    frame: u64,
    shown: Vec<Overlay>,
    /// Held back for a frame, see `after_text`.
    held: Vec<Overlay>,
    wanted: Vec<(Overlay, Rc<Canvas>)>,
    encoded: HashMap<(u64, u16, u16), Rc<String>>,
    /// Sent before the text of this frame.
    before: String,
}

impl Canvas {
    pub fn shows(&self, picture: &Picture) -> bool {
        self.picture == *picture
    }
}

impl Painter {
    pub fn new(graphics: Graphics) -> Self {
        Self {
            graphics,
            next: 1,
            kitty: Vec::new(),
            frame: 0,
            shown: Vec::new(),
            held: Vec::new(),
            wanted: Vec::new(),
            encoded: HashMap::new(),
            before: String::new(),
        }
    }

    /// Fit a picture into cells, keeping its shape and leaving the rest transparent.
    pub fn canvas(&mut self, picture: &Picture, columns: u16, rows: u16) -> Option<Rc<Canvas>> {
        let valid = picture.rgba.len() == picture.width as usize * picture.height as usize * 4;
        if !valid || picture.rgba.is_empty() || columns == 0 || rows == 0 {
            return None;
        }
        let (dots_x, dots_y) = self.graphics.dots();
        let (width, height) = (u32::from(columns) * dots_x, u32::from(rows) * dots_y);
        // Half-block pixels are as wide as a cell and half as tall, which is close to square.
        let scale = (width as f32 / picture.width as f32).min(height as f32 / picture.height as f32);
        let near = |size: f32, full: u32| (size.round() as u32).clamp(1, full);
        let inner =
            resize(picture, near(picture.width as f32 * scale, width), near(picture.height as f32 * scale, height));
        let picture = if (inner.width, inner.height) == (width, height) {
            inner
        } else {
            let mut rgba = vec![0; (width * height * 4) as usize];
            for (from, to) in
                inner.rgba.chunks_exact(inner.width as usize * 4).zip(rgba.chunks_exact_mut(width as usize * 4))
            {
                to[..from.len()].copy_from_slice(from);
            }
            Picture { width, height, rgba }
        };
        let id = self.next;
        self.next += 1;
        Some(Rc::new(Canvas { id, columns, rows, picture }))
    }

    pub fn begin(&mut self) {
        self.frame += 1;
        self.wanted.clear();
    }

    /// Show rows of a canvas starting at `first_row`, in `area`.
    pub fn place(&mut self, canvas: &Rc<Canvas>, first_row: u16, area: Rect, buf: &mut Buffer) {
        let area = area.intersection(buf.area);
        let area = Rect {
            width: area.width.min(canvas.columns),
            height: area.height.min(canvas.rows.saturating_sub(first_row)),
            ..area
        };
        if area.is_empty() {
            return;
        }
        match self.graphics.protocol {
            None => {},
            Some(Protocol::HalfBlocks) => self.half_blocks(canvas, first_row, area, buf),
            Some(Protocol::Kitty) => {
                let Some(id) = self.kitty_id(canvas) else { return };
                for row in 0..area.height {
                    let mark = |i: u16| MARKS[usize::from(i).min(MARKS.len() - 1)];
                    for column in 0..area.width {
                        let cell = &mut buf[(area.x + column, area.y + row)];
                        // Every cell names its place, so a menu may cover part of a row.
                        let symbol = format!("{PLACEHOLDER}{}{}", mark(first_row + row), mark(column));
                        cell.reset();
                        cell.set_symbol(&symbol).set_fg(Color::Indexed(id));
                    }
                }
            },
            Some(Protocol::Sixel | Protocol::Iterm2) => {
                self.wanted.push((Overlay { canvas: canvas.id, area, first_row }, canvas.clone()));
            },
        }
    }

    fn half_blocks(&self, canvas: &Canvas, first_row: u16, area: Rect, buf: &mut Buffer) {
        let width = canvas.picture.width as usize;
        let color = |x: usize, y: usize| {
            let at = (y * width + x) * 4;
            let p = &canvas.picture.rgba[at..at + 4];
            let rgb = [p[0], p[1], p[2]];
            (p[3] >= 128).then(|| if self.graphics.truecolor { Color::Rgb(p[0], p[1], p[2]) } else { indexed(rgb) })
        };
        for row in 0..area.height {
            for column in 0..area.width {
                let (x, y) = (usize::from(column), usize::from(first_row + row) * 2);
                let (symbol, style) = match (color(x, y), color(x, y + 1)) {
                    (None, None) => continue,
                    (Some(top), None) => ("▀", Style::new().fg(top)),
                    (None, Some(bottom)) => ("▄", Style::new().fg(bottom)),
                    (Some(top), Some(bottom)) => ("▀", Style::new().fg(top).bg(bottom)),
                };
                let cell = &mut buf[(area.x + column, area.y + row)];
                cell.reset();
                cell.set_symbol(symbol).set_style(style);
            }
        }
    }

    /// The image id of a canvas, sending it to the terminal if needed.
    fn kitty_id(&mut self, canvas: &Canvas) -> Option<u8> {
        if let Some(entry) = self.kitty.iter_mut().find(|(c, ..)| *c == canvas.id) {
            entry.2 = self.frame;
            return Some(entry.1);
        }
        // Low ids are ordinary terminal colors and may be in use by other programs.
        let id = (32..=255).rev().find(|id| self.kitty.iter().all(|(_, used, _)| used != id))?;
        self.before += &kitty_send(id, canvas, self.graphics.multiplexer);
        self.kitty.push((canvas.id, id, self.frame));
        Some(id)
    }

    /// The terminal was cleared, so nothing drawn over the text is left.
    pub fn forget_screen(&mut self) {
        self.shown.clear();
        self.held.clear();
    }

    /// Call after building the frame and before its text is written.
    pub fn before_text(&mut self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(std::mem::take(&mut self.before).as_bytes())?;
        for old in &self.shown {
            if self.wanted.iter().all(|(new, _)| new != old) {
                // Writing text removes the picture. These cells are blank in the text layer,
                // so its own update would skip them.
                for y in old.area.y..old.area.bottom() {
                    let blank = " ".repeat(old.area.width.into());
                    write!(out, "\x1b[0m\x1b[{};{}H{blank}", y + 1, old.area.x + 1)?;
                }
            }
        }
        Ok(())
    }

    /// Pictures are waiting for another frame.
    pub fn waiting(&self) -> bool {
        !self.held.is_empty()
    }

    /// Call after the frame's text is written.
    ///
    /// tmux paints cells erased in an update after the pictures of that update. There, a
    /// picture is held back until the text under it was finished one frame earlier.
    pub fn after_text(&mut self, out: &mut impl Write) -> io::Result<()> {
        let mut wanted = std::mem::take(&mut self.wanted);
        let held = std::mem::take(&mut self.held);
        if self.graphics.multiplexer == Multiplexer::Tmux {
            wanted.retain(|(new, _)| {
                let ready = self.shown.contains(new) || held.contains(new);
                if !ready {
                    self.held.push(new.clone());
                }
                ready
            });
        }
        let changed: Vec<_> = wanted.iter().filter(|(new, _)| !self.shown.contains(new)).collect();
        if !changed.is_empty() {
            out.write_all(b"\x1b7")?;
            for (overlay, canvas) in &changed {
                let data = self.overlay_data(overlay, canvas);
                write!(out, "\x1b[{};{}H", overlay.area.y + 1, overlay.area.x + 1)?;
                out.write_all(data.as_bytes())?;
            }
            out.write_all(b"\x1b8")?;
        }
        self.shown = wanted.into_iter().map(|(overlay, _)| overlay).collect();
        self.kitty.sort_by_key(|(.., used)| std::cmp::Reverse(*used));
        while self.kitty.len() > KITTY_KEPT && self.kitty.last().is_some_and(|(.., used)| *used < self.frame) {
            let (_, id, _) = self.kitty.pop().expect("not empty");
            out.write_all(kitty_delete(id, self.graphics.multiplexer).as_bytes())?;
        }
        out.flush()
    }

    fn overlay_data(&mut self, overlay: &Overlay, canvas: &Canvas) -> Rc<String> {
        let key = (overlay.canvas, overlay.first_row, overlay.area.height);
        if let Some(data) = self.encoded.get(&key).filter(|_| overlay.area.width == canvas.columns) {
            return data.clone();
        }
        let (dots_x, dots_y) = self.graphics.dots();
        let width = u32::from(overlay.area.width) * dots_x;
        let height = u32::from(overlay.area.height) * dots_y;
        let stride = canvas.picture.width as usize * 4;
        let rows = canvas.picture.rgba.chunks_exact(stride).skip((u32::from(overlay.first_row) * dots_y) as usize);
        let rgba = rows.take(height as usize).flat_map(|r| &r[..width as usize * 4]).copied().collect();
        let visible = Picture { width, height, rgba };
        let data = Rc::new(match self.graphics.protocol {
            Some(Protocol::Iterm2) => iterm2(&visible, overlay.area.width, overlay.area.height),
            _ => sixel(&visible),
        });
        // Enough for scrolling a picture in and out again.
        if self.encoded.len() >= 64 {
            self.encoded.clear();
        }
        self.encoded.insert(key, data.clone());
        data
    }

    /// Remove our pictures from the terminal.
    pub fn clean_up(&mut self, out: &mut impl Write) -> io::Result<()> {
        for (_, id, _) in self.kitty.drain(..) {
            out.write_all(kitty_delete(id, self.graphics.multiplexer).as_bytes())?;
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests;
