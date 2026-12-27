# sdoc

A terminal documentation browser powered by the real [Servo](https://servo.org) engine.
Pages run their JavaScript and CSS layout as in any browser; you read them as crisp,
reflowed terminal text.

```sh
sdoc docs.rs/serde        # read it
sdoc rs:Vec               # by alias
sdoc ./target/doc/        # local files
sdoc --keys standard      # arrows and Ctrl shortcuts instead of vim keys
sdoc --dump mdn:fetch     # print it
sdoc --doctor             # check your setup
```

- Link hints, contents, find, site search, tabs, history, bookmarks, exact code copying
- Works offline with pages you have read
- Pictures in Kitty, Ghostty, iTerm2 and Sixel terminals, and a pixel mode that shows the
  page as the site draws it
- Runs in tmux, without a display server, and in panes as small as 50×18

**Use it for sites you trust.** The engine runs in one process without a sandbox. See
[the trade-off](docs/architecture.md#security-trade-off-single-process).

## Benchmarks

The binary is 116.5 MB, most of it Servo.

| Page | First text | Memory | Idle CPU |
| --- | --- | --- | --- |
| Small local file | 84 ms | 164 MB | 0.00 % |
| MDN, `fetch()` | 0.5 s | 244 MB | 0.00 % |
| VitePress guide (built by JavaScript) | 0.8 s | 213 MB | 0.00 % |
| std `Vec` (very large) | 1.6 s | 383 MB | 0.00 % |
| Any of these web pages again, offline | 7 to 31 ms | 19 to 24 MB | 0.00 % |

Medians of three runs in text mode on a 16-thread laptop, from starting `sdoc` to text on
screen, with empty caches. Web pages include the network. Measure yours with
`scripts/bench.py target/release/sdoc URL`.

## Layout

| Path | What it is |
| --- | --- |
| `crates/doc-model` | Document AST, sanitizer, terminal layout, Markdown/text/JSON output. No Servo. |
| `crates/engine` | Servo embedding: loading, extraction, screenshots. |
| `crates/tui` | The interactive reader. |
| `crates/cli` | The `sdoc` binary. |
| `scripts/bench.py` | Measures size, speed, memory and idle CPU. |
| `base-servo/servo` | Upstream Servo checkout. Not modified, not tracked here. |

## Building

Clone Servo into `base-servo/servo` at commit `30728ff8fd6`, then:

```sh
cargo build --release
```

The first build compiles Servo (about 4 minutes on 12 jobs). After that, changes to our
crates rebuild in seconds.

Run tests with `cargo test --release --workspace`. Testing one crate with `-p` can select
different Servo features and recompile Servo for a few minutes.

Format with `cargo fmt`, never `cargo fmt --all`: that rewrites the Servo checkout too.

To install:

```sh
cp target/release/sdoc ~/.local/bin/
```

| Variant | Command | Notes |
| --- | --- | --- |
| No JIT | add `--no-default-features` | 5 % smaller, scripts up to 17 times slower |
| Bundled FreeType | add `--features bundled` | For systems without FreeType. Not tested. |

Linux needs `clang`, `cmake`, `python3`, `pkg-config`, `m4`, fontconfig and FreeType to
build, and Mesa's EGL (`libEGL`, `llvmpipe`) to run. No display server is needed.

## Docs

- [docs/usage.md](docs/usage.md): commands and options
- [docs/phase-0.md](docs/phase-0.md): feasibility results and baseline numbers
- [docs/phase-1.md](docs/phase-1.md): extraction, live-site results, tests
- [docs/phase-2.md](docs/phase-2.md): the reader, live-site results, known limits
- [docs/phase-3.md](docs/phase-3.md): pictures and pixel mode, what was tested where
- [docs/phase-4.md](docs/phase-4.md): final checks and numbers
- [docs/architecture.md](docs/architecture.md): how the pieces fit and why
