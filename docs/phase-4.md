# Phase 4: polish and final numbers

Measured on 2026-12-27 on the Phase 0 machine with `scripts/bench.py`.

## Numbers

Release binary: 116,481,272 bytes, stripped.

| Page | First text | Memory | Idle CPU |
| --- | --- | --- | --- |
| Small local file | 84 ms | 164 MB | 0.00 % |
| MDN, `fetch()` | 0.5 s | 244 MB | 0.00 % |
| VitePress guide (built by JavaScript) | 0.8 s | 213 MB | 0.00 % |
| std `Vec` (very large) | 1.6 s | 383 MB | 0.00 % |
| Any of these web pages again, offline | 7 to 31 ms | 19 to 24 MB | 0.00 % |

A page loading its first time also uses 39 to 41 threads; a saved page uses 2.

## Link-time optimization

Tried and dropped. Medians of 12 alternating runs:

| | Stripped release | Thin LTO, stripped |
| --- | --- | --- |
| Binary | 116.6 MB | 119.9 MB |
| Local file | 82 ms | 83 ms |
| Script-heavy page | 195 ms | 194 ms |
| Clean build | about 4 min | 8 min 45 s |

## Final checks

| Requirement | Result |
| --- | --- |
| Servo unmodified | `git status` is empty at `30728ff8fd6` |
| Tests | 89 pass, including escape-sequence, OSC 52 and BiDi payloads |
| GUI terminal | foot, dark and light |
| 50×18 pane | A JavaScript-built site and a local file, in tmux |
| `NO_COLOR=1` | No color codes |
| `TERM=dumb` | Prints the page |
| `--offline` after reading | The Rust Book, from the saved copy |

The pane, `NO_COLOR`, `dumb` and offline checks ran on the LTO build of the same code.

## Known limits

- Not seen on screen: Kitty, Ghostty, iTerm2, WezTerm, Zellij. Not built: macOS, Windows.
- Drop-down lists cannot be changed in text modes. Pixel mode was not checked for them.
- No sandbox. See [architecture.md](architecture.md).
- No background service. See [architecture.md](architecture.md).
