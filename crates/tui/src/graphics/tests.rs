use super::*;

fn picture(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
    let rgba = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| color(x, y)).collect();
    Picture { width, height, rgba }
}

fn painter(protocol: Protocol) -> Painter {
    Painter::new(Graphics { protocol: Some(protocol), cell: (10, 20), truecolor: true, multiplexer: Multiplexer::None })
}

/// A small Sixel reader, written from the format's description.
fn read_sixel(data: &str) -> Picture {
    let body = data.strip_prefix("\x1bP0;1;0q\"1;1;").unwrap().strip_suffix("\x1b\\").unwrap();
    let bytes = body.as_bytes();
    let mut at = 0;
    let number = |at: &mut usize| {
        let start = *at;
        while *at < bytes.len() && bytes[*at].is_ascii_digit() {
            *at += 1;
        }
        body[start..*at].parse::<u32>().unwrap()
    };
    let width = number(&mut at);
    at += 1;
    let height = number(&mut at);
    let mut rgba = vec![0; (width * height * 4) as usize];
    let mut colors = HashMap::new();
    let (mut x, mut top, mut color) = (0, 0, 0);
    while at < bytes.len() {
        let mut count = 1;
        match bytes[at] {
            b'#' => {
                at += 1;
                color = number(&mut at);
                if bytes.get(at) == Some(&b';') {
                    let mut values = [0; 4];
                    for value in &mut values {
                        at += 1;
                        *value = number(&mut at);
                    }
                    assert_eq!(values[0], 2);
                    colors.insert(color, [values[1], values[2], values[3]].map(|v| (v * 255 / 100) as u8));
                }
                continue;
            },
            b'$' => {
                x = 0;
                at += 1;
                continue;
            },
            b'-' => {
                (x, top) = (0, top + 6);
                at += 1;
                continue;
            },
            b'!' => {
                at += 1;
                count = number(&mut at);
            },
            _ => {},
        }
        let bits = bytes[at] - 63;
        at += 1;
        for _ in 0..count {
            for row in (0..6).filter(|row| bits & (1 << row) != 0) {
                assert!(x < width && top + row < height, "outside the picture");
                let start = (((top + row) * width + x) * 4) as usize;
                rgba[start..start + 3].copy_from_slice(&colors[&color]);
                rgba[start + 3] = 255;
            }
            x += 1;
        }
    }
    Picture { width, height, rgba }
}

fn assert_close(a: &Picture, b: &Picture, limit: i16) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    for (i, (p, q)) in a.rgba.chunks(4).zip(b.rgba.chunks(4)).enumerate() {
        assert_eq!(p[3] >= 128, q[3] >= 128, "transparency at {i}");
        if p[3] >= 128 {
            let far = (0..3).any(|c| (i16::from(p[c]) - i16::from(q[c])).abs() > limit);
            assert!(!far, "pixel {i}: {p:?} and {q:?}");
        }
    }
}

#[test]
fn sixel_round_trips() {
    // Height is not a multiple of six, and there is a transparent corner.
    let few = picture(37, 20, |x, y| match (x / 5 + y / 7) % 3 {
        _ if x < 4 && y < 9 => [0; 4],
        0 => [255, 0, 0, 255],
        1 => [255, 255, 255, 255],
        _ => [12, 200, 90, 255],
    });
    assert_close(&read_sixel(&sixel(&few)), &few, 3);
    // Far more than 255 colors.
    let many = picture(120, 64, |x, y| [(x * 2) as u8, (y * 4 - y / 64) as u8, (x + y) as u8, 255]);
    assert_close(&read_sixel(&sixel(&many)), &many, 40);
    let empty = picture(8, 8, |_, _| [0; 4]);
    assert_close(&read_sixel(&sixel(&empty)), &empty, 0);
}

#[test]
fn resizing_averages_and_ignores_transparent_color() {
    let checks = picture(4, 4, |x, _| if x % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] });
    assert!(resize(&checks, 2, 2).rgba.chunks(4).all(|p| p == [127, 127, 127, 255]));
    let half = picture(2, 1, |x, _| if x == 0 { [200, 100, 0, 255] } else { [0; 4] });
    assert_eq!(resize(&half, 1, 1).rgba, [200, 100, 0, 127]);
    let up = resize(&picture(1, 1, |_, _| [1, 2, 3, 255]), 5, 3);
    assert_eq!((up.width, up.height, up.rgba.len()), (5, 3, 60));
}

#[test]
fn canvas_keeps_the_shape() {
    let mut painter = painter(Protocol::Sixel);
    let wide = painter.canvas(&picture(100, 10, |_, _| [9, 9, 9, 255]), 10, 2).unwrap();
    assert_eq!((wide.picture.width, wide.picture.height), (100, 40));
    let opaque = wide.picture.rgba.chunks(4).filter(|p| p[3] > 0).count();
    assert_eq!(opaque, 1000);
    assert!(painter.canvas(&Picture { width: 5, height: 5, rgba: vec![0; 3] }, 2, 2).is_none());
}

