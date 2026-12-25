//! Privacy-conscious recent connection history for the Home page.
//!
//! Entries intentionally contain only a display label and a Unix timestamp. In
//! particular, this type has no place to put a password, key path, or auth data.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const LIMIT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentConnection {
    pub label: String,
    pub connected_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
struct RecentFile {
    #[serde(default)]
    connection: Vec<RecentConnection>,
}

#[derive(Debug, Clone)]
pub struct RecentConnectionStore {
    path: PathBuf,
}

impl RecentConnectionStore {
    pub fn new(settings_path: impl AsRef<Path>) -> Self {
        let mut name = settings_path.as_ref().as_os_str().to_os_string();
        name.push(".recent.toml");
        Self {
            path: PathBuf::from(name),
        }
    }

    pub fn load(&self) -> Result<Vec<RecentConnection>, std::io::Error> {
        let content = match std::fs::read_to_string(&self.path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut file: RecentFile = toml::from_str(&content)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        file.connection.truncate(LIMIT);
        Ok(file.connection)
    }

    pub fn record(&self, label: &str, connected_at: i64) -> Result<(), std::io::Error> {
        let label = label.trim();
        if label.is_empty() {
            return Ok(());
        }
        let mut entries = self.load()?;
        entries.retain(|entry| entry.label != label);
        entries.insert(
            0,
            RecentConnection {
                label: label.to_owned(),
                connected_at,
            },
        );
        entries.truncate(LIMIT);
        self.write(&entries)
    }

    pub fn clear(&self) -> Result<(), std::io::Error> {
        self.write(&[])
    }

    fn write(&self, entries: &[RecentConnection]) -> Result<(), std::io::Error> {
        let content = toml::to_string(&RecentFile {
            connection: entries.to_vec(),
        })
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        emuterra_fsutil::write_atomic_detailed(&self.path, content.as_bytes())
            .map_err(std::io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "emuterra-recent-{}-{unique}.toml",
            std::process::id()
        ))
    }

    #[test]
    fn stores_only_labels_and_times_and_keeps_ten() {
        let settings = path();
        let store = RecentConnectionStore::new(&settings);
        for n in 0..12 {
            store.record(&format!("host-{n}"), n).unwrap();
        }
        let entries = store.load().unwrap();
        assert_eq!(entries.len(), LIMIT);
        assert_eq!(entries[0].label, "host-11");
        let raw = std::fs::read_to_string(&store.path).unwrap();
        assert!(raw.contains("host-11"));
        assert!(!raw.to_lowercase().contains("password"));
        assert!(!raw.to_lowercase().contains("secret"));
        assert!(!raw.contains("private-key"));
        let _ = std::fs::remove_file(&store.path);
        let _ = std::fs::remove_file(settings);
    }

    #[test]
    fn records_move_to_front_and_clear_removes_entries() {
        let settings = path();
        let store = RecentConnectionStore::new(&settings);
        store.record("alpha", 1).unwrap();
        store.record("beta", 2).unwrap();
        store.record("alpha", 3).unwrap();
        assert_eq!(store.load().unwrap()[0].label, "alpha");
        store.clear().unwrap();
        assert!(store.load().unwrap().is_empty());
        let _ = std::fs::remove_file(&store.path);
        let _ = std::fs::remove_file(settings);
    }
}
