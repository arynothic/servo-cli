# Phase 2: the reader

Measured on 2026-12-27 on the Phase 0 machine, in tmux, without `DISPLAY` or
`WAYLAND_DISPLAY`.

## What works

Scrolling, link hints, contents with site navigation, find in page, site search, tabs,
back and forward, history, bookmarks, exact code copying, offline reading, mouse, and two
key presets. See [usage.md](usage.md).

## Checked in a real terminal

| Case | Result |
| --- | --- |
| 50×18 pane, VitePress | Readable; hints, contents, find and search all fit |
| VitePress, idle for 6 s | 0 CPU ticks, 268 MB RSS |
| rustdoc `Vec`, after a search | 436 MB RSS |
| `--offline`, saved MDN page | Shown within 0.4 s, 21 MB RSS, Servo not started |
| `--offline`, page never read | Says so |
| Unreachable server | Says why, and which key retries |
| `NO_COLOR=1` | No color codes in the output |
| `TERM=dumb` | Prints the page and exits |
| Custom keys, invalid config | Applied; rejected with the bad name |

## Site search

| Site | Search | Result |
| --- | --- | --- |
| VitePress | Local index | 8 results for "markdown" |
| The Rust Book | mdBook | 30 for "borrow" |
| Docusaurus | Algolia | 5 for "sidebar" |
| Material for MkDocs | Built in | 100 for "tags" |
| std docs | rustdoc | 53 for "HashMap" |
| docs.python.org | Sphinx | Opens the site's own results page |

## Tests

`cargo test --release --workspace`. The reader's tests drive it with key presses and check
the drawn screen, including every mode at 48 terminal sizes down to 1×1. They run offline
and never start Servo. `crates/engine/tests/navigation.rs` covers clicks, `pushState`, back
and forward against real Servo.

## Known limits

- Drop-down lists cannot be changed yet.
- Tested in tmux only. Kitty, Ghostty, foot and Zellij are still to be checked.
- No images yet: they show as their alt text.
- Large rustdoc pages use far more memory than guides.
