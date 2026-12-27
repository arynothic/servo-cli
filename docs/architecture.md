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

**Pictures are off until a mode needs them.** Servo treats inline SVG as an image, so
`reader` mode shows neither, and uses about half the memory of `hybrid`.

**Servo takes screenshots only while painting.** Captures therefore paint, but only while
one is pending. Pictures are captured when they come within a screen of the view.

**Kitty pictures are text cells.** They use Unicode placeholders, so scrolling and menus
need no special care, and tmux handles them. Sixel and iTerm2 pictures sit on top of the
text: the reader tracks them, erases them, and hides them under menus.

**In tmux, Sixel pictures come one frame after their text.** tmux paints cells erased in an
update after the pictures of the same update, which cut them off.

**Offline mode is ours, not Servo's.** `NetworkManager::set_online_state(false)` changes
only `navigator.onLine`; requests still go out. Offline reading therefore uses saved
document snapshots, and network access is blocked separately.

**Pages are read after they settle, not at `load`.** SPA content can arrive later: in
`fixtures/spa.html` the load event fires with no headings in the document.

**The reader starts Servo only when it needs the network.** A saved page is shown at once
and replaced when the live one is ready. Fully offline, Servo never starts: reading a saved
MDN page takes 21 MB and 2 threads.

**The reader sleeps.** Its loop waits on terminal input, engine events and an optional
timer. The timer exists only while a page loads, a message shows, or `g` waits for a
second key.

**Pages cannot steer the reader.** A web page's links open only `http` and `https`; `file:`
and other schemes are refused.

**History needs its own signal.** Servo can bring a page back from memory without any load
event, and single-page sites change address without loading, so both trigger a new reading.

**No background service.** The brief suggests an optional warm process. A page read before
appears in 7 to 31 ms without Servo, and a new local page in about 0.1 s, so a service
would save little and hold over 150 MB.

## Security trade-off: single process

Servo runs in one process with no sandbox. This saves memory and startup time, and suits
trusted documentation, but a memory-safety bug in the engine would run with your user's
privileges. Do not use sdoc as a general browser for untrusted sites. A `multiprocess`
feature is the intended place for a hardened build later.
