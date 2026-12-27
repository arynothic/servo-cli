# sdoc

A terminal documentation browser powered by the real [Servo](https://servo.org) engine.
Pages run their JavaScript and CSS layout as in any browser; you read them as crisp,
reflowed terminal text.

```sh
sdoc docs.rs/serde        # read it
sdoc rs:Vec               # by alias
sdoc --keys standard      # arrows and Ctrl shortcuts instead of vim keys
sdoc --dump mdn:fetch     # print it
```

> **Status:** the reader, inline pictures, pixel mode and `--dump` work on real
> documentation sites. Polish and `--doctor` are next. The full brief is in [PROMPT.md](PROMPT.md).

## Layout

| Path | What it is |
| --- | --- |
| `crates/doc-model` | Document AST, sanitizer, terminal layout, Markdown/text/JSON output. No Servo. |
| `crates/engine` | Servo embedding: loading, extraction, screenshots. |
| `crates/tui` | The interactive reader. |
| `crates/cli` | The `sdoc` binary. |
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

Linux needs `clang`, `cmake`, `python3`, `pkg-config`, `m4`, fontconfig and FreeType to
build, and Mesa's EGL (`libEGL`, `llvmpipe`) to run. No display server is needed.

## Docs

- [docs/usage.md](docs/usage.md): commands and options
- [docs/phase-0.md](docs/phase-0.md): feasibility results and baseline numbers
- [docs/phase-1.md](docs/phase-1.md): extraction, live-site results, tests
- [docs/phase-2.md](docs/phase-2.md): the reader, live-site results, known limits
- [docs/phase-3.md](docs/phase-3.md): pictures and pixel mode, what was tested where
- [docs/architecture.md](docs/architecture.md): how the pieces fit and why
