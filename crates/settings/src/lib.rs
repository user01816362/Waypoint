//! Validated preferences shared by native desktop shells.

use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};

#[cfg(unix)]
use std::fs::File;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Nightly,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Modifier {
    Control,
    Alt,
    Shift,
    Super,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    pub key: String,
    pub modifiers: Vec<Modifier>,
}

impl Shortcut {
    pub fn validate(&self) -> Result<(), SettingsError> {
        if self.key.trim().is_empty()
            || self.key.len() > 32
            || self.key.chars().any(char::is_control)
            || self.modifiers.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err(SettingsError::Invalid(
                "shortcut key or modifiers are invalid",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserSettings {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub ui_scale_percent: u16,
    pub locale: String,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub update_channel: UpdateChannel,
    pub check_for_updates_on_start: bool,
    pub download_updates_automatically: bool,
    pub shortcuts: BTreeMap<String, Shortcut>,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            appearance: Appearance::System,
            ui_scale_percent: 100,
            locale: "system".to_owned(),
            high_contrast: false,
            reduced_motion: false,
            update_channel: UpdateChannel::Stable,
            check_for_updates_on_start: true,
            download_updates_automatically: false,
            shortcuts: BTreeMap::new(),
        }
    }
}

impl UserSettings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        if self.schema_version != SETTINGS_SCHEMA_VERSION {
            return Err(SettingsError::Invalid("unsupported settings schema"));
        }
        if !(75..=200).contains(&self.ui_scale_percent) {
            return Err(SettingsError::Invalid(
                "UI scale must be between 75% and 200%",
            ));
        }
        if self.locale != "system" && !valid_locale(&self.locale) {
            return Err(SettingsError::Invalid(
                "locale must be a valid BCP 47-style tag",
            ));
        }
        let mut assigned = BTreeMap::<Shortcut, &str>::new();
        for (action, shortcut) in &self.shortcuts {
            if !valid_action_id(action) {
                return Err(SettingsError::Invalid("shortcut action ID is invalid"));
            }
            shortcut.validate()?;
            if let Some(previous) = assigned.insert(shortcut.clone(), action) {
                return Err(SettingsError::ShortcutConflict {
                    first: previous.to_owned(),
                    second: action.clone(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum SettingsError {
    Io(io::Error),
    Json(serde_json::Error),
    Invalid(&'static str),
    ShortcutConflict { first: String, second: String },
    TooLarge { actual: u64, limit: u64 },
    UnsafePath,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "settings storage failed: {error}"),
            Self::Json(error) => write!(formatter, "settings data is invalid: {error}"),
            Self::Invalid(reason) => write!(formatter, "settings are invalid: {reason}"),
            Self::ShortcutConflict { first, second } => write!(
                formatter,
                "shortcut assignments conflict between {first} and {second}"
            ),
            Self::TooLarge { actual, limit } => {
                write!(formatter, "settings are {actual} bytes; limit is {limit}")
            }
            Self::UnsafePath => formatter.write_str("settings path is not a regular file"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl From<io::Error> for SettingsError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for SettingsError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Atomic file-backed settings store under the manager's private data directory.
pub struct SettingsStore {
    root: PathBuf,
    file: PathBuf,
}

impl SettingsStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, SettingsError> {
        fs::create_dir_all(root.as_ref())?;
        let root = fs::canonicalize(root.as_ref())?;
        ensure_directory(&root)?;
        Ok(Self {
            file: root.join("settings.json"),
            root,
        })
    }

    pub fn load(&self) -> Result<UserSettings, SettingsError> {
        match fs::symlink_metadata(&self.file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(UserSettings::default()),
            Err(error) => Err(SettingsError::Io(error)),
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                Err(SettingsError::UnsafePath)
            }
            Ok(metadata) if metadata.len() > MAX_SETTINGS_BYTES => Err(SettingsError::TooLarge {
                actual: metadata.len(),
                limit: MAX_SETTINGS_BYTES,
            }),
            Ok(_) => {
                let settings: UserSettings = serde_json::from_slice(&fs::read(&self.file)?)?;
                settings.validate()?;
                Ok(settings)
            }
        }
    }

    pub fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        settings.validate()?;
        ensure_directory(&self.root)?;
        match fs::symlink_metadata(&self.file) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(SettingsError::UnsafePath);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(SettingsError::Io(error)),
            Ok(_) => {}
        }
        let bytes = serde_json::to_vec_pretty(settings)?;
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(SettingsError::TooLarge {
                actual: bytes.len() as u64,
                limit: MAX_SETTINGS_BYTES,
            });
        }
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = self.root.join(format!("settings.{sequence}.tmp"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if let Err(error) = fs::rename(&temporary, &self.file) {
            let _ = fs::remove_file(&temporary);
            return Err(SettingsError::Io(error));
        }
        sync_directory(&self.root);
        Ok(())
    }
}

fn ensure_directory(path: &Path) -> Result<(), SettingsError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        Ok(())
    } else {
        Err(SettingsError::UnsafePath)
    }
}

fn valid_action_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_locale(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 35
        && value.split('-').all(|part| {
            (2..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic())
        })
}

#[cfg(unix)]
fn sync_directory(directory: &Path) {
    if let Ok(file) = File::open(directory) {
        let _ = file.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_directory(_directory: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "waypoint-settings-{}-{}",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create temp settings directory");
        path
    }

    #[test]
    fn defaults_round_trip_through_atomic_settings_store() {
        let root = temp_dir();
        let store = SettingsStore::open(&root).expect("open settings store");
        let mut settings = store.load().expect("load defaults");
        settings.appearance = Appearance::Dark;
        settings.ui_scale_percent = 125;
        store.save(&settings).expect("save settings");
        assert_eq!(store.load().expect("reload settings"), settings);
        fs::remove_dir_all(root).expect("clean temp data");
    }

    #[test]
    fn validation_rejects_scale_and_duplicate_shortcuts() {
        let mut settings = UserSettings {
            ui_scale_percent: 201,
            ..UserSettings::default()
        };
        assert!(settings.validate().is_err());
        settings.ui_scale_percent = 100;
        let shortcut = Shortcut {
            key: "k".to_owned(),
            modifiers: vec![Modifier::Control],
        };
        settings
            .shortcuts
            .insert("open-search".to_owned(), shortcut.clone());
        settings
            .shortcuts
            .insert("show-activity".to_owned(), shortcut);
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::ShortcutConflict { .. })
        ));
    }
}
