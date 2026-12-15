//! Provider observations and an explicit registry for user-selected installs.

mod persistence;
mod validation;

use persistence::load_registry;
use persistence::open_registry_lock;
use persistence::read_registry_bytes;
use validation::canonical_provider_path;
use validation::ensure_real_directory;
#[cfg(test)]
use validation::hex_lower;
use validation::installation_id;
use validation::is_valid_product_id;
use validation::is_valid_source_id;
use validation::real_directory;
use validation::safe_display_name;
use validation::validate_adapter_metadata;
use validation::validate_record;

mod folders;
mod inspect;
mod launch;
mod providers;

pub use inspect::{GameRuntimeInspection, inspect_installation_runtime};
pub use launch::*;
pub use providers::{
    LocalProviderObservations, ProviderDiscoveryOutcome, discover_epic_launcher_observations,
    discover_heroic_observations,
};

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};

use fs4::FileExt;
use semver::Version as SemanticVersion;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use waypoint_domain::GameId;

const REGISTRY_SCHEMA_VERSION: u32 = 4;
const MAX_REGISTRY_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct InstallSource(String);

impl InstallSource {
    pub fn steam() -> Self {
        Self("steam".to_owned())
    }

    pub fn manual() -> Self {
        Self("manual".to_owned())
    }

