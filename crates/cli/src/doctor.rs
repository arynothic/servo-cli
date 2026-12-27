//! `--doctor`: check what sdoc needs and say how to fix what is missing.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::config::{self, Config};

fn line(mark: &str, name: &str, value: &str) {
    // Values come from the environment, so treat them like page text.
    println!("{mark:<5}{name:<12} {}", doc_model::SafeText::single_line(value));
}

fn font(family: &str) -> Option<String> {
    let mut command = Command::new("fc-match");
    let output = command.arg(family).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()).filter(|f| !f.is_empty())
}

fn writable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!(".doctor-{}", std::process::id()));
    std::fs::write(&file, "").and_then(|()| std::fs::remove_file(&file)).map_err(|e| e.to_string())
}

pub fn run() -> Result<(), String> {
    let mut problems = 0;
    let mut check = |name: &str, result: Result<String, String>| match result {
        Ok(value) => line("ok", name, &value),
        Err(value) => {
            problems += 1;
            line("FAIL", name, &value);
        },
    };

    let jit = if cfg!(feature = "js_jit") { "with" } else { "without" };
    check("Version", Ok(format!("sdoc {}, {jit} JavaScript JIT", env!("CARGO_PKG_VERSION"))));
    check("Renderer", engine::probe_gl().map(|gl| format!("{}, OpenGL {}", gl.renderer, gl.version)));
    let set = |name: &'static str| std::env::var_os(name).is_some_and(|v| !v.is_empty()).then_some(name);
    let displays: Vec<&str> = ["WAYLAND_DISPLAY", "DISPLAY"].into_iter().filter_map(set).collect();
    let display = if displays.is_empty() { "none".to_owned() } else { displays.join(", ") };
    line("info", "Display", &format!("{display} (not needed)"));
    if cfg!(target_os = "linux") {
        match (font("sans-serif"), font("monospace")) {
            (Some(sans), Some(mono)) => line("ok", "Fonts", &format!("{sans}; {mono}")),
            _ => line("info", "Fonts", "could not ask fc-match; pixel mode needs fonts"),
        }
    }

    for (name, value) in tui::terminal_report() {
        line("info", name, &value);
    }

    let path = Config::path().map(|p| p.display().to_string()).unwrap_or_default();
    let exists = Path::new(&path).exists();
    check("Config", Config::load().map(|_| if exists { path } else { format!("{path} (none, using defaults)") }));
    for (name, dir) in [("Cache", config::cache_dir()), ("Data", config::data_dir())] {
        let result = match dir {
            Some(dir) => match writable(&dir) {
                Ok(()) => Ok(dir.display().to_string()),
                Err(error) => Err(format!("{}: {error}", dir.display())),
            },
            None => Err("no home directory, so nothing is saved".into()),
        };
        check(name, result);
    }
    match problems {
        0 => Ok(()),
        1 => Err("1 problem found".into()),
        n => Err(format!("{n} problems found")),
    }
}
