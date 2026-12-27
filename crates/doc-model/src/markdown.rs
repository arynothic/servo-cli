//! GitHub-flavoured Markdown output.

use crate::model::*;

pub fn render(document: &Document) -> String {
    let mut out = String::new();
    blocks(&document.blocks, "", &mut out);
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

/// Append `text`, starting each line after the first with `indent`.
fn push_lines(text: &str, indent: &str, out: &mut String) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
            // No trailing whitespace on blank lines.
            out.push_str(if line.is_empty() { indent.trim_end() } else { indent });
        }
        out.push_str(line);
    }
}

fn separate(indent: &str, out: &mut String) {
    out.push('\n');
    out.push_str(indent.trim_end());
    out.push('\n');
    out.push_str(indent);
}

fn blocks(list: &[Block], indent: &str, out: &mut String) {
    for (i, block) in list.iter().enumerate() {
        if i > 0 {
            separate(indent, out);
        }
        self::block(block, indent, out);
    }
}

fn block(block: &Block, indent: &str, out: &mut String) {
    match block {
        Block::Heading { level, content, .. } => {
            out.push_str(&"#".repeat((*level).clamp(1, 6).into()));
            out.push(' ');
            out.push_str(&inlines(content, false).replace('\n', " "));
        },
        Block::Paragraph { content } => push_lines(&escape_line_starts(&inlines(content, false)), indent, out),
        Block::Quote { blocks } => quote(blocks, indent, out),
        Block::Callout { kind, title, blocks } => {
            let label = if title.trim().is_empty() { kind.to_uppercase() } else { title.to_string() };
            let mut all = Vec::with_capacity(blocks.len() + 1);
            if !label.is_empty() {
                let emphasis = Emphasis { bold: true, ..Default::default() };
                all.push(Block::Paragraph { content: vec![Inline::Text { text: label.as_str().into(), emphasis }] });
            }
            all.extend(blocks.iter().cloned());
            quote(&all, indent, out);
        },
        Block::List { ordered, start, items } => {
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                    out.push_str(indent);
                }
                let mut marker =
                    if *ordered { format!("{}. ", start.saturating_add(i as i64)) } else { "- ".to_owned() };
                let inner = format!("{indent}{}", " ".repeat(marker.len()));
                if let Some(checked) = item.checked {
                    marker.push_str(if checked { "[x] " } else { "[ ] " });
                }
                out.push_str(&marker);
                for (j, child) in item.blocks.iter().enumerate() {
                    if j > 0 && matches!(child, Block::List { .. }) {
                        out.push('\n');
                        out.push_str(&inner);
                    } else if j > 0 {
                        separate(&inner, out);
                    }
                    self::block(child, &inner, out);
                }
            }
        },
        Block::Definitions { items } => {
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    separate(indent, out);
                }
                out.push_str(&format!("**{}**", inlines(&item.term, false).replace('\n', " ")));
                if !item.blocks.is_empty() {
                    separate(indent, out);
                    blocks(&item.blocks, indent, out);
                }
            }
        },
        Block::Details { summary, blocks, .. } => {
            out.push_str(&format!("**{}**", inlines(summary, false).replace('\n', " ")));
            if !blocks.is_empty() {
                separate(indent, out);
                self::blocks(blocks, indent, out);
            }
        },
        Block::Table { header, rows } => table(header, rows, indent, out),
        Block::Code { lang, text } => {
            let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
            let info: String = lang.chars().filter(|c| !c.is_whitespace() && *c != '`').collect();
            push_lines(&format!("{fence}{info}\n{}\n{fence}", text.strip_suffix('\n').unwrap_or(text)), indent, out);
        },
        Block::Rule => out.push_str("---"),
        Block::Image(image) => out.push_str(&inlines(&[Inline::Image(image.clone())], false)),
        Block::Control(control) => out.push_str(&inlines(&[Inline::Control(control.clone())], false)),
    }
}

fn quote(list: &[Block], indent: &str, out: &mut String) {
    out.push_str("> ");
    blocks(list, &format!("{indent}> "), out);
}

