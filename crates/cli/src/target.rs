//! Turns what the user typed into a URL.

use std::path::{Path, PathBuf};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use url::Url;

use crate::config::Config;

/// Keep path-like characters so `crate:serde/latest/serde` works.
const ALIAS_ESCAPES: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~');

pub fn resolve(input: &str, config: &Config) -> Result<Url, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("nothing to open".into());
    }
    if input.contains("://") {
        let url = Url::parse(input).map_err(|e| format!("{input}: {e}"))?;
        return match url.scheme() {
            "http" | "https" => Ok(url),
            "file" => match url.to_file_path() {
                Ok(path) => with_fragment(resolve_path(&path)?, url.fragment()),
                Err(()) => Err(format!("{input}: not a local path")),
            },
            other => Err(format!("{other}: only http, https and file URLs are supported")),
        };
    }
    if let Some((name, rest)) = input.split_once(':')
        && let Some(template) = config.alias(name)
    {
        let url = template.replace("{}", &utf8_percent_encode(rest.trim(), ALIAS_ESCAPES).to_string());
        return Url::parse(&url).map_err(|e| format!("alias {name}: {url}: {e}"));
    }
    let expanded = expand_home(input);
    if expanded.exists() {
        return resolve_path(&expanded);
    }
    // `docs/guide.html#setup`
    if let Some((path, fragment)) = input.rsplit_once('#')
        && expand_home(path).exists()
    {
        return with_fragment(resolve_path(&expand_home(path))?, Some(fragment));
    }
    let host = input.split(['/', '?', '#']).next().unwrap_or(input);
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let looks_like_path = input.starts_with(['.', '/', '~'])
        || Path::new(input).extension().is_some_and(|e| e == "html" || e == "htm") && !input.contains('/');
    if looks_like_path {
        return Err(format!("{input}: no such file or directory"));
    }
    let local = name == "localhost"
        || name.ends_with(".localhost")
        || host.starts_with('[')
        || name.parse::<std::net::Ipv4Addr>().is_ok();
    if local {
        return Url::parse(&format!("http://{input}")).map_err(|e| format!("{input}: {e}"));
    }
    if name.contains('.') && !name.contains(char::is_whitespace) {
        return Url::parse(&format!("https://{input}")).map_err(|e| format!("{input}: {e}"));
    }
    Err(format!("{input}: not a URL, file or alias (aliases look like rs:Vec or mdn:fetch)"))
}

fn expand_home(input: &str) -> PathBuf {
    match (input.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(input),
    }
}

fn with_fragment(mut url: Url, fragment: Option<&str>) -> Result<Url, String> {
    url.set_fragment(fragment);
    Ok(url)
}

fn resolve_path(path: &Path) -> Result<Url, String> {
    let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    let file = if path.is_dir() { index_of(&path)? } else { path };
    Url::from_file_path(&file).map_err(|()| format!("{}: not a usable path", file.display()))
}

/// The page to open for a directory. `target/doc` has no index of its own, only one
/// directory per crate.
fn index_of(dir: &Path) -> Result<PathBuf, String> {
    let index = dir.join("index.html");
    if index.is_file() {
        return Ok(index);
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|entry| entry.path().join("index.html"))
        .filter(|index| index.is_file())
        .collect();
    found.sort();
    match found.as_slice() {
        [] => Err(format!("{}: no index.html here", dir.display())),
        [only] => Ok(only.clone()),
        many => {
            let list: Vec<String> =
                many.iter().take(20).filter_map(|p| Some(format!("  {}", p.parent()?.display()))).collect();
            Err(format!("{}: choose one of\n{}", dir.display(), list.join("\n")))
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(input: &str) -> String {
        resolve(input, &Config::default()).map_or_else(|e| format!("error: {e}"), String::from)
    }

    #[test]
    fn web_addresses() {
        assert_eq!(url("https://a.test/x#y"), "https://a.test/x#y");
        assert_eq!(url("docs.rs/serde"), "https://docs.rs/serde");
        assert_eq!(url("localhost:3000/guide"), "http://localhost:3000/guide");
        assert_eq!(url("127.0.0.1:8000"), "http://127.0.0.1:8000/");
        assert_eq!(url("[::1]:8000"), "http://[::1]:8000/");
        assert_eq!(url("example.com:8443/a"), "https://example.com:8443/a");
    }

    #[test]
    fn aliases() {
        assert_eq!(url("py:pathlib"), "https://docs.python.org/3/library/pathlib.html");
        assert_eq!(url("rs:Vec<T>::push"), "https://doc.rust-lang.org/std/?search=Vec%3CT%3E%3A%3Apush");
        assert_eq!(url("crate:serde/latest"), "https://docs.rs/serde/latest");
        let config: Config = toml::from_str("[aliases]\npy = 'https://my.test/{}'").unwrap();
        assert_eq!(resolve("py:x", &config).unwrap().as_str(), "https://my.test/x");
    }

    #[test]
    fn rejected() {
        for bad in [
            "",
            "javascript:alert(1)",
            "ftp://a.test",
            "chrome://x",
            "serde",
            "./missing",
            "gone.html",
            "file:///no/such",
        ] {
            assert!(url(bad).starts_with("error: "), "{bad} gave {}", url(bad));
        }
    }

    #[test]
    fn directories_use_their_index() {
        let dir = std::env::temp_dir().join(format!("sdoc-target-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("one")).unwrap();
        std::fs::write(dir.join("one/index.html"), "x").unwrap();
        let path = dir.to_str().unwrap().to_owned();
        assert!(url(&path).ends_with("/one/index.html"));
        assert!(url(&format!("{path}/one/index.html#s")).ends_with("/one/index.html#s"));
        std::fs::create_dir_all(dir.join("two")).unwrap();
        std::fs::write(dir.join("two/index.html"), "x").unwrap();
        assert!(url(&path).contains("choose one of"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
