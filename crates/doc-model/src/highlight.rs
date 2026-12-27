//! A small language-family lexer for code blocks.
//!
//! Documentation snippets only need comments, strings, numbers and keywords told apart.
//! This does that without a grammar engine, which would add megabytes to the binary.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Plain,
    Comment,
    Str,
    Number,
    Keyword,
    Type,
}

struct Family {
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    quotes: &'static [char],
    keywords: &'static str,
}

const C_LIKE: &str = "as async await break case catch class const continue crate default defer delete do else enum \
export extends extern false finally fn for from func function go if impl implements import in instanceof interface \
let loop match mod move mut namespace new nil null of package private protected pub public range ref return select self \
static struct super switch this throw trait true try type typeof undefined unsafe use using var virtual void where while yield";
const SCRIPT: &str = "and as assert async await begin break case class continue def del do done echo elif else end esac \
except exit export false fi finally for from function global if import in is lambda local module nil none None not or \
pass raise require return self source sudo then true True False try unless until while with yield";
const SQL: &str = "add all alter and as asc begin by case commit create delete desc distinct drop else end exists false \
foreign from group having in index inner insert into is join key left limit not null on or order outer primary \
references returning right select set table then true union unique update values view when where with";

fn family(lang: &str) -> Option<Family> {
    let lang = lang.to_ascii_lowercase();
    Some(match lang.as_str() {
        "" | "text" | "plain" | "plaintext" | "txt" | "console" | "output" | "diff" | "none" => return None,
        "html" | "xml" | "svg" | "vue" | "svelte" | "markup" => {
            Family { line_comments: &[], block_comment: Some(("<!--", "-->")), quotes: &['"'], keywords: "" }
        },
        "json" | "jsonc" | "json5" => {
            Family { line_comments: &["//"], block_comment: None, quotes: &['"'], keywords: "true false null" }
        },
        "css" | "scss" | "less" => {
            Family { line_comments: &[], block_comment: Some(("/*", "*/")), quotes: &['"', '\''], keywords: "" }
        },
        "sql" | "postgresql" | "mysql" | "sqlite" => {
            Family { line_comments: &["--"], block_comment: Some(("/*", "*/")), quotes: &['\''], keywords: SQL }
        },
        "lua" | "haskell" | "hs" | "elm" => {
            Family { line_comments: &["--"], block_comment: None, quotes: &['"'], keywords: SCRIPT }
        },
        "python" | "py" | "python3" | "pycon" | "ruby" | "rb" | "sh" | "bash" | "zsh" | "shell" | "fish" | "toml"
        | "yaml" | "yml" | "ini" | "make" | "makefile" | "dockerfile" | "docker" | "perl" | "r" | "elixir" | "nix"
        | "powershell" | "ps1" => {
            Family { line_comments: &["#"], block_comment: None, quotes: &['"', '\''], keywords: SCRIPT }
        },
        // `'` is a lifetime in Rust far more often than it opens a literal.
        "rust" | "rs" => {
            Family { line_comments: &["//"], block_comment: Some(("/*", "*/")), quotes: &['"'], keywords: C_LIKE }
        },
        _ => Family {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\'', '`'],
            keywords: C_LIKE,
        },
    })
}

/// Split `text` into consecutive tokens. Concatenating the slices gives `text` back.
pub fn highlight<'a>(lang: &str, text: &'a str) -> Vec<(Token, &'a str)> {
    let Some(family) = family(lang) else {
        return vec![(Token::Plain, text)];
    };
    let ignore_case = family.keywords == SQL;
    let mut out: Vec<(Token, &str)> = Vec::new();
    let mut plain_from = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let c = rest.chars().next().expect("at is a char boundary inside text");
        let before = text[..at].chars().next_back();
        let found = if let Some((open, close)) = family.block_comment.filter(|(open, _)| rest.starts_with(open)) {
            let len = rest[open.len()..].find(close).map_or(rest.len(), |i| open.len() + i + close.len());
            Some((Token::Comment, len))
        } else if family.line_comments.iter().any(|m| rest.starts_with(m))
            && before.is_none_or(|b| b.is_whitespace() || b.is_ascii_punctuation() && b != ':' && b != '$')
        {
            Some((Token::Comment, rest.find('\n').unwrap_or(rest.len())))
        } else if family.quotes.contains(&c) {
            Some((Token::Str, string_len(rest, c)))
        } else if c.is_alphanumeric() || c == '_' {
            let len = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            let word = &rest[..len];
            let keyword =
                family.keywords.split_whitespace().any(|k| k == word || ignore_case && k.eq_ignore_ascii_case(word));
            let token = if c.is_ascii_digit() {
                Token::Number
            } else if keyword {
                Token::Keyword
            } else if c.is_uppercase() && word.chars().any(char::is_lowercase) {
                Token::Type
            } else {
                Token::Plain
            };
            if token == Token::Plain {
                at += len;
                continue;
            }
            Some((token, len))
        } else {
            None
        };
        match found {
            Some((token, len)) => {
                if plain_from < at {
                    out.push((Token::Plain, &text[plain_from..at]));
                }
                out.push((token, &rest[..len]));
                at += len;
                plain_from = at;
            },
            None => at += c.len_utf8(),
        }
    }
    if plain_from < text.len() {
        out.push((Token::Plain, &text[plain_from..]));
    }
    out
}

/// Length of the string literal opening `rest`. An unterminated one ends at the line end,
/// so a stray apostrophe cannot color the rest of the block.
fn string_len(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            '\n' if quote != '`' => return i,
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if c == quote => return i + c.len_utf8(),
            _ => {},
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_always_reassemble_the_source() {
        let source = "fn main() { // héllo\n  let s = \"a\\\"b\"; /* unterminated 日本";
        for lang in ["rust", "js", "python", "sql", "html", "json", "", "unknown"] {
            let joined: String = highlight(lang, source).iter().map(|(_, s)| *s).collect();
            assert_eq!(joined, source, "{lang}");
        }
    }

    #[test]
    fn rust_basics() {
        let tokens = highlight("rust", "let x: Vec<&'a str> = 42; // done");
        assert!(tokens.contains(&(Token::Keyword, "let")));
        assert!(tokens.contains(&(Token::Type, "Vec")));
        assert!(tokens.contains(&(Token::Number, "42")));
        assert!(tokens.contains(&(Token::Comment, "// done")));
    }

    #[test]
    fn urls_and_shell_variables_are_not_comments() {
        assert!(highlight("js", "fetch(https://a.b)").iter().all(|(t, _)| *t != Token::Comment));
        assert!(highlight("sh", "echo $#").iter().all(|(t, _)| *t != Token::Comment));
    }

    #[test]
    fn stray_quote_stops_at_line_end() {
        let tokens = highlight("sh", "echo don't\nif true");
        assert!(tokens.contains(&(Token::Keyword, "if")));
    }
}
