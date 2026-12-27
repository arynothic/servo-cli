# Project Brief: Build a Lightweight, Universal Terminal Documentation Browser Powered by Servo

You are a principal Rust systems engineer building a terminal-first web browser powered by the real **Servo** browser engine.

## 1. Mission & Core User Workflow

A developer is working in a CLI (shell, editor, tmux, zellij, or SSH session). They open a second terminal window or split pane and run a single command to read **live or local documentation**—MDN, `docs.rs`, `rustdoc`, mdBook, Docusaurus, VitePress, MkDocs Material, Sphinx, Astro Starlight, React/Next.js docs, API references, `http://localhost:*` dev servers, and `file://` HTML—without leaving the keyboard or launching a heavy desktop browser.

Design priorities (in strict order):
1. **Useful for real documentation** — real HTML5, CSS layout, JavaScript (SpiderMonkey/mozjs), cookies, history, disk cache, and SPA hydration, so modern JS-rendered doc sites actually work.
2. **Lightweight** — aggressive compile-time feature trimming, single-process mode by default, bounded threads/GC/cache, lazy pixel rendering, near-zero idle CPU, and fast incremental builds for our own code.
3. **Universal** — works cleanly across modern GUI terminals (Kitty, Ghostty, WezTerm, Foot, Alacritty, iTerm2, Windows Terminal), multiplexers (`tmux`, `zellij`, `screen`), remote SSH sessions, 16/256-color/truecolor terminals, `NO_COLOR`, Linux TTYs, tiny split panes, and non-interactive shell pipes.

## 2. Workspace Grounding (Verify Before Coding)

- Repository root: `/home/arynothic/code_arynothic/servo-cli`
- Upstream Servo checkout: `base-servo/servo` (commit `30728ff8fd6`, `servo` crate `0.9.0`, `edition = "2024"`, `rust-version = "1.89.0"`, `rust-toolchain.toml` pins `channel = "1.99.1"`).
- **Do not modify `base-servo/servo`** unless you hit a proven upstream blocker. Put all new code in a separate Rust workspace/crate tree (e.g., `crates/` at the repo root) referencing `base-servo/servo/components/servo` via path dependency so our UI/parser/CLI code compiles in seconds without rebuilding Servo.
- Always verify every Servo API signature directly against `base-servo/servo` before using it—do not rely on outdated Servo examples from memory. Key verified facts in this checkout:
  - Public API exports (`components/servo/lib.rs`): `Servo`, `ServoBuilder`, `WebView`, `WebViewBuilder`, `WebViewDelegate`, `RenderingContext`, `SoftwareRenderingContext`, `OffscreenRenderingContext`, `WindowRenderingContext`, `UserContentManager`, `NetworkManager`, `SiteDataManager`, `EventLoopWaker`, `Opts`, `Preferences`, `accesskit`.
  - TLS provider: install `rustls::crypto::aws_lc_rs::default_provider().install_default()` before constructing `Servo`.
  - Shutdown: `Servo` shuts down in `Drop for ServoInner` (drop all `WebView` handles first, then `Servo`; there is no public `start_shutting_down()` method on `Servo`).
  - Threading: `Servo` and `WebView` are `!Send` (`Rc<RefCell<...>>`). Keep all Servo objects on one dedicated thread (or the main thread) and communicate with the TUI via typed channels (`crossbeam_channel`).
  - `RenderingContext` (`components/shared/paint/rendering_context.rs`): `WebViewBuilder` requires `Rc<dyn RenderingContext>` backed by OpenGL/GLES (`gleam` + `glow`). `SoftwareRenderingContext` still uses `surfman::Connection::new()` + `create_software_adapter()`. Do **not** blindly try to stub WebRender GL calls; test headless software GL availability first in Phase 0.

## 3. Architecture: Three-Tier Rendering on One Real Servo Engine

Do **not** rasterize blurry bitmap text as the primary reading mode. Do **not** build a dumb regex/HTML-only scraper that breaks on JS-rendered docs. Use a **three-tier rendering model** backed by one real `Servo` instance:

