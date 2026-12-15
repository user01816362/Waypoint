//! Catalog source management, bounded metadata validation, cached offline search.

mod manager;
mod resolution;
mod search;
pub mod thunderstore;
mod validation;

use search::matches_installed;
use search::package_matches;
use validation::validate_artifact;
use validation::validate_dependencies;
use validation::validate_https_url;
use validation::validate_optional_metadata;
use validation::validate_text;
use validation::validate_unique_ids;

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    time::Duration,
};

use semver::{Version as SemverVersion, VersionReq};
use serde::{Deserialize, Serialize};
use url::Url;
use waypoint_domain::{CatalogId, DomainError, GameId, PackageId, Version, validate_sha256};
use waypoint_network::{HttpsClient, NetworkError};

pub use resolution::{PlannedRelease, ResolutionError, ResolutionPlan, ResolutionSnapshot};
pub use thunderstore::{
    CatalogPreset, curated_thunderstore_presets, detect_catalog_format,
    parse_thunderstore_v1_reader,
};

pub const CATALOG_SCHEMA_VERSION: u32 = 1;
pub const MAX_CATALOG_SOURCE_BYTES: usize = 1024 * 1024;
pub const MAX_CATALOG_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_THUNDERSTORE_FETCH_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_CATALOG_SOURCES: usize = 1_000;
pub const MAX_CATALOG_PACKAGES: usize = 50_000;
pub const MAX_CATALOG_ARTIFACT_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_SEARCH_QUERY_BYTES: usize = 256;
pub const DEFAULT_CACHE_TTL_SECONDS: u64 = 24 * 60 * 60;
const ARTIFACT_CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const ARTIFACT_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const THUNDERSTORE_TIMEOUT: Duration = Duration::from_secs(120);

pub const THUNDERSTORE_REDIRECT_HOSTS: &[&str] = &[
    "thunderstore.io",
    "gcdn.thunderstore.io",
    "cdn.thunderstore.io",
];
pub const GITHUB_REDIRECT_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

/// Return the host-family-isolated redirect allowlist for an artifact download URL.
/// Unknown hosts never follow redirects.
pub fn artifact_redirect_hosts(url: &Url) -> &'static [&'static str] {
    if is_allowed_host(url, THUNDERSTORE_REDIRECT_HOSTS) {
        THUNDERSTORE_REDIRECT_HOSTS
    } else if is_allowed_host(url, GITHUB_REDIRECT_HOSTS) {
        GITHUB_REDIRECT_HOSTS
    } else {
        &[]
    }
}

