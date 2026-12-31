//! Persistence in `%APPDATA%\BterNet\`.
//!
//! The design's persistence list is small and flat — theme, language, selected
//! config, saved DNS profiles, method options, ports and toggles — so this is
//! separate JSON files rather than a database. Separate files because a corrupt
//! settings write should not take the user's configs with it.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::Result;

/// `%APPDATA%\BterNet\`
pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::temp_dir()
        });
    base.join("BterNet")
}

/// Where generated core configs go while a chain is running.
pub fn run_dir() -> PathBuf {
    data_dir().join("run")
}

pub fn ensure_dirs() -> Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::create_dir_all(run_dir())?;
    Ok(())
}

/// Read a JSON file, or return the default when it does not exist.
///
/// A *corrupt* file is different from a missing one: it is reported, because
/// silently resetting someone's config list to empty is worse than an error.
pub fn load<T: DeserializeOwned + Default>(name: &str) -> Result<T> {
    let path = data_dir().join(name);
    if !path.is_file() {
        return Ok(T::default());
    }
    let body = std::fs::read_to_string(&path)?;
    if body.trim().is_empty() {
        return Ok(T::default());
    }
    Ok(serde_json::from_str(&body)?)
}

/// Write a JSON file atomically.
///
/// Write-then-rename, so a crash mid-write leaves the previous file intact
/// rather than a truncated one. Losing a config list to a power cut would be a
/// bad way to learn this lesson.
pub fn save<T: Serialize>(name: &str, value: &T) -> Result<()> {
    ensure_dirs()?;
    let path = data_dir().join(name);
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));

    std::fs::write(&tmp, serde_json::to_string_pretty(value)?)?;
    if let Err(error) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(tmp);
        return Err(error.into());
    }
    Ok(())
}

/// Delete stale generated configs from a previous run.
///
/// These contain credentials — UUIDs, passwords, private keys — so leaving them
/// on disk after the app closes is a real exposure, not just clutter.
pub fn clean_run_dir() {
    let dir = run_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
}

/// File names, in one place so a typo cannot split a store in two.
pub mod files {
    pub const SETTINGS: &str = "settings.json";
    pub const CONFIGS: &str = "configs.json";
    pub const DNS_PROFILES: &str = "dns-profiles.json";
    pub const METHODS: &str = "methods.json";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_is_under_appdata_when_set() {
        if std::env::var("APPDATA").is_ok() {
            assert!(data_dir().ends_with("BterNet"));
        }
    }

    #[test]
    fn a_missing_file_yields_the_default() {
        #[derive(Default, serde::Deserialize, serde::Serialize, PartialEq, Debug)]
        struct T {
            v: u32,
        }
        let got: T = load("definitely-not-a-real-file-9f2a.json").unwrap();
        assert_eq!(got, T::default());
    }

    #[test]
    fn round_trips() {
        #[derive(Default, serde::Deserialize, serde::Serialize, PartialEq, Debug)]
        struct T {
            v: u32,
        }
        let name = "betrnet-storage-test.json";
        save(name, &T { v: 7 }).unwrap();
        let got: T = load(name).unwrap();
        assert_eq!(got.v, 7);
        let _ = std::fs::remove_file(data_dir().join(name));
    }
}
