//! Optional read-only imports from local game-launcher metadata.

use std::{
    collections::BTreeSet,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;
use waypoint_domain::fs_atomic;

use crate::{InstallSource, ProviderObservation};

const MAX_PROVIDER_JSON_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PROVIDER_ENTRIES: usize = 20_000;

#[derive(Clone, Debug, Default)]
pub struct ProviderDiscoveryOutcome {
    pub installations: Vec<super::GameInstallation>,
    /// Stable, nonlocalized provider error identifiers for the desktop shell.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LocalProviderObservations {
    pub observations: Vec<ProviderObservation>,
    pub warnings: Vec<String>,
}

/// Read installed Epic and GOG entries from known Heroic/Legendary data files.
/// These records are launcher observations only; their product IDs do not
/// establish game identity or runtime compatibility.
pub fn discover_heroic_observations() -> LocalProviderObservations {
    scan_heroic_files(&heroic_config_roots())
}

/// Read Epic Launcher manifest observations on Windows when its standard
/// ProgramData manifest directory is available. This does not verify identity,
/// select a launch executable, or imply runtime compatibility.
pub fn discover_epic_launcher_observations() -> LocalProviderObservations {
    scan_epic_launcher_manifests(&epic_launcher_manifest_roots())
}

fn scan_heroic_files(roots: &[PathBuf]) -> LocalProviderObservations {
    let mut result = LocalProviderObservations::default();
    let mut visited_files = BTreeSet::new();
    let mut observations = Vec::new();

    for path in epic_metadata_paths(roots) {
        if !visited_files.insert(path.clone()) {
            continue;
        }
        match read_json_file(&path) {
            Ok(Some(value)) => match epic_observations(&value) {
                Ok(mut rows) => observations.append(&mut rows),
                Err(()) => result
                    .warnings
                    .push("heroic_epic_metadata_invalid".to_owned()),
            },
            Ok(None) => {}
            Err(()) => result
                .warnings
                .push("heroic_epic_metadata_unreadable".to_owned()),
        }
    }

    for path in gog_metadata_paths(roots) {
        if !visited_files.insert(path.clone()) {
            continue;
        }
        match read_json_file(&path) {
            Ok(Some(value)) => match gog_observations(&value) {
                Ok(mut rows) => observations.append(&mut rows),
                Err(()) => result
                    .warnings
                    .push("heroic_gog_metadata_invalid".to_owned()),
            },
            Ok(None) => {}
            Err(()) => result
                .warnings
                .push("heroic_gog_metadata_unreadable".to_owned()),
        }
    }

    let mut seen = BTreeSet::new();
    observations
        .retain(|row| seen.insert((row.source.clone(), row.product_id.clone(), row.path.clone())));
    result.observations = observations;
    result.warnings.sort();
    result.warnings.dedup();
    result
}

fn scan_epic_launcher_manifests(roots: &[PathBuf]) -> LocalProviderObservations {
    let mut result = LocalProviderObservations::default();
    let mut observations = Vec::new();
    let mut visited_files = BTreeSet::new();

    for root in roots {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                result
                    .warnings
                    .push("epic_launcher_manifest_directory_unreadable".to_owned());
                continue;
            }
        };
        for (index, entry) in entries.enumerate() {
            if index >= MAX_PROVIDER_ENTRIES {
                result
                    .warnings
                    .push("epic_launcher_manifest_entry_limit".to_owned());
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    result
                        .warnings
                        .push("epic_launcher_manifest_entry_unreadable".to_owned());
                    continue;
                }
            };
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("item"))
                || !visited_files.insert(path.clone())
            {
                continue;
            }
            match read_json_file(&path) {
                Ok(Some(value)) => match epic_launcher_observation(&value) {
                    Some(observation) => observations.push(observation),
                    None => result
                        .warnings
                        .push("epic_launcher_manifest_record_skipped".to_owned()),
                },
                Ok(None) => {}
                Err(()) => result
                    .warnings
                    .push("epic_launcher_manifest_invalid".to_owned()),
            }
        }
    }

    let mut seen = BTreeSet::new();
    observations
        .retain(|row| seen.insert((row.source.clone(), row.product_id.clone(), row.path.clone())));
    result.observations = observations;
    result.warnings.sort();
    result.warnings.dedup();
    result
}

