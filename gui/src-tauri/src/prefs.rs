//! Versioned, atomically written preferences in the app configuration
//! directory. The Rust side validates before persisting and falls back to
//! shared defaults when stored data is corrupt, outdated, or invalid.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{validate_destination, GuiSettings};

/// Current on-disk schema version.
pub const PREFERENCES_VERSION: u32 = 1;
/// File name inside the app configuration directory.
pub const PREFERENCES_FILE: &str = "preferences.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct StoredPreferences {
    version: u32,
    settings: GuiSettings,
    destination: Option<String>,
}

/// Result of loading preferences at startup.
#[derive(Debug, Clone)]
pub struct LoadedPreferences {
    pub settings: GuiSettings,
    pub destination: Option<String>,
    pub warning: Option<String>,
    /// True when a file existed but could not be used and defaults replaced it.
    pub recovered_from_invalid: bool,
}

/// Load preferences, falling back to shared defaults on any invalid state.
pub fn load_preferences(config_dir: &Path) -> LoadedPreferences {
    let path = config_dir.join(PREFERENCES_FILE);
    let defaults = || LoadedPreferences {
        settings: GuiSettings::default(),
        destination: None,
        warning: None,
        recovered_from_invalid: false,
    };
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return defaults(),
        Err(err) => {
            return LoadedPreferences {
                settings: GuiSettings::default(),
                destination: None,
                warning: Some(format!(
                    "Saved settings could not be read ({err}); CLI defaults are in use."
                )),
                recovered_from_invalid: true,
            };
        }
    };
    let invalid = |detail: &str| LoadedPreferences {
        settings: GuiSettings::default(),
        destination: None,
        warning: Some(format!(
            "Saved settings were invalid ({detail}); CLI defaults are in use."
        )),
        recovered_from_invalid: true,
    };
    let stored: StoredPreferences = match serde_json::from_str(&raw) {
        Ok(stored) => stored,
        Err(err) => return invalid(&err.to_string()),
    };
    if stored.version != PREFERENCES_VERSION {
        return invalid(&format!(
            "unsupported version {} (expected {PREFERENCES_VERSION})",
            stored.version
        ));
    }
    if let Err(err) = stored.settings.resolve() {
        return invalid(&err);
    }
    if validate_destination(&stored.destination).is_err() {
        return invalid("invalid destination");
    }
    LoadedPreferences {
        settings: stored.settings,
        destination: stored.destination.filter(|value| !value.trim().is_empty()),
        warning: None,
        recovered_from_invalid: false,
    }
}

/// Validate and atomically write preferences. Returns an error without touching
/// the existing file when the settings cannot be resolved.
pub fn save_preferences(
    config_dir: &Path,
    settings: &GuiSettings,
    destination: Option<&str>,
) -> Result<(), String> {
    settings.resolve()?;
    let destination = validate_destination(&destination.map(str::to_string))?;
    fs::create_dir_all(config_dir)
        .map_err(|err| format!("could not create settings directory: {err}"))?;
    let stored = StoredPreferences {
        version: PREFERENCES_VERSION,
        settings: settings.clone(),
        destination,
    };
    let pretty = serde_json::to_string_pretty(&stored)
        .map_err(|err| format!("could not serialize settings: {err}"))?;
    let target = config_dir.join(PREFERENCES_FILE);
    let temp: PathBuf = config_dir.join(format!(".{PREFERENCES_FILE}.tmp-{}", std::process::id()));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(pretty.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temp, &target)?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(format!("could not save settings: {err}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FormatDto, RateModeDto};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ferrite-gui-prefs-{name}-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_returns_defaults_without_warning() {
        let dir = scratch("missing");
        let loaded = load_preferences(&dir);
        assert_eq!(loaded.settings, GuiSettings::default());
        assert_eq!(loaded.destination, None);
        assert!(loaded.warning.is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn round_trip_remembers_settings_and_destination() {
        let dir = scratch("roundtrip");
        let settings = GuiSettings {
            format: FormatDto::Adts,
            rate_mode: RateModeDto::Bitrate,
            bitrate_kbps: 96,
            skip_existing: true,
            ..GuiSettings::default()
        };
        save_preferences(&dir, &settings, Some("/tmp/ferrite-out")).unwrap();
        let loaded = load_preferences(&dir);
        assert_eq!(loaded.settings, settings);
        assert_eq!(loaded.destination.as_deref(), Some("/tmp/ferrite-out"));
        assert!(loaded.warning.is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults_with_warning() {
        let dir = scratch("corrupt");
        fs::write(dir.join(PREFERENCES_FILE), "{ not json").unwrap();
        let loaded = load_preferences(&dir);
        assert_eq!(loaded.settings, GuiSettings::default());
        assert!(loaded.recovered_from_invalid);
        assert!(loaded.warning.unwrap().contains("CLI defaults"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn wrong_version_and_invalid_values_fall_back_to_defaults() {
        let dir = scratch("invalid");
        let valid = StoredPreferences {
            version: 99,
            settings: GuiSettings::default(),
            destination: None,
        };
        fs::write(
            dir.join(PREFERENCES_FILE),
            serde_json::to_string(&valid).unwrap(),
        )
        .unwrap();
        assert!(load_preferences(&dir).recovered_from_invalid);

        let invalid = StoredPreferences {
            version: PREFERENCES_VERSION,
            settings: GuiSettings {
                rate_mode: RateModeDto::Bitrate,
                bitrate_kbps: 1,
                ..GuiSettings::default()
            },
            destination: None,
        };
        fs::write(
            dir.join(PREFERENCES_FILE),
            serde_json::to_string(&invalid).unwrap(),
        )
        .unwrap();
        let loaded = load_preferences(&dir);
        assert!(loaded.recovered_from_invalid);
        assert_eq!(loaded.settings, GuiSettings::default());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn save_rejects_invalid_settings_without_creating_a_file() {
        let dir = scratch("reject");
        let invalid = GuiSettings {
            jobs_mode: crate::model::JobsModeDto::Custom,
            jobs: 0,
            ..GuiSettings::default()
        };
        assert!(save_preferences(&dir, &invalid, None).is_err());
        assert!(!dir.join(PREFERENCES_FILE).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reset_defaults_round_trip_over_previous_values() {
        let dir = scratch("reset");
        let custom = GuiSettings {
            skip_existing: true,
            ..GuiSettings::default()
        };
        save_preferences(&dir, &custom, Some("/tmp/out")).unwrap();
        save_preferences(&dir, &GuiSettings::default(), Some("/tmp/out")).unwrap();
        let loaded = load_preferences(&dir);
        assert_eq!(loaded.settings, GuiSettings::default());
        assert_eq!(loaded.destination.as_deref(), Some("/tmp/out"));
        let _ = fs::remove_dir_all(dir);
    }
}
