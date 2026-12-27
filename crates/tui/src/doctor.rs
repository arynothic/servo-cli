//! The terminal's part of `--doctor`.

use std::io::IsTerminal;

use crate::clipboard::Multiplexer;
use crate::probe;

/// What the reader will find, as name and value. Asks the terminal if there is one.
pub fn terminal_report() -> Vec<(&'static str, String)> {
    let var = |name| std::env::var(name).unwrap_or_default();
    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let raw = interactive && crossterm::terminal::enable_raw_mode().is_ok();
    let probe::Terminal { graphics, facts } = probe::detect(raw);
    if raw {
        let _ = crossterm::terminal::disable_raw_mode();
    }

    let mut report = Vec::new();
    let or = |text: &str, other: &str| if text.is_empty() { other.to_owned() } else { text.to_owned() };
    let name = facts.name.split(' ').next().unwrap_or_default();
    report.push(("Terminal", format!("{} (TERM={})", or(name, "did not say"), or(&var("TERM"), "unset"))));
    if !interactive {
        report.push(("Note", "not a terminal, so sdoc would print the page".into()));
    }
    if let Ok((columns, rows)) = crossterm::terminal::size() {
        let cell = facts.cell.map_or("unknown".into(), |(w, h)| format!("{w}x{h} pixels"));
        report.push(("Size", format!("{columns}x{rows}, cell {cell}")));
    }
    let colors = if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        "off (NO_COLOR)"
    } else if graphics.truecolor {
        "truecolor"
    } else if var("TERM").contains("256") {
        "256"
    } else {
        "16"
    };
    let background = match facts.light {
        Some(true) => "light background",
        Some(false) => "dark background",
        None => "background unknown, assuming dark (see --theme)",
    };
    report.push(("Colors", format!("{colors}, {background}")));
    let pictures = match graphics.protocol {
        Some(protocol) => protocol.name().to_owned(),
        None if facts.tmux && (facts.term.contains("kitty") || facts.term.contains("ghostty")) => {
            "none: run `tmux set -g allow-passthrough on`".into()
        },
        None => "none found; --images halfblocks works in color terminals".into(),
    };
    report.push(("Pictures", pictures));
    let multiplexer = match graphics.multiplexer {
        Multiplexer::Tmux => "tmux",
        Multiplexer::Screen => "screen",
        Multiplexer::None if std::env::var_os("ZELLIJ").is_some() => "zellij",
        Multiplexer::None => "none",
    };
    report.push(("Multiplexer", multiplexer.into()));
    let setting = facts.tmux.then(|| probe::tmux(&["show-options", "-sv", "set-clipboard"])).flatten();
    let clipboard = match setting.as_deref() {
        Some("off") if !facts.passthrough => "blocked by tmux: run `tmux set -s set-clipboard on`",
        _ => "OSC 52 (terminals do not confirm support)",
    };
    report.push(("Copying", clipboard.into()));
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().map(var).find(|v| !v.is_empty()).unwrap_or_default();
    let unicode = locale.to_ascii_lowercase().replace('-', "").contains("utf8");
    let advice = if unicode { "" } else { "; if boxes look wrong, use --ascii" };
    report.push(("Locale", or(&locale, "unset") + advice));
    report
}
