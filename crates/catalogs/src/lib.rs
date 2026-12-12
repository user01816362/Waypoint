//! Catalog source management, bounded metadata validation, cached offline search.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

use semver::{Version as SemverVersion, VersionReq};
use serde::{Deserialize, Serialize};
use url::Url;
use waypoint_domain::{CatalogId, DomainError, GameId, PackageId, Version, validate_sha256};
use waypoint_network::{HttpsClient, NetworkError};

mod resolution;

pub use resolution::{PlannedRelease, ResolutionError, ResolutionPlan, ResolutionSnapshot};

pub const CATALOG_SCHEMA_VERSION: u32 = 1;
pub const MAX_CATALOG_SOURCE_BYTES: usize = 1024 * 1024;
pub const MAX_CATALOG_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_CATALOG_SOURCES: usize = 1_000;
pub const MAX_CATALOG_PACKAGES: usize = 50_000;
pub const MAX_CATALOG_ARTIFACT_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_SEARCH_QUERY_BYTES: usize = 256;
pub const DEFAULT_CACHE_TTL_SECONDS: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetOperatingSystem {
    Windows,
    MacOs,
    Linux,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetArchitecture {
    X86_64,
    Aarch64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CatalogOrigin {
    Included,
    UserAdded,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogSource {
    pub id: CatalogId,
    pub name: String,
    pub index_url: String,
    pub origin: CatalogOrigin,
    pub enabled: bool,
}

impl CatalogSource {
    pub fn included(
        id: CatalogId,
        name: impl Into<String>,
        index_url: impl Into<String>,
    ) -> Result<Self, CatalogError> {
        let source = Self {
            id,
            name: name.into(),
            index_url: index_url.into(),
            origin: CatalogOrigin::Included,
            enabled: true,
        };
        source.validate()?;
        Ok(source)
    }

    pub fn user_added(
        id: CatalogId,
        name: impl Into<String>,
        index_url: impl Into<String>,
        user_confirmed: bool,
    ) -> Result<Self, CatalogError> {
        if !user_confirmed {
            return Err(CatalogError::ConfirmationRequired);
        }
        let source = Self {
            id,
            name: name.into(),
            index_url: index_url.into(),
            origin: CatalogOrigin::UserAdded,
            enabled: true,
        };
        source.validate()?;
        Ok(source)
    }

    pub fn validate(&self) -> Result<Url, CatalogError> {
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.name.chars().any(char::is_control)
        {
            return Err(CatalogError::InvalidSource("catalog name is invalid"));
        }
        let url = Url::parse(&self.index_url)
            .map_err(|_| CatalogError::InvalidSource("catalog URL is invalid"))?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(CatalogError::InvalidSource(
                "catalog URL must use HTTPS, have a host, and contain no credentials or fragment",
            ));
        }
        Ok(url)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogIndex {
    pub schema_version: u32,
    pub catalog_id: CatalogId,
    pub generated_at_unix_seconds: u64,
    pub packages: Vec<PackageListing>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageListing {
    pub id: PackageId,
    pub name: String,
    pub author: String,
    pub description: String,
    pub readme_url: Option<String>,
    pub releases: Vec<PackageRelease>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageRelease {
    pub version: Version,
    pub release_notes: String,
    pub dependencies: Vec<PackageDependency>,
    pub conflicts: Vec<PackageId>,
    pub targets: Vec<GameTarget>,
    pub artifacts: Vec<DownloadArtifact>,
}

/// Return the newest release versions using semantic version precedence.
/// Catalog indexes are validated before being made available to the manager.
pub fn latest_release_versions(
    releases: &[PackageRelease],
    limit: usize,
) -> Result<Vec<Version>, CatalogError> {
    let mut versions = releases
        .iter()
        .map(|release| {
            SemverVersion::parse(release.version.as_str())
                .map(|semantic| (semantic, release.version.clone()))
                .map_err(|_| {
                    CatalogError::InvalidIndex("release version is not semantic versioning")
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    versions.sort_by(|left, right| {
        SemverVersion::cmp_precedence(&right.0, &left.0).then_with(|| right.1.cmp(&left.1))
    });
    Ok(versions
        .into_iter()
        .take(limit)
        .map(|(_, version)| version)
        .collect())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageDependency {
    pub package_id: PackageId,
    pub version_requirement: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameTarget {
    pub game_id: GameId,
    pub game_builds: Vec<String>,
    pub runtimes: Vec<String>,
    pub operating_system: TargetOperatingSystem,
    pub architecture: TargetArchitecture,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadArtifact {
    pub filename: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub operating_system: TargetOperatingSystem,
    pub architecture: TargetArchitecture,
}

impl CatalogIndex {
    pub fn from_json(bytes: &[u8]) -> Result<Self, CatalogError> {
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_BYTES,
            });
        }
        let index: Self = serde_json::from_slice(bytes)?;
        index.validate()?;
        Ok(index)
    }

    pub fn validate(&self) -> Result<(), CatalogError> {
        if self.schema_version != CATALOG_SCHEMA_VERSION {
            return Err(CatalogError::InvalidIndex("unsupported schema version"));
        }
        if self.packages.len() > MAX_CATALOG_PACKAGES {
            return Err(CatalogError::TooManyPackages);
        }
        let mut package_ids = BTreeSet::new();
        for package in &self.packages {
            if !package_ids.insert(&package.id) {
                return Err(CatalogError::InvalidIndex("duplicate package ID"));
            }
            validate_text(&package.name, 256, "package name")?;
            validate_text(&package.author, 128, "package author")?;
            if package.description.len() > 64 * 1024 || package.releases.is_empty() {
                return Err(CatalogError::InvalidIndex(
                    "package description is too long or package has no releases",
                ));
            }
            if let Some(readme_url) = &package.readme_url {
                validate_https_url(readme_url)?;
            }
            let mut versions = BTreeSet::new();
            for release in &package.releases {
                if !versions.insert(&release.version) {
                    return Err(CatalogError::InvalidIndex(
                        "duplicate package release version",
                    ));
                }
                SemverVersion::parse(release.version.as_str()).map_err(|_| {
                    CatalogError::InvalidIndex("release version is not semantic versioning")
                })?;
                if release.release_notes.len() > 64 * 1024 {
                    return Err(CatalogError::InvalidIndex("release notes are too long"));
                }
                validate_dependencies(&release.dependencies, &package.id)?;
                validate_unique_ids(&release.conflicts, &package.id)?;
                let dependency_set: BTreeSet<_> = release
                    .dependencies
                    .iter()
                    .map(|dependency| &dependency.package_id)
                    .collect();
                if release
                    .conflicts
                    .iter()
                    .any(|id| dependency_set.contains(id))
                {
                    return Err(CatalogError::InvalidIndex(
                        "a package cannot both require and conflict with the same package",
                    ));
                }
                let mut targets = BTreeSet::new();
                for target in &release.targets {
                    if !targets.insert((
                        &target.game_id,
                        target.operating_system,
                        target.architecture,
                    )) {
                        return Err(CatalogError::InvalidIndex("duplicate game target"));
                    }
                    for build in &target.game_builds {
                        validate_text(build, 128, "game build")?;
                    }
                    for runtime in &target.runtimes {
                        validate_text(runtime, 128, "runtime")?;
                    }
                }
                if release.artifacts.is_empty() || release.artifacts.len() > 256 {
                    return Err(CatalogError::InvalidIndex(
                        "release must contain between 1 and 256 artifacts",
                    ));
                }
                let mut artifact_targets = BTreeSet::new();
                for artifact in &release.artifacts {
                    if !artifact_targets.insert((artifact.operating_system, artifact.architecture))
                    {
                        return Err(CatalogError::InvalidIndex(
                            "release contains more than one artifact for a platform and architecture",
                        ));
                    }
                    validate_filename(&artifact.filename)?;
                    validate_https_url(&artifact.download_url)?;
                    if artifact.size_bytes == 0 || artifact.size_bytes > MAX_CATALOG_ARTIFACT_BYTES
                    {
                        return Err(CatalogError::InvalidIndex(
                            "artifact size must be positive and within the download limit",
                        ));
                    }
                    validate_sha256(&artifact.sha256)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CachedCatalog {
    pub index: CatalogIndex,
    pub fetched_at_unix_seconds: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogSourcesDocument {
    schema_version: u32,
    sources: Vec<CatalogSource>,
}

impl CachedCatalog {
    pub fn freshness(&self, now_unix_seconds: u64, ttl_seconds: u64) -> CacheFreshness {
        if now_unix_seconds < self.fetched_at_unix_seconds {
            return CacheFreshness::ClockSkew;
        }
        let age_seconds = now_unix_seconds - self.fetched_at_unix_seconds;
        if age_seconds <= ttl_seconds {
            CacheFreshness::Fresh { age_seconds }
        } else {
            CacheFreshness::Stale { age_seconds }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CacheFreshness {
    Fresh { age_seconds: u64 },
    Stale { age_seconds: u64 },
    ClockSkew,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstalledFilter {
    All,
    Installed,
    Available,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageSearch {
    pub text: String,
    pub source: Option<CatalogId>,
    pub game: Option<GameId>,
    pub installed: BTreeSet<PackageId>,
    pub installed_filter: InstalledFilter,
}

impl Default for PackageSearch {
    fn default() -> Self {
        Self {
            text: String::new(),
            source: None,
            game: None,
            installed: BTreeSet::new(),
            installed_filter: InstalledFilter::All,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageSearchHit<'a> {
    pub catalog: &'a CatalogId,
    pub origin: CatalogOrigin,
    pub freshness: CacheFreshness,
    pub package: &'a PackageListing,
}

#[derive(Debug)]
pub enum CatalogError {
    Json(serde_json::Error),
    Domain(DomainError),
    TooLarge {
        actual: usize,
        limit: usize,
    },
    TooManyPackages,
    ConfirmationRequired,
    SourceNotFound(CatalogId),
    SourceAlreadyExists(CatalogId),
    DisabledSource(CatalogId),
    CatalogMismatch {
        expected: CatalogId,
        actual: CatalogId,
    },
    InvalidSource(&'static str),
    InvalidIndex(&'static str),
    InvalidState(&'static str),
}

#[derive(Debug)]
pub enum CatalogFetchError {
    Catalog(CatalogError),
    Network(NetworkError),
    Artifact(NetworkError),
}

impl std::fmt::Display for CatalogFetchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Catalog(error) => write!(formatter, "catalog could not be refreshed: {error}"),
            Self::Network(error) => write!(formatter, "catalog could not be refreshed: {error}"),
            Self::Artifact(error) => write!(formatter, "catalog artifact download failed: {error}"),
        }
    }
}

impl std::error::Error for CatalogFetchError {}

impl From<CatalogError> for CatalogFetchError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<NetworkError> for CatalogFetchError {
    fn from(error: NetworkError) -> Self {
        Self::Network(error)
    }
}

/// Network work runs on a manager worker thread; callers should not invoke this
/// blocking API from a native UI event loop.
pub struct CatalogFetcher {
    client: HttpsClient,
}

impl CatalogFetcher {
    pub fn new() -> Result<Self, CatalogFetchError> {
        Ok(Self {
            client: HttpsClient::new()?,
        })
    }

    pub fn fetch_index(&self, source: &CatalogSource) -> Result<CatalogIndex, CatalogFetchError> {
        let url = source.validate()?;
        if !source.enabled {
            return Err(CatalogError::DisabledSource(source.id.clone()).into());
        }
        let bytes = self.client.get_bounded(&url, MAX_CATALOG_BYTES as u64)?;
        let index = CatalogIndex::from_json(&bytes)?;
        if index.catalog_id != source.id {
            return Err(CatalogError::CatalogMismatch {
                expected: source.id.clone(),
                actual: index.catalog_id,
            }
            .into());
        }
        Ok(index)
    }

    /// Stream one validated catalog artifact directly to a bounded destination.
    /// Redirects are not followed: catalog metadata must name the final HTTPS
    /// download URL so the user-approved source cannot redirect the manager to
    /// an unrelated host.
    pub fn stream_artifact<W: Write>(
        &self,
        artifact: &DownloadArtifact,
        output: &mut W,
    ) -> Result<u64, CatalogFetchError> {
        validate_https_url(&artifact.download_url)?;
        validate_sha256(&artifact.sha256).map_err(CatalogError::Domain)?;
        if artifact.size_bytes == 0 || artifact.size_bytes > MAX_CATALOG_ARTIFACT_BYTES {
            return Err(
                CatalogError::InvalidIndex("artifact size is outside the download limit").into(),
            );
        }
        let url = Url::parse(&artifact.download_url)
            .map_err(|_| CatalogError::InvalidIndex("artifact URL is invalid"))?;
        self.client
            .get_bounded_to(&url, artifact.size_bytes, &[], output)
            .map_err(CatalogFetchError::Artifact)
    }
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "catalog index is invalid: {error}"),
            Self::Domain(error) => write!(formatter, "catalog index is invalid: {error}"),
            Self::TooLarge { actual, limit } => {
                write!(
                    formatter,
                    "catalog index is {actual} bytes; limit is {limit}"
                )
            }
            Self::TooManyPackages => formatter.write_str("catalog contains too many packages"),
            Self::ConfirmationRequired => {
                formatter.write_str("adding a custom catalog requires explicit user confirmation")
            }
            Self::SourceNotFound(id) => write!(formatter, "catalog source {id} was not found"),
            Self::SourceAlreadyExists(id) => {
                write!(formatter, "catalog source {id} already exists")
            }
            Self::DisabledSource(id) => write!(formatter, "catalog source {id} is disabled"),
            Self::CatalogMismatch { expected, actual } => {
                write!(
                    formatter,
                    "catalog returned ID {actual}; expected {expected}"
                )
            }
            Self::InvalidSource(reason) => write!(formatter, "catalog source is invalid: {reason}"),
            Self::InvalidIndex(reason) => write!(formatter, "catalog index is invalid: {reason}"),
            Self::InvalidState(reason) => {
                write!(formatter, "catalog cache state is invalid: {reason}")
            }
        }
    }
}

impl std::error::Error for CatalogError {}

impl From<serde_json::Error> for CatalogError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<DomainError> for CatalogError {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

/// Catalog state is passed into/out of persistence and network adapters. This
/// module owns validation and search; it does not own an HTTP stack or secrets.
#[derive(Default)]
pub struct CatalogManager {
    sources: BTreeMap<CatalogId, CatalogSource>,
    cache: BTreeMap<CatalogId, CachedCatalog>,
}

impl CatalogManager {
    pub fn sources_from_json(bytes: &[u8]) -> Result<Self, CatalogError> {
        if bytes.len() > MAX_CATALOG_SOURCE_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_SOURCE_BYTES,
            });
        }
        let document: CatalogSourcesDocument = serde_json::from_slice(bytes)?;
        if document.schema_version != CATALOG_SCHEMA_VERSION
            || document.sources.len() > MAX_CATALOG_SOURCES
        {
            return Err(CatalogError::InvalidState(
                "unsupported source-list version or too many sources",
            ));
        }
        let mut manager = Self::default();
        for source in document.sources {
            match source.origin {
                CatalogOrigin::Included => manager.add_included_source(source)?,
                CatalogOrigin::UserAdded => manager.add_custom_source(source)?,
            }
        }
        Ok(manager)
    }

    pub fn sources_to_json(&self) -> Result<Vec<u8>, CatalogError> {
        let document = CatalogSourcesDocument {
            schema_version: CATALOG_SCHEMA_VERSION,
            sources: self.sources.values().cloned().collect(),
        };
        let bytes = serde_json::to_vec_pretty(&document)?;
        if bytes.len() > MAX_CATALOG_SOURCE_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_SOURCE_BYTES,
            });
        }
        Ok(bytes)
    }

    pub fn add_included_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        if source.origin != CatalogOrigin::Included {
            return Err(CatalogError::InvalidSource(
                "included-source registration requires included provenance",
            ));
        }
        self.insert_source(source)
    }

    pub fn add_custom_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        if source.origin != CatalogOrigin::UserAdded {
            return Err(CatalogError::InvalidSource(
                "custom-source registration requires user-added provenance",
            ));
        }
        self.insert_source(source)
    }

    pub fn remove_custom_source(&mut self, id: &CatalogId) -> Result<(), CatalogError> {
        let source = self
            .sources
            .get(id)
            .ok_or_else(|| CatalogError::SourceNotFound(id.clone()))?;
        if source.origin != CatalogOrigin::UserAdded {
            return Err(CatalogError::InvalidSource(
                "included catalogs cannot be removed",
            ));
        }
        self.sources.remove(id);
        self.cache.remove(id);
        Ok(())
    }

    pub fn set_enabled(&mut self, id: &CatalogId, enabled: bool) -> Result<(), CatalogError> {
        let source = self
            .sources
            .get_mut(id)
            .ok_or_else(|| CatalogError::SourceNotFound(id.clone()))?;
        source.enabled = enabled;
        Ok(())
    }

    pub fn sources(&self) -> impl Iterator<Item = &CatalogSource> {
        self.sources.values()
    }

    pub fn replace_cache(
        &mut self,
        id: &CatalogId,
        index: CatalogIndex,
        fetched_at_unix_seconds: u64,
    ) -> Result<(), CatalogError> {
        let source = self
            .sources
            .get(id)
            .ok_or_else(|| CatalogError::SourceNotFound(id.clone()))?;
        if !source.enabled {
            return Err(CatalogError::DisabledSource(id.clone()));
        }
        index.validate()?;
        if &index.catalog_id != id {
            return Err(CatalogError::CatalogMismatch {
                expected: id.clone(),
                actual: index.catalog_id,
            });
        }
        self.cache.insert(
            id.clone(),
            CachedCatalog {
                index,
                fetched_at_unix_seconds,
            },
        );
        Ok(())
    }

    pub fn cached_catalog_to_json(&self, id: &CatalogId) -> Result<Option<Vec<u8>>, CatalogError> {
        let Some(cached) = self.cache.get(id) else {
            return Ok(None);
        };
        let bytes = serde_json::to_vec_pretty(cached)?;
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_BYTES,
            });
        }
        Ok(Some(bytes))
    }

    pub fn restore_cached_catalog(
        &mut self,
        id: &CatalogId,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_BYTES,
            });
        }
        if !self.sources.contains_key(id) {
            return Err(CatalogError::SourceNotFound(id.clone()));
        }
        let cached: CachedCatalog = serde_json::from_slice(bytes)?;
        cached.index.validate()?;
        if &cached.index.catalog_id != id {
            return Err(CatalogError::CatalogMismatch {
                expected: id.clone(),
                actual: cached.index.catalog_id,
            });
        }
        self.cache.insert(id.clone(), cached);
        Ok(())
    }

    pub fn clear_cache(&mut self, id: &CatalogId) -> Result<(), CatalogError> {
        if !self.sources.contains_key(id) {
            return Err(CatalogError::SourceNotFound(id.clone()));
        }
        self.cache.remove(id);
        Ok(())
    }

    pub fn cached_catalog(&self, id: &CatalogId) -> Option<&CachedCatalog> {
        self.cache.get(id)
    }

    /// Plan a selected release against enabled cached catalogs without writing
    /// profile or game files.
    pub fn resolve_package(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        version: &Version,
    ) -> Result<ResolutionPlan, ResolutionError> {
        let source = self
            .sources
            .get(catalog_id)
            .ok_or(ResolutionError::RootCatalogUnavailable)?;
        if !source.enabled {
            return Err(ResolutionError::RootCatalogUnavailable);
        }
        self.resolution_snapshot()?
            .resolve_package(catalog_id, package_id, version)
    }

    /// Copy compact dependency metadata from enabled cached catalogs. Callers
    /// can resolve the returned snapshot after releasing manager-state locks.
    pub fn resolution_snapshot(&self) -> Result<ResolutionSnapshot, ResolutionError> {
        let indexes = self
            .cache
            .iter()
            .filter_map(|(id, cached)| {
                self.sources
                    .get(id)
                    .filter(|source| source.enabled)
                    .map(|_| &cached.index)
            })
            .collect::<Vec<_>>();
        ResolutionSnapshot::from_validated_catalogs(&indexes)
    }

    pub fn search(
        &self,
        query: &PackageSearch,
        now_unix_seconds: u64,
        ttl_seconds: u64,
    ) -> Vec<PackageSearchHit<'_>> {
        self.search_limited(query, now_unix_seconds, ttl_seconds, usize::MAX)
            .0
    }

    /// Search cached indexes while keeping both result memory and serialization
    /// bounded. The returned flag is true only when at least one additional hit
    /// exists beyond `limit`.
    pub fn search_limited(
        &self,
        query: &PackageSearch,
        now_unix_seconds: u64,
        ttl_seconds: u64,
        limit: usize,
    ) -> (Vec<PackageSearchHit<'_>>, bool) {
        if query.text.len() > MAX_SEARCH_QUERY_BYTES {
            return (Vec::new(), false);
        }
        let needle = query.text.trim().to_lowercase();
        let mut hits = Vec::with_capacity(limit.min(MAX_CATALOG_PACKAGES));
        let mut truncated = false;
        'catalogs: for (catalog_id, cached) in &self.cache {
            let Some(source) = self.sources.get(catalog_id) else {
                continue;
            };
            if !source.enabled
                || query
                    .source
                    .as_ref()
                    .is_some_and(|selected| selected != catalog_id)
            {
                continue;
            }
            let freshness = cached.freshness(now_unix_seconds, ttl_seconds);
            for package in &cached.index.packages {
                let is_installed = query.installed.contains(&package.id);
                if !matches_installed(query.installed_filter, is_installed)
                    || query.game.as_ref().is_some_and(|game| {
                        !package
                            .releases
                            .iter()
                            .flat_map(|release| &release.targets)
                            .any(|target| &target.game_id == game)
                    })
                    || (!needle.is_empty() && !package_matches(package, &needle))
                {
                    continue;
                }
                if hits.len() == limit {
                    truncated = true;
                    break 'catalogs;
                }
                hits.push(PackageSearchHit {
                    catalog: catalog_id,
                    origin: source.origin,
                    freshness,
                    package,
                });
            }
        }
        hits.sort_by_cached_key(|hit| (hit.package.name.to_lowercase(), hit.package.id.clone()));
        (hits, truncated)
    }

    fn insert_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        source.validate()?;
        if self.sources.len() >= MAX_CATALOG_SOURCES {
            return Err(CatalogError::InvalidState("too many catalog sources"));
        }
        if self.sources.contains_key(&source.id) {
            return Err(CatalogError::SourceAlreadyExists(source.id));
        }
        self.sources.insert(source.id.clone(), source);
        Ok(())
    }
}

fn matches_installed(filter: InstalledFilter, installed: bool) -> bool {
    match filter {
        InstalledFilter::All => true,
        InstalledFilter::Installed => installed,
        InstalledFilter::Available => !installed,
    }
}

fn package_matches(package: &PackageListing, needle: &str) -> bool {
    contains_case_insensitive(package.id.as_str(), needle)
        || contains_case_insensitive(&package.name, needle)
        || contains_case_insensitive(&package.author, needle)
        || contains_case_insensitive(&package.description, needle)
}

fn contains_case_insensitive(value: &str, lowered_needle: &str) -> bool {
    if lowered_needle.is_empty() {
        return true;
    }
    if lowered_needle.is_ascii() {
        let needle = lowered_needle.as_bytes();
        value
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
    } else {
        value.to_lowercase().contains(lowered_needle)
    }
}

fn validate_text(
    value: &str,
    maximum_bytes: usize,
    label: &'static str,
) -> Result<(), CatalogError> {
    if value.trim().is_empty() || value.len() > maximum_bytes || value.chars().any(char::is_control)
    {
        return Err(CatalogError::InvalidIndex(label));
    }
    Ok(())
}

fn validate_unique_ids(ids: &[PackageId], owner: &PackageId) -> Result<(), CatalogError> {
    let set: BTreeSet<_> = ids.iter().collect();
    if set.len() != ids.len() || ids.iter().any(|id| id == owner) {
        return Err(CatalogError::InvalidIndex(
            "package relations contain duplicates or a self-reference",
        ));
    }
    Ok(())
}

fn validate_dependencies(
    dependencies: &[PackageDependency],
    owner: &PackageId,
) -> Result<(), CatalogError> {
    let mut ids = BTreeSet::new();
    for dependency in dependencies {
        if dependency.package_id == *owner
            || dependency.version_requirement.is_empty()
            || dependency.version_requirement.len() > 128
            || !ids.insert(&dependency.package_id)
        {
            return Err(CatalogError::InvalidIndex(
                "dependency list contains a duplicate, self-reference, or invalid version constraint",
            ));
        }
        VersionReq::parse(&dependency.version_requirement)
            .map_err(|_| CatalogError::InvalidIndex("dependency version constraint is invalid"))?;
    }
    Ok(())
}

fn validate_filename(filename: &str) -> Result<(), CatalogError> {
    if filename.is_empty()
        || filename.len() > 255
        || filename
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':' | '\0'))
        || filename == "."
        || filename == ".."
        || filename.chars().any(char::is_control)
    {
        return Err(CatalogError::InvalidIndex("artifact filename is invalid"));
    }
    Ok(())
}

fn validate_https_url(value: &str) -> Result<Url, CatalogError> {
    let url = Url::parse(value).map_err(|_| CatalogError::InvalidIndex("URL is invalid"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(CatalogError::InvalidIndex(
            "URLs must use HTTPS, have a host, and contain no credentials or fragment",
        ));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> PackageId {
        PackageId::new(value).expect("valid package ID")
    }

    fn source(id_value: &str, url: &str) -> CatalogSource {
        CatalogSource::user_added(
            CatalogId::new(id_value).expect("valid catalog ID"),
            "Custom source",
            url,
            true,
        )
        .expect("valid source")
    }

    fn index(catalog: &str) -> CatalogIndex {
        CatalogIndex {
            schema_version: CATALOG_SCHEMA_VERSION,
            catalog_id: CatalogId::new(catalog).expect("valid catalog ID"),
            generated_at_unix_seconds: 1_700_000_000,
            packages: vec![PackageListing {
                id: id("sample-mod"),
                name: "Sample Mod".to_owned(),
                author: "Waypoint contributor".to_owned(),
                description: "A sample package for catalog checks.".to_owned(),
                readme_url: Some("https://example.org/sample-mod".to_owned()),
                releases: vec![PackageRelease {
                    version: Version::new("1.2.0").expect("valid version"),
                    release_notes: "First release".to_owned(),
                    dependencies: Vec::new(),
                    conflicts: Vec::new(),
                    targets: vec![GameTarget {
                        game_id: GameId::new("sample-game").expect("valid game ID"),
                        game_builds: vec!["build-7".to_owned()],
                        runtimes: vec!["runtime-a".to_owned()],
                        operating_system: TargetOperatingSystem::Windows,
                        architecture: TargetArchitecture::X86_64,
                    }],
                    artifacts: vec![DownloadArtifact {
                        filename: "sample-mod.zip".to_owned(),
                        download_url: "https://downloads.example.org/sample-mod.zip".to_owned(),
                        size_bytes: 512,
                        sha256: "a".repeat(64),
                        operating_system: TargetOperatingSystem::Windows,
                        architecture: TargetArchitecture::X86_64,
                    }],
                }],
            }],
        }
    }

    #[test]
    fn release_previews_use_semantic_precedence_and_are_independent_of_catalog_order() {
        let release_template = index("custom").packages.remove(0).releases.remove(0);
        let mut releases = Vec::new();
        for version in ["1.0.0+alpha", "1.0.1-rc.1", "2.0.0", "1.0.0+zeta", "1.0.0"] {
            let mut release = release_template.clone();
            release.version = Version::new(version).expect("valid semantic version");
            releases.push(release);
        }

        let newest = latest_release_versions(&releases, 3).expect("valid release versions");
        assert_eq!(
            newest.iter().map(Version::as_str).collect::<Vec<_>>(),
            vec!["2.0.0", "1.0.1-rc.1", "1.0.0+zeta"]
        );
    }

    #[test]
    fn custom_catalog_requires_explicit_user_confirmation() {
        assert!(matches!(
            CatalogSource::user_added(
                CatalogId::new("custom").expect("valid ID"),
                "Custom",
                "https://example.org/index.json",
                false
            ),
            Err(CatalogError::ConfirmationRequired)
        ));
    }

    #[test]
    fn source_and_download_urls_reject_non_https_credentials_and_fragments() {
        assert!(
            CatalogSource::user_added(
                CatalogId::new("custom").expect("valid ID"),
                "Custom",
                "http://example.org/index.json",
                true
            )
            .is_err()
        );
        assert!(
            CatalogSource::user_added(
                CatalogId::new("custom").expect("valid ID"),
                "Custom",
                "https://user:secret@example.org/index.json",
                true
            )
            .is_err()
        );
        let mut broken = index("custom");
        broken.packages[0].releases[0].artifacts[0].download_url =
            "https://example.org/download.zip#fragment".to_owned();
        assert!(broken.validate().is_err());
    }

    #[test]
    fn cache_freshness_exposes_stale_and_clock_skew_states() {
        let cached = CachedCatalog {
            index: index("custom"),
            fetched_at_unix_seconds: 100,
        };
        assert_eq!(
            cached.freshness(110, 20),
            CacheFreshness::Fresh { age_seconds: 10 }
        );
        assert_eq!(
            cached.freshness(150, 20),
            CacheFreshness::Stale { age_seconds: 50 }
        );
        assert_eq!(cached.freshness(90, 20), CacheFreshness::ClockSkew);
    }

    #[test]
    fn package_search_filters_by_installed_state_source_and_game() {
        let mut manager = CatalogManager::default();
        let source = source("custom", "https://example.org/index.json");
        let catalog_id = source.id.clone();
        manager.add_custom_source(source).expect("register source");
        manager
            .replace_cache(&catalog_id, index("custom"), 100)
            .expect("load index");
        let package_id = id("sample-mod");
        let query = PackageSearch {
            text: "sample".to_owned(),
            source: Some(catalog_id.clone()),
            game: Some(GameId::new("sample-game").expect("valid game ID")),
            installed: BTreeSet::from([package_id]),
            installed_filter: InstalledFilter::Installed,
        };
        let results = manager.search(&query, 110, 20);
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].freshness,
            CacheFreshness::Fresh { age_seconds: 10 }
        );
        assert_eq!(results[0].origin, CatalogOrigin::UserAdded);
    }

    #[test]
    fn limited_search_stops_at_the_requested_hit_cap_and_reports_more_results() {
        let mut manager = CatalogManager::default();
        let source = source("custom", "https://example.org/index.json");
        let catalog_id = source.id.clone();
        manager.add_custom_source(source).expect("add source");
        let mut catalog_index = index("custom");
        let mut second_package = catalog_index.packages[0].clone();
        second_package.id = id("another-mod");
        second_package.name = "Another Mod".to_owned();
        catalog_index.packages.push(second_package);
        manager
            .replace_cache(&catalog_id, catalog_index, 100)
            .expect("cache index");

        let (hits, truncated) =
            manager.search_limited(&PackageSearch::default(), 100, DEFAULT_CACHE_TTL_SECONDS, 1);

        assert_eq!(hits.len(), 1);
        assert!(truncated);
    }

    #[test]
    fn catalog_sources_and_offline_cache_round_trip_as_separate_documents() {
        let mut manager = CatalogManager::default();
        let source = source("custom", "https://example.org/index.json");
        let catalog_id = source.id.clone();
        manager.add_custom_source(source).expect("register source");
        manager
            .replace_cache(&catalog_id, index("custom"), 100)
            .expect("load index");

        let source_document = manager.sources_to_json().expect("serialize sources");
        let cache_document = manager
            .cached_catalog_to_json(&catalog_id)
            .expect("serialize cache")
            .expect("cache exists");
        let mut reopened =
            CatalogManager::sources_from_json(&source_document).expect("restore sources");
        reopened
            .restore_cached_catalog(&catalog_id, &cache_document)
            .expect("restore offline cache");
        assert_eq!(reopened.search(&PackageSearch::default(), 200, 20).len(), 1);
        assert_eq!(
            reopened.search(&PackageSearch::default(), 200, 20)[0].freshness,
            CacheFreshness::Stale { age_seconds: 100 }
        );
    }

    #[test]
    fn disabled_sources_keep_cache_for_reenable_but_are_hidden_from_search() {
        let mut manager = CatalogManager::default();
        let source = source("custom", "https://example.org/index.json");
        let catalog_id = source.id.clone();
        manager.add_custom_source(source).expect("register source");
        manager
            .replace_cache(&catalog_id, index("custom"), 100)
            .expect("load index");
        manager
            .set_enabled(&catalog_id, false)
            .expect("disable source");
        assert!(
            manager
                .search(&PackageSearch::default(), 100, 20)
                .is_empty()
        );
        assert!(manager.cached_catalog(&catalog_id).is_some());
        manager
            .set_enabled(&catalog_id, true)
            .expect("enable source");
        assert_eq!(manager.search(&PackageSearch::default(), 100, 20).len(), 1);
    }

    #[test]
    fn cache_replacement_requires_matching_enabled_source_identity() {
        let mut manager = CatalogManager::default();
        let source = source("custom", "https://example.org/index.json");
        let catalog_id = source.id.clone();
        manager.add_custom_source(source).expect("register source");
        manager
            .set_enabled(&catalog_id, false)
            .expect("disable source");
        assert!(matches!(
            manager.replace_cache(&catalog_id, index("custom"), 100),
            Err(CatalogError::DisabledSource(_))
        ));
        manager
            .set_enabled(&catalog_id, true)
            .expect("enable source");
        assert!(matches!(
            manager.replace_cache(&catalog_id, index("different"), 100),
            Err(CatalogError::CatalogMismatch { .. })
        ));
    }

    #[test]
    fn catalog_rejects_duplicate_package_ids_and_unsafe_artifact_names() {
        let mut catalog = index("custom");
        catalog.packages.push(catalog.packages[0].clone());
        assert!(catalog.validate().is_err());
        let mut catalog = index("custom");
        catalog.packages[0].releases[0].artifacts[0].filename = "../../save.dat".to_owned();
        assert!(catalog.validate().is_err());
    }

    #[test]
    fn index_parser_enforces_byte_limit_and_strict_schema() {
        assert!(matches!(
            CatalogIndex::from_json(&vec![b' '; MAX_CATALOG_BYTES + 1]),
            Err(CatalogError::TooLarge { .. })
        ));
        assert!(CatalogIndex::from_json(br#"{"schema_version":1,"catalog_id":"custom","generated_at_unix_seconds":1,"packages":[],"guess":true}"#).is_err());
    }
}
