//! In-page search over laid-out rows. Matches may continue onto the next row.

use doc_model::Line;

/// Part of a match on one row, as byte offsets into the row's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

pub type Match = Vec<Segment>;

/// Case-insensitive unless the query has an uppercase letter.
pub fn find(lines: &[Line], query: &str) -> Vec<Match> {
    let sensitive = query.chars().any(char::is_uppercase);
    let fold = |c: char| if sensitive { c } else { c.to_lowercase().next().unwrap_or(c) };
    let needle: Vec<char> = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(fold).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    // All text with whitespace runs and row ends as single spaces, and where each came from.
    let mut hay: Vec<char> = Vec::new();
    let mut from: Vec<(usize, usize, usize)> = Vec::new();
    for (line, row) in lines.iter().enumerate() {
        if hay.last().is_some_and(|c| *c != ' ') {
            hay.push(' ');
            from.push((line, 0, 0));
        }
        for (at, c) in row.text().char_indices() {
            if c.is_whitespace() {
                if hay.last().is_none_or(|last| *last == ' ') {
                    continue;
                }
                hay.push(' ');
            } else {
                hay.push(fold(c));
            }
            from.push((line, at, at + c.len_utf8()));
        }
    }
    let mut matches = Vec::new();
    let mut at = 0;
    while at + needle.len() <= hay.len() {
        if hay[at..at + needle.len()] != needle[..] {
            at += 1;
            continue;
        }
        let mut found: Match = Vec::new();
        for &(line, start, end) in &from[at..at + needle.len()] {
            match found.last_mut() {
                Some(last) if last.line == line => last.end = last.end.max(end),
                _ if end > start => found.push(Segment { line, start, end }),
                _ => {},
            }
        }
        matches.push(found);
        at += needle.len();
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc_model::Span;

    fn lines(rows: &[&str]) -> Vec<Line> {
        rows.iter().map(|r| Line { spans: vec![Span { text: (*r).into(), ..Default::default() }] }).collect()
    }

    #[test]
    fn case_follows_the_query() {
        let rows = lines(&["Vec and vec", "a VEC"]);
        assert_eq!(find(&rows, "vec").len(), 3);
        assert_eq!(find(&rows, "Vec").len(), 1);
        assert!(find(&rows, "  ").is_empty());
    }

    #[test]
    fn matches_continue_across_rows() {
        let found = find(&lines(&["the quick brown", "", "  fox jumps"]), "brown fox");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0][0], Segment { line: 0, start: 10, end: 15 });
        assert_eq!(found[0][1], Segment { line: 2, start: 2, end: 5 });
    }

    #[test]
    fn offsets_are_bytes_in_the_original_row() {
        let found = find(&lines(&["né 日本語 x"]), "本語");
        assert_eq!(&"né 日本語 x"[found[0][0].start..found[0][0].end], "本語");
    }
}