fn epic_launcher_observation(value: &Value) -> Option<ProviderObservation> {
    let metadata = value.as_object()?;
    let product_id = metadata.get("AppName").and_then(Value::as_str)?;
    let install_path = metadata.get("InstallLocation").and_then(Value::as_str)?;
    if !valid_product_id(product_id) {
        return None;
    }
    let path = existing_install_path(install_path)?;
    let display_name = crate::safe_display_name(
        metadata
            .get("DisplayName")
            .and_then(Value::as_str)
            .unwrap_or(product_id),
    );
    let build_id = metadata
        .get("AppVersionString")
        .and_then(Value::as_str)
        .filter(|value| valid_optional_metadata(value) && !value.trim().is_empty())
        .map(str::to_owned);
    Some(ProviderObservation {
        source: InstallSource::provider("epic-launcher")?,
        product_id: product_id.to_owned(),
        display_name: if display_name.is_empty() {
            product_id.to_owned()
        } else {
            display_name
        },
        path,
        build_id,
    })
}

fn epic_metadata_paths(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .flat_map(|root| {
            [
                root.join("legendaryConfig/legendary/installed.json"),
                root.join("legendary/installed.json"),
                root.join("installed.json"),
            ]
        })
        .collect()
}

fn gog_metadata_paths(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .flat_map(|root| {
            [
                root.join("gog_store/installed.json"),
                root.join("gogdlConfig/heroic_gogdl/installed.json"),
            ]
        })
        .collect()
}

fn read_json_file(path: &Path) -> Result<Option<Value>, ()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    if !fs_atomic::is_non_symlink_regular_file(&metadata)
        || metadata.len() > MAX_PROVIDER_JSON_BYTES
    {
        return Err(());
    }
    let mut contents = Vec::with_capacity(metadata.len() as usize);
    fs_atomic::open_regular_file_nofollow(path)
        .map_err(|_| ())?
        .take(MAX_PROVIDER_JSON_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|_| ())?;
    if contents.len() as u64 > MAX_PROVIDER_JSON_BYTES {
        return Err(());
    }
    serde_json::from_slice(&contents).map(Some).map_err(|_| ())
}

fn epic_observations(value: &Value) -> Result<Vec<ProviderObservation>, ()> {
    let entries = value.as_object().ok_or(())?;
    if entries.len() > MAX_PROVIDER_ENTRIES {
        return Err(());
    }
    let mut observations = Vec::with_capacity(entries.len());
    for (app_name, metadata) in entries {
        let Some(install_path) = metadata.get("install_path").and_then(Value::as_str) else {
            continue;
        };
        let Some(path) = existing_install_path(install_path) else {
            continue;
        };
        if !valid_product_id(app_name) {
            continue;
        }
        let display_name = metadata
            .get("app_title")
            .or_else(|| metadata.get("title"))
            .or_else(|| metadata.get("app_name"))
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(app_name)
            .to_owned();
        let display_name = crate::safe_display_name(&display_name);
        let build_id = metadata
            .get("version")
            .or_else(|| metadata.get("build_version"))
            .and_then(Value::as_str)
            .filter(|value| valid_optional_metadata(value))
            .map(str::to_owned);
        observations.push(ProviderObservation {
            source: InstallSource::provider("heroic-epic").ok_or(())?,
            product_id: app_name.to_owned(),
            display_name: if display_name.is_empty() {
                app_name.to_owned()
            } else {
                display_name
            },
            path,
            build_id,
        });
    }
    Ok(observations)
}

