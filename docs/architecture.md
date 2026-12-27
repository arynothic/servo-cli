# Architecture

```
 cli ──► tui ──► doc-model          (pure Rust, no Servo)
  │       │
  └──► engine ──► servo             (path dependency on base-servo/servo)
```

`Servo` and `WebView` are `!Send`, so `engine` keeps them on one dedicated thread and
talks to the rest of the program over typed channels.

## Decisions

**Extraction uses `evaluate_javascript`, not AccessKit.** Evaluation is not subject to the
page's CSP, sees the live DOM, and returns MDN's 7 kB article in about 1 ms. AccessKit
delivered 12,505 nodes for the same page, 8,059 of them text runs split by line and word,
and does not carry code language or link targets as directly.

**Every page string is a `SafeText`.** It can only be built by sanitizing, including when
deserialized, so no later code can forget. Escape bytes become visible symbols (`␛`)
instead of vanishing: documentation about escape codes stays readable.

**The reader never paints.** Layout and extraction do not need pixels, and skipping
`WebView::paint` saves about 110 MB on an MDN page.

**Mesa software rendering is preferred over the GPU.** Servo's `SoftwareRenderingContext`
does not guarantee a software renderer: with NVIDIA's EGL installed it returns the GPU.
Mesa starts about three times faster and does not wake a discrete GPU to read text.

**Offline mode is ours, not Servo's.** `NetworkManager::set_online_state(false)` changes
only `navigator.onLine`; requests still go out. Offline reading therefore uses saved
document snapshots, and network access is blocked separately.

**Pages are read after they settle, not at `load`.** SPA content can arrive later: in
`fixtures/spa.html` the load event fires with no headings in the document.

## Security trade-off: single process

Servo runs in one process with no sandbox. This saves memory and startup time, and suits
trusted documentation, but a memory-safety bug in the engine would run with your user's
privileges. Do not use sdoc as a general browser for untrusted sites. A `multiprocess`
feature is the intended place for a hardened build later.