pub(crate) fn is_allowed_host(url: &Url, allowed_hosts: &[&str]) -> bool {
    url.host_str().is_some_and(|host| {
        allowed_hosts
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed))
    })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CatalogFormat {
    #[default]
    WaypointV1,
    ThunderstoreV1,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetOperatingSystem {
    Windows,
    MacOs,
    Linux,
    #[serde(rename = "any")]
    Any,
}

impl TargetOperatingSystem {
    pub fn matches_os(self, target: Self) -> bool {
        self == target || self == Self::Any || target == Self::Any
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetArchitecture {
    X86_64,
    Aarch64,
    #[serde(rename = "any")]
    Any,
}

impl TargetArchitecture {
    pub fn matches_arch(self, target: Self) -> bool {
        self == target || self == Self::Any || target == Self::Any
    }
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
    #[serde(default)]
    pub format: CatalogFormat,
}

impl CatalogSource {
    pub fn included(
        id: CatalogId,
        name: impl Into<String>,
        index_url: impl Into<String>,
    ) -> Result<Self, CatalogError> {
        Self::included_with_format(id, name, index_url, None)
    }

    pub fn included_with_format(
        id: CatalogId,
        name: impl Into<String>,
        index_url: impl Into<String>,
        format: Option<CatalogFormat>,
    ) -> Result<Self, CatalogError> {
        let mut source = Self {
            id,
            name: name.into(),
            index_url: index_url.into(),
            origin: CatalogOrigin::Included,
            enabled: true,
            format: CatalogFormat::WaypointV1,
        };
        let url = source.validate()?;
        source.format = format.unwrap_or_else(|| detect_catalog_format(&url));
        Ok(source)
    }

    pub fn user_added(
        id: CatalogId,
        name: impl Into<String>,
        index_url: impl Into<String>,
        user_confirmed: bool,
    ) -> Result<Self, CatalogError> {
        Self::user_added_with_format(id, name, index_url, user_confirmed, None)
    }

    pub fn user_added_with_format(
        id: CatalogId,
        name: impl Into<String>,
        index_url: impl Into<String>,
        user_confirmed: bool,
        format: Option<CatalogFormat>,
    ) -> Result<Self, CatalogError> {
        if !user_confirmed {
            return Err(CatalogError::ConfirmationRequired);
        }
        let mut source = Self {
            id,
            name: name.into(),
            index_url: index_url.into(),
            origin: CatalogOrigin::UserAdded,
            enabled: true,
            format: CatalogFormat::WaypointV1,
        };
        let url = source.validate()?;
        source.format = format.unwrap_or_else(|| detect_catalog_format(&url));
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
            || url.port_or_known_default() != Some(443)
            || !waypoint_network::has_public_host(&url)
        {
            return Err(CatalogError::InvalidSource(
                "catalog URL must use public HTTPS (port 443) without credentials or fragment",
            ));
        }
        Ok(url)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogIndex {
    pub schema_version: u32,
    #[serde(default)]
    pub format: CatalogFormat,
    pub catalog_id: CatalogId,
    pub generated_at_unix_seconds: u64,
    pub packages: Vec<PackageListing>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageListing {
    pub id: PackageId,
    pub name: String,
    pub author: String,
    pub description: String,
    pub readme_url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_deprecated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_score: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_url: Option<String>,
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

impl PackageRelease {
    /// Select the most specific artifact matching `(operating_system, architecture)`,
    /// preferring an exact match and falling back to `Any` wildcards.
    pub fn select_artifact(
        &self,
        operating_system: TargetOperatingSystem,
        architecture: TargetArchitecture,
    ) -> Option<&DownloadArtifact> {
        select_artifact_for_target(&self.artifacts, operating_system, architecture)
    }
}

/// Select the most specific artifact matching `(operating_system, architecture)`,
/// preferring an exact match and falling back to `Any` wildcards.
pub fn select_artifact_for_target(
    artifacts: &[DownloadArtifact],
    operating_system: TargetOperatingSystem,
    architecture: TargetArchitecture,
) -> Option<&DownloadArtifact> {
    artifacts
        .iter()
        .filter(|artifact| artifact.matches_target(operating_system, architecture))
        .max_by_key(|artifact| {
            (
                u8::from(artifact.operating_system == operating_system),
                u8::from(artifact.architecture == architecture),
            )
        })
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
    #[serde(default)]
    pub sha256: Option<String>,
    pub operating_system: TargetOperatingSystem,
    pub architecture: TargetArchitecture,
}

impl DownloadArtifact {
    pub fn matches_target(
        &self,
        operating_system: TargetOperatingSystem,
        architecture: TargetArchitecture,
    ) -> bool {
        self.operating_system.matches_os(operating_system)
            && self.architecture.matches_arch(architecture)
    }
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
            validate_optional_metadata(package)?;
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
                    validate_artifact(artifact, self.format)?;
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
    metadata_client: HttpsClient,
    download_client: HttpsClient,
}

impl CatalogFetcher {
    pub fn new() -> Result<Self, CatalogFetchError> {
        Ok(Self {
            metadata_client: HttpsClient::new()?,
            download_client: HttpsClient::with_timeouts(
                ARTIFACT_CONNECT_TIMEOUT,
                ARTIFACT_DOWNLOAD_TIMEOUT,
            )?,
        })
    }

    pub fn fetch_index(&self, source: &CatalogSource) -> Result<CatalogIndex, CatalogFetchError> {
        let url = source.validate()?;
        if !source.enabled {
            return Err(CatalogError::DisabledSource(source.id.clone()).into());
        }
        match source.format {
            CatalogFormat::WaypointV1 => {
                let bytes = self
                    .metadata_client
                    .get_bounded(&url, MAX_CATALOG_BYTES as u64)?;
                let index = CatalogIndex::from_json(&bytes)?;
                if index.format != CatalogFormat::WaypointV1 {
                    return Err(invalid_index("catalog format does not match source"));
                }
                if index.catalog_id != source.id {
                    return Err(CatalogError::CatalogMismatch {
                        expected: source.id.clone(),
                        actual: index.catalog_id,
                    }
                    .into());
                }
                Ok(index)
            }
            CatalogFormat::ThunderstoreV1 => {
                if !is_allowed_host(&url, THUNDERSTORE_REDIRECT_HOSTS) {
                    return Err(invalid_source("Thunderstore URL host is not approved"));
                }
                let client =
                    HttpsClient::with_timeouts(ARTIFACT_CONNECT_TIMEOUT, THUNDERSTORE_TIMEOUT)?;
                let reader = client.get_bounded_reader(
                    &url,
                    MAX_THUNDERSTORE_FETCH_BYTES,
                    THUNDERSTORE_REDIRECT_HOSTS,
                )?;
                parse_thunderstore_v1_reader(source, reader).map_err(map_thunderstore_error)
            }
        }
    }

    /// Stream one validated catalog artifact directly to a bounded destination.
    /// Redirects are scoped to the artifact URL's approved host family; unknown
    /// hosts never follow redirects.
    pub fn stream_artifact<W: Write>(
        &self,
        artifact: &DownloadArtifact,
        output: &mut W,
    ) -> Result<u64, CatalogFetchError> {
        let url = validate_https_url(&artifact.download_url)?;
        if let Some(sha256) = artifact.sha256.as_deref() {
            validate_sha256(sha256).map_err(CatalogError::Domain)?;
        } else if !is_allowed_host(&url, THUNDERSTORE_REDIRECT_HOSTS) {
            return Err(invalid_index("SHA-256 is required for this artifact host"));
        }
        if artifact.size_bytes == 0 || artifact.size_bytes > MAX_CATALOG_ARTIFACT_BYTES {
            return Err(
                CatalogError::InvalidIndex("artifact size is outside the download limit").into(),
            );
        }
        let redirect_hosts = artifact_redirect_hosts(&url);
        self.download_client
            .get_bounded_to(&url, artifact.size_bytes, redirect_hosts, output)
            .map_err(CatalogFetchError::Artifact)
    }
}

fn invalid_index(reason: &'static str) -> CatalogFetchError {
    CatalogFetchError::Catalog(CatalogError::InvalidIndex(reason))
}

fn invalid_source(reason: &'static str) -> CatalogFetchError {
    CatalogFetchError::Catalog(CatalogError::InvalidSource(reason))
}

fn map_thunderstore_error(error: CatalogError) -> CatalogFetchError {
    match error {
        CatalogError::Json(ref json_error) if json_error.is_io() => {
            if json_error.io_error_kind() == Some(io::ErrorKind::InvalidData)
                && json_error
                    .to_string()
                    .contains("response exceeded size limit")
            {
                CatalogFetchError::Network(NetworkError::ResponseTooLarge {
                    limit: MAX_THUNDERSTORE_FETCH_BYTES,
                })
            } else {
                CatalogFetchError::Network(NetworkError::RequestFailed)
            }
        }
        other => CatalogFetchError::Catalog(other),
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

#[cfg(test)]
mod tests;
