//! History and bookmarks: one `time<TAB>url<TAB>title` line per entry.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use doc_model::SafeText;

const LIMIT: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct Store {
    path: Option<PathBuf>,
}

impl Store {
    /// Without a directory, nothing is kept.
    pub fn new(dir: Option<&Path>, name: &str) -> Self {
        Self { path: dir.map(|d| d.join(name)) }
    }

    /// Newest first, one entry per URL.
    pub fn entries(&self) -> Vec<Entry> {
        let Some(text) = self.path.as_ref().and_then(|p| fs::read_to_string(p).ok()) else { return Vec::new() };
        let mut seen = std::collections::HashSet::new();
        let parsed = text.lines().rev().filter_map(|line| {
            let mut fields = line.splitn(3, '\t').skip(1);
            let url = SafeText::single_line(fields.next()?).into_string();
            let title = SafeText::single_line(fields.next().unwrap_or("")).into_string();
            (!url.is_empty()).then_some(Entry { url, title })
        });
        parsed.filter(|e| seen.insert(e.url.clone())).collect()
    }

    pub fn add(&self, url: &str, title: &str) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let line = line(url, title);
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        // One write call, so entries from several instances do not interleave.
        options.open(path)?.write_all(line.as_bytes())?;
        if fs::metadata(path)?.len() > (LIMIT * 200) as u64 {
            let mut entries = self.entries();
            entries.truncate(LIMIT);
            self.rewrite(&entries)?;
        }
        Ok(())
    }

    pub fn remove(&self, url: &str) -> io::Result<()> {
        let entries: Vec<Entry> = self.entries().into_iter().filter(|e| e.url != url).collect();
        self.rewrite(&entries)
    }

    fn rewrite(&self, newest_first: &[Entry]) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let text: String = newest_first.iter().rev().map(|e| line(&e.url, &e.title)).collect();
        let partial = path.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&partial, text)?;
        fs::rename(partial, path)
    }
}

fn line(url: &str, title: &str) -> String {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{time}\t{}\t{}\n", SafeText::single_line(url), SafeText::single_line(title))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_and_unique() {
        let dir = std::env::temp_dir().join(format!("sdoc-store-test-{}", std::process::id()));
        let store = Store::new(Some(&dir), "history");
        for (url, title) in [("a", "one\ttab\nline"), ("b", "\x1b]0;x\x07"), ("a", "again")] {
            store.add(url, title).unwrap();
        }
        let entries = store.entries();
        assert_eq!(entries.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(entries[0].title, "again");
        assert!(!entries[1].title.contains('\x1b'));
        store.remove("a").unwrap();
        assert_eq!(store.entries().len(), 1);
        fs::remove_dir_all(&dir).unwrap();
        assert!(Store::new(None, "x").entries().is_empty());
    }
}
