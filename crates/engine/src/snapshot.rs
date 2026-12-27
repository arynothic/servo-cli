//! Saved documents, so pages read once can be read again offline.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use doc_model::Document;
use url::Url;

/// Oldest snapshots are removed beyond this many.
const LIMIT: usize = 2000;

#[derive(Clone, Debug)]
pub struct Snapshots {
    dir: PathBuf,
}

impl Snapshots {
    pub fn new(cache_dir: &std::path::Path) -> Self {
        Self { dir: cache_dir.join("pages") }
    }

    fn path(&self, url: &Url) -> PathBuf {
        let mut url = url.clone();
        url.set_fragment(None);
        // `DefaultHasher::new` uses fixed keys. A collision or a new hash in a future Rust
        // only costs a cache miss, because `load` checks the URL.
        let mut hasher = DefaultHasher::new();
        url.as_str().hash(&mut hasher);
        self.dir.join(format!("{:016x}.json", hasher.finish()))
    }

    pub fn save(&self, url: &Url, document: &Document) -> io::Result<()> {
        if !matches!(url.scheme(), "http" | "https") || !document.error.is_empty() || document.blocks.is_empty() {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let mut key = url.clone();
        key.set_fragment(None);
        let path = self.path(url);
        // Write then rename, so a second instance never sees half a file.
        let partial = path.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&partial, serde_json::to_vec(&(key.as_str(), document))?)?;
        fs::rename(&partial, &path)?;
        self.prune()
    }

    pub fn load(&self, url: &Url) -> Option<Document> {
        let bytes = fs::read(self.path(url)).ok()?;
        let (saved, document): (String, Document) = serde_json::from_slice(&bytes).ok()?;
        let mut key = url.clone();
        key.set_fragment(None);
        (saved == key.as_str()).then_some(document)
    }

    fn prune(&self) -> io::Result<()> {
        let mut files: Vec<(SystemTime, PathBuf)> = fs::read_dir(&self.dir)?
            .flatten()
            .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
            .collect();
        if files.len() > LIMIT {
            files.sort();
            for (_, path) in &files[..files.len() - LIMIT] {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }

    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_ignores_the_fragment_and_skips_errors() {
        let dir = std::env::temp_dir().join(format!("sdoc-snapshot-test-{}", std::process::id()));
        let store = Snapshots::new(&dir);
        let url = Url::parse("https://a.test/x?q=1#one").unwrap();
        let mut doc = Document::from_json(r#"{"title":"T","blocks":[{"type":"rule"}]}"#).unwrap();
        store.save(&url, &doc).unwrap();
        assert_eq!(store.load(&Url::parse("https://a.test/x?q=1#two").unwrap()).unwrap().title, doc.title);
        assert!(store.load(&Url::parse("https://a.test/x?q=2").unwrap()).is_none());

        let failed = Url::parse("https://a.test/down").unwrap();
        doc.error = "refused".into();
        store.save(&failed, &doc).unwrap();
        assert!(store.load(&failed).is_none());
        store.clear().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