fn gog_observations(value: &Value) -> Result<Vec<ProviderObservation>, ()> {
    let entries = if let Some(entries) = value.get("installed").and_then(Value::as_array) {
        entries.iter().collect::<Vec<_>>()
    } else if let Some(entries) = value.as_array() {
        entries.iter().collect::<Vec<_>>()
    } else {
        return Err(());
    };
    if entries.len() > MAX_PROVIDER_ENTRIES {
        return Err(());
    }
    let mut observations = Vec::with_capacity(entries.len());
    for metadata in entries {
        let Some(app_name) = metadata.get("appName").and_then(Value::as_str) else {
            continue;
        };
        let Some(install_path) = metadata
            .get("install_path")
            .or_else(|| metadata.get("instapp_path"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let Some(path) = existing_install_path(install_path) else {
            continue;
        };
        if !valid_product_id(app_name) {
            continue;
        }
        let display_name = metadata
            .get("title")
            .or_else(|| metadata.get("name"))
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(app_name)
            .to_owned();
        let display_name = crate::safe_display_name(&display_name);
        observations.push(ProviderObservation {
            source: InstallSource::provider("heroic-gog").ok_or(())?,
            product_id: app_name.to_owned(),
            display_name: if display_name.is_empty() {
                app_name.to_owned()
            } else {
                display_name
            },
            path,
            build_id: metadata
                .get("version")
                .and_then(Value::as_str)
                .filter(|value| valid_optional_metadata(value))
                .map(str::to_owned),
        });
    }
    Ok(observations)
}

fn existing_install_path(value: &str) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    if value.trim().is_empty() || !path.is_absolute() {
        return None;
    }
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !fs_atomic::is_non_symlink_directory(&metadata) {
        return None;
    }
    fs::canonicalize(path).ok()
}

fn valid_product_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

fn valid_optional_metadata(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

fn heroic_config_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let home = env::var_os("HOME").map(PathBuf::from);

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = env::var_os("APPDATA") {
            roots.push(PathBuf::from(appdata).join("heroic"));
        }
        if let Some(profile) = env::var_os("USERPROFILE") {
            roots.push(PathBuf::from(profile).join(".config/legendary"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = &home {
            roots.push(home.join("Library/Application Support/heroic"));
            roots.push(home.join(".config/heroic"));
            roots.push(home.join(".config/legendary"));
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(config_home) = env::var_os("XDG_CONFIG_HOME") {
            let config_home = PathBuf::from(config_home);
            roots.push(config_home.join("heroic"));
            roots.push(config_home.join("legendary"));
        }
        if let Some(home) = &home {
            roots.push(home.join(".config/heroic"));
            roots.push(home.join(".config/legendary"));
            let flatpak = home.join(".var/app/com.heroicgameslauncher.hgl/config");
            roots.push(flatpak.join("heroic"));
            roots.push(flatpak.join("legendary"));
        }
    }

    roots.sort();
    roots.dedup();
    roots
}

fn epic_launcher_manifest_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        return env::var_os("PROGRAMDATA")
            .map(|program_data| {
                vec![PathBuf::from(program_data).join("Epic/EpicGamesLauncher/Data/Manifests")]
            })
            .unwrap_or_default();
    }
    #[allow(unreachable_code)]
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{
        epic_launcher_observation, epic_observations, gog_observations,
        scan_epic_launcher_manifests, scan_heroic_files,
    };

    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

    fn temp_root() -> PathBuf {
        let id = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "waypoint-heroic-discovery-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create fixture root");
        path
    }

    #[test]
    fn parses_epic_installed_entries_without_claiming_identity() {
        let root = temp_root();
        let install = root.join("Game");
        fs::create_dir(&install).expect("create install fixture");
        let value = serde_json::json!({
            "product_123": {
                "app_title": "Example Game",
                "install_path": install,
                "version": "1.2.3"
            }
        });
        let rows = epic_observations(&value).expect("parse Epic record");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source.as_str(), "heroic-epic");
        assert_eq!(rows[0].product_id, "product_123");
        assert_eq!(rows[0].display_name, "Example Game");
        assert_eq!(rows[0].build_id.as_deref(), Some("1.2.3"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_gog_installed_entries_and_ignores_missing_paths() {
        let root = temp_root();
        let install = root.join("GOG Game");
        fs::create_dir(&install).expect("create install fixture");
        let value = serde_json::json!({
            "installed": [
                { "appName": "1234567890", "title": "GOG Game", "install_path": install },
                { "appName": "missing", "install_path": root.join("absent") }
            ]
        });
        let rows = gog_observations(&value).expect("parse GOG records");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source.as_str(), "heroic-gog");
        assert_eq!(rows[0].display_name, "GOG Game");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reports_malformed_provider_metadata_without_importing_it() {
        let root = temp_root();
        let config = root.join("heroic");
        let metadata_dir = config.join("legendaryConfig/legendary");
        fs::create_dir_all(&metadata_dir).expect("create metadata directory");
        let metadata = metadata_dir.join("installed.json");
        fs::write(&metadata, b"not-json").expect("write invalid JSON");
        let unreadable = scan_heroic_files(std::slice::from_ref(&config));
        assert!(unreadable.observations.is_empty());
        assert!(
            unreadable
                .warnings
                .iter()
                .any(|warning| warning == "heroic_epic_metadata_unreadable")
        );
        fs::write(&metadata, b"[]").expect("write malformed metadata");
        let outcome = scan_heroic_files(std::slice::from_ref(&config));
        assert!(outcome.observations.is_empty());
        assert!(
            outcome
                .warnings
                .iter()
                .any(|warning| warning == "heroic_epic_metadata_invalid")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scans_epic_launcher_item_manifests_as_provider_observations() {
        let root = temp_root();
        let manifests = root.join("Manifests");
        let install = root.join("Installed Game");
        fs::create_dir_all(&manifests).expect("create Epic manifest directory");
        fs::create_dir(&install).expect("create install fixture");
        fs::write(
            manifests.join("product.item"),
            serde_json::to_vec(&serde_json::json!({
                "AppName": "ExampleGame",
                "DisplayName": "Example Game",
                "AppVersionString": "1.7.3",
                "InstallLocation": install,
            }))
            .expect("encode manifest"),
        )
        .expect("write Epic manifest");

        let outcome = scan_epic_launcher_manifests(std::slice::from_ref(&manifests));
        assert_eq!(outcome.observations.len(), 1);
        assert_eq!(outcome.observations[0].source.as_str(), "epic-launcher");
        assert_eq!(outcome.observations[0].product_id, "ExampleGame");
        assert_eq!(outcome.observations[0].display_name, "Example Game");
        assert_eq!(outcome.observations[0].build_id.as_deref(), Some("1.7.3"));
        let fallback = epic_launcher_observation(&serde_json::json!({
            "AppName": "ExampleGame",
            "InstallLocation": install,
            "DisplayName": "  ",
            "AppVersionString": "invalid\nvalue"
        }))
        .unwrap();
        assert_eq!(fallback.display_name, "ExampleGame");
        assert!(fallback.build_id.is_none());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn ignores_epic_manifest_records_without_documented_identity_or_install_path() {
        let root = temp_root();
        let install = root.join("Installed Game");
        fs::create_dir(&install).expect("create install fixture");
        let missing_identity = serde_json::json!({"InstallLocation": install});
        assert!(epic_launcher_observation(&missing_identity).is_none());
        let invalid_identity =
            serde_json::json!({"AppName": "../escape", "InstallLocation": install});
        assert!(epic_launcher_observation(&invalid_identity).is_none());
        let _ = fs::remove_dir_all(root);
    }
}
