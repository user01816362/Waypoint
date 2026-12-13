//! Provider observations and an explicit registry for user-selected installs.

mod folders;
mod providers;

pub use providers::{
    LocalProviderObservations, ProviderDiscoveryOutcome, discover_epic_launcher_observations,
    discover_heroic_observations,
};

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use fs4::FileExt;
use semver::Version as SemanticVersion;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use waypoint_domain::GameId;

const REGISTRY_SCHEMA_VERSION: u32 = 4;
const MAX_REGISTRY_BYTES: u64 = 4 * 1024 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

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

    pub fn can_open_through_steam(&self) -> bool {
        self.source.as_str() == "steam"
            && self
                .provider_product_id
                .as_deref()
                .and_then(|id| id.parse::<u32>().ok())
                .is_some_and(|id| id != 0)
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
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "game installation registry failed: {error}"),
            Self::Json(error) => write!(formatter, "game installation data is invalid: {error}"),
            Self::Steam(error) => write!(formatter, "Steam installation discovery failed: {error}"),
            Self::InvalidPath => formatter.write_str("selected game folder is unavailable or unsafe"),
            Self::InvalidProviderObservation => {
                formatter.write_str("game store returned invalid installation metadata")
            }
            Self::InvalidIdentityAdapter => {
                formatter.write_str("game identity adapter metadata or result is invalid")
            }
            Self::UnsafeRegistry => formatter.write_str("game installation registry path is unsafe"),
            Self::RegistryTooLarge { actual, limit } => {
                write!(formatter, "game installation registry is {actual} bytes; maximum is {limit}")
            }
            Self::ConcurrentRegistryChange => formatter.write_str(
                "game installation data changed in another Waypoint window; refresh the library and retry",
            ),
            Self::RegistryUnavailable => formatter.write_str(
                "game installation data is unavailable; existing registry data was left unchanged",
            ),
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
        let steam_dirs =
            steamlocate::locate_all().map_err(|error| DiscoveryError::Steam(error.to_string()))?;
        let mut observations = Vec::new();
        for steam_dir in steam_dirs {
            let libraries = steam_dir
                .libraries()
                .map_err(|error| DiscoveryError::Steam(error.to_string()))?;
            for library in libraries {
                let library = library.map_err(|error| DiscoveryError::Steam(error.to_string()))?;
                let library_root = match fs::canonicalize(library.path()) {
                    Ok(path) => path,
                    Err(_) => continue,
                };
                for app in library.apps() {
                    let app = app.map_err(|error| DiscoveryError::Steam(error.to_string()))?;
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
        self.record_provider_observations(observations)
    }

    /// Discover installed entries from available local providers. Provider
    /// failures are returned as warnings so one unavailable launcher does not
    /// suppress observations from another provider.
    pub fn discover_known_providers(&mut self) -> ProviderDiscoveryOutcome {
        let mut outcome = ProviderDiscoveryOutcome::default();
        match self.discover_steam() {
            Ok(installations) => outcome.installations.extend(installations),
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
            };
            if let Some(existing) = self.installations.get(&installation.id)
                && existing.path == installation.path
                && existing.identity_status == IdentityStatus::GameValidated
                && existing.identity_adapter.is_some()
            {
                installation.game_id = existing.game_id.clone();
                installation.identity_status = IdentityStatus::GameValidated;
                installation.identity_adapter = existing.identity_adapter.clone();
                installation
                    .identity_evidence
                    .push(IdentityEvidence::GameAdapterMatch);
            }
            validate_record(&installation)?;
            if let Some(previous) = discovered.insert(installation.id.clone(), installation.clone())
                && previous != installation
            {
                return Err(DiscoveryError::InvalidProviderObservation);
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
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = self.root.join(format!(
            "installations.{}.{}.{}.tmp",
            std::process::id(),
            timestamp,
            sequence
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&temporary);
            return Err(DiscoveryError::Io(error));
        }
        drop(file);
        if let Err(error) = fs::rename(&temporary, &self.file) {
            let _ = fs::remove_file(&temporary);
            return Err(DiscoveryError::Io(error));
        }
        self.file_digest = Some(Sha256::digest(&bytes).into());
        sync_directory(&self.root);
        Ok(())
    }
}

fn open_registry_lock(root: &Path) -> Result<File, DiscoveryError> {
    let lock_path = root.join("installations.lock");
    match fs::symlink_metadata(&lock_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(DiscoveryError::Io(error)),
        Ok(_) => {}
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    if !lock.metadata()?.is_file() {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok(lock)
}

type LoadedRegistry = (
    BTreeMap<String, GameInstallation>,
    Option<String>,
    Option<[u8; 32]>,
);

fn load_registry(path: &Path) -> Result<LoadedRegistry, DiscoveryError> {
    let Some(bytes) = read_registry_bytes(path)? else {
        return Ok((BTreeMap::new(), None, None));
    };
    let schema_version = serde_json::from_slice::<serde_json::Value>(&bytes)?
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .and_then(|version| u32::try_from(version).ok())
        .ok_or(DiscoveryError::UnsafeRegistry)?;
    let (records, selected_installation_id) = match schema_version {
        1 => migrate_v1(serde_json::from_slice::<RegistryFileV1>(&bytes)?)?,
        version @ (3 | REGISTRY_SCHEMA_VERSION) => {
            let registry: RegistryFile = serde_json::from_slice(&bytes)?;
            if registry.schema_version != version {
                return Err(DiscoveryError::UnsafeRegistry);
            }
            (registry.installations, registry.selected_installation_id)
        }
        _ => return Err(DiscoveryError::UnsafeRegistry),
    };
    let mut installations = BTreeMap::new();
    for installation in records {
        validate_record(&installation)?;
        if installations
            .insert(installation.id.clone(), installation)
            .is_some()
        {
            return Err(DiscoveryError::UnsafeRegistry);
        }
    }
    if selected_installation_id
        .as_ref()
        .is_some_and(|id| !installations.contains_key(id))
    {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok((
        installations,
        selected_installation_id,
        Some(Sha256::digest(bytes).into()),
    ))
}

fn migrate_v1(
    registry: RegistryFileV1,
) -> Result<(Vec<GameInstallation>, Option<String>), DiscoveryError> {
    if registry.schema_version != 1 {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    let old_selected_id = registry.selected_installation_id;
    let mut selected_installation_id = None;
    let mut installations = Vec::with_capacity(registry.installations.len());
    let mut legacy_ids = BTreeSet::new();
    for old in registry.installations {
        if old.id.is_empty()
            || old.id.len() > 256
            || old.id.chars().any(char::is_control)
            || !legacy_ids.insert(old.id.clone())
            || old.game_id.trim().is_empty()
            || old.game_id.len() > 80
            || old.display_name.trim().is_empty()
            || old.display_name.len() > 256
            || !old.path.is_absolute()
        {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        let new_id = installation_id(old.source.as_str(), &old.path);
        if old_selected_id.as_deref() == Some(old.id.as_str()) {
            selected_installation_id = Some(new_id.clone());
        }
        if old.identity_evidence.is_empty()
            || !old.identity_evidence.iter().all(|evidence| {
                matches!(
                    evidence,
                    IdentityEvidenceV1::SteamAppId
                        | IdentityEvidenceV1::SteamDisplayName
                        | IdentityEvidenceV1::ExpectedExecutableFilename
                        | IdentityEvidenceV1::UnityDataDirectory
                        | IdentityEvidenceV1::ExpectedMacApplicationBundleName
                        | IdentityEvidenceV1::MacBundleMetadataFile
                )
            })
        {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        let (
            display_name,
            provider_product_id,
            provider_build_id,
            identity_status,
            identity_evidence,
        ) = match old.source.as_str() {
            "steam" => {
                let Some(app_id) = old.steam_app_id.filter(|id| *id != 0) else {
                    return Err(DiscoveryError::UnsafeRegistry);
                };
                let had_app_id = old
                    .identity_evidence
                    .iter()
                    .any(|evidence| matches!(evidence, IdentityEvidenceV1::SteamAppId));
                let had_name = old
                    .identity_evidence
                    .iter()
                    .any(|evidence| matches!(evidence, IdentityEvidenceV1::SteamDisplayName));
                if !had_app_id || !had_name {
                    return Err(DiscoveryError::UnsafeRegistry);
                }
                (
                    safe_display_name(&old.display_name),
                    Some(app_id.to_string()),
                    old.game_build,
                    IdentityStatus::ProviderReported,
                    vec![
                        IdentityEvidence::ProviderProductId,
                        IdentityEvidence::ProviderDisplayName,
                    ],
                )
            }
            "manual" => {
                let has_store_evidence = old.identity_evidence.iter().any(|evidence| {
                    matches!(
                        evidence,
                        IdentityEvidenceV1::SteamAppId | IdentityEvidenceV1::SteamDisplayName
                    )
                });
                if old.steam_app_id.is_some() || old.game_build.is_some() || has_store_evidence {
                    return Err(DiscoveryError::UnsafeRegistry);
                }
                (
                    old.path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(safe_display_name)
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "Unidentified folder".to_owned()),
                    None,
                    None,
                    IdentityStatus::Unidentified,
                    vec![IdentityEvidence::UserSelectedFolder],
                )
            }
            _ => return Err(DiscoveryError::UnsafeRegistry),
        };
        installations.push(GameInstallation {
            id: new_id,
            game_id: None,
            display_name,
            path: old.path,
            source: old.source,
            provider_product_id,
            provider_build_id,
            identity_status,
            identity_evidence,
            identity_adapter: None,
        });
    }
    if old_selected_id.is_some() && selected_installation_id.is_none() {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok((installations, selected_installation_id))
}

fn read_registry_bytes(path: &Path) -> Result<Option<Vec<u8>>, DiscoveryError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(DiscoveryError::Io(error)),
    };
    if metadata.len() > MAX_REGISTRY_BYTES {
        return Err(DiscoveryError::RegistryTooLarge {
            actual: metadata.len(),
            limit: MAX_REGISTRY_BYTES,
        });
    }
    let file = File::open(path)?;
    let opened_metadata = file.metadata()?;
    if !opened_metadata.is_file() {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    if opened_metadata.len() > MAX_REGISTRY_BYTES {
        return Err(DiscoveryError::RegistryTooLarge {
            actual: opened_metadata.len(),
            limit: MAX_REGISTRY_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(opened_metadata.len() as usize);
    file.take(MAX_REGISTRY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(DiscoveryError::RegistryTooLarge {
            actual: bytes.len() as u64,
            limit: MAX_REGISTRY_BYTES,
        });
    }
    Ok(Some(bytes))
}

fn validate_record(installation: &GameInstallation) -> Result<(), DiscoveryError> {
    let unique_evidence = installation
        .identity_evidence
        .iter()
        .collect::<BTreeSet<_>>();
    let source = installation.source.as_str();
    let valid_source_id = is_valid_source_id(source);
    let valid_source_record = if source == "manual" {
        installation.provider_product_id.is_none() && installation.provider_build_id.is_none()
    } else {
        installation
            .provider_product_id
            .as_deref()
            .is_some_and(|id| is_valid_product_id(id, source))
            && installation
                .provider_build_id
                .as_deref()
                .is_none_or(|build| {
                    !build.is_empty() && build.len() <= 256 && !build.chars().any(char::is_control)
                })
    };
    let has_adapter_match = installation
        .identity_evidence
        .contains(&IdentityEvidence::GameAdapterMatch);
    let has_provider_evidence = installation
        .identity_evidence
        .contains(&IdentityEvidence::ProviderProductId)
        && installation
            .identity_evidence
            .contains(&IdentityEvidence::ProviderDisplayName);
    let has_user_evidence = installation
        .identity_evidence
        .contains(&IdentityEvidence::UserSelectedFolder);
    let valid_identity = match installation.identity_status {
        IdentityStatus::Unidentified => {
            source == "manual"
                && installation.game_id.is_none()
                && installation.identity_adapter.is_none()
                && !has_adapter_match
                && !has_provider_evidence
                && has_user_evidence
                && installation.identity_evidence == [IdentityEvidence::UserSelectedFolder]
        }
        IdentityStatus::ProviderReported => {
            source != "manual"
                && installation.game_id.is_none()
                && installation.identity_adapter.is_none()
                && !has_adapter_match
                && has_provider_evidence
                && !has_user_evidence
        }
        IdentityStatus::GameValidated => {
            let valid_game_id = installation
                .game_id
                .as_deref()
                .is_some_and(|game_id| GameId::new(game_id).is_ok());
            let valid_adapter = installation
                .identity_adapter
                .as_ref()
                .is_some_and(|adapter| {
                    validate_adapter_metadata(&adapter.adapter_id, &adapter.adapter_version).is_ok()
                });
            let source_evidence = if source == "manual" {
                has_user_evidence && !has_provider_evidence
            } else {
                has_provider_evidence && !has_user_evidence
            };
            valid_game_id && valid_adapter && has_adapter_match && source_evidence
        }
    };
    if !valid_source_id
        || installation.display_name.trim().is_empty()
        || installation.display_name.len() > 256
        || installation.display_name.chars().any(char::is_control)
        || installation.id != installation_id(source, &installation.path)
        || installation.path.as_os_str().is_empty()
        || !installation.path.is_absolute()
        || installation.path.to_string_lossy().len() > 32 * 1024
        || installation.identity_evidence.is_empty()
        || unique_evidence.len() != installation.identity_evidence.len()
        || !valid_source_record
        || !valid_identity
    {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok(())
}

fn validate_adapter_metadata(
    adapter_id: &str,
    adapter_version: &str,
) -> Result<(), DiscoveryError> {
    if !is_valid_source_id(adapter_id)
        || SemanticVersion::parse(adapter_version).is_err()
        || adapter_version.len() > 64
    {
        return Err(DiscoveryError::InvalidIdentityAdapter);
    }
    Ok(())
}

fn is_valid_source_id(value: &str) -> bool {
    let Some(first) = value.as_bytes().first() else {
        return false;
    };
    value.len() <= 64
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

fn is_valid_product_id(value: &str, source: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        && (source != "steam" || value.parse::<u32>().is_ok_and(|number| number != 0))
}

fn installation_id(source: &str, path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update([0]);
    hasher.update(path.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    format!("install-{}", &hex_lower(&digest)[..24])
}

fn canonical_provider_path(path: &Path) -> Result<PathBuf, DiscoveryError> {
    if path.as_os_str().is_empty() || path.to_string_lossy().len() > 32 * 1024 {
        return Err(DiscoveryError::InvalidProviderObservation);
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|_| DiscoveryError::InvalidProviderObservation)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(DiscoveryError::InvalidProviderObservation);
    }
    let canonical =
        fs::canonicalize(path).map_err(|_| DiscoveryError::InvalidProviderObservation)?;
    if !real_directory(&canonical) {
        return Err(DiscoveryError::InvalidProviderObservation);
    }
    Ok(canonical)
}

fn safe_display_name(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_control())
        .take(256)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(HEX[(byte >> 4) as usize]));
        result.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    result
}

fn real_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
}

fn ensure_real_directory(path: &Path) -> Result<(), DiscoveryError> {
    let metadata = fs::symlink_metadata(path).map_err(DiscoveryError::Io)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok(())
}

#[cfg(unix)]
fn sync_directory(path: &Path) {
    if let Ok(directory) = fs::File::open(path) {
        let _ = directory.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_directory(_path: &Path) {}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::{
        DiscoveryError, GameIdentityAdapter, IdentityEvidence, IdentityStatus, InstallSource,
        InstallationRegistry, ProviderObservation, hex_lower, installation_id, is_valid_product_id,
        validate_record,
    };
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use waypoint_domain::GameId;

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

    fn temporary_root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "waypoint-discovery-{label}-{}-{}",
            std::process::id(),
            TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create test root");
        path
    }

    #[test]
    fn library_scan_groups_programs_and_stops_at_application_bundles() {
        let root = temporary_root("collection");
        let games = root.join("Games");
        let app = games.join("Example/Example.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/Info.plist"), b"fixture").unwrap();
        fs::create_dir_all(games.join("Another")).unwrap();
        for exe in ["Another.exe", "launcher.exe"] {
            fs::write(games.join("Another").join(exe), b"fixture").unwrap();
        }
        let mut registry = InstallationRegistry::open(root.join("data")).unwrap();
        registry.add_manual(&games).unwrap();
        let direct = registry.add_manual(&app).unwrap();
        assert_eq!(direct.display_name, "Example");
        assert_eq!(registry.list().len(), 2);
        assert!(registry.list().iter().all(|item| item.game_id.is_none()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manual_folders_remain_unidentified_and_removal_only_changes_waypoint_data() {
        let root = temporary_root("registry");
        let game = root.join("game");
        fs::create_dir(&game).expect("create game directory");
        fs::write(game.join("game.bin"), b"fixture").expect("write game fixture");

        let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
        let installation = registry.add_manual(&game).expect("add game install");
        assert!(installation.is_present());
        assert_eq!(installation.identity_status, IdentityStatus::Unidentified);
        assert_eq!(installation.game_id, None);
        assert_eq!(registry.selected_id(), None);
        registry
            .select(&installation.id)
            .expect("select installation");

        let mut reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
        assert_eq!(reloaded.selected_id(), Some(installation.id.as_str()));
        assert!(
            reloaded
                .remove(&installation.id)
                .expect("remove registry entry")
        );
        assert!(
            game.join("game.bin").is_file(),
            "removing a library entry must leave game files untouched"
        );

        fs::remove_dir_all(root).expect("remove test root");
    }

    #[test]
    fn bundled_identity_adapter_can_promote_and_revoke_identity_with_provenance() {
        struct ExampleAdapter(bool);

        impl GameIdentityAdapter for ExampleAdapter {
            fn id(&self) -> &str {
                "example-adapter"
            }

            fn version(&self) -> &str {
                "1.2.3"
            }

            fn identify(&self, _installation_path: &std::path::Path) -> Option<GameId> {
                self.0
                    .then(|| GameId::new("example-game").expect("valid game ID"))
            }
        }

        let root = temporary_root("adapter-identity");
        let game = root.join("game");
        fs::create_dir(&game).expect("create game directory");
        let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
        let source = InstallSource::provider("test-store").expect("valid source");
        let installation = registry
            .record_provider_observations([ProviderObservation {
                source: source.clone(),
                product_id: "product-42".to_owned(),
                display_name: "Example title".to_owned(),
                path: game.clone(),
                build_id: None,
            }])
            .expect("record provider installation")
            .remove(0);
        let identified = registry
            .identify_with_adapter(&installation.id, &ExampleAdapter(true))
            .expect("adapter identity is persisted");
        assert_eq!(identified.game_id.as_deref(), Some("example-game"));
        assert_eq!(identified.identity_status, IdentityStatus::GameValidated);
        assert!(
            identified
                .identity_evidence
                .contains(&IdentityEvidence::GameAdapterMatch)
        );
        assert_eq!(
            identified.identity_adapter.as_ref().unwrap().adapter_id,
            "example-adapter"
        );
        assert!(validate_record(&identified).is_ok());

        let persisted =
            InstallationRegistry::open(root.join("data")).expect("reload verified identity");
        assert_eq!(persisted.list(), [identified]);

        let mut registry = persisted;
        let rediscovered = registry
            .record_provider_observations([ProviderObservation {
                source: source.clone(),
                product_id: "product-42".to_owned(),
                display_name: "Example title".to_owned(),
                path: game.clone(),
                build_id: Some("build-2".to_owned()),
            }])
            .expect("refresh store metadata");
        assert_eq!(
            rediscovered[0].identity_status,
            IdentityStatus::GameValidated
        );
        assert_eq!(rediscovered[0].game_id.as_deref(), Some("example-game"));

        let reset = registry
            .identify_with_adapter(&installation.id, &ExampleAdapter(false))
            .expect("stale identity is cleared");
        assert_eq!(reset.identity_status, IdentityStatus::ProviderReported);
        assert_eq!(reset.game_id, None);
        assert_eq!(reset.identity_adapter, None);
        assert!(
            !reset
                .identity_evidence
                .contains(&IdentityEvidence::GameAdapterMatch)
        );

        fs::remove_dir_all(root).expect("remove test root");
    }

    #[test]
    fn provider_observations_use_validated_provider_neutral_ids() {
        let root = temporary_root("provider-id");
        let game = root.join("install");
        fs::create_dir(&game).expect("create game directory");
        let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
        let source = InstallSource::provider("gog-galaxy").expect("valid provider id");
        let discovered = registry
            .record_provider_observations([ProviderObservation {
                source,
                product_id: "product-42".to_owned(),
                display_name: "Example title".to_owned(),
                path: game.clone(),
                build_id: None,
            }])
            .expect("record provider observation");
        assert_eq!(discovered.len(), 1);
        let installation = &discovered[0];
        assert!(validate_record(installation).is_ok());
        assert_ne!(
            installation.id,
            installation_id("steam", &installation.path)
        );
        assert_eq!(installation.game_id, None);
        assert_eq!(
            installation.identity_status,
            IdentityStatus::ProviderReported
        );
        assert!(!is_valid_product_id("product id", "gog-galaxy"));
        assert!(InstallSource::provider("Bad Source").is_none());
        assert!(InstallSource::provider("manual").is_none());

        let mut reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
        assert_eq!(reloaded.list(), discovered);
        assert!(matches!(
            reloaded.record_provider_observations([ProviderObservation {
                source: InstallSource::provider("epic").expect("valid provider"),
                product_id: "bad id".to_owned(),
                display_name: "Invalid product".to_owned(),
                path: game,
                build_id: None,
            }]),
            Err(DiscoveryError::InvalidProviderObservation)
        ));
        assert_eq!(
            reloaded.list(),
            discovered,
            "invalid scans do not change the registry"
        );

        fs::remove_dir_all(root).expect("remove test root");
    }

    #[test]
    fn registry_migrates_the_previous_schema_without_preserving_unverified_identity_claims() {
        let root = temporary_root("migration");
        let data = root.join("data");
        fs::create_dir(&data).expect("create data directory");
        let game = root.join("selected-game");
        fs::create_dir(&game).expect("create selected folder");
        let old_id = format!(
            "legacy-install-{}",
            &hex_lower(&Sha256::digest(game.to_string_lossy().as_bytes()))[..24]
        );
        let old_record = json!({
            "schema_version": 1,
            "installations": [{
                "id": old_id,
                "game_id": "example-game",
                "display_name": "Example Game",
                "path": game,
                "source": "manual",
                "steam_app_id": null,
                "game_build": null,
                "identity_evidence": ["expected-executable-filename", "unity-data-directory"]
            }],
            "selected_installation_id": old_id
        });
        fs::write(
            data.join("installations.json"),
            serde_json::to_vec(&old_record).expect("encode v1 registry"),
        )
        .expect("write v1 registry");

        let mut registry = InstallationRegistry::open(&data).expect("open migrated registry");
        let installations = registry.list();
        assert_eq!(installations.len(), 1);
        let migrated = &installations[0];
        assert_eq!(migrated.id, installation_id("manual", &game));
        assert_eq!(migrated.game_id, None);
        assert_eq!(migrated.identity_status, IdentityStatus::Unidentified);
        assert_eq!(registry.selected_id(), Some(migrated.id.as_str()));
        registry
            .select(&migrated.id)
            .expect("persist migrated registry");
        let saved: serde_json::Value = serde_json::from_slice(
            &fs::read(data.join("installations.json")).expect("read migrated registry"),
        )
        .expect("parse migrated registry");
        assert_eq!(
            saved
                .get("schema_version")
                .and_then(serde_json::Value::as_u64),
            Some(4)
        );

        fs::remove_dir_all(root).expect("remove test root");
    }

    #[test]
    fn manual_selection_rejects_files_and_symlink_directories() {
        let root = temporary_root("invalid");
        let file_path = root.join("not-a-folder");
        fs::write(&file_path, b"file").expect("write fixture file");
        let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
        assert!(matches!(
            registry.add_manual(&file_path),
            Err(DiscoveryError::InvalidPath)
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = root.join("target");
            let link = root.join("link");
            fs::create_dir(&target).expect("create target");
            symlink(&target, &link).expect("create symlink");
            assert!(matches!(
                registry.add_manual(&link),
                Err(DiscoveryError::InvalidPath)
            ));
        }
        fs::remove_dir_all(root).expect("remove test root");
    }

    #[cfg(unix)]
    #[test]
    fn registry_root_rejects_symlinks() {
        use std::os::unix::fs::symlink;

        let root = temporary_root("symlink");
        let target = root.join("target");
        let redirected = root.join("redirected");
        fs::create_dir(&target).expect("create target directory");
        symlink(&target, &redirected).expect("create registry symlink");

        assert!(matches!(
            InstallationRegistry::open(&redirected),
            Err(DiscoveryError::UnsafeRegistry)
        ));
        assert_eq!(fs::read_dir(&target).expect("read target").count(), 0);

        fs::remove_dir_all(root).expect("remove test root");
    }

    #[test]
    fn manual_path_length_is_rejected_before_filesystem_access() {
        let root = temporary_root("long-path");
        let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
        let oversized = PathBuf::from(format!("/{}", "a".repeat(32 * 1024)));
        assert!(matches!(
            registry.add_manual(oversized),
            Err(DiscoveryError::InvalidPath)
        ));
        fs::remove_dir_all(root).expect("remove test root");
    }
}
