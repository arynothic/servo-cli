# Phase 0: feasibility and baseline

Measured on 2026-12-27: 16-thread laptop, 23 GB RAM, NVIDIA RTX 4050 plus Mesa 26.3.1,
Linux 7.3.11, Rust 1.99.1, Servo `30728ff8fd6`. Reproduce with
`cargo run --release -p engine --example spike -- --idle 7 URL` and `fixtures/serve.py`.

## Verdict

Everything the design depends on works, with no change to Servo.

| Question | Answer |
| --- | --- |
| Does Servo build with `default-features = false`? | Yes: `aws-lc-rs`, `baked-in-resources`, optional `js_jit`. Only unused-code warnings. |
| Clean build | 3 min 48 s (`-j 12`) |
| Rebuild after editing our crate | 2 s |
| Works without `DISPLAY` and `WAYLAND_DISPLAY`? | Yes, through Mesa's surfaceless EGL platform. Also with an empty environment. |
| Without any EGL vendor library | Fails cleanly: `SoftwareRenderingContext::new` returns `ConnectionFailed`. |
| `evaluate_javascript` under `script-src 'none'`? | Works. The page's own script stayed blocked. |
| SPA content at the `load` event? | Missing. Present after settling. |
| Clean shutdown | 3 to 22 ms, no hung threads |

## Runtime prerequisites on Linux

libglvnd's `libEGL` plus one vendor library. Mesa (`50_mesa.json` with llvmpipe) is enough
and needs no GPU or display server.

## JavaScript JIT

Three runs each, median, never painting:

| | With JIT | Without |
| --- | --- | --- |
| Stripped spike binary | 114.1 MB | 108.7 MB |
| Compute-heavy script | 119 ms | 1995 ms |
| react.dev load, RSS | 752 ms, 260 MB | 1460 ms, 242 MB |
| VitePress load, RSS | 687 ms, 191 MB | 551 ms, 181 MB |

The JIT stays on: 5 % more binary and 10 to 18 MB of memory for scripts that run up to 17
times faster. Load times include the network, so the VitePress difference is noise-sized.

## Extraction: JavaScript or AccessKit

| Page | `evaluate_javascript` | AccessKit |
| --- | --- | --- |
| Static fixture | full, 0.3 ms | 50 nodes, 3 updates |
| CSP fixture | full, 0.5 ms | 17 nodes, 3 updates |
| MDN `fetch()` | full, 1.0 ms | 12,505 nodes, 12 updates |

JavaScript is the primary path. AccessKit remains a possible fallback.

## Baseline numbers (no paint suppression unless noted)

| Renderer, page | Context ready | Page loaded | RSS | Threads | Idle CPU |
| --- | --- | --- | --- | --- | --- |
| NVIDIA, static | 107 ms | 130 ms | 171 MB | 41 | 0.00 % |
| Mesa, static | 89 ms | 110 ms | 214 MB | 74 | 0.00 % |
| Mesa + `LIBGL_ALWAYS_SOFTWARE=1`, static | 32 ms | 52 ms | 201 MB | 74 | 0.14 % |
| Mesa + `LIBGL_ALWAYS_SOFTWARE=1`, MDN | 31 ms | 1040 ms | 321 MB | 76 | 0.71 % |
| Same, never painting | 34 ms | 388 ms | 209 MB | 76 | 0.00 % |

Idle CPU is over 7 seconds. MDN load times include the network and vary between runs.

