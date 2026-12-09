//! Remembered key and recipient file locations. Only paths are stored,
//! never keys, passphrases or document content.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Private key files the user added.
    #[serde(default)]
    pub key_files: Vec<String>,
    /// Recipients files (public keys) the user added.
    #[serde(default)]
    pub recipient_files: Vec<String>,
}

pub fn path_in(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

/// Load settings; a missing or unreadable file gives the defaults.
pub fn load(config_dir: &Path) -> Settings {
    std::fs::read(path_in(config_dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(config_dir: &Path, settings: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let mut clean = settings.clone();
    for list in [&mut clean.key_files, &mut clean.recipient_files] {
        let mut seen = std::collections::HashSet::new();
        list.retain(|p| !p.trim().is_empty() && seen.insert(p.clone()));
    }
    let json = serde_json::to_vec_pretty(&clean).map_err(std::io::Error::other)?;
    let tmp = config_dir.join("settings.json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path_in(config_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_dedupes() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), Settings::default());
        let s = Settings {
            key_files: vec!["/a".into(), "/a".into(), " ".into(), "/b".into()],
            recipient_files: vec!["/team.txt".into()],
        };
        save(dir.path(), &s).unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.key_files, vec!["/a", "/b"]);
        assert_eq!(loaded.recipient_files, vec!["/team.txt"]);
        std::fs::write(path_in(dir.path()), b"not json").unwrap();
        assert_eq!(load(dir.path()), Settings::default());
    }
}