    pub fn provider(source_id: impl Into<String>) -> Option<Self> {
        let source_id = source_id.into();
        (source_id != "manual" && is_valid_source_id(&source_id)).then_some(Self(source_id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdentityEvidence {
    ProviderProductId,
    ProviderDisplayName,
    UserSelectedFolder,
    GameAdapterMatch,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdentityStatus {
    ProviderReported,
    GameValidated,
    Unidentified,
}

/// Provenance for a game identity established by an in-process, product-owned
/// identity adapter. This is identity evidence only; it does not imply that a
/// runtime, loader, or modded launch has been verified.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityAdapterEvidence {
    pub adapter_id: String,
    pub adapter_version: String,
}

/// A game identity adapter performs bounded, read-only checks against one
/// installation. Store metadata and user-selected folder names are not enough
/// to return a game ID.
pub trait GameIdentityAdapter {
    fn id(&self) -> &str;
    fn version(&self) -> &str;
    fn identify(&self, installation_path: &Path) -> Option<GameId>;
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GameInstallation {
    pub id: String,
    /// Canonical game identity is absent until a game adapter validates it.
    pub game_id: Option<String>,
    pub display_name: String,
    pub path: PathBuf,
    pub source: InstallSource,
    pub provider_product_id: Option<String>,
    pub provider_build_id: Option<String>,
    pub identity_status: IdentityStatus,
    pub identity_evidence: Vec<IdentityEvidence>,
    #[serde(default)]
    pub identity_adapter: Option<IdentityAdapterEvidence>,
    #[serde(default, skip_serializing_if = "InstallationLaunchOptions::is_default")]
    pub launch_options: InstallationLaunchOptions,
}

/// A read-only provider's observation before it is committed to Waypoint's
/// installation registry. It is never treated as verified game identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderObservation {
    pub source: InstallSource,
    pub product_id: String,
    pub display_name: String,
    pub path: PathBuf,
    pub build_id: Option<String>,
}

impl GameInstallation {
    pub fn is_present(&self) -> bool {
        real_directory(&self.path)
    }

    pub fn steam_product_id(&self) -> Option<u32> {
        if self.source.as_str() != "steam" {
            return None;
        }
        self.provider_product_id
            .as_deref()?
            .parse::<u32>()
            .ok()
            .filter(|id| *id != 0)
    }

    pub fn can_open_through_steam(&self) -> bool {
        self.steam_product_id().is_some()
    }
}

#[derive(Debug)]
pub enum DiscoveryError {
    Io(io::Error),
    Json(serde_json::Error),
    Steam(String),
    InvalidPath,
    InvalidProviderObservation,
    InvalidIdentityAdapter,
    UnsafeRegistry,
    RegistryTooLarge { actual: u64, limit: u64 },
    ConcurrentRegistryChange,
    RegistryUnavailable,
    InvalidLaunchOptions(String),
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "game installation registry failed: {error}"),
            Self::Json(error) => write!(formatter, "game installation data is invalid: {error}"),
            Self::Steam(error) => write!(formatter, "Steam installation discovery failed: {error}"),
            Self::InvalidPath => {
                formatter.write_str("selected game folder is unavailable or unsafe")
            }
            Self::InvalidProviderObservation => {
                formatter.write_str("game store returned invalid installation metadata")
            }
            Self::InvalidIdentityAdapter => {
                formatter.write_str("game identity adapter metadata or result is invalid")
            }
            Self::UnsafeRegistry => {
                formatter.write_str("game installation registry path is unsafe")
            }
            Self::RegistryTooLarge { actual, limit } => {
                write!(
                    formatter,
                    "game installation registry is {actual} bytes; maximum is {limit}"
                )
            }
            Self::ConcurrentRegistryChange => formatter.write_str(
                "game installation data changed in another Waypoint window; refresh the library and retry",
            ),
            Self::RegistryUnavailable => formatter.write_str(
                "game installation data is unavailable; existing registry data was left unchanged",
            ),
            Self::InvalidLaunchOptions(reason) => {
                write!(formatter, "invalid launch options: {reason}")
            }
        }
    }
}

impl std::error::Error for DiscoveryError {}

impl From<io::Error> for DiscoveryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for DiscoveryError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    schema_version: u32,
    installations: Vec<GameInstallation>,
    selected_installation_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryFileV1 {
    schema_version: u32,
    installations: Vec<GameInstallationV1>,
    selected_installation_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GameInstallationV1 {
    id: String,
    game_id: String,
    display_name: String,
    path: PathBuf,
    source: InstallSource,
    steam_app_id: Option<u32>,
    game_build: Option<String>,
    identity_evidence: Vec<IdentityEvidenceV1>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum IdentityEvidenceV1 {
    SteamAppId,
    SteamDisplayName,
    ExpectedExecutableFilename,
    UnityDataDirectory,
    ExpectedMacApplicationBundleName,
    MacBundleMetadataFile,
}

/// Owns only Waypoint's installation records. Discovery never writes into game folders.
pub struct InstallationRegistry {
    root: PathBuf,
    file: PathBuf,
    installations: BTreeMap<String, GameInstallation>,
    selected_installation_id: Option<String>,
    file_digest: Option<[u8; 32]>,
    unavailable: bool,
}

impl InstallationRegistry {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, DiscoveryError> {
        let requested_root = root.as_ref();
        match fs::symlink_metadata(requested_root) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(DiscoveryError::UnsafeRegistry);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(requested_root)?;
            }
            Err(error) => return Err(DiscoveryError::Io(error)),
        }
        let root = fs::canonicalize(requested_root)?;
        ensure_real_directory(&root)?;
        let file = root.join("installations.json");
        let lock = open_registry_lock(&root)?;
        FileExt::lock_shared(&lock)?;
        let loaded = load_registry(&file);
        FileExt::unlock(&lock)?;
        let (installations, selected_installation_id, file_digest) = loaded?;
        Ok(Self {
            root,
            file,
            installations,
            selected_installation_id,
            file_digest,
            unavailable: false,
        })
    }

    pub fn unavailable(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        Self {
            file: root.join("installations.json"),
            root,
            installations: BTreeMap::new(),
            selected_installation_id: None,
            file_digest: None,
            unavailable: true,
        }
    }

    pub fn is_available(&self) -> bool {
        !self.unavailable
    }

    pub fn reload(&mut self) -> Result<(), DiscoveryError> {
        self.ensure_available()?;
        let lock = open_registry_lock(&self.root)?;
        FileExt::lock_shared(&lock)?;
        let loaded = load_registry(&self.file);
        FileExt::unlock(&lock)?;
        let (installations, selected_installation_id, file_digest) = loaded?;
        self.installations = installations;
        self.selected_installation_id = selected_installation_id;
        self.file_digest = file_digest;
        Ok(())
    }

    fn ensure_available(&self) -> Result<(), DiscoveryError> {
        if self.unavailable {
            Err(DiscoveryError::RegistryUnavailable)
        } else {
            Ok(())
        }
    }

    pub fn list(&self) -> Vec<GameInstallation> {
        self.installations.values().cloned().collect()
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected_installation_id.as_deref()
    }

    pub fn select(&mut self, id: &str) -> Result<(), DiscoveryError> {
        self.reload()?;
        let Some(installation) = self.installations.get(id) else {
            return Err(DiscoveryError::InvalidPath);
        };
        if !installation.is_present() {
            return Err(DiscoveryError::InvalidPath);
        }
        let previous = self.selected_installation_id.replace(id.to_owned());
        if let Err(error) = self.save() {
            self.selected_installation_id = previous;
            return Err(error);
        }
        Ok(())
    }

    pub fn discover_steam(&mut self) -> Result<Vec<GameInstallation>, DiscoveryError> {
        self.discover_steam_with_warnings()
            .map(|(installations, _)| installations)
    }

    fn discover_steam_with_warnings(
        &mut self,
    ) -> Result<(Vec<GameInstallation>, Vec<String>), DiscoveryError> {
        let steam_dirs =
            steamlocate::locate_all().map_err(|error| DiscoveryError::Steam(error.to_string()))?;
        let mut observations = Vec::new();
        let mut warnings = Vec::new();
        for steam_dir in steam_dirs {
            let libraries = match steam_dir.libraries() {
                Ok(libraries) => libraries,
                Err(_) => {
                    warnings.push("steam_library_list_unreadable".to_owned());
                    continue;
                }
            };
            for library in libraries {
                let library = match library {
                    Ok(library) => library,
                    Err(_) => {
                        warnings.push("steam_library_unreadable".to_owned());
                        continue;
                    }
                };
                let library_root = match fs::canonicalize(library.path()) {
                    Ok(path) => path,
                    Err(_) => continue,
                };
                for app in library.apps() {
                    let app = match app {
                        Ok(app) => app,
                        Err(_) => {
                            warnings.push("steam_app_manifest_unreadable".to_owned());
                            continue;
                        }
                    };
                    if app.app_id == 0 {
                        continue;
                    }
                    let Some(name) = app.name.as_deref().filter(|name| !name.trim().is_empty())
                    else {
                        continue;
                    };
                    let display_name = safe_display_name(name);
                    if display_name.is_empty() {
                        continue;
                    }
                    let product_id = app.app_id.to_string();
                    let resolved_path = library.resolve_app_dir(&app);
                    let path = match fs::canonicalize(&resolved_path) {
                        Ok(path) if path.starts_with(&library_root) && real_directory(&path) => {
                            path
                        }
                        _ => continue,
                    };
                    observations.push(ProviderObservation {
                        source: InstallSource::steam(),
                        product_id,
                        display_name,
                        path,
                        build_id: app.build_id.map(|build| build.to_string()),
                    });
                }
            }
        }
        let installations = self.record_provider_observations(observations)?;
        Ok((installations, warnings))
    }

    /// Discover installed entries from available local providers. Provider
    /// failures are returned as warnings so one unavailable launcher does not
    /// suppress observations from another provider.
    pub fn discover_known_providers(&mut self) -> ProviderDiscoveryOutcome {
        let mut outcome = ProviderDiscoveryOutcome::default();
        match self.discover_steam_with_warnings() {
            Ok((installations, warnings)) => {
                outcome.installations.extend(installations);
                outcome.warnings.extend(warnings);
            }
            Err(_) => outcome.warnings.push("steam_scan_failed".to_owned()),
        }

        let heroic = discover_heroic_observations();
        outcome.warnings.extend(heroic.warnings);
        if !heroic.observations.is_empty() {
            match self.record_provider_observations(heroic.observations) {
                Ok(installations) => outcome.installations.extend(installations),
                Err(_) => outcome
                    .warnings
                    .push("heroic_registry_update_failed".to_owned()),
            }
        }

        let epic_launcher = discover_epic_launcher_observations();
        outcome.warnings.extend(epic_launcher.warnings);
        if !epic_launcher.observations.is_empty() {
            match self.record_provider_observations(epic_launcher.observations) {
                Ok(installations) => outcome.installations.extend(installations),
                Err(_) => outcome
                    .warnings
                    .push("epic_launcher_registry_update_failed".to_owned()),
            }
        }
        outcome
            .installations
            .sort_by(|left, right| left.id.cmp(&right.id));
        outcome
            .installations
            .dedup_by(|left, right| left.id == right.id);
        outcome.warnings.sort();
        outcome.warnings.dedup();
        outcome
    }

    /// Run a product-owned, read-only adapter against one saved installation.
    /// A successful identity match is persisted with adapter provenance. A
    /// stale match from the same adapter is cleared when that adapter no longer
    /// recognizes the installation. Other adapter/runtime support facts are
    /// intentionally untouched.
    pub fn identify_with_adapter(
        &mut self,
        installation_id: &str,
        adapter: &impl GameIdentityAdapter,
    ) -> Result<GameInstallation, DiscoveryError> {
        self.ensure_available()?;
        self.reload()?;
        let adapter_id = adapter.id();
        let adapter_version = adapter.version();
        validate_adapter_metadata(adapter_id, adapter_version)?;

        let current = self
            .installations
            .get(installation_id)
            .cloned()
            .ok_or(DiscoveryError::InvalidPath)?;
        if !current.is_present()
            || fs::canonicalize(&current.path).ok().as_deref() != Some(current.path.as_path())
        {
            return Err(DiscoveryError::InvalidPath);
        }

        let identity = adapter.identify(&current.path);
        let mut updated = current.clone();
        match identity {
            Some(game_id) => {
                updated.game_id = Some(game_id.to_string());
                updated.identity_status = IdentityStatus::GameValidated;
                if !updated
                    .identity_evidence
                    .contains(&IdentityEvidence::GameAdapterMatch)
                {
                    updated
                        .identity_evidence
                        .push(IdentityEvidence::GameAdapterMatch);
                }
                updated.identity_adapter = Some(IdentityAdapterEvidence {
                    adapter_id: adapter_id.to_owned(),
                    adapter_version: adapter_version.to_owned(),
                });
            }
            None if current
                .identity_adapter
                .as_ref()
                .is_some_and(|evidence| evidence.adapter_id == adapter_id) =>
            {
                updated.game_id = None;
                updated.identity_adapter = None;
                updated
                    .identity_evidence
                    .retain(|evidence| *evidence != IdentityEvidence::GameAdapterMatch);
                updated.identity_status = if updated.source.as_str() == "manual" {
                    IdentityStatus::Unidentified
                } else {
                    IdentityStatus::ProviderReported
                };
            }
            None => return Ok(current),
        }

        validate_record(&updated)?;
        self.installations
            .insert(updated.id.clone(), updated.clone());
        if let Err(error) = self.save() {
            self.installations.insert(current.id.clone(), current);
            return Err(error);
        }
        Ok(updated)
    }

    /// Validate and persist one provider scan atomically. Provider adapters
    /// pass observations only; identity and runtime compatibility remain
    /// separate game-adapter decisions.
    pub fn record_provider_observations(
        &mut self,
        observations: impl IntoIterator<Item = ProviderObservation>,
    ) -> Result<Vec<GameInstallation>, DiscoveryError> {
        self.ensure_available()?;
        self.reload()?;
        let mut discovered = BTreeMap::<String, GameInstallation>::new();
        for observation in observations {
            let source_id = observation.source.as_str();
            if source_id == "manual" || !is_valid_source_id(source_id) {
                return Err(DiscoveryError::InvalidProviderObservation);
            }
            if !is_valid_product_id(&observation.product_id, source_id) {
                return Err(DiscoveryError::InvalidProviderObservation);
            }
            let display_name = safe_display_name(&observation.display_name);
            if display_name.is_empty() {
                return Err(DiscoveryError::InvalidProviderObservation);
            }
            let build_id = match observation.build_id {
                Some(build_id)
                    if !build_id.is_empty()
                        && build_id.len() <= 256
                        && !build_id.chars().any(char::is_control) =>
                {
                    Some(build_id)
                }
                Some(_) => return Err(DiscoveryError::InvalidProviderObservation),
                None => None,
            };
            let canonical_path = canonical_provider_path(&observation.path)?;
            let mut installation = GameInstallation {
                id: installation_id(source_id, &canonical_path),
                game_id: None,
                display_name,
                path: canonical_path,
                source: observation.source,
                provider_product_id: Some(observation.product_id),
                provider_build_id: build_id,
                identity_status: IdentityStatus::ProviderReported,
                identity_evidence: vec![
                    IdentityEvidence::ProviderProductId,
                    IdentityEvidence::ProviderDisplayName,
                ],
                identity_adapter: None,
                launch_options: InstallationLaunchOptions::default(),
            };
            let existing = self.installations.get(&installation.id);
            if let Some(existing) = existing.filter(|existing| existing.path == installation.path) {
                installation.launch_options = existing.launch_options.clone();
                if existing.identity_status == IdentityStatus::GameValidated
                    && existing.identity_adapter.is_some()
                {
                    installation.game_id = existing.game_id.clone();
                    installation.identity_status = IdentityStatus::GameValidated;
                    installation.identity_adapter = existing.identity_adapter.clone();
                    installation
                        .identity_evidence
                        .push(IdentityEvidence::GameAdapterMatch);
                }
            }
            validate_record(&installation)?;
            match discovered.entry(installation.id.clone()) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(installation);
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    let existing = slot.get();
                    let prefer_new = (existing.provider_build_id.is_none()
                        && installation.provider_build_id.is_some())
                        || (existing.provider_build_id == installation.provider_build_id
                            && installation.display_name.len() > existing.display_name.len());
                    if prefer_new {
                        slot.insert(installation);
                    }
                }
            }
        }
        let discovered = discovered.into_values().collect::<Vec<_>>();
        if discovered.is_empty() {
            return Ok(discovered);
        }
        let previous = self.installations.clone();
        for installation in &discovered {
            self.installations
                .insert(installation.id.clone(), installation.clone());
        }
        if let Err(error) = self.save() {
            self.installations = previous;
            return Err(error);
        }
        Ok(discovered)
    }

    pub fn add_manual(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<GameInstallation, DiscoveryError> {
        self.ensure_available()?;
        let path = path.as_ref();
        if path.as_os_str().is_empty() || path.to_string_lossy().len() > 32 * 1024 {
            return Err(DiscoveryError::InvalidPath);
        }
        let metadata = fs::symlink_metadata(path).map_err(|_| DiscoveryError::InvalidPath)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(DiscoveryError::InvalidPath);
        }
        let canonical_path = fs::canonicalize(path).map_err(|_| DiscoveryError::InvalidPath)?;
        let candidates = folders::candidates(&canonical_path)?;
        self.reload()?;
        let first = candidates
            .first()
            .ok_or(DiscoveryError::InvalidPath)?
            .id
            .clone();
        let mut added = Vec::new();
        for record in candidates {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.installations.entry(record.id.clone())
            {
                added.push(record.id.clone());
                entry.insert(record);
            }
        }
        let result = if added.is_empty() {
            Ok(())
        } else {
            self.save()
        };
        if let Err(error) = result {
            for id in added {
                self.installations.remove(&id);
            }
            return Err(error);
        }
        self.installations
            .get(&first)
            .cloned()
            .ok_or(DiscoveryError::InvalidPath)
    }

    pub fn remove(&mut self, id: &str) -> Result<bool, DiscoveryError> {
        self.reload()?;
        let Some(previous) = self.installations.remove(id) else {
            return Ok(false);
        };
        let previous_selected = self.selected_installation_id.clone();
        if previous_selected.as_deref() == Some(id) {
            self.selected_installation_id = None;
        }
        if let Err(error) = self.save() {
            self.installations.insert(id.to_owned(), previous);
            self.selected_installation_id = previous_selected;
            return Err(error);
        }
        Ok(true)
    }

    /// Validate and atomically persist custom launch options for one saved
    /// installation, returning the updated installation record.
    pub fn set_launch_options(
        &mut self,
        installation_id: &str,
        options: InstallationLaunchOptions,
    ) -> Result<GameInstallation, DiscoveryError> {
        self.ensure_available()?;
        self.reload()?;

        parse_launch_args(&options.custom_args)?;
        let custom_args = options.custom_args.trim().to_owned();
        let proton_dll_override = options
            .proton_dll_override
            .as_deref()
            .map(validate_dll_override)
            .transpose()?;

        let current = self
            .installations
            .get(installation_id)
            .cloned()
            .ok_or(DiscoveryError::InvalidPath)?;
        let mut updated = current.clone();
        updated.launch_options = InstallationLaunchOptions {
            custom_args,
            proton_dll_override,
        };
        validate_record(&updated)?;

        self.installations
            .insert(updated.id.clone(), updated.clone());
        if let Err(error) = self.save() {
            self.installations.insert(current.id.clone(), current);
            return Err(error);
        }
        Ok(updated)
    }

    fn save(&mut self) -> Result<(), DiscoveryError> {
        self.ensure_available()?;
        for installation in self.installations.values() {
            validate_record(installation)?;
        }
        ensure_real_directory(&self.root)?;
        match fs::symlink_metadata(&self.file) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(DiscoveryError::UnsafeRegistry);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(DiscoveryError::Io(error)),
            Ok(_) => {}
        }
        let lock = open_registry_lock(&self.root)?;
        FileExt::lock(&lock)?;
        let current_digest =
            read_registry_bytes(&self.file)?.map(|bytes| <[u8; 32]>::from(Sha256::digest(bytes)));
        if current_digest != self.file_digest {
            return Err(DiscoveryError::ConcurrentRegistryChange);
        }
        let bytes = serde_json::to_vec_pretty(&RegistryFile {
            schema_version: REGISTRY_SCHEMA_VERSION,
            installations: self.list(),
            selected_installation_id: self.selected_installation_id.clone(),
        })?;
        if bytes.len() as u64 > MAX_REGISTRY_BYTES {
            return Err(DiscoveryError::RegistryTooLarge {
                actual: bytes.len() as u64,
                limit: MAX_REGISTRY_BYTES,
            });
        }
        waypoint_domain::fs_atomic::write_atomic(&self.file, &bytes)?;
        self.file_digest = Some(Sha256::digest(&bytes).into());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
