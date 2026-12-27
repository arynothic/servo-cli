# Phase 3: pictures and pixel mode

Measured on 2026-12-27 on the Phase 0 machine, in foot 1.28 under a headless Sway session.

## Results

| The Rust Book, "What is Ownership?" | Memory | Idle CPU over 4 s |
| --- | --- | --- |
| `reader` | 179 MB | 0 ticks |
| `hybrid` | 355 MB | 0 ticks |
| `pixel` | 358 MB | 0 ticks |

One picture takes 30 to 70 ms to capture.

## What was tested where

| Protocol | Status |
| --- | --- |
| Sixel in foot | Checked on screen: scrolling, menus, tabs, pixel mode |
| Sixel in tmux 3.8 inside foot | Checked on screen, in a split pane |
| Half blocks | Checked on screen |
| Kitty (also Ghostty, and through tmux) | Output checked by tests only. Not seen in a real terminal. |
| iTerm2 | Detection checked by tests. Pictures not checked. |
| Zellij, WezTerm | Not tried. Should use Sixel if they report it. |

Clicking a button, typing in a field, and switching tabs in pixel mode were checked on
screen.

## Tests

- `crates/engine/tests/pictures.rs` runs real Servo: captures of SVG, canvas and image files
  above and below the view, frames, wheel, clicks, typing, resizing, and no frames once
  painting is off.
- Sixel output is read back by a separate decoder in the tests and compared by pixel.

## Known limits

- Small pictures inside a line of text stay as their description.
- A picture that changes after capture, such as an animation, is not updated in `hybrid`.
- Returning from pixel mode goes to where the text was, not to where the page was scrolled.
- Saved pages, including offline ones, show descriptions instead of pictures.
