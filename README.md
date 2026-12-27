# sdoc

A terminal documentation browser powered by the real [Servo](https://servo.org) engine.
Pages run their JavaScript and CSS layout as in any browser; you read them as crisp,
reflowed terminal text.

> **Status:** `sdoc --dump` works on real documentation sites. The interactive reader is next.
> The full brief is in [PROMPT.md](PROMPT.md).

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

Linux needs `clang`, `cmake`, `python3`, `pkg-config`, `m4`, fontconfig and FreeType to
build, and Mesa's EGL (`libEGL`, `llvmpipe`) to run. No display server is needed.

## Docs

- [docs/usage.md](docs/usage.md): commands and options
- [docs/phase-0.md](docs/phase-0.md): feasibility results and baseline numbers
- [docs/phase-1.md](docs/phase-1.md): extraction, live-site results, tests
- [docs/architecture.md](docs/architecture.md): how the pieces fit and why
