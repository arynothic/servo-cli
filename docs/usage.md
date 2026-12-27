# Usage

```sh
sdoc [OPTIONS] [TARGET]
```

On a terminal this opens the reader. When output is piped, or `TERM=dumb`, it prints the
page instead.

## Targets

| You type | It opens |
| --- | --- |
| `https://…`, `docs.rs/serde` | That page. Bare hosts use https. |
| `localhost:3000`, `127.0.0.1:8000` | A dev server, over http |
| `./page.html`, `target/doc/` | A local file, or a directory's `index.html` |
| `rs:Vec`, `mdn:fetch`, `py:pathlib` | An alias |
| `-` | HTML from standard input |

Built-in aliases: `rs`, `crate`, `mdn`, `py`, `go`, `node`, `npm`, `man`. Add your own in
`~/.config/sdoc/config.toml`; `{}` is what follows the colon:

```toml
[aliases]
api = "http://localhost:4000/docs/{}"
```

## Reading

Press `?` (or `F1`) for every key. Two presets are built in:

| | `vim` (default) | `standard` |
| --- | --- | --- |
| Scroll | `j` `k`, `Ctrl-d` `Ctrl-u`, `gg` `G` | Arrows, `Shift-Down` `Shift-Up`, `Home` `End` |
| Next, previous heading | `]` `[` | `Alt-Down` `Alt-Up` |
| Pick a link by letter | `f`, or `F` for a new tab | `Ctrl-g`, or `Ctrl-n` for a new tab |
| Back, forward | `H` `L` | `Alt-Left` `Alt-Right` |
| Find in page | `/` then `n` `N` | `Ctrl-f` |
| Command line | `:` | `Ctrl-p` |
| Quit | `q` | `Ctrl-q` |

Arrows, Page Up and Down, Space, Tab, Enter and the mouse work in both. Choose with
`--keys standard`, with `keymap` in the config file, or while reading with `:keys standard`.

**Contents** lists the page's headings and the site's navigation; type to filter.
**Copy code** copies the block in view exactly as written, or asks which one.
**Search this site** uses the site's own search box and lists the results.

| Command | Effect |
| --- | --- |
| `:open ADDRESS`, `:tabnew ADDRESS` | Open an address or alias |
| `:keys vim`, `:keys standard` | Switch presets |
| `:dump md`, `:dump text`, `:dump json` | Save the page in the current directory. Never replaces a file. |
| `:offline` | Show saved pages only, or go back online |
| `:cache clear` | Delete saved pages |
| `:quit` | Quit |

Any action name also works as a command, such as `:toggle-raw`.

To select text with the terminal, turn the mouse off with `m` (vim), `F2` (standard) or `:toggle-mouse`.
`--no-color` or `NO_COLOR=1` uses bold and underline only.

## Pictures and pixel mode

| Mode | Shows |
| --- | --- |
| `reader` | Text only. Pictures are not downloaded. |
| `hybrid` | The same text, with pictures and diagrams in place |
| `pixel` | The page as the site draws it |

`hybrid` is the default where the terminal shows real pictures: Kitty, Ghostty, iTerm2, and
any terminal with Sixel. Elsewhere the default is `reader`. Choose with `--mode`, `mode` in
the config file, or `:mode`.

Press `p` (vim) or `F8` (standard) to switch pixel mode on and off. It opens at the section
you were reading. The mouse works on the page, and scrolling keys scroll it. To type into
the page press `i` or `F7`; Esc stops. Keys that work on text, such as find, return to text.

`--images kitty|sixel|iterm2|halfblocks|off` overrides detection. `halfblocks` works in any
color terminal but is coarse.

In tmux, Sixel terminals need tmux 3.4 or newer built with Sixel. Kitty and Ghostty need
`set -g allow-passthrough on`.

## Colors

sdoc asks the terminal for its background color and picks readable colors. Sites that have
a dark design use it when the terminal is dark. Set `--theme dark` or `--theme light` if
the terminal does not answer.

## If something does not work

`sdoc --doctor` checks the renderer, terminal, picture support, clipboard, fonts, config
and directories, and says how to fix what it can. It exits with an error if something
sdoc needs is missing.

## Configuration

`~/.config/sdoc/config.toml`, all optional:

```toml
keymap = "standard"
max_width = 90        # longest line of text; default 100
mouse = false
mode = "hybrid"       # or "reader", "pixel"
images = "auto"       # as for --images
theme = "auto"        # or "dark", "light"
ascii = true

[keys]                # changes to the preset
"ctrl-j" = "next-heading"
"gb" = "bookmarks"
```

Key names: `a`, `G`, `ctrl-d`, `alt-left`, `f5`, `space`, `pageup`, or a sequence like `gb`.

## Printing a page

`--dump` prints the page and exits.

| Option | Meaning |
| --- | --- |
| `--format text\|markdown\|json` | Output format. Default: `text`. |
| `--selector CSS` | Print only matching elements |
| `--wait-for idle\|load\|CSS` | When the page is ready. `idle` waits until it stops changing. |
| `--timeout SECS` | Give up and exit with an error. Default: 30. |
| `--width COLUMNS` | Text width. Default: the terminal's, or 80 when piped. |
| `--raw` | Keep navigation, footers and other page furniture |
| `--no-js` | Do not run the page's scripts |
| `--ascii` | ASCII borders and markers |
| `--offline` | Use saved pages and make no network requests |

```sh
sdoc --dump --format markdown docs.rs/serde > serde.md
sdoc --dump --selector '#method.push' https://doc.rust-lang.org/std/vec/struct.Vec.html
curl -s https://example.com | sdoc --dump -
```

Pages you have read are saved in `~/.cache/sdoc/pages` (the newest 2000), so `--offline`
can show them again. A selector or `--raw` always needs the live page.

Set `SDOC_LOG=debug` to log to standard error.
