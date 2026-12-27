//! Runs the real binary, and so real Servo, against a local server.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

struct Server {
    port: u16,
    hits: Arc<AtomicUsize>,
}

/// Serves the fixtures. `/hang` accepts and never answers.
fn serve() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let counter = counter.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut request = String::new();
                reader.read_line(&mut request).ok();
                let mut header = String::new();
                while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                    header.clear();
                }
                let path = request.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
                if path == "hang" {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    return;
                }
                counter.fetch_add(1, Ordering::SeqCst);
                let (status, body) = match std::fs::read(fixtures().join(&path)) {
                    Ok(body) => ("200 OK", body),
                    Err(_) => ("404 Not Found", b"<h1>Not found</h1>".to_vec()),
                };
                let policy = if path == "csp.html" {
                    "Content-Security-Policy: default-src 'none'; script-src 'none'\r\n"
                } else {
                    ""
                };
                let mut stream = reader.into_inner();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n{policy}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .ok();
                stream.write_all(&body).ok();
            });
        }
    });
    Server { port, hits }
}

/// A private home, so tests never touch the user's cache or config.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("sdoc-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sdoc"));
        command.args(args).env("HOME", &self.0).env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        for (name, dir) in [("XDG_CACHE_HOME", "cache"), ("XDG_CONFIG_HOME", "config"), ("XDG_DATA_HOME", "data")] {
            command.env(name, self.0.join(dir));
        }
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output) -> String {
    assert!(output.status.success(), "failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn local_file_as_text() {
    let home = Home::new("file");
    let file = fixtures().join("static.html");
    let text = stdout(&home.run(&["--dump", "--width", "60", file.to_str().unwrap()]));
    assert!(text.starts_with("# Static fixture\n\nPlain HTML with a link.\n"), "{text}");
    assert!(text.contains("│ fn main() {\n│     println!(\"two  spaces\\tand a tab\");\n│ }"), "{text}");
    assert!(!text.contains("hidden text"), "{text}");
}

#[test]
fn spa_is_read_after_it_renders() {
    let (home, server) = (Home::new("spa"), serve());
    let url = format!("localhost:{}/spa.html", server.port);
    let md = stdout(&home.run(&["--dump", "--format", "markdown", &url]));
    assert!(md.starts_with("# Page one\n\nFirst body\n"), "{md}");
    assert!(md.contains("```js\nlet x = 1;\n  let y = 2;\n```"), "{md}");
    // Without JavaScript the page never renders.
    let output = home.run(&["--dump", "--no-js", &url]);
    assert!(!output.status.success() && output.stdout.is_empty());
}

#[test]
fn strict_csp_blocks_the_page_but_not_us() {
    let (home, server) = (Home::new("csp"), serve());
    let text = stdout(&home.run(&["--dump", &format!("http://127.0.0.1:{}/csp.html", server.port)]));
    assert_eq!(text, "# CSP fixture\n\nscript-src is none\n");
}

#[test]
fn selector_and_wait_for() {
    let (home, server) = (Home::new("selector"), serve());
    let url = format!("http://127.0.0.1:{}/spa.html", server.port);
    let text = stdout(&home.run(&["--dump", "--wait-for", "#next", "--selector", "main p", &url]));
    assert_eq!(text, "First body\n");
}

#[test]
fn escape_sequences_never_reach_stdout() {
    let (home, server) = (Home::new("hostile"), serve());
    let url = format!("http://127.0.0.1:{}/hostile.html", server.port);
    for format in ["text", "markdown", "json"] {
        let text = stdout(&home.run(&["--dump", "--format", format, &url]));
        assert!(text.contains("spoofed"), "{text}");
        assert!(!text.chars().any(|c| c.is_control() && c != '\n' && c != '\t'), "{format}: {text:?}");
        assert!(!text.contains('\u{202e}'), "{format}");
    }
}

#[test]
fn offline_reuses_saved_pages_and_sends_nothing() {
    let (home, server) = (Home::new("offline"), serve());
    let url = format!("http://127.0.0.1:{}/static.html", server.port);
    let online = stdout(&home.run(&["--dump", &url]));
    let hits = server.hits.load(Ordering::SeqCst);
    assert_eq!(stdout(&home.run(&["--dump", "--offline", &url])), online);
    assert_eq!(server.hits.load(Ordering::SeqCst), hits);

    let output = home.run(&["--dump", "--offline", "--timeout", "15", "http://sdoc-test.invalid/"]);
    let error = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success() && error.contains("offline"), "{error}");
}

#[test]
fn unreachable_and_hanging_servers_give_readable_errors() {
    let (home, server) = (Home::new("errors"), serve());
    let output = home.run(&["--dump", "--timeout", "2", &format!("http://127.0.0.1:{}/hang", server.port)]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("timed out after 2 s"), "{output:?}");
    // Port 1 refuses connections.
    let output = home.run(&["--dump", "http://127.0.0.1:1/"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("sdoc: http://127.0.0.1:1/: "), "{output:?}");
}

#[test]
fn html_from_stdin_leaves_no_files_behind() {
    let home = Home::new("stdin");
    let mut child = home
        .command(&["--dump", "-"])
        .env("TMPDIR", &home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"<h1>Piped</h1><ul><li>one<li>two</ul>").unwrap();
    assert_eq!(stdout(&child.wait_with_output().unwrap()), "# Piped\n\n• one\n• two\n");
    let left = std::fs::read_dir(&home.0)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("sdoc-stdin"));
    assert!(!left);
}

#[test]
fn doctor_reports_problems_and_a_broken_config() {
    let home = std::env::temp_dir().join(format!("sdoc-doctor-{}", std::process::id()));
    std::fs::create_dir_all(home.join("config/sdoc")).unwrap();
    let doctor = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sdoc"));
        command.arg("--doctor").stdin(Stdio::null()).env_remove("TMUX");
        for (name, dir) in [("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache"), ("XDG_DATA_HOME", "data")] {
            command.env(name, home.join(dir));
        }
        command.output().unwrap()
    };
    let healthy = doctor();
    let text = String::from_utf8_lossy(&healthy.stdout).into_owned();
    assert!(healthy.status.success(), "{text}");
    assert!(text.contains("ok   Renderer"), "{text}");
    std::fs::write(home.join("config/sdoc/config.toml"), "colour = 1").unwrap();
    let broken = doctor();
    let text = String::from_utf8_lossy(&broken.stdout).into_owned();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(!broken.status.success());
    assert!(text.contains("FAIL Config") && text.contains("colour"), "{text}");
}
