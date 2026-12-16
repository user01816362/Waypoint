//! Validated preferences shared by native desktop shells.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use waypoint_domain::fs_atomic;

pub const SETTINGS_SCHEMA_VERSION: u32 = 2;
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;
const NAVIGATION_SHORTCUT_ACTIONS: [(&str, &str); 6] = [
    ("open-library", "1"),
    ("open-profiles", "2"),
    ("open-mods", "3"),
    ("open-configuration", "4"),
    ("open-activity", "5"),
    ("open-settings", "6"),
];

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
        if !valid_navigation_key(&self.key)
            || self.modifiers.is_empty()
            || self.modifiers.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err(SettingsError::Invalid(
                "shortcut key or modifiers are invalid",
            ));
        }
        Ok(())
    }
}

fn default_shortcuts() -> BTreeMap<String, Shortcut> {
    #[cfg(target_os = "macos")]
    let modifiers = vec![Modifier::Super];
    #[cfg(target_os = "windows")]
    let modifiers = vec![Modifier::Control, Modifier::Alt];
    #[cfg(target_os = "linux")]
    let modifiers = vec![Modifier::Control, Modifier::Shift];
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let modifiers = vec![Modifier::Control, Modifier::Alt];

    NAVIGATION_SHORTCUT_ACTIONS
        .into_iter()
        .map(|(action, key)| {
            (
                action.to_owned(),
                Shortcut {
                    key: key.to_owned(),
                    modifiers: modifiers.clone(),
                },
            )
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserSettings {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub locale: String,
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
            locale: "system".to_owned(),
            update_channel: UpdateChannel::Stable,
            check_for_updates_on_start: true,
            download_updates_automatically: false,
            shortcuts: default_shortcuts(),
        }
    }
}

impl UserSettings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        if self.schema_version != SETTINGS_SCHEMA_VERSION {
            return Err(SettingsError::Invalid("unsupported settings schema"));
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
            let normalized = Shortcut {
                key: shortcut.key.to_ascii_lowercase(),
                modifiers: shortcut.modifiers.clone(),
            };
            if let Some(previous) = assigned.insert(normalized, action) {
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
            Ok(metadata) if !fs_atomic::is_non_symlink_regular_file(&metadata) => {
                Err(SettingsError::UnsafePath)
            }
            Ok(metadata) if metadata.len() > MAX_SETTINGS_BYTES => Err(SettingsError::TooLarge {
                actual: metadata.len(),
                limit: MAX_SETTINGS_BYTES,
            }),
            Ok(_) => {
                let file = fs_atomic::open_regular_file_nofollow(&self.file).map_err(|error| {
                    if error.kind() == io::ErrorKind::InvalidInput {
                        SettingsError::UnsafePath
                    } else {
                        SettingsError::Io(error)
                    }
                })?;
                let opened = file.metadata()?;
                if !fs_atomic::is_non_symlink_regular_file(&opened) {
                    return Err(SettingsError::UnsafePath);
                }
                if opened.len() > MAX_SETTINGS_BYTES {
                    return Err(SettingsError::TooLarge {
                        actual: opened.len(),
                        limit: MAX_SETTINGS_BYTES,
                    });
                }
                let mut bytes = Vec::with_capacity(usize::try_from(opened.len()).unwrap_or(0));
                file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_SETTINGS_BYTES {
                    return Err(SettingsError::TooLarge {
                        actual: bytes.len() as u64,
                        limit: MAX_SETTINGS_BYTES,
                    });
                }
                let value: serde_json::Value = serde_json::from_slice(&bytes)?;
                let schema_version = value
                    .get("schema_version")
                    .and_then(serde_json::Value::as_u64)
                    .ok_or(SettingsError::Invalid("settings schema version is missing"))?;
                match schema_version {
                    1 => {
                        let previous: UserSettingsV1 = serde_json::from_value(value)?;
                        let settings = UserSettings::from(previous);
                        settings.validate()?;
                        // Best-effort persistence: read-only storage must not block startup.
                        let _ = self.save(&settings);
                        Ok(settings)
                    }
                    version if version == u64::from(SETTINGS_SCHEMA_VERSION) => {
                        let settings: UserSettings = serde_json::from_value(value)?;
                        settings.validate()?;
                        Ok(settings)
                    }
                    _ => Err(SettingsError::Invalid("unsupported settings schema")),
                }
            }
        }
    }

    pub fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        settings.validate()?;
        ensure_directory(&self.root)?;
        match fs::symlink_metadata(&self.file) {
            Ok(metadata) if !fs_atomic::is_non_symlink_regular_file(&metadata) => {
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
        fs_atomic::write_atomic(&self.file, &bytes).map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidInput {
                SettingsError::UnsafePath
            } else {
                SettingsError::Io(error)
            }
        })?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UserSettingsV1 {
    schema_version: u32,
    appearance: Appearance,
    ui_scale_percent: u16,
    locale: String,
    high_contrast: bool,
    reduced_motion: bool,
    update_channel: UpdateChannel,
    check_for_updates_on_start: bool,
    download_updates_automatically: bool,
    shortcuts: BTreeMap<String, Shortcut>,
}

impl From<UserSettingsV1> for UserSettings {
    fn from(previous: UserSettingsV1) -> Self {
        let shortcuts = migrate_navigation_shortcuts(previous.shortcuts);
        let _removed_preferences = (
            previous.schema_version,
            previous.ui_scale_percent,
            previous.high_contrast,
            previous.reduced_motion,
        );
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            appearance: previous.appearance,
            locale: previous.locale,
            update_channel: previous.update_channel,
            check_for_updates_on_start: previous.check_for_updates_on_start,
            download_updates_automatically: previous.download_updates_automatically,
            shortcuts,
        }
    }
}