### Tier 1 — Reader / Structured TUI Mode (Default, Universal)
- Extract a semantic document AST from the live, **post-JS** Servo DOM via `WebView::evaluate_javascript`:
  - Headings (`h1`–`h6`) with anchor `id`s for TOC and fragment jumps.
  - Navigation / sidebar TOC (`<nav>`, `<aside>`, `.sidebar`, `[role=navigation]`) separated from main content (`<main>`, `<article>`, `[role=main]`, known doc-site containers).
  - Paragraphs, blockquotes, admonitions/callouts, ordered/unordered/definition lists, `<details>`/`<summary>` (interactive toggle), tables (aligned box-drawn cells with wrapping), horizontal rules.
  - `<pre><code>` blocks with language detection (`language-*` / `data-lang`), exact preserved whitespace/indentation, and copyable raw source (strip UI "Copy" button labels that get concatenated into `textContent`).
  - Links (`<a>`) with resolved absolute URLs and interactive hint targets; buttons/inputs/search boxes (`<input type="search">`, `role="searchbox"`).
  - Images, `<svg>`, `<canvas>`, and Mermaid diagrams with `alt` text and layout bounding rects (for optional Tier 2 inline rendering).
- Use Servo's **AccessKit tree** (`prefs.accessibility_enabled = true`, `webview.set_accessibility_active(true)`, `WebViewDelegate::notify_accessibility_tree_update`) as a cross-check / fallback for layout-computed visibility, roles, bounds, and CSP-strict pages. In Phase 0, explicitly verify whether `evaluate_javascript` succeeds on CSP-protected doc pages and compare its fidelity/overhead against AccessKit.
- Wait for **SPA hydration** before snapshotting: after `LoadStatus::Complete`, use a short debounced DOM-mutation quiet window (with a hard timeout cap) and detect SPA client-side navigations (`pushState`, `replaceState`, `popstate`, `hashchange`) so switching doc pages refreshes the reader view automatically.
- Render everything as crisp, native, reflowable, terminal-selectable text.