#[test]
fn kitty_pictures_are_sent_once_and_clipped_by_row() {
    let mut painter = painter(Protocol::Kitty);
    let noise = picture(200, 200, |x, y| [(x * y) as u8, (x * 7 ^ y * 13) as u8, (x + y * 31) as u8, 255]);
    let canvas = painter.canvas(&noise, 20, 10).unwrap();
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 12));
    let mut out = Vec::new();
    painter.begin();
    painter.place(&canvas, 3, Rect::new(2, 0, 20, 7), &mut buf);
    painter.before_text(&mut out).unwrap();
    painter.after_text(&mut out).unwrap();
    let sent = String::from_utf8(out).unwrap();
    let chunks: Vec<&str> = sent.split_terminator("\x1b\\").collect();
    assert!(chunks.len() > 1);
    assert!(chunks[0].starts_with("\x1b_Ga=T,U=1,q=2,f=100,i=255,c=20,r=10,m=1;"), "{:.80}", chunks[0]);
    assert!(chunks.last().unwrap().starts_with("\x1b_Gq=2,m=0;"));
    assert!(chunks.iter().all(|c| c.split_once(';').unwrap().1.len() <= 4096));
    // Row 3 is the fourth mark.
    assert_eq!(buf[(2, 0)].symbol(), "\u{10EEEE}\u{310}\u{305}");
    assert_eq!(buf[(3, 0)].symbol(), "\u{10EEEE}\u{310}\u{30d}");
    assert_eq!(buf[(2, 0)].fg, Color::Indexed(255));
    assert_eq!(buf[(22, 0)].symbol(), " ");

    let mut out = Vec::new();
    painter.begin();
    painter.place(&canvas, 0, Rect::new(2, 0, 20, 10), &mut buf);
    painter.before_text(&mut out).unwrap();
    painter.after_text(&mut out).unwrap();
    assert!(out.is_empty(), "already in the terminal");
    painter.clean_up(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b_Ga=d,d=I,q=2,i=255\x1b\\");
}

#[test]
fn overlays_are_drawn_only_when_they_change_and_erased_when_they_leave() {
    let mut painter = painter(Protocol::Sixel);
    let canvas = painter.canvas(&picture(100, 100, |_, _| [255, 0, 0, 255]), 10, 5).unwrap();
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 12));
    let mut frame = |painter: &mut Painter, at: Option<(u16, u16)>| {
        let mut out = Vec::new();
        painter.begin();
        if let Some((first, height)) = at {
            painter.place(&canvas, first, Rect::new(3, 1, 10, height), &mut buf);
        }
        painter.before_text(&mut out).unwrap();
        painter.after_text(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    let first = frame(&mut painter, Some((0, 5)));
    assert!(first.starts_with("\x1b7\x1b[2;4H\x1bP") && first.ends_with("\x1b8"));
    assert_eq!(frame(&mut painter, Some((0, 5))), "");
    let clipped = frame(&mut painter, Some((2, 3)));
    assert_eq!(clipped.matches(&" ".repeat(10)).count(), 5, "old rows erased");
    assert!(clipped.contains("\"1;1;100;60"));
    assert_eq!(frame(&mut painter, None).matches(&" ".repeat(10)).count(), 3);
    frame(&mut painter, Some((0, 5)));
    painter.forget_screen();
    assert!(frame(&mut painter, Some((0, 5))).contains("\x1bP"));
}

#[test]
fn half_blocks_use_both_halves() {
    let mut painter = painter(Protocol::HalfBlocks);
    let canvas = painter.canvas(&picture(2, 2, |_, y| [if y == 0 { 255 } else { 0 }, 0, 0, 255]), 2, 1).unwrap();
    let mut buf = Buffer::empty(Rect::new(0, 0, 4, 2));
    painter.place(&canvas, 0, Rect::new(1, 1, 2, 1), &mut buf);
    let cell = &buf[(1, 1)];
    assert_eq!((cell.symbol(), cell.fg, cell.bg), ("▀", Color::Rgb(255, 0, 0), Color::Rgb(0, 0, 0)));
    assert_eq!(buf[(0, 1)].symbol(), " ");
    assert_eq!(indexed([255, 255, 255]), Color::Indexed(231));
    assert_eq!(indexed([0, 0, 0]), Color::Indexed(16));
}

#[test]
fn tmux_gets_pictures_one_frame_after_the_text() {
    let mut painter = painter(Protocol::Sixel);
    painter.graphics.multiplexer = Multiplexer::Tmux;
    let canvas = painter.canvas(&picture(100, 100, |_, _| [255, 0, 0, 255]), 10, 5).unwrap();
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 12));
    let mut sizes = Vec::new();
    for _ in 0..3 {
        let mut out = Vec::new();
        painter.begin();
        painter.place(&canvas, 0, Rect::new(3, 1, 10, 5), &mut buf);
        painter.before_text(&mut out).unwrap();
        painter.after_text(&mut out).unwrap();
        sizes.push((!out.is_empty(), painter.waiting()));
    }
    assert_eq!(sizes, [(false, true), (true, false), (false, false)]);
}