fn migrate_navigation_shortcuts(
    previous: BTreeMap<String, Shortcut>,
) -> BTreeMap<String, Shortcut> {
    let mut shortcuts = previous
        .into_iter()
        .filter(|(action, shortcut)| {
            valid_action_id(action)
                && valid_navigation_key(&shortcut.key)
                && shortcut.validate().is_ok()
        })
        .collect::<BTreeMap<_, _>>();
    let mut assigned = shortcuts.values().cloned().collect::<BTreeSet<_>>();

    for (action, default) in default_shortcuts() {
        if shortcuts.contains_key(&action) {
            continue;
        }
        let available = if assigned.contains(&default) {
            (1..=9).find_map(|key| {
                let candidate = Shortcut {
                    key: key.to_string(),
                    modifiers: default.modifiers.clone(),
                };
                (!assigned.contains(&candidate)).then_some(candidate)
            })
        } else {
            Some(default)
        };
        if let Some(shortcut) = available {
            assigned.insert(shortcut.clone());
            shortcuts.insert(action, shortcut);
        }
    }
    shortcuts
}

fn ensure_directory(path: &Path) -> Result<(), SettingsError> {
    let metadata = fs::symlink_metadata(path)?;
    if fs_atomic::is_non_symlink_directory(&metadata) {
        Ok(())
    } else {
        Err(SettingsError::UnsafePath)
    }
}

fn valid_action_id(value: &str) -> bool {
    NAVIGATION_SHORTCUT_ACTIONS
        .iter()
        .any(|(action, _)| *action == value)
}

