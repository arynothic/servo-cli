# Phase 1: engine, document model and `--dump`

## Verified against live sites

2026-12-27, one run each with four at a time, `--dump --width 90`, network included.

| Site | Generator | Time |
| --- | --- | --- |
| docs.python.org, pathlib | Sphinx | 1.0 s |
| The Rust Book, ownership | mdBook | 0.9 s |
| Material for MkDocs | MkDocs Material | 0.8 s |
| VitePress guide | VitePress | 1.4 s |
| Starlight guide | Astro Starlight | 1.4 s |
| react.dev, useState | Next.js | 1.5 s |
| MDN, fetch() | MDN | 1.5 s |
| std `Vec` (7,057 lines) | rustdoc | 1.6 s |
| docs.rs, serde | rustdoc | 1.6 s |
| Next.js installation | Next.js | 2.0 s |
| Docusaurus installation | Docusaurus | 3.6 s |

A small local file takes 0.24 s from command to finished output.

## How a page is read

1. `observe.js` runs in the page's `<head>`. It watches the DOM and reports changes through
   a console message carrying a random token, so nothing polls an idle page.
2. After `load`, the engine waits until the page has content and has been unchanged for
   120 ms, up to 8 s.
3. `extract.js` finds the article, sidebar and search box, and returns JSON.
4. `doc-model` deserializes it, sanitizing every string, then lays it out.

Later changes, such as SPA navigation or a clicked tab, trigger a new extraction.

## Tests

- `cargo test -p doc-model`: 24 tests in under 0.1 s, including escape-sequence, OSC 52
  and BiDi payloads.
- `cargo test --release -p sdoc`: runs the real binary against a local server. Covers SPA
  rendering, strict CSP, offline reuse with zero requests, hostile escapes in every output
  format, timeouts and stdin.

## Known limits

- `--no-js` blocks script requests and applies `script-src 'none'` from the page's `<head>`.
- Offline mode shows pages as last read. Other views need the network.
- Extraction depends on site markup, so a redesign can bring back clutter. `--raw` shows
  everything.
