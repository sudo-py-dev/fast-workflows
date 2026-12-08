//! User preferences, saved as `settings.json` beside the workspace store.

use crate::i18n::tr;
use crate::store::{Result, read_bounded};
use serde::{Deserialize, Serialize};
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// A language code such as `he`, or empty to follow the system.
    pub language: String,
    pub appearance: Appearance,
    /// Skip apps, folders, and links that are already open, without asking first.
    pub check_open_items: bool,
    /// Check for and prepare signed updates in the background.
    pub auto_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(),
            appearance: Appearance::System,
            check_open_items: true,
            auto_updates: false,
        }
    }
}

impl Settings {
    /// Uses defaults for a missing file and preserves files that cannot be read or decoded.
    pub fn load(path: &Path) -> Result<Self> {
        let result = match read_bounded(path, MAX_SETTINGS_BYTES) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::from),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => Err(error),
        };
        result
            .map_err(|error| tr!("Cannot load settings at {0}: {1}", path.display(), error).into())
    }

    /// Replaces the settings file atomically.
    pub fn save(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| tr!("The settings path has no folder."))?;
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(tr!("The data file exceeds the size limit.").into());
        }
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// Where settings live for a given store path.
pub fn path_for(store: &Path) -> PathBuf {
    store.with_file_name("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults_unknown_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        std::fs::write(&path, b"{\"appearance\":\"light\"}").unwrap();
        assert!(!Settings::load(&path).unwrap().auto_updates);
        let settings = Settings {
            language: "he".into(),
            appearance: Appearance::Dark,
            check_open_items: false,
            auto_updates: true,
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        std::fs::write(&path, b"{\"appearance\":\"sepia\"}").unwrap();
        assert!(Settings::load(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"appearance\":\"sepia\"}");
    }
}