### Tier 2 — Hybrid Inline-Visual Mode (Auto-detected or Toggleable)
- Keep all prose, headings, tables, and code blocks as razor-sharp native terminal text.
- Rasterize diagrams/images (`<svg>`, `<canvas>`, `<img>`) on demand via Servo (`SoftwareRenderingContext::read_to_image` or `WebView::take_screenshot` cropped to the element's bounding rect).
- Auto-detect terminal image support and degrade gracefully:
  1. Kitty Graphics Protocol
  2. Sixel
  3. iTerm2 inline images
  4. Unicode half-block / sextant fallback (opt-in or auto on truecolor)
  5. Clean `[image: alt text]` placeholder on plain/TTY/`--no-images` terminals
- Handle `tmux`/`zellij` passthrough detection cleanly and let users override via `--images=auto|kitty|sixel|iterm2|halfblocks|off`.

### Tier 3 — Full Pixel / Visual Mode (Optional Toggle)
- Paint the full Servo viewport via `SoftwareRenderingContext` and display it using the detected terminal graphics protocol (for inspecting CSS layout, interactive visual widgets, or pages whose DOM defeats Reader Mode).
- Map terminal cell/pixel coordinates back to Servo `DevicePoint`/`WebViewPoint` and forward mouse clicks, wheel scrolling (`notify_scroll_event` / `InputEvent::Wheel`), and keyboard input when in interactive page mode.
- In Reader Mode (Tier 1), keep painting **lazy/paused** so Servo doesn't burn CPU re-rasterizing frames nobody is viewing.

## 4. Lightweight Compile-Time & Runtime Tuning

### Cargo Features (`base-servo/servo/components/servo/Cargo.toml`)
Depend on `servo` with `default-features = false` and enable only the minimal set:
- Enable: `aws-lc-rs`, `baked-in-resources` (or `bundled` if system FreeType isn't guaranteed).
- Benchmark with vs without `js_jit` (measure binary size, RSS, startup time, and JS doc-site load speed; make it a Cargo feature so users can pick minimal vs fast-JS builds).
- Exclude heavy features by default: `webgl`, `webgpu`, `webxr`, `bluetooth`, `native-bluetooth`, `media-gstreamer`, `gamepad`, `geolocation`, `devtools`, `multiprocess`.
  - Document the explicit security tradeoff: single-process mode cuts memory/startup/IPC overhead drastically for trusted documentation browsing; leave a clear boundary so a hardened `--features multiprocess` profile remains possible later.
- Make `clipboard` (`arboard`) optional; prefer **OSC 52** terminal clipboard escape sequences first so copying code blocks works over SSH and inside `tmux`/`zellij` without X11/Wayland.

### Runtime `Opts` & `Preferences` (`components/config/{opts,prefs}.rs`)
- Set `Opts::cache_directory` and `Opts::storage_directory` to platform-standard XDG dirs (e.g., via `dirs`), keeping cache reusable across invocations.
- Tune `Preferences` specifically for lean documentation reading (expose overrides in config/CLI):
  - `accessibility_enabled` (enable only when AccessKit fallback/mode is active, or benchmark overhead)
  - `layout_threads = 1` or `2` (keep low to reduce memory/thread overhead)
  - `network_http_cache_enabled = true`, `network_http_disk_cache_enabled = true`, bounded `network_http_disk_cache_size`
  - `js_timers_minimum_duration` (throttle background timers when idle)
  - `js_offthread_compilation_enabled` (tune for low RAM vs speed)
  - `js_mem_max` (optional configurable cap)
  - `js_wasm_enabled = false` by default (toggleable flag for docs needing WASM)
  - `dom_serviceworker_enabled = false`, `dom_webgpu_enabled = false`, `dom_bluetooth_enabled = false`, `dom_notification_enabled = false`, `dom_speech_synthesis_enabled = false`
- Support `NetworkManager::set_online_state(false)` for `--offline`, `NetworkManager::store_http_cache_to_disk()` on navigation settle/exit, and `NetworkManager::clear_cache()` via command bar/CLI.
- Support `UserContentManager` (`add_stylesheet`, `add_script`) to optionally suppress cookie banners, newsletter overlays, and distracting animations—always toggleable via a "Full/Raw Page" key so nothing is permanently hidden.
- **Event Loop Discipline**: implement `EventLoopWaker` to wake the UI loop immediately on Servo activity. Never busy-spin `spin_event_loop()` at 100% CPU; only tick on a frame interval while `webview.animating()` or actively loading.

## 5. CLI & Documentation-First UX

### CLI Interface (Built for Instant Pane Launches & Pipe Composability)
- `<bin> <target>` — accepts `https://...`, `http://localhost:3000`, bare hostnames, local files/directories (`./target/doc/index.html`, `./docs/`), and stdin HTML (`-`).
- Configurable doc aliases/shortcuts in TOML (with sensible built-in examples): e.g., `rs:Vec`, `docs.rs/serde`, `mdn:fetch`, `py:pathlib`.
- Non-interactive scriptable modes:
  - `--dump` with `--format markdown|text|json`
  - `--selector <css>` (extract only a matching element/section)
  - `--wait-for <selector|load|idle>` and `--timeout <secs>`
  - `--mode reader|hybrid|pixel`
  - `--images auto|kitty|sixel|iterm2|halfblocks|off`
  - `--offline`, `--no-js`, `--no-color`, `--raw` (disable reader noise filtering)
  - `--doctor` (diagnostic check: Servo software GL/EGL status, `DISPLAY`/`WAYLAND_DISPLAY`, terminal color depth, image protocol, OSC 52, tmux/zellij, font availability, cache dirs)
- Phase 4 optional enhancement: `--daemon` / `--open <url>` over a Unix domain socket (or named pipe) so opening docs in a second pane reuses a warm Servo process instantaneously.

### Keyboard-First TUI Controls (Vim-like Defaults + Arrow/Mouse Support, Remappable)
- **Scroll**: `j`/`k`, `Ctrl-d`/`Ctrl-u`, `g`/`G`, `PgUp`/`PgDn`, mouse wheel, `[`/`]` jump prev/next heading.
- **Link & element hints**: `f` shows compact jump-labels on visible links, `<details>`, buttons, and search inputs (`F` opens in a new tab); `Tab`/`Shift-Tab` cycles interactive elements.
- **Copy code block**: `y` (with hint labels when multiple code blocks are visible) copies exact raw code (no box borders, no line numbers) via OSC 52 + optional `arboard` fallback, with brief toast confirmation.
- **TOC / Sidebar drawer**: `t` toggles a fuzzy-filterable outline combining extracted headings (`h1`–`h4`) and doc sidebar navigation links; works cleanly even in narrow panes (overlay modal instead of stealing half the screen).
- **In-page find**: `/` live incremental search with highlighted matches and `n`/`N` cycling + match counter.
- **Site doc search**: `s` locates and focuses the page's search input (e.g., rustdoc, mdBook, Algolia DocSearch, Sphinx, MkDocs) and handles JS-driven search result popups smoothly.
- **Tabs & navigation**: `Ctrl-t` new tab, `Ctrl-w` close, `gt`/`gT` switch, `H`/`L` history back/forward, `r` reload, `R` toggle Reader/Raw noise filter, `Ctrl-h` fuzzy history picker, `b`/`B` add/browse bookmarks.
- **Open / Command bar**: `o` open URL/alias/local path, `O` edit current URL, `:` commands (`:mode reader|hybrid|pixel`, `:toc`, `:dump md`, `:offline`, `:cache clear`, `:help`, `:q`).
- **Mouse ergonomics**: make mouse capture toggleable (`m`) so users can always fall back to native terminal text selection effortlessly.
- **Minimal chrome**: single-line status bar showing mode badge, loading spinner/status, title/URL, scroll %, offline/JS badges, and transient notifications.

## 6. Universality, Resilience & Security Requirements

- **Terminal matrix**: gracefully support truecolor, 256-color, 16-color, `NO_COLOR`, `TERM=dumb` (fall back to non-interactive text dump or clear notice), UTF-8 vs `--ascii` box-drawing fallback, and `tmux`/`zellij` passthrough quirks.
- **Theme adaptation**: adapt syntax highlighting and UI accents cleanly to both dark and light terminal backgrounds.
- **Layout resilience**: never panic or produce garbled wrapping on resize (`Event::Resize`) or tiny panes (must remain readable down to **50×18** cells).
- **Terminal injection security (MANDATORY)**: sanitize **every** byte extracted from web content (titles, URLs, headings, body text, code blocks, alt text, tooltips, console logs) by stripping or visibly escaping ANSI/VT escape sequences (`ESC`, C0/C1 control chars, OSC/DCS/APC/PM payloads, unsafe BiDi overrides) before rendering or sending to stdout/OSC 52. Include unit tests for malicious payloads attempting title spoofing, cursor repositioning, or clipboard hijacking.
- **Graceful errors**: never crash the TUI on TLS failures, offline/DNS errors, JS exceptions, or `WebViewDelegate::notify_crashed`—show a clean, readable error page with retry/offline-cache options.
- **Cross-platform hygiene**: target Linux first (Wayland, X11, headless SSH/TTY), avoid Linux-only assumptions in core crates so macOS and Windows remain straightforward.

## 7. Modular Crate Architecture

Create a clean workspace outside `base-servo/servo`:
- `crates/doc-model`: Pure Rust semantic document AST (blocks, inline spans, links, code blocks, tables, images, TOC, interactive elements), ANSI/BiDi sanitizer, layout reflow engine, and `markdown`/`text`/`json` serializers. **Zero Servo dependency** so `cargo test -p doc-model` runs in milliseconds.
- `crates/engine`: Thin Servo embedding layer (`Servo`, `WebView`, `SoftwareRenderingContext`, `EventLoopWaker`, `Preferences` presets, `NetworkManager`, `UserContentManager`, DOM-extraction JS + AccessKit fallback, SPA settle detector, screenshot/element cropper, typed command/event channels).
- `crates/tui`: `ratatui` + `crossterm` frontend (reader renderer, syntax highlighter—evaluate lightweight crate/binary size tradeoff—hint overlay, TOC drawer, find bar, URL/command bar, tab strip, image protocol adapter, OSC 52 emitter, keymap).
- `crates/cli`: Binary entry point (`bpaf` or `clap`), CLI flags, `--doctor`, `--dump`, TOML config, doc aliases/bangs, XDG history/bookmarks store, optional Phase 4 IPC hook.

## 8. Phased Plan & Measurable Acceptance Criteria

### Phase 0 — Feasibility & Baseline Spike
- Verify toolchain compatibility (`rust-toolchain.toml` `1.99.1`) and minimal `servo` feature build (`default-features = false`).
- Spike `SoftwareRenderingContext::new` both in a desktop terminal session and in a headless environment (`env -u DISPLAY -u WAYLAND_DISPLAY`); document exact OS/Mesa prerequisites and failure modes.
- Spike `evaluate_javascript` vs AccessKit extraction on (a) static HTML, (b) a CSP-strict doc page, and (c) a JS-hydrated SPA doc page.
- Record baseline metrics: binary size (stripped release, with/without `js_jit`), cold start to first rendered doc, idle RSS, RSS on a real doc page, and idle CPU %.

### Phase 1 — Engine + Semantic Model + `--dump` CLI
- Implement `crates/doc-model`, `crates/engine`, and non-interactive `--dump` (`markdown|text|json`, `--selector`, `--wait-for`, `--timeout`, `--offline`, `--no-js`).
- Verify clean shutdown with zero hung threads/aborts.
- Unit-test `doc-model` parsing, table formatting, code block whitespace fidelity, Markdown/JSON output, and ANSI/OSC/BiDi injection neutralization.

### Phase 2 — Universal Reader TUI
- Build the full keyboard-first TUI over typed channels to the Servo thread.
- Ship scrolling, link hints (`f`), TOC drawer (`t`), code block copy (`y` + OSC 52), in-page find (`/`), site search (`s`), tabs, history, bookmarks, URL/command bar, `--offline` cache reuse, and `NO_COLOR`/ASCII/tiny-pane resilience.
- Verify on a real smoke matrix: local `file://` HTML, `rustdoc`, `mdBook`, MDN, Docusaurus or VitePress, and MkDocs Material.

### Phase 3 — Hybrid Inline Visuals & Full Pixel Mode
- Add on-demand element/viewport rasterization, capability auto-detection (Kitty, Sixel, iTerm2, half-blocks, off), `tmux`/`zellij` handling, and Tier 3 mouse/wheel/keyboard forwarding.

### Phase 4 — Polish, Config & Speed
- TOML config with custom aliases/bangs and keybindings, `--doctor`, light/dark theme adaptation, optional `--daemon`/`--open` warm socket mode, and README covering build prerequisites, feature profiles, and measured benchmarks.

### Definition of Done (Report Actual Numbers)
- Zero modifications to `base-servo/servo` (or documented minimal justification).
- Measured release binary size, cold start time, RSS (idle + real doc site), and idle CPU % (~0% when not animating/loading).
- Passing `doc-model` unit tests including ANSI/OSC/BiDi injection payloads.
- Verified in: (1) a normal GUI terminal, (2) a `50×18` tmux/split pane, (3) `NO_COLOR=1` and `TERM=dumb`, (4) `--offline` after caching a doc site, and (5) at least one JS-rendered SPA doc site + one local `file://` doc page.