fn valid_navigation_key(value: &str) -> bool {
    matches!(value, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
}

fn valid_locale(value: &str) -> bool {
    if value.is_empty() || value.len() > 35 {
        return false;
    }
    let mut parts = value.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    if !(2..=8).contains(&language.len())
        || !language.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return false;
    }
    parts.all(|part| {
        ((2..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
            || (part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()))
            || ((4..=8).contains(&part.len())
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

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
        store.save(&settings).expect("save settings");
        assert_eq!(store.load().expect("reload settings"), settings);
        fs::remove_dir_all(root).expect("clean temp data");
    }

    #[test]
    fn validation_rejects_duplicate_shortcuts() {
        let mut settings = UserSettings::default();
        let shortcut = Shortcut {
            key: "1".to_owned(),
            modifiers: vec![Modifier::Control],
        };
        settings
            .shortcuts
            .insert("open-library".to_owned(), shortcut.clone());
        settings
            .shortcuts
            .insert("open-profiles".to_owned(), shortcut);
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::ShortcutConflict { .. })
        ));
    }

    #[test]
    fn validation_rejects_shortcuts_without_a_modifier() {
        let mut settings = UserSettings::default();
        settings
            .shortcuts
            .get_mut("open-library")
            .unwrap()
            .modifiers
            .clear();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn defaults_cover_each_navigation_section_with_distinct_shortcuts() {
        let settings = UserSettings::default();

        assert_eq!(settings.shortcuts.len(), NAVIGATION_SHORTCUT_ACTIONS.len());
        assert!(settings.validate().is_ok());
        for (action, _) in NAVIGATION_SHORTCUT_ACTIONS {
            assert!(settings.shortcuts.contains_key(action));
        }
    }

    #[test]
    fn v1_migration_fills_missing_actions_without_duplicate_bindings() {
        let modifiers = default_shortcuts()["open-library"].modifiers.clone();
        let legacy = BTreeMap::from([(
            "open-library".to_owned(),
            Shortcut {
                key: "2".to_owned(),
                modifiers,
            },
        )]);

        let migrated = migrate_navigation_shortcuts(legacy);

        assert_eq!(migrated.len(), NAVIGATION_SHORTCUT_ACTIONS.len());
        assert!(
            UserSettings {
                schema_version: SETTINGS_SCHEMA_VERSION,
                appearance: Appearance::System,
                locale: "system".to_owned(),
                update_channel: UpdateChannel::Stable,
                check_for_updates_on_start: true,
                download_updates_automatically: false,
                shortcuts: migrated.clone(),
            }
            .validate()
            .is_ok()
        );
        assert_eq!(migrated["open-library"].key, "2");
        assert_ne!(migrated["open-profiles"].key, "2");
    }

    #[test]
    fn validation_rejects_unsupported_shortcut_actions_and_keys() {
        let mut settings = UserSettings::default();
        settings.shortcuts.insert(
            "open-search".to_owned(),
            Shortcut {
                key: "1".to_owned(),
                modifiers: vec![Modifier::Control],
            },
        );
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::Invalid("shortcut action ID is invalid"))
        ));

        settings.shortcuts.remove("open-search");
        settings.shortcuts.get_mut("open-library").unwrap().key = "k".to_owned();
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::Invalid(
                "shortcut key or modifiers are invalid"
            ))
        ));
    }

    #[test]
    fn loading_v1_preferences_migrates_and_preserves_supported_values() {
        let root = temp_dir();
        let store = SettingsStore::open(&root).expect("open settings store");
        fs::write(
            root.join("settings.json"),
            br#"{
                "schema_version": 1,
                "appearance": "dark",
                "ui_scale_percent": 125,
                "locale": "ar-SA",
                "high_contrast": true,
                "reduced_motion": true,
                "update_channel": "nightly",
                "check_for_updates_on_start": false,
                "download_updates_automatically": true,
                "shortcuts": {"open-library":{"key":"9","modifiers":["control"]},"open-search":{"key":"k","modifiers":["control"]}}
            }"#,
        )
        .expect("write v1 settings");

        let settings = store.load().expect("migrate saved preferences");

        assert_eq!(settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings.appearance, Appearance::Dark);
        assert_eq!(settings.locale, "ar-SA");
        assert_eq!(settings.update_channel, UpdateChannel::Nightly);
        assert!(!settings.check_for_updates_on_start);
        assert!(settings.download_updates_automatically);
        assert_eq!(settings.shortcuts["open-library"].key, "9");
        assert_eq!(settings.shortcuts["open-profiles"].key, "2");
        assert!(!settings.shortcuts.contains_key("open-search"));
        let migrated: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
        assert_eq!(migrated["schema_version"], SETTINGS_SCHEMA_VERSION);
        assert!(migrated.get("ui_scale_percent").is_none());
        assert!(migrated.get("high_contrast").is_none());
        assert!(migrated.get("reduced_motion").is_none());

        fs::remove_dir_all(root).expect("clean temp settings directory");
    }

    #[test]
    fn locale_validation_accepts_un_m49_numeric_regions_and_rejects_invalid_tags() {
        for valid in ["en", "en-US", "es-419", "zh-Hans-CN", "de-DE-1996"] {
            assert!(valid_locale(valid), "expected {valid} to be valid");
        }
        for invalid in ["", "419", "123-US", "es-41", "es-", "-es", "es-419!"] {
            assert!(!valid_locale(invalid), "expected {invalid} to be invalid");
        }
    }
}
