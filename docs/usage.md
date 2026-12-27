# Usage

```sh
sdoc [OPTIONS] TARGET
```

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