fn table(header: &[Cell], rows: &[Vec<Cell>], indent: &str, out: &mut String) {
    let columns = rows.iter().map(Vec::len).chain([header.len()]).max().unwrap_or(0);
    let row = |cells: &[Cell]| {
        let mut line = String::from("|");
        for i in 0..columns {
            let text = cells.get(i).map(|c| inlines(&c.content, true)).unwrap_or_default();
            line.push_str(&format!(" {text} |"));
        }
        line
    };
    let aligned = if header.is_empty() { rows.first().map_or(&[][..], Vec::as_slice) } else { header };
    let mut rule = String::from("|");
    for i in 0..columns {
        rule.push_str(match aligned.get(i).map_or(Align::Left, |c| c.align) {
            Align::Left => " --- |",
            Align::Center => " :-: |",
            Align::Right => " --: |",
        });
    }
    let lines: Vec<String> = [row(header), rule].into_iter().chain(rows.iter().map(|r| row(r))).collect();
    push_lines(&lines.join("\n"), indent, out);
}

fn longest_run(text: &str, wanted: char) -> usize {
    text.split(|c| c != wanted).map(str::len).max().unwrap_or(0)
}

fn escape(text: &str, in_table: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut previous = ' ';
    while let Some(c) = chars.next() {
        let inside_word = previous.is_alphanumeric() && chars.peek().is_some_and(|n| n.is_alphanumeric());
        let special = match c {
            '\\' | '`' | '*' | '[' | ']' | '<' => true,
            '_' => !inside_word,
            '|' => in_table,
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(if c == '\n' { ' ' } else { c });
        previous = c;
    }
    out
}

/// Keep prose that merely starts like a heading, list or quote from becoming one.
fn escape_line_starts(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 && line[digits..].starts_with(". ") {
                format!("{}\\{}", &line[..digits], &line[digits..])
            } else if ["# ", "## ", "### ", "- ", "+ ", "> ", "---", "~~~"].iter().any(|p| line.starts_with(p)) {
                format!("\\{line}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn code_span(text: &str, in_table: bool) -> String {
    let text = text.replace('\n', " ");
    let text = if in_table { text.replace('|', "\\|") } else { text };
    let run = longest_run(&text, '`');
    if run == 0 {
        return format!("`{text}`");
    }
    let ticks = "`".repeat(run + 1);
    format!("{ticks} {text} {ticks}")
}

/// A URL that cannot end the link early.
fn destination(url: &str) -> String {
    url.chars()
        .map(|c| match c {
            '(' => "%28".to_owned(),
            ')' => "%29".to_owned(),
            '<' => "%3C".to_owned(),
            '>' => "%3E".to_owned(),
            c if c.is_whitespace() => "%20".to_owned(),
            c => c.to_string(),
        })
        .collect()
}

fn inlines(content: &[Inline], in_table: bool) -> String {
    let mut out = String::new();
    for inline in content {
        match inline {
            Inline::Text { text, emphasis } => {
                let escaped = escape(text, in_table);
                let body = escaped.trim();
                if body.is_empty() || *emphasis == Emphasis::default() {
                    out.push_str(&escaped);
                    continue;
                }
                // Markers must touch the word, so move outer spaces outside them.
                let lead = &escaped[..escaped.len() - escaped.trim_start().len()];
                let trail = &escaped[escaped.trim_end().len()..];
                let mut marks = String::new();
                for (on, mark) in [(emphasis.bold, "**"), (emphasis.italic, "*"), (emphasis.strike, "~~")] {
                    if on {
                        marks.push_str(mark);
                    }
                }
                let close: String = marks.chars().rev().collect();
                out.push_str(&format!("{lead}{marks}{body}{close}{trail}"));
            },
            Inline::Code { text } | Inline::Key { text } => out.push_str(&code_span(text, in_table)),
            Inline::Link { href, content, .. } => {
                let label = inlines(content, in_table).replace('\n', " ");
                if href.is_empty() {
                    out.push_str(&label);
                } else if !label.trim().is_empty() {
                    out.push_str(&format!("[{}]({})", label.trim(), destination(href)));
                }
            },
            Inline::Image(image) => {
                let alt = escape(&image.alt, in_table);
                if image.src.is_empty() || image.src.starts_with("data:") {
                    out.push_str(&if alt.is_empty() {
                        "\\[image\\]".to_owned()
                    } else {
                        format!("\\[image: {alt}\\]")
                    });
                } else {
                    out.push_str(&format!("![{alt}]({})", destination(&image.src)));
                }
            },
            // Controls do nothing in a dump.
            Inline::Control(_) => {},
            Inline::Break => out.push_str(if in_table { "<br>" } else { "\\\n" }),
        }
    }
    out
}
