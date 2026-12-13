#![allow(unsafe_code)]

//! Narrow versioned JSON C ABI for native desktop shells.

mod config_fields;
mod portable;
mod transfers;

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    ptr, slice,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use semver::Version as SemverVersion;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use waypoint_application::OnboardingRecord;
use waypoint_catalogs::{
    CacheFreshness, CatalogFetcher, CatalogIndex, CatalogManager, CatalogOrigin, CatalogSource,
    DEFAULT_CACHE_TTL_SECONDS, DownloadArtifact, InstalledFilter, MAX_CATALOG_BYTES,
    MAX_CATALOG_SOURCE_BYTES, MAX_SEARCH_QUERY_BYTES, PackageListing, PackageSearch,
    PlannedRelease, TargetArchitecture, TargetOperatingSystem,
};
use waypoint_compatibility::CompatibilityManifest;
use waypoint_diagnostics::{DiagnosticLog, LogComponent, LogLevel, RedactionRules};
use waypoint_discovery::{GameInstallation, InstallationRegistry};
use waypoint_domain::{
    CatalogId, GameId, MAX_MOD_CONFIG_BYTES, ModEntry, PackageId, PackageSource, Profile,
    ProfileId, ProfileTarget, Version,
};
use waypoint_packages::{PackageStore, StagedPackage};
use waypoint_profiles::{
    FileProfileStore, FolderSyncOutcome, FolderSyncResolution, ImportResolution,
};
use waypoint_settings::{SettingsStore, UserSettings};
use waypoint_updates::{AvailableUpdate, StagedUpdate, UpdateChecker};

pub const ABI_VERSION: u32 = 6;
const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const MAX_ONBOARDING_BYTES: u64 = 1024 * 1024;
const MAX_ACTIVITY_EVENTS: usize = 500;
const MAX_TOTAL_CATALOG_CACHE_BYTES: usize = 256 * 1024 * 1024;
const MAX_CATALOG_SEARCH_RESULTS: usize = 200;
const MAX_CATALOG_RELEASE_PLAN_PREVIEWS: usize = 20;
const MAX_PROFILE_MOD_UPDATE_PREVIEW_CANDIDATES: usize = 4_096;
const MAX_PROFILE_MOD_UPDATE_PREVIEW_PACKAGES: usize = 4_096;
const MAX_PROFILE_MOD_UPDATE_PREVIEW_DEPENDENCY_EDGES: usize = 16_384;
const MAX_CATALOG_INSTALL_PLAN_REVIEW_PACKAGES: usize = 256;
const MAX_PENDING_PACKAGE_REVIEWS: usize = 16;
const PACKAGE_REVIEW_TTL_SECONDS: u64 = 15 * 60;
static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_PACKAGE_REVIEW_ID: AtomicU64 = AtomicU64::new(1);

struct CoreState {
    root: PathBuf,
    profiles: FileProfileStore,
    settings: SettingsStore,
    diagnostics: DiagnosticLog,
    catalogs: CatalogStore,
    installations: InstallationRegistry,
    pending_package_reviews: BTreeMap<String, PendingPackageReview>,
    onboarding_path: PathBuf,
    onboarding: OnboardingRecord,
}

struct PendingPackageReview {
    archive_path: PathBuf,
    file_name: String,
    archive_sha256: String,
    archive_bytes: u64,
    uncompressed_bytes: u64,
    expires_at_unix_seconds: u64,
}

struct CatalogStore {
    directory: PathBuf,
    manager: CatalogManager,
    cached_bytes: BTreeMap<CatalogId, usize>,
    refresh_attempts: BTreeMap<CatalogId, CatalogRefreshAttempt>,
}

#[derive(Clone, Debug)]
struct CatalogRefreshAttempt {
    attempted_at_unix_seconds: u64,
    status: &'static str,
    error_code: Option<&'static str>,
}

struct CatalogPackageDetailSnapshot {
    value: Value,
    resolver: Result<waypoint_catalogs::ResolutionSnapshot, waypoint_catalogs::ResolutionError>,
    catalog_id: CatalogId,
    package_id: PackageId,
    versions: Vec<Version>,
    fallback_preview_versions: Vec<Version>,
    catalog_freshness: BTreeMap<CatalogId, String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct CatalogInstallArtifact {
    release: PlannedRelease,
    artifact: DownloadArtifact,
    dependencies: Vec<PackageId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileModUpdateRequest {
    catalog_id: CatalogId,
    package_id: PackageId,
    current_version: Version,
    candidate_version: Version,
    expected_plan_sha256: String,
}

struct PackageTarget {
    profile_id: ProfileId,
    expected_revision: u64,
    package_id: PackageId,
    version: Version,
}

struct UpdateContext<'a> {
    catalog_id: &'a CatalogId,
    package_id: &'a PackageId,
    entry: &'a ModEntry,
    profile: &'a Profile,
    package: Option<&'a PackageListing>,
    source_available: bool,
    source_enabled: bool,
    freshness: &'a str,
    resolver: &'a Result<waypoint_catalogs::ResolutionSnapshot, waypoint_catalogs::ResolutionError>,
}

#[derive(Serialize)]
struct ReviewedCatalogInstallPlan<'a> {
    packages: &'a [CatalogInstallArtifact],
    profile_entries: BTreeMap<&'a PackageId, Option<&'a ModEntry>>,
}

fn catalog_install_plan_sha256(
    plan: &[CatalogInstallArtifact],
    profile: &Profile,
) -> Result<String, String> {
    let profile_entries = plan
        .iter()
        .map(|item| {
            (
                &item.release.package_id,
                profile.mods.get(&item.release.package_id),
            )
        })
        .collect();
    let reviewed = ReviewedCatalogInstallPlan {
        packages: plan,
        profile_entries,
    };
    let bytes =
        serde_json::to_vec(&reviewed).map_err(|_| "update plan cannot be encoded".to_owned())?;
    Ok(waypoint_packages::sha256_hex(&bytes))
}

fn catalog_install_plan_preview(plan: &[CatalogInstallArtifact], profile: &Profile) -> Value {
    let packages = plan
        .iter()
        .map(|item| {
            let existing = profile.mods.get(&item.release.package_id);
            let action = match existing {
                Some(entry) if entry.version == item.release.version => "keep",
                Some(_) => "update",
                None => "add",
            };
            json!({
                "catalog_id": item.release.catalog_id,
                "package_id": item.release.package_id,
                "version": item.release.version,
                "dependencies": item.dependencies,
                "action": action,
                "previous_version": existing.map(|entry| entry.version.as_str()),
                "enabled": existing.is_some_and(|entry| entry.enabled),
                "artifact": {
                    "filename": item.artifact.filename,
                    "size_bytes": item.artifact.size_bytes,
                    "sha256": item.artifact.sha256
                }
            })
        })
        .collect::<Vec<_>>();
    Value::Array(packages)
}

fn apply_catalog_install_plan_to_profile(
    profile: &mut Profile,
    plan: &[CatalogInstallArtifact],
) -> Result<bool, String> {
    let mut enabled = profile
        .mods
        .iter()
        .filter_map(|(id, entry)| entry.enabled.then_some(id.clone()))
        .collect::<BTreeSet<_>>();
    loop {
        let previous_count = enabled.len();
        for (id, entry) in &profile.mods {
            if enabled.contains(id) {
                enabled.extend(entry.dependencies.iter().cloned());
            }
        }
        for item in plan {
            if enabled.contains(&item.release.package_id) {
                enabled.extend(item.dependencies.iter().cloned());
            }
        }
        if enabled.len() == previous_count {
            break;
        }
    }
    enabled.retain(|id| plan.iter().any(|item| &item.release.package_id == id));

    let mut changed = false;
    for item in plan {
        let package_id = &item.release.package_id;
        let entry = ModEntry {
            version: item.release.version.clone(),
            enabled: enabled.contains(package_id),
            source: PackageSource::Catalog {
                catalog_id: item.release.catalog_id.clone(),
            },
            dependencies: item.dependencies.clone(),
            pinned_version: profile
                .mods
                .get(package_id)
                .and_then(|entry| entry.pinned_version.clone()),
            ignored_version: profile
                .mods
                .get(package_id)
                .and_then(|entry| entry.ignored_version.clone()),
        };
        if profile.mods.get(package_id) == Some(&entry) {
            continue;
        }
        profile
            .upsert_mod(package_id.clone(), entry)
            .map_err(|error| error.to_string())?;
        changed = true;
    }
    Ok(changed)
}

impl CatalogPackageDetailSnapshot {
    fn finish(mut self) -> Result<Value, String> {
        let releases = self
            .value
            .get_mut("package")
            .and_then(Value::as_object_mut)
            .and_then(|package| package.get_mut("releases"))
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "catalog package releases are unavailable".to_owned())?;
        if releases.len() != self.versions.len() {
            return Err("catalog package release versions are inconsistent".to_owned());
        }
        let resolver_versions = match &self.resolver {
            Ok(resolver) => resolver.latest_versions(
                &self.catalog_id,
                &self.package_id,
                MAX_CATALOG_RELEASE_PLAN_PREVIEWS,
            ),
            Err(_) => Vec::new(),
        };
        let preview_versions = if resolver_versions.is_empty() {
            self.fallback_preview_versions
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
        } else {
            resolver_versions.into_iter().collect::<BTreeSet<_>>()
        };

        for (release, version) in releases.iter_mut().zip(&self.versions) {
            let preview = if !preview_versions.contains(version) {
                json!({
                    "status": "not-evaluated",
                    "scope": "catalog-dependency-closure",
                    "error_code": "preview-limit"
                })
            } else {
                match &self.resolver {
                    Ok(resolver) => {
                        match resolver.resolve_package(&self.catalog_id, &self.package_id, version)
                        {
                            Ok(plan) => {
                                let packages = plan
                                    .packages
                                    .iter()
                                    .map(|package| {
                                        json!({
                                            "catalog_id": package.catalog_id.as_str(),
                                            "package_id": package.package_id.as_str(),
                                            "version": package.version.as_str(),
                                            "catalog_freshness": self.catalog_freshness
                                                .get(&package.catalog_id)
                                                .map(String::as_str)
                                                .unwrap_or("missing")
                                        })
                                    })
                                    .collect::<Vec<_>>();
                                json!({
                                    "status": "ready",
                                    "scope": "catalog-dependency-closure",
                                    "packages": packages
                                })
                            }
                            Err(error) => resolution_preview_error(&error),
                        }
                    }
                    Err(error) => resolution_preview_error(error),
                }
            };
            let object = release
                .as_object_mut()
                .ok_or_else(|| "catalog release could not be represented".to_owned())?;
            object.insert("resolution_preview".to_owned(), preview);
        }
        Ok(self.value)
    }
}

fn resolution_preview_error(error: &waypoint_catalogs::ResolutionError) -> Value {
    use waypoint_catalogs::ResolutionError;

    let mut value = json!({
        "status": "blocked",
        "scope": "catalog-dependency-closure"
    });
    let Some(object) = value.as_object_mut() else {
        return value;
    };
    match error {
        ResolutionError::InvalidCatalog(_) => {
            object.insert("error_code".to_owned(), json!("catalog-invalid"));
        }
        ResolutionError::RootCatalogUnavailable => {
            object.insert("error_code".to_owned(), json!("catalog-unavailable"));
        }
        ResolutionError::RootPackageNotFound => {
            object.insert("error_code".to_owned(), json!("package-not-found"));
        }
        ResolutionError::RootVersionNotFound => {
            object.insert("error_code".to_owned(), json!("version-not-found"));
        }
        ResolutionError::MissingDependency(package_id) => {
            object.insert("error_code".to_owned(), json!("dependency-missing"));
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::NoCompatibleRelease(package_id) => {
            object.insert(
                "error_code".to_owned(),
                json!("dependency-version-unavailable"),
            );
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::AmbiguousSource(package_id) => {
            object.insert(
                "error_code".to_owned(),
                json!("dependency-source-ambiguous"),
            );
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::Conflict {
            package_id,
            conflicting_package_id,
        } => {
            object.insert("error_code".to_owned(), json!("package-conflict"));
            object.insert("package_id".to_owned(), json!(package_id));
            object.insert(
                "conflicting_package_id".to_owned(),
                json!(conflicting_package_id),
            );
        }
        ResolutionError::DependencyCycle(package_id) => {
            object.insert("error_code".to_owned(), json!("dependency-cycle"));
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::SearchLimitExceeded => {
            object.insert("error_code".to_owned(), json!("search-limit"));
        }
    }
    value
}

impl CatalogStore {
    fn open(root: &Path, diagnostics: &mut DiagnosticLog) -> Result<Self, String> {
        let directory = ensure_catalog_directory(root)?;
        let sources_path = directory.join("sources.json");
        let mut manager = match read_bounded_regular_file(
            &sources_path,
            MAX_CATALOG_SOURCE_BYTES,
            "catalog source store",
        )? {
            Some(bytes) => CatalogManager::sources_from_json(&bytes)
                .map_err(|error| format!("catalog source store is invalid: {error}"))?,
            None => CatalogManager::default(),
        };

        // Only the compiled endpoint can carry Waypoint provenance.
        let official = CatalogSource::included(
            CatalogId::new("waypoint-official").map_err(|error| error.to_string())?,
            "Waypoint",
            "https://raw.githubusercontent.com/user01816362/Waypoint/main/support/catalog.json",
        )
        .map_err(|error| error.to_string())?;
        let mut registered = false;
        for source in manager.sources() {
            if source.origin == CatalogOrigin::Included
                && (source.id != official.id
                    || source.name != official.name
                    || source.index_url != official.index_url)
            {
                return Err("unrecognized included catalog".to_owned());
            }
            // Preserve existing custom sources, including a colliding ID.
            registered |= source.id == official.id;
        }
        if !registered && manager.sources().count() < waypoint_catalogs::MAX_CATALOG_SOURCES {
            manager
                .add_included_source(official)
                .map_err(|error| error.to_string())?;
        }

        let source_ids = manager
            .sources()
            .map(|source| source.id.clone())
            .collect::<Vec<_>>();
        let mut cached_bytes = BTreeMap::new();
        let mut total_bytes = 0_usize;
        for id in source_ids {
            let path = catalog_cache_path(&directory, &id);
            let bytes = match read_bounded_regular_file(&path, MAX_CATALOG_BYTES, "catalog cache") {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(_) => {
                    record_unavailable_catalog_cache(diagnostics);
                    continue;
                }
            };
            let Some(next_total) = total_bytes.checked_add(bytes.len()) else {
                record_unavailable_catalog_cache(diagnostics);
                continue;
            };
            if next_total > MAX_TOTAL_CATALOG_CACHE_BYTES {
                record_unavailable_catalog_cache(diagnostics);
                continue;
            }
            if manager.restore_cached_catalog(&id, &bytes).is_err() {
                record_unavailable_catalog_cache(diagnostics);
                continue;
            }
            total_bytes = next_total;
            cached_bytes.insert(id, bytes.len());
        }

        Ok(Self {
            directory,
            manager,
            cached_bytes,
            refresh_attempts: BTreeMap::new(),
        })
    }

    fn list(&self, now_unix_seconds: u64) -> Result<Value, String> {
        let catalogs = self
            .manager
            .sources()
            .map(|source| self.summary(source, now_unix_seconds))
            .collect::<Vec<_>>();
        Ok(json!({"catalogs": catalogs}))
    }

    fn add_custom_source(
        &mut self,
        source: CatalogSource,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        let id = source.id.clone();
        self.manager
            .add_custom_source(source)
            .map_err(|error| error.to_string())?;
        if let Err(error) = self.persist_sources() {
            let _ = self.manager.remove_custom_source(&id);
            return Err(error);
        }
        let source = self.source(&id)?;
        Ok(json!({"catalog": self.summary(source, now_unix_seconds)}))
    }

    fn set_enabled(
        &mut self,
        id: &CatalogId,
        enabled: bool,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        let previous = self.source(id)?.enabled;
        if previous == enabled {
            let source = self.source(id)?;
            return Ok(json!({"catalog": self.summary(source, now_unix_seconds)}));
        }
        self.manager
            .set_enabled(id, enabled)
            .map_err(|error| error.to_string())?;
        if let Err(error) = self.persist_sources() {
            let _ = self.manager.set_enabled(id, previous);
            return Err(error);
        }
        let source = self.source(id)?;
        Ok(json!({"catalog": self.summary(source, now_unix_seconds)}))
    }

    fn remove_custom_source(&mut self, id: &CatalogId) -> Result<Value, String> {
        let source = self.source(id)?.clone();
        if source.origin != CatalogOrigin::UserAdded {
            return Err("included catalog sources cannot be removed".to_owned());
        }
        let cache_path = catalog_cache_path(&self.directory, id);
        let disk_cache =
            read_bounded_regular_file(&cache_path, MAX_CATALOG_BYTES, "catalog cache")?;
        let memory_cache = self
            .manager
            .cached_catalog_to_json(id)
            .map_err(|error| error.to_string())?;
        let cache_backup = disk_cache.or_else(|| memory_cache.clone());
        let previous_cache_size = self.cached_bytes.get(id).copied();

        remove_regular_file_if_present(&cache_path, "catalog cache")?;
        if let Err(error) = self.manager.remove_custom_source(id) {
            if let Some(bytes) = cache_backup.as_deref() {
                let _ = write_catalog_file(&self.directory, &cache_path, bytes, MAX_CATALOG_BYTES);
            }
            return Err(error.to_string());
        }
        if let Err(error) = self.persist_sources() {
            let _ = self.manager.add_custom_source(source);
            if let Some(bytes) = memory_cache.as_deref() {
                let _ = self.manager.restore_cached_catalog(id, bytes);
            }
            if let Some(bytes) = cache_backup.as_deref() {
                let _ = write_catalog_file(&self.directory, &cache_path, bytes, MAX_CATALOG_BYTES);
            }
            if let Some(size) = previous_cache_size {
                self.cached_bytes.insert(id.clone(), size);
            }
            return Err(error);
        }
        self.cached_bytes.remove(id);
        self.refresh_attempts.remove(id);
        Ok(json!({"removed_catalog_id": id}))
    }

    fn source(&self, id: &CatalogId) -> Result<&CatalogSource, String> {
        self.manager
            .sources()
            .find(|source| &source.id == id)
            .ok_or_else(|| format!("catalog source {id} was not found"))
    }

    fn source_snapshot(&self, id: &CatalogId) -> Result<CatalogSource, String> {
        self.source(id).cloned()
    }

    fn commit_refresh(
        &mut self,
        expected_source: &CatalogSource,
        index: CatalogIndex,
        fetched_at_unix_seconds: u64,
    ) -> Result<Value, String> {
        let id = &expected_source.id;
        let current = self.source(id)?;
        if current != expected_source {
            return Err(
                "catalog source changed while refresh was running; review it and retry".to_owned(),
            );
        }
        if !current.enabled {
            return Err("catalog source is disabled".to_owned());
        }

        let previous_cache = self
            .manager
            .cached_catalog_to_json(id)
            .map_err(|error| error.to_string())?;
        let previous_size = self.cached_bytes.get(id).copied().unwrap_or_default();
        self.manager
            .replace_cache(id, index, fetched_at_unix_seconds)
            .map_err(|error| error.to_string())?;
        let cache_bytes = match self.manager.cached_catalog_to_json(id) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                self.restore_previous_cache(id, previous_cache.as_deref())?;
                return Err("validated catalog cache was not available after refresh".to_owned());
            }
            Err(error) => {
                self.restore_previous_cache(id, previous_cache.as_deref())?;
                return Err(error.to_string());
            }
        };

        let Some(existing_total) = self
            .cached_bytes
            .values()
            .try_fold(0_usize, |total, size| total.checked_add(*size))
        else {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err("catalog cache size accounting overflowed".to_owned());
        };
        let Some(total_without_previous) = existing_total.checked_sub(previous_size) else {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err("catalog cache size accounting is inconsistent".to_owned());
        };
        let Some(new_total) = total_without_previous.checked_add(cache_bytes.len()) else {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err("catalog cache size accounting overflowed".to_owned());
        };
        if new_total > MAX_TOTAL_CATALOG_CACHE_BYTES {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err(format!(
                "catalog cache storage is full ({MAX_TOTAL_CATALOG_CACHE_BYTES} byte limit); existing offline caches were kept"
            ));
        }

        let path = catalog_cache_path(&self.directory, id);
        if let Err(error) =
            write_catalog_file(&self.directory, &path, &cache_bytes, MAX_CATALOG_BYTES)
        {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err(error);
        }
        self.cached_bytes.insert(id.clone(), cache_bytes.len());
        let source = self.source(id)?;
        let summary = self.summary(source, now_unix_seconds());
        let package_count = self
            .manager
            .cached_catalog(id)
            .map(|cached| cached.index.packages.len())
            .unwrap_or_default();
        Ok(json!({"catalog": summary, "package_count": package_count}))
    }

    fn restore_previous_cache(
        &mut self,
        id: &CatalogId,
        previous_cache: Option<&[u8]>,
    ) -> Result<(), String> {
        match previous_cache {
            Some(bytes) => self
                .manager
                .restore_cached_catalog(id, bytes)
                .map_err(|error| error.to_string()),
            None => self
                .manager
                .clear_cache(id)
                .map_err(|error| error.to_string()),
        }
    }

    fn package_detail_snapshot(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        now_unix_seconds: u64,
    ) -> Result<CatalogPackageDetailSnapshot, String> {
        let source = self.source(catalog_id)?.clone();
        let cached = self.manager.cached_catalog(catalog_id).ok_or_else(|| {
            "catalog has no cached index; refresh it before opening packages".to_owned()
        })?;
        let package = cached
            .index
            .packages
            .iter()
            .find(|package| &package.id == package_id)
            .ok_or_else(|| "package was not found in the selected catalog cache".to_owned())?;
        let releases = package
            .releases
            .iter()
            .map(|release| serde_json::to_value(release).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, String>>()?;
        let versions = package
            .releases
            .iter()
            .map(|release| release.version.clone())
            .collect();
        let fallback_preview_versions = waypoint_catalogs::latest_release_versions(
            &package.releases,
            MAX_CATALOG_RELEASE_PLAN_PREVIEWS,
        )
        .map_err(|error| error.to_string())?;
        let package_value = json!({
            "id": package.id,
            "name": package.name,
            "author": package.author,
            "description": package.description,
            "readme_url": package.readme_url,
            "releases": releases
        });
        let value = json!({
            "catalog_id": catalog_id,
            "catalog_name": source.name,
            "origin": source.origin,
            "freshness": self.display_freshness(catalog_id, cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS)),
            "package": package_value
        });
        let resolver = self.manager.resolution_snapshot();
        let catalog_freshness = self
            .manager
            .sources()
            .filter_map(|source| {
                self.manager.cached_catalog(&source.id).map(|cached| {
                    (
                        source.id.clone(),
                        self.display_freshness(
                            &source.id,
                            cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                        )
                        .to_owned(),
                    )
                })
            })
            .collect();
        Ok(CatalogPackageDetailSnapshot {
            value,
            resolver,
            catalog_id: catalog_id.clone(),
            package_id: package_id.clone(),
            versions,
            fallback_preview_versions,
            catalog_freshness,
        })
    }

    fn install_artifact_plan(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        version: &Version,
        profile: &Profile,
    ) -> Result<Vec<CatalogInstallArtifact>, String> {
        let resolver = self
            .manager
            .resolution_snapshot()
            .map_err(|error| error.to_string())?;
        self.install_artifact_plan_from_snapshot(
            catalog_id, package_id, version, profile, &resolver,
        )
    }

    fn install_artifact_plan_from_snapshot(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        version: &Version,
        profile: &Profile,
        resolver: &waypoint_catalogs::ResolutionSnapshot,
    ) -> Result<Vec<CatalogInstallArtifact>, String> {
        let (operating_system, architecture) = current_catalog_target()
            .ok_or_else(|| "this Waypoint build has no catalog artifact target".to_owned())?;
        let plan = resolver
            .resolve_package(catalog_id, package_id, version)
            .map_err(|error| error.to_string())?;
        let planned_ids = plan
            .packages
            .iter()
            .map(|release| release.package_id.clone())
            .collect::<BTreeSet<_>>();
        let mut artifacts = Vec::with_capacity(plan.packages.len());

        for planned in plan.packages {
            let cached = self
                .manager
                .cached_catalog(&planned.catalog_id)
                .ok_or_else(|| {
                    format!("catalog {} has no cached package data", planned.catalog_id)
                })?;
            let release = cached
                .index
                .packages
                .iter()
                .find(|package| package.id == planned.package_id)
                .and_then(|package| {
                    package
                        .releases
                        .iter()
                        .find(|release| release.version == planned.version)
                })
                .ok_or_else(|| {
                    format!(
                        "package {} version {} is no longer available in its catalog cache",
                        planned.package_id,
                        planned.version.as_str()
                    )
                })?;
            let artifact = release
                .artifacts
                .iter()
                .find(|artifact| {
                    artifact.operating_system == operating_system
                        && artifact.architecture == architecture
                })
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "package {} version {} has no artifact for this operating system and CPU",
                        planned.package_id,
                        planned.version.as_str()
                    )
                })?;

            if let Some(existing) = profile.mods.get(&planned.package_id) {
                if let Some(pinned) = &existing.pinned_version {
                    if pinned != &planned.version {
                        return Err(format!(
                            "package {} is pinned to version {}; clear its pin before selecting another version",
                            planned.package_id,
                            pinned.as_str()
                        ));
                    }
                }
                if existing.ignored_version.as_ref() == Some(&planned.version) {
                    return Err(format!(
                        "package {} version {} is ignored in this profile",
                        planned.package_id,
                        planned.version.as_str()
                    ));
                }
            }

            for conflict in &release.conflicts {
                if profile.mods.contains_key(conflict) && !planned_ids.contains(conflict) {
                    return Err(format!(
                        "package {} conflicts with package {} already present in this profile",
                        planned.package_id, conflict
                    ));
                }
            }

            artifacts.push(CatalogInstallArtifact {
                release: planned,
                artifact,
                dependencies: release
                    .dependencies
                    .iter()
                    .map(|dependency| dependency.package_id.clone())
                    .collect(),
            });
        }

        for (existing_id, existing) in &profile.mods {
            if planned_ids.contains(existing_id) {
                continue;
            }
            let PackageSource::Catalog { catalog_id } = &existing.source else {
                continue;
            };
            let Some(cached) = self.manager.cached_catalog(catalog_id) else {
                continue;
            };
            let existing_release = cached
                .index
                .packages
                .iter()
                .find(|package| package.id == *existing_id)
                .and_then(|package| {
                    package
                        .releases
                        .iter()
                        .find(|release| release.version == existing.version)
                });
            if let Some(existing_release) = existing_release {
                if let Some(conflict) = artifacts.iter().find(|artifact| {
                    existing_release
                        .conflicts
                        .contains(&artifact.release.package_id)
                }) {
                    return Err(format!(
                        "package {} conflicts with package {} already present in this profile",
                        conflict.release.package_id, existing_id
                    ));
                }
            }
        }

        Ok(artifacts)
    }

    fn profile_mod_update_candidate(
        &self,
        context: UpdateContext<'_>,
        include_plan_details: bool,
        resolved_plan: &mut Option<Vec<CatalogInstallArtifact>>,
    ) -> Value {
        let UpdateContext {
            catalog_id,
            package_id,
            entry,
            profile,
            package,
            source_available,
            source_enabled,
            freshness,
            resolver,
        } = context;
        *resolved_plan = None;
        let base = |status: &str, freshness: &str| {
            json!({
                "catalog_id": catalog_id,
                "package_id": package_id,
                "current_version": entry.version,
                "status": status,
                "cache_freshness": freshness
            })
        };
        if !source_available {
            let mut value = base("metadata-unavailable", freshness);
            value["reason_code"] = json!("source-not-configured");
            return value;
        }
        if !source_enabled {
            let mut value = base("blocked", freshness);
            value["reason_code"] = json!("source-disabled");
            return value;
        }
        let Some(package) = package else {
            let mut value = base("metadata-unavailable", freshness);
            value["reason_code"] = json!("catalog-refresh-required");
            return value;
        };
        let Ok(installed_version) = SemverVersion::parse(entry.version.as_str()) else {
            let mut value = base("blocked", freshness);
            value["reason_code"] = json!("invalid-installed-version");
            return value;
        };

        let pinned_version = entry.pinned_version.as_ref();
        let selected_release = if let Some(pinned_version) = pinned_version {
            match SemverVersion::parse(pinned_version.as_str()) {
                Ok(pinned)
                    if SemverVersion::cmp_precedence(&pinned, &installed_version)
                        != std::cmp::Ordering::Greater =>
                {
                    let mut value = base("pinned", freshness);
                    value["pinned_version"] = json!(pinned_version.as_str());
                    value["reason"] = json!("This profile pins the installed package version.");
                    return value;
                }
                Ok(_) => {}
                Err(_) => {
                    let mut value = base("blocked", freshness);
                    value["pinned_version"] = json!(pinned_version.as_str());
                    value["reason_code"] = json!("invalid-pinned-version");
                    return value;
                }
            }
            package
                .releases
                .iter()
                .find(|release| &release.version == pinned_version)
        } else {
            package
                .releases
                .iter()
                .filter_map(|release| {
                    SemverVersion::parse(release.version.as_str())
                        .ok()
                        .filter(|version| {
                            SemverVersion::cmp_precedence(version, &installed_version)
                                == std::cmp::Ordering::Greater
                        })
                        .map(|version| (version, release))
                })
                .filter(|(_, release)| entry.ignored_version.as_ref() != Some(&release.version))
                .max_by(|left, right| {
                    SemverVersion::cmp_precedence(&left.0, &right.0)
                        .then_with(|| left.1.version.cmp(&right.1.version))
                })
                .map(|(_, release)| release)
        };

        let Some(release) = selected_release else {
            if let Some(pinned_version) = pinned_version {
                let mut value = base("blocked", freshness);
                value["pinned_version"] = json!(pinned_version.as_str());
                value["reason_code"] = json!("pinned-version-unavailable");
                return value;
            }
            let ignored_newer_version = package
                .releases
                .iter()
                .filter_map(|release| {
                    SemverVersion::parse(release.version.as_str())
                        .ok()
                        .filter(|version| {
                            SemverVersion::cmp_precedence(version, &installed_version)
                                == std::cmp::Ordering::Greater
                        })
                        .map(|version| (version, release))
                })
                .filter(|(_, release)| entry.ignored_version.as_ref() == Some(&release.version))
                .max_by(|left, right| {
                    SemverVersion::cmp_precedence(&left.0, &right.0)
                        .then_with(|| left.1.version.cmp(&right.1.version))
                })
                .map(|(_, release)| release);
            if let Some(ignored) = ignored_newer_version {
                let mut value = base("ignored", freshness);
                value["candidate_version"] = json!(ignored.version.as_str());
                value["ignored_version"] = json!(ignored.version.as_str());
                value["reason"] = json!("The newest package version is ignored in this profile.");
                return value;
            }
            return base("up-to-date", freshness);
        };

        let mut value = base("available", freshness);
        value["candidate_version"] = json!(release.version.as_str());
        if let Some(pinned_version) = pinned_version {
            value["pinned_version"] = json!(pinned_version.as_str());
        }
        if let Some(ignored_version) = &entry.ignored_version {
            value["ignored_version"] = json!(ignored_version.as_str());
        }
        let Some((operating_system, architecture)) = current_catalog_target() else {
            value["status"] = json!("blocked");
            value["reason_code"] = json!("platform-target-unavailable");
            return value;
        };
        let Some(artifact) = release.artifacts.iter().find(|artifact| {
            artifact.operating_system == operating_system && artifact.architecture == architecture
        }) else {
            value["status"] = json!("blocked");
            value["reason_code"] = json!("artifact-unavailable");
            return value;
        };
        value["artifact"] = json!({
            "filename": artifact.filename,
            "size_bytes": artifact.size_bytes,
            "sha256": artifact.sha256
        });
        let plan = resolver
            .as_ref()
            .map_err(|error| error.to_string())
            .and_then(|resolver| {
                self.install_artifact_plan_from_snapshot(
                    catalog_id,
                    package_id,
                    &release.version,
                    profile,
                    resolver,
                )
            });
        match plan {
            Ok(plan) => {
                value["dependency_count"] = json!(plan.len().saturating_sub(1));
                match catalog_install_plan_sha256(&plan, profile) {
                    Ok(plan_sha256) => {
                        value["plan_sha256"] = json!(plan_sha256);
                        if include_plan_details {
                            value["plan_packages"] = catalog_install_plan_preview(&plan, profile);
                        }
                        *resolved_plan = Some(plan);
                    }
                    Err(_) => {
                        value["status"] = json!("blocked");
                        value["reason_code"] = json!("dependency-plan-blocked");
                    }
                }
            }
            Err(_) => {
                value["status"] = json!("blocked");
                value["reason_code"] = json!("dependency-plan-blocked");
            }
        }
        value
    }

    fn profile_mod_update_candidates(
        &self,
        profile: &Profile,
        now_unix_seconds: u64,
    ) -> BTreeMap<PackageId, Value> {
        let mut requested_by_catalog = BTreeMap::<CatalogId, BTreeMap<PackageId, &ModEntry>>::new();
        for (package_id, entry) in &profile.mods {
            if let PackageSource::Catalog { catalog_id } = &entry.source {
                requested_by_catalog
                    .entry(catalog_id.clone())
                    .or_default()
                    .insert(package_id.clone(), entry);
            }
        }
        if requested_by_catalog.is_empty() {
            return BTreeMap::new();
        }

        let mut updates = BTreeMap::new();
        let resolver = self.manager.resolution_snapshot();
        for (catalog_id, requested) in requested_by_catalog {
            let source = self.source(&catalog_id).ok();
            let source_available = source.is_some();
            let source_enabled = source.is_some_and(|source| source.enabled);
            let cached = self.manager.cached_catalog(&catalog_id);
            let freshness = cached
                .map(|cached| {
                    self.display_freshness(
                        &catalog_id,
                        cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                    )
                })
                .unwrap_or("missing");
            let packages = cached.map(|cached| {
                cached
                    .index
                    .packages
                    .iter()
                    .filter(|package| requested.contains_key(&package.id))
                    .map(|package| (package.id.clone(), package))
                    .collect::<BTreeMap<_, _>>()
            });

            for (package_id, entry) in requested {
                let package = packages
                    .as_ref()
                    .and_then(|packages| packages.get(&package_id).copied());
                let mut resolved_plan = None;
                updates.insert(
                    package_id.clone(),
                    self.profile_mod_update_candidate(
                        UpdateContext {
                            catalog_id: &catalog_id,
                            package_id: &package_id,
                            entry,
                            profile,
                            package,
                            source_available,
                            source_enabled,
                            freshness,
                            resolver: &resolver,
                        },
                        false,
                        &mut resolved_plan,
                    ),
                );
            }
        }
        updates
    }

    fn preview_profile_mod_updates(
        &self,
        profile: &Profile,
        revision: u64,
        requests: Vec<ProfileModUpdateRequest>,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        if requests.is_empty() || requests.len() > MAX_PROFILE_MOD_UPDATE_PREVIEW_CANDIDATES {
            return Err(format!(
                "update review must contain between 1 and {MAX_PROFILE_MOD_UPDATE_PREVIEW_CANDIDATES} packages"
            ));
        }
        let mut requested_by_catalog = BTreeMap::<CatalogId, BTreeSet<PackageId>>::new();
        let mut requested_ids = BTreeSet::new();
        for request in &requests {
            if !requested_ids.insert(request.package_id.clone()) {
                return Err("update review contains a duplicate package".to_owned());
            }
            waypoint_domain::validate_sha256(&request.expected_plan_sha256)
                .map_err(|_| "update review plan checksum is invalid".to_owned())?;
            requested_by_catalog
                .entry(request.catalog_id.clone())
                .or_default()
                .insert(request.package_id.clone());
        }

        let resolver = self
            .manager
            .resolution_snapshot()
            .map_err(|error| error.to_string())?;
        let resolver: Result<
            waypoint_catalogs::ResolutionSnapshot,
            waypoint_catalogs::ResolutionError,
        > = Ok(resolver);
        let mut source_states = BTreeMap::new();
        let mut package_indexes = BTreeMap::new();
        for (catalog_id, requested_packages) in &requested_by_catalog {
            let source = self.source(catalog_id).ok();
            let source_available = source.is_some();
            let source_enabled = source.is_some_and(|source| source.enabled);
            let cached = self.manager.cached_catalog(catalog_id);
            let freshness = cached
                .map(|cached| {
                    self.display_freshness(
                        catalog_id,
                        cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                    )
                })
                .unwrap_or("missing")
                .to_owned();
            let packages = cached.map(|cached| {
                cached
                    .index
                    .packages
                    .iter()
                    .filter(|package| requested_packages.contains(&package.id))
                    .map(|package| (package.id.clone(), package))
                    .collect::<BTreeMap<_, _>>()
            });
            source_states.insert(
                catalog_id.clone(),
                (source_available, source_enabled, freshness),
            );
            package_indexes.insert(catalog_id.clone(), packages);
        }

        let mut simulated_profile = profile.clone();
        let mut simulated_updates = BTreeSet::new();
        let mut total_plan_packages = 0_usize;
        let mut total_dependency_edges = 0_usize;
        let mut previews = Vec::with_capacity(requests.len());
        for request in requests {
            let original_entry = profile.mods.get(&request.package_id).ok_or_else(|| {
                format!(
                    "package {} is no longer in this profile",
                    request.package_id
                )
            })?;
            let PackageSource::Catalog { catalog_id } = &original_entry.source else {
                return Err(format!(
                    "package {} is no longer catalog-backed",
                    request.package_id
                ));
            };
            if catalog_id != &request.catalog_id
                || original_entry.version != request.current_version
            {
                return Err(format!(
                    "package {} changed since its update was reviewed",
                    request.package_id
                ));
            }
            let entry = simulated_profile
                .mods
                .get(&request.package_id)
                .ok_or_else(|| {
                    format!(
                        "package {} disappeared from the reviewed update plan",
                        request.package_id
                    )
                })?;
            let (source_available, source_enabled, freshness) = source_states
                .get(catalog_id)
                .ok_or_else(|| "catalog source state is unavailable".to_owned())?;
            let package = package_indexes
                .get(catalog_id)
                .and_then(Option::as_ref)
                .and_then(|packages| packages.get(&request.package_id).copied());
            let mut _listed_plan = None;
            let listed_candidate = self.profile_mod_update_candidate(
                UpdateContext {
                    catalog_id,
                    package_id: &request.package_id,
                    entry: original_entry,
                    profile,
                    package,
                    source_available: *source_available,
                    source_enabled: *source_enabled,
                    freshness,
                    resolver: &resolver,
                },
                false,
                &mut _listed_plan,
            );
            if listed_candidate.get("status").and_then(Value::as_str) != Some("available")
                || listed_candidate
                    .get("candidate_version")
                    .and_then(Value::as_str)
                    != Some(request.candidate_version.as_str())
                || listed_candidate.get("plan_sha256").and_then(Value::as_str)
                    != Some(request.expected_plan_sha256.as_str())
            {
                return Err(format!(
                    "the update candidate for package {} changed; refresh and review it again",
                    request.package_id
                ));
            }
            if simulated_updates.contains(&request.package_id)
                && entry.version == request.candidate_version
            {
                previews.push(json!({
                    "catalog_id": request.catalog_id,
                    "package_id": request.package_id,
                    "current_version": request.current_version,
                    "candidate_version": request.candidate_version,
                    "status": "included-in-update-plan",
                    "reason_code": "dependency-included",
                    "plan_packages": []
                }));
                continue;
            }
            let mut plan = None;
            let mut candidate = self.profile_mod_update_candidate(
                UpdateContext {
                    catalog_id,
                    package_id: &request.package_id,
                    entry,
                    profile: &simulated_profile,
                    package,
                    source_available: *source_available,
                    source_enabled: *source_enabled,
                    freshness,
                    resolver: &resolver,
                },
                true,
                &mut plan,
            );
            if candidate.get("status").and_then(Value::as_str) != Some("available")
                || candidate.get("candidate_version").and_then(Value::as_str)
                    != Some(request.candidate_version.as_str())
            {
                return Err(format!(
                    "the reviewed update plan for package {} changed; refresh and review it again",
                    request.package_id
                ));
            }
            // Keep the list-time version in the response identity. The
            // per-step previous version is shown on each resolved plan row,
            // and may differ after an earlier selected update changed a
            // shared dependency.
            candidate["current_version"] = json!(request.current_version.as_str());
            let plan_package_count = candidate
                .get("plan_packages")
                .and_then(Value::as_array)
                .map(Vec::len)
                .ok_or_else(|| "the update dependency plan is unavailable".to_owned())?;
            total_plan_packages = total_plan_packages.saturating_add(plan_package_count);
            if total_plan_packages > MAX_PROFILE_MOD_UPDATE_PREVIEW_PACKAGES {
                return Err(format!(
                    "update review exceeds the {MAX_PROFILE_MOD_UPDATE_PREVIEW_PACKAGES} package preview limit; review fewer updates at a time"
                ));
            }
            let plan = plan.ok_or_else(|| {
                format!(
                    "the reviewed update plan for package {} could not be resolved",
                    request.package_id
                )
            })?;
            let plan_edges = plan.iter().fold(0_usize, |total, package| {
                total.saturating_add(package.dependencies.len())
            });
            total_dependency_edges = total_dependency_edges.saturating_add(plan_edges);
            if total_dependency_edges > MAX_PROFILE_MOD_UPDATE_PREVIEW_DEPENDENCY_EDGES {
                return Err(format!(
                    "update review exceeds the {MAX_PROFILE_MOD_UPDATE_PREVIEW_DEPENDENCY_EDGES} dependency-edge limit; review fewer updates at a time"
                ));
            }
            apply_catalog_install_plan_to_profile(&mut simulated_profile, &plan).map_err(
                |error| format!("the reviewed update plan could not be simulated: {error}"),
            )?;
            simulated_updates.extend(plan.iter().map(|item| item.release.package_id.clone()));
            previews.push(candidate);
        }

        Ok(json!({"profile_id": profile.id, "revision": revision, "updates": previews}))
    }

    fn display_freshness(&self, id: &CatalogId, age: CacheFreshness) -> &'static str {
        match age {
            CacheFreshness::Fresh { .. }
                if self
                    .refresh_attempts
                    .get(id)
                    .is_some_and(|attempt| attempt.status == "failed") =>
            {
                "stale"
            }
            _ => freshness_name(age),
        }
    }

    fn summary(&self, source: &CatalogSource, now_unix_seconds: u64) -> Value {
        let cached = self.manager.cached_catalog(&source.id);
        let cached_package_count = cached.map(|entry| entry.index.packages.len());
        let fetched_at_unix_seconds = cached.map(|entry| entry.fetched_at_unix_seconds);
        let freshness = cached
            .map(|entry| {
                self.display_freshness(
                    &source.id,
                    entry.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                )
            })
            .unwrap_or("missing");
        let refresh_attempt = self.refresh_attempts.get(&source.id);
        json!({
            "id": source.id,
            "name": source.name,
            "index_url": source.index_url,
            "origin": source.origin,
            "enabled": source.enabled,
            "cached_package_count": cached_package_count,
            "fetched_at_unix_seconds": fetched_at_unix_seconds,
            "freshness": freshness,
            "last_refresh_status": refresh_attempt.map(|attempt| attempt.status).unwrap_or("not-checked"),
            "last_refresh_attempt_at_unix_seconds": refresh_attempt.map(|attempt| attempt.attempted_at_unix_seconds),
            "last_refresh_error_code": refresh_attempt.and_then(|attempt| attempt.error_code)
        })
    }

    fn record_refresh_attempt(
        &mut self,
        id: &CatalogId,
        attempted_at_unix_seconds: u64,
        status: &'static str,
        error_code: Option<&'static str>,
    ) {
        self.refresh_attempts.insert(
            id.clone(),
            CatalogRefreshAttempt {
                attempted_at_unix_seconds,
                status,
                error_code,
            },
        );
    }

    fn persist_sources(&self) -> Result<(), String> {
        let bytes = self
            .manager
            .sources_to_json()
            .map_err(|error| error.to_string())?;
        write_catalog_file(
            &self.directory,
            &self.directory.join("sources.json"),
            &bytes,
            MAX_CATALOG_SOURCE_BYTES,
        )
    }
}

pub struct CoreHandle {
    transfers: transfers::Transfers,
    state: Mutex<CoreState>,
    packages: PackageStore,
    package_imports: Mutex<()>,
    refreshing_catalogs: Mutex<BTreeSet<CatalogId>>,
}

struct CatalogRefreshPermit<'a> {
    refreshing_catalogs: &'a Mutex<BTreeSet<CatalogId>>,
    catalog_id: CatalogId,
}

impl Drop for CatalogRefreshPermit<'_> {
    fn drop(&mut self) {
        if let Ok(mut refreshing) = self.refreshing_catalogs.lock() {
            refreshing.remove(&self.catalog_id);
        }
    }
}

impl CoreHandle {
    fn open(data_directory: PathBuf) -> Result<Self, String> {
        let state = CoreState::open(data_directory)?;
        let packages =
            PackageStore::open(state.root.join("packages")).map_err(|error| error.to_string())?;
        Ok(Self {
            transfers: transfers::Transfers::default(),
            state: Mutex::new(state),
            packages,
            package_imports: Mutex::new(()),
            refreshing_catalogs: Mutex::new(BTreeSet::new()),
        })
    }

    fn begin_package_import(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        // PackageStore is shared outside CoreState so archive I/O and tree
        // verification do not block unrelated manager commands. Serialize its
        // import transactions independently to avoid conflicting commits.
        self.package_imports
            .lock()
            .map_err(|_| "package import state is unavailable".to_owned())
    }

    fn begin_catalog_refresh(
        &self,
        catalog_id: &CatalogId,
    ) -> Result<CatalogRefreshPermit<'_>, String> {
        let mut refreshing = self
            .refreshing_catalogs
            .lock()
            .map_err(|_| "catalog refresh state is unavailable".to_owned())?;
        if !refreshing.insert(catalog_id.clone()) {
            return Err("a refresh for this catalog is already running".to_owned());
        }
        Ok(CatalogRefreshPermit {
            refreshing_catalogs: &self.refreshing_catalogs,
            catalog_id: catalog_id.clone(),
        })
    }
}

/// Safe in-process client for Rust shells. It uses the same versioned JSON
/// command contract as the Swift and C++ shells.
#[derive(Clone)]
pub struct ManagerClient {
    core: Arc<CoreHandle>,
}

impl ManagerClient {
    pub fn open(data_directory: impl Into<PathBuf>) -> Result<Self, String> {
        Ok(Self {
            core: Arc::new(CoreHandle::open(data_directory.into())?),
        })
    }

    pub fn request(&self, command: Value) -> Result<Value, String> {
        let request_id = NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
        let request = json!({
            "schema_version": ABI_VERSION,
            "request_id": format!("rust-{request_id}"),
            "command": command
        });
        let bytes =
            serde_json::to_vec(&request).map_err(|_| "cannot encode manager request".to_owned())?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err("manager request exceeds the supported size".to_owned());
        }
        let response = dispatch_core(&self.core, &bytes);
        let response: Value = serde_json::from_slice(&response)
            .map_err(|_| "manager returned an invalid response".to_owned())?;
        if response.get("success").and_then(Value::as_bool) == Some(true) {
            return Ok(response.get("result").cloned().unwrap_or(Value::Null));
        }
        Err(response
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("manager request failed")
            .to_owned())
    }
}

#[repr(C)]
pub struct ByteBuffer {
    pub data: *mut u8,
    pub length: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema_version: u32,
    request_id: String,
    command: Command,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum Command {
    GetOverview,
    ListGameInstallations,
    DiscoverGames,
    AddGameInstallation {
        path: String,
    },
    RemoveGameInstallation {
        installation_id: String,
        confirmed: bool,
    },
    SelectGameInstallation {
        installation_id: String,
    },
    GetStandardLaunchUri {
        installation_id: String,
    },
    RecordStandardLaunchHandoff {
        installation_id: String,
        handed_off: bool,
    },
    ListProfiles,
    OpenMods,
    ClearRecentActivity,
    CreateProfile {
        name: String,
        #[serde(default)]
        target: Option<ProfileTarget>,
    },
    SetProfileTarget {
        profile_id: ProfileId,
        target: ProfileTarget,
        expected_revision: u64,
        confirmed: bool,
    },
    SelectProfile {
        profile_id: ProfileId,
    },
    CloneProfile {
        source_id: ProfileId,
        name: String,
    },
    RenameProfile {
        profile_id: ProfileId,
        name: String,
        expected_revision: u64,
    },
    DeleteProfile {
        profile_id: ProfileId,
        expected_revision: u64,
        confirmed: bool,
    },
    ListProfileHistory {
        profile_id: ProfileId,
    },
    RestoreProfile {
        profile_id: ProfileId,
        source_revision: u64,
        expected_current_revision: u64,
        confirmed: bool,
    },
    ExportProfileBundle {
        profile_id: ProfileId,
        archive_path: PathBuf,
        selected: Vec<PackageId>,
        expected_revision: u64,
    },
    PreviewProfileBundle {
        archive_path: PathBuf,
    },
    ImportProfileBundle {
        archive_path: PathBuf,
        expected_sha256: String,
        target: ProfileTarget,
        resolution: ImportResolutionRequest,
        confirmed: bool,
    },
    ListDownloads,
    CancelDownload {
        id: u64,
    },
    ListStagedUpdates,
    RecoverStagedUpdate {
        tag: String,
    },
    ExportProfile {
        profile_id: ProfileId,
    },
    PreviewProfileImport {
        archive_json: String,
    },
    CommitProfileImport {
        archive_json: String,
        resolution: ImportResolutionRequest,
        #[serde(default)]
        target: Option<ProfileTarget>,
    },
    ReviewLocalPackage {
        archive_path: String,
    },
    CancelLocalPackageReview {
        review_id: String,
    },
    ImportLocalPackage {
        review_id: String,
        profile_id: ProfileId,
        expected_revision: u64,
        package_id: PackageId,
        version: Version,
        confirmed: bool,
    },
    ListProfileMods {
        profile_id: ProfileId,
    },
    PreviewProfileModUpdates {
        profile_id: ProfileId,
        expected_revision: u64,
        updates: Vec<ProfileModUpdateRequest>,
    },
    ConfigFields {
        config_json: String,
        values: Option<Vec<String>>,
    },
    SetProfileModConfig {
        profile_id: ProfileId,
        package_id: PackageId,
        config_json: String,
        expected_revision: u64,
    },
    ClearProfileModConfig {
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
    },
    SetProfileModEnabled {
        profile_id: ProfileId,
        package_id: PackageId,
        enabled: bool,
        expected_revision: u64,
    },
    SetProfileModPin {
        profile_id: ProfileId,
        package_id: PackageId,
        version: Option<Version>,
        expected_revision: u64,
    },
    SetProfileModIgnore {
        profile_id: ProfileId,
        package_id: PackageId,
        version: Option<Version>,
        expected_revision: u64,
    },
    SetProfileLoadOrder {
        profile_id: ProfileId,
        order: Vec<PackageId>,
        expected_revision: u64,
    },
    RemoveProfileMod {
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
        confirmed: bool,
    },
    SyncProfileFolder {
        profile_id: ProfileId,
        folder_path: String,
    },
    ResolveProfileFolderSync {
        profile_id: ProfileId,
        folder_path: String,
        resolution: FolderSyncResolutionRequest,
    },
    GetSettings,
    SaveSettings {
        settings: UserSettings,
    },
    GetOnboarding,
    BeginOrResumeOnboarding,
    AdvanceOnboarding,
    SkipOnboarding,
    ResetOnboarding,
    ChooseOnboardingInstallation {
        installation_id: Option<String>,
    },
    ChooseOnboardingProfile {
        profile_id: ProfileId,
    },
    MarkSetupReviewed,
    ListRecentActivity {
        limit: usize,
    },
    ListPackageRecovery,
    PreviewPackageRecovery {
        operation_id: String,
    },
    DiscardPackageRecovery {
        operation_id: String,
        confirmed: bool,
    },
    RestorePackageRecovery {
        operation_id: String,
        confirmed: bool,
    },
    ListCatalogs,
    AddCustomCatalog {
        id: CatalogId,
        name: String,
        index_url: String,
        confirmed: bool,
    },
    SetCatalogEnabled {
        id: CatalogId,
        enabled: bool,
    },
    RemoveCustomCatalog {
        id: CatalogId,
        confirmed: bool,
    },
    RefreshCatalog {
        id: CatalogId,
    },
    SearchCatalogs {
        query: String,
        source_id: Option<CatalogId>,
        game_id: Option<GameId>,
        installed_filter: String,
    },
    GetCatalogPackage {
        catalog_id: CatalogId,
        package_id: PackageId,
    },
    PreviewCatalogPackageInstall {
        catalog_id: CatalogId,
        package_id: PackageId,
        version: Version,
        profile_id: ProfileId,
        expected_revision: u64,
    },
    DownloadCatalogPackage {
        catalog_id: CatalogId,
        package_id: PackageId,
        version: Version,
        profile_id: ProfileId,
        expected_revision: u64,
        expected_plan_sha256: String,
        confirmed: bool,
    },
    CheckAppUpdate,
    StageAppUpdate {
        expected_tag: String,
        expected_sha256: String,
        expected_size: u64,
        confirmed: bool,
    },
    PreviewDiagnostics,
}

impl Command {
    fn activity_metadata(&self) -> Option<(LogComponent, &'static str, &'static str)> {
        let (component, code, message) = match self {
            Self::CreateProfile { .. } => {
                (LogComponent::Profile, "profile_created", "Profile created.")
            }
            Self::SetProfileTarget { .. } => (
                LogComponent::Profile,
                "profile_target_changed",
                "Profile installation scope changed.",
            ),
            Self::DiscoverGames => (
                LogComponent::Manager,
                "game_discovery_completed",
                "Game installation discovery completed.",
            ),
            Self::AddGameInstallation { .. } => (
                LogComponent::Manager,
                "game_installation_added",
                "A manually selected game installation was added.",
            ),
            Self::RemoveGameInstallation { .. } => (
                LogComponent::Manager,
                "game_installation_removed",
                "A game installation was removed from Waypoint's library.",
            ),
            Self::SelectGameInstallation { .. } => (
                LogComponent::Manager,
                "game_installation_selected",
                "The active game installation changed.",
            ),
            Self::SelectProfile { .. } => (
                LogComponent::Profile,
                "profile_selected",
                "Active profile changed.",
            ),
            Self::CloneProfile { .. } => (
                LogComponent::Profile,
                "profile_cloned",
                "Profile duplicated.",
            ),
            Self::RenameProfile { .. } => {
                (LogComponent::Profile, "profile_renamed", "Profile renamed.")
            }
            Self::DeleteProfile { .. } => {
                (LogComponent::Profile, "profile_deleted", "Profile deleted.")
            }
            Self::RestoreProfile { .. } => (
                LogComponent::Profile,
                "profile_restored",
                "Profile restored.",
            ),
            Self::ExportProfile { .. } => (
                LogComponent::Profile,
                "profile_exported",
                "Profile exported.",
            ),
            Self::CommitProfileImport { .. } => (
                LogComponent::Profile,
                "profile_imported",
                "Profile imported.",
            ),
            Self::ImportLocalPackage { .. } => (
                LogComponent::Package,
                "local_package_imported",
                "Local package was imported into a profile.",
            ),
            Self::SetProfileModEnabled { enabled: true, .. } => (
                LogComponent::Profile,
                "profile_mod_enabled",
                "Package enabled in profile.",
            ),
            Self::SetProfileModEnabled { enabled: false, .. } => (
                LogComponent::Profile,
                "profile_mod_disabled",
                "Package disabled in profile.",
            ),
            Self::SetProfileModPin { .. } => (
                LogComponent::Profile,
                "profile_mod_pin_changed",
                "Package version pin changed.",
            ),
            Self::SetProfileModIgnore { .. } => (
                LogComponent::Profile,
                "profile_mod_ignore_changed",
                "Package ignored version changed.",
            ),
            Self::SetProfileLoadOrder { .. } => (
                LogComponent::Profile,
                "profile_load_order_changed",
                "Profile load order changed.",
            ),
            Self::RemoveProfileMod { .. } => (
                LogComponent::Profile,
                "profile_mod_removed",
                "Package removed from profile.",
            ),
            Self::SetProfileModConfig { .. } => (
                LogComponent::Profile,
                "profile_mod_configuration_saved",
                "Package configuration saved to profile.",
            ),
            Self::ClearProfileModConfig { .. } => (
                LogComponent::Profile,
                "profile_mod_configuration_reset",
                "Package configuration override cleared.",
            ),
            Self::SyncProfileFolder { .. } => (
                LogComponent::Profile,
                "profile_folder_sync_checked",
                "Profile folder sync checked.",
            ),
            Self::ResolveProfileFolderSync { .. } => (
                LogComponent::Profile,
                "profile_folder_sync_resolved",
                "Profile folder sync conflict resolved.",
            ),
            Self::SaveSettings { .. } => {
                (LogComponent::Manager, "settings_saved", "Settings saved.")
            }
            Self::BeginOrResumeOnboarding => (
                LogComponent::Manager,
                "setup_resumed",
                "Setup opened or resumed.",
            ),
            Self::AdvanceOnboarding => (
                LogComponent::Manager,
                "setup_advanced",
                "Setup step completed.",
            ),
            Self::SkipOnboarding => (
                LogComponent::Manager,
                "setup_skipped",
                "Setup skipped for now.",
            ),
            Self::ResetOnboarding => (LogComponent::Manager, "setup_reset", "Setup reset."),
            Self::ChooseOnboardingInstallation { .. } => (
                LogComponent::Manager,
                "setup_installation_selected",
                "Setup installation selection changed.",
            ),
            Self::ChooseOnboardingProfile { .. } => (
                LogComponent::Manager,
                "setup_profile_selected",
                "Setup profile selected.",
            ),
            Self::MarkSetupReviewed => (
                LogComponent::Manager,
                "setup_reviewed",
                "Setup changes reviewed.",
            ),
            Self::AddCustomCatalog { .. } => (
                LogComponent::Catalog,
                "catalog_source_added",
                "Custom catalog source added.",
            ),
            Self::SetCatalogEnabled { enabled: true, .. } => (
                LogComponent::Catalog,
                "catalog_enabled",
                "Catalog source enabled.",
            ),
            Self::SetCatalogEnabled { enabled: false, .. } => (
                LogComponent::Catalog,
                "catalog_disabled",
                "Catalog source disabled.",
            ),
            Self::RemoveCustomCatalog { .. } => (
                LogComponent::Catalog,
                "catalog_source_removed",
                "Custom catalog source removed.",
            ),
            Self::RefreshCatalog { .. } => (
                LogComponent::Catalog,
                "catalog_refreshed",
                "Catalog index refreshed.",
            ),
            Self::CheckAppUpdate => (
                LogComponent::Update,
                "app_update_checked",
                "Waypoint app update check completed.",
            ),
            Self::StageAppUpdate { .. } => (
                LogComponent::Update,
                "app_update_staged",
                "Waypoint app update package was staged and verified.",
            ),
            Self::GetOverview
            | Self::ConfigFields { .. }
            | Self::ListGameInstallations
            | Self::GetStandardLaunchUri { .. }
            | Self::RecordStandardLaunchHandoff { .. }
            | Self::OpenMods
            | Self::ClearRecentActivity
            | Self::ListProfiles
            | Self::ListProfileHistory { .. }
            | Self::ExportProfileBundle { .. }
            | Self::PreviewProfileBundle { .. }
            | Self::ImportProfileBundle { .. }
            | Self::ListDownloads
            | Self::CancelDownload { .. }
            | Self::ListStagedUpdates
            | Self::RecoverStagedUpdate { .. }
            | Self::PreviewProfileImport { .. }
            | Self::ReviewLocalPackage { .. }
            | Self::CancelLocalPackageReview { .. }
            | Self::ListProfileMods { .. }
            | Self::PreviewProfileModUpdates { .. }
            | Self::GetSettings
            | Self::GetOnboarding
            | Self::ListRecentActivity { .. }
            | Self::ListPackageRecovery
            | Self::PreviewPackageRecovery { .. }
            | Self::DiscardPackageRecovery { .. }
            | Self::RestorePackageRecovery { .. }
            | Self::ListCatalogs
            | Self::SearchCatalogs { .. }
            | Self::GetCatalogPackage { .. }
            | Self::PreviewCatalogPackageInstall { .. }
            | Self::DownloadCatalogPackage { .. }
            | Self::PreviewDiagnostics => return None,
        };
        Some((component, code, message))
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum ImportResolutionRequest {
    UseArchiveId,
    KeepBoth { new_id: ProfileId },
    ReplaceExisting { expected_revision: u64 },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum FolderSyncResolutionRequest {
    UseLocal,
    UseShared,
}

#[derive(Serialize)]
struct Response {
    schema_version: u32,
    request_id: String,
    success: bool,
    result: Option<Value>,
    error: Option<FfiError>,
}

#[derive(Serialize)]
struct FfiError {
    code: &'static str,
    message: String,
}

fn ensure_catalog_directory(root: &Path) -> Result<PathBuf, String> {
    let directory = root.join("catalogs");
    match fs::symlink_metadata(&directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("catalog data directory is unsafe".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&directory)
                .map_err(|_| "cannot create catalog data directory".to_owned())?;
        }
        Err(_) => return Err("cannot inspect catalog data directory".to_owned()),
    }
    let canonical = fs::canonicalize(&directory)
        .map_err(|_| "cannot resolve catalog data directory".to_owned())?;
    if canonical.parent() != Some(root) {
        return Err("catalog data directory must remain inside Waypoint data".to_owned());
    }
    Ok(canonical)
}

fn validate_local_archive_path(value: &str) -> Result<(PathBuf, String), String> {
    if value.is_empty() || value.len() > 32 * 1024 || value.chars().any(char::is_control) {
        return Err("selected archive path is invalid".to_owned());
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err("select a local package using an absolute path".to_owned());
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "selected archive must have a valid file name".to_owned())?;
    if file_name.is_empty()
        || file_name.len() > 255
        || file_name
            .chars()
            .any(|character| matches!(character, '/' | '\\' | '\0') || character.is_control())
    {
        return Err("selected archive file name is invalid".to_owned());
    }
    if !waypoint_packages::is_local_library(&path)
        && !Path::new(file_name)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    {
        return Err("select a ZIP, DLL, dylib or SO file".to_owned());
    }
    let file_name = file_name.to_owned();
    Ok((path, file_name))
}

fn read_bounded_regular_file(
    path: &Path,
    maximum_bytes: usize,
    label: &str,
) -> Result<Option<Vec<u8>>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(format!("cannot inspect {label}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{label} path is unsafe"));
    }
    if metadata.len() > maximum_bytes as u64 {
        return Err(format!("{label} exceeds its supported size"));
    }
    let bytes = fs::read(path).map_err(|_| format!("cannot read {label}"))?;
    if bytes.len() > maximum_bytes {
        return Err(format!("{label} exceeds its supported size"));
    }
    Ok(Some(bytes))
}

fn write_catalog_file(
    directory: &Path,
    path: &Path,
    bytes: &[u8],
    maximum_bytes: usize,
) -> Result<(), String> {
    if bytes.len() > maximum_bytes {
        return Err("catalog data exceeds its supported size".to_owned());
    }
    if path.parent() != Some(directory) {
        return Err("catalog data path is outside its storage directory".to_owned());
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("catalog data path is unsafe".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("cannot inspect existing catalog data".to_owned()),
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = directory.join(format!("catalog-stage-{timestamp}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|_| "cannot stage catalog data".to_owned())?;
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("cannot write staged catalog data".to_owned());
    }
    drop(file);
    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("cannot commit catalog data".to_owned());
    }
    Ok(())
}

fn remove_regular_file_if_present(path: &Path, label: &str) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(format!("cannot inspect {label}")),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(format!("{label} path is unsafe"))
        }
        Ok(_) => fs::remove_file(path).map_err(|_| format!("cannot remove {label}")),
    }
}

fn catalog_cache_path(directory: &Path, id: &CatalogId) -> PathBuf {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(id.as_str().len() * 2);
    for byte in id.as_str().bytes() {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    directory.join(format!("cache-{encoded}.json"))
}

fn freshness_name(freshness: CacheFreshness) -> &'static str {
    match freshness {
        CacheFreshness::Fresh { .. } => "fresh",
        CacheFreshness::Stale { .. } => "stale",
        CacheFreshness::ClockSkew => "clock-skew",
    }
}

fn current_catalog_target() -> Option<(TargetOperatingSystem, TargetArchitecture)> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return Some((TargetOperatingSystem::Windows, TargetArchitecture::X86_64));
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        return Some((TargetOperatingSystem::Windows, TargetArchitecture::Aarch64));
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        return Some((TargetOperatingSystem::MacOs, TargetArchitecture::X86_64));
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return Some((TargetOperatingSystem::MacOs, TargetArchitecture::Aarch64));
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        return Some((TargetOperatingSystem::Linux, TargetArchitecture::X86_64));
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        return Some((TargetOperatingSystem::Linux, TargetArchitecture::Aarch64));
    }
    #[allow(unreachable_code)]
    None
}

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn game_installation_json(
    installation: &GameInstallation,
    selected: bool,
    unique_steam_install: bool,
) -> Value {
    let present = installation.is_present();
    let launch_unavailable_reason = if !present {
        Some("installation-missing")
    } else if !installation.can_open_through_steam() {
        Some("launcher-route-unavailable")
    } else if !unique_steam_install {
        Some("multiple-steam-installations")
    } else {
        None
    };
    json!({
        "id": installation.id,
        "game_id": installation.game_id,
        "display_name": installation.display_name,
        "path": installation.path,
        "source": installation.source.as_str(),
        "provider_product_id": installation.provider_product_id,
        "provider_build_id": installation.provider_build_id,
        "identity_status": installation.identity_status,
        "identity_evidence": installation.identity_evidence,
        "identity_adapter": installation.identity_adapter,
        "is_selected": selected,
        "present": present,
        "standard_launch_available": launch_unavailable_reason.is_none(),
        "standard_launch_unavailable_reason": launch_unavailable_reason,
        "modded_launch_available": false,
        "compatibility_status": "unsupported"
    })
}

fn record_unavailable_catalog_cache(diagnostics: &mut DiagnosticLog) {
    let _ = diagnostics.record(
        LogLevel::Warning,
        LogComponent::Catalog,
        "catalog_cache_unavailable",
        "A saved catalog index could not be loaded. Refresh the source to replace its cache.",
        Default::default(),
    );
}

impl CoreState {
    fn open(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&root)
            .map_err(|_| "cannot create Waypoint data directory".to_owned())?;
        let root = fs::canonicalize(&root)
            .map_err(|_| "cannot resolve Waypoint data directory".to_owned())?;
        let profiles =
            FileProfileStore::open(root.join("profiles")).map_err(|error| error.to_string())?;
        let settings =
            SettingsStore::open(root.join("settings")).map_err(|error| error.to_string())?;
        let mut diagnostics =
            DiagnosticLog::open(root.join("diagnostics"), RedactionRules::for_current_user())
                .map_err(|error| error.to_string())?;
        let catalogs = CatalogStore::open(&root, &mut diagnostics)?;
        let installations = match InstallationRegistry::open(root.join("games")) {
            Ok(installations) => installations,
            Err(_) => {
                let _ = diagnostics.record(
                    LogLevel::Warning,
                    LogComponent::Manager,
                    "game_registry_unavailable",
                    "Game installation data could not be loaded. Existing data was left unchanged; game library operations are disabled.",
                    Default::default(),
                );
                InstallationRegistry::unavailable(root.join("games"))
            }
        };
        let onboarding_path = root.join("onboarding.json");
        let onboarding = load_onboarding(&onboarding_path)?;
        Ok(Self {
            root,
            profiles,
            settings,
            diagnostics,
            catalogs,
            installations,
            pending_package_reviews: BTreeMap::new(),
            onboarding_path,
            onboarding,
        })
    }

    fn dispatch(&mut self, command: Command) -> Result<Value, String> {
        match command {
            Command::GetOverview => self.overview(),
            Command::ConfigFields {
                config_json,
                values,
            } => config_fields::edit(&config_json, values),
            Command::ListGameInstallations => self.list_game_installations(),
            Command::DiscoverGames => self.discover_games(),
            Command::AddGameInstallation { path } => self.add_game_installation(path),
            Command::RemoveGameInstallation {
                installation_id,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm removing this game from the Waypoint library".to_owned());
                }
                let removed = self
                    .installations
                    .remove(&installation_id)
                    .map_err(|error| error.to_string())?;
                Ok(
                    json!({"installation_id": installation_id, "removed": removed, "game_files_modified": false}),
                )
            }
            Command::SelectGameInstallation { installation_id } => {
                self.installations
                    .select(&installation_id)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"installation_id": installation_id, "selected": true}))
            }
            Command::GetStandardLaunchUri { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if self.installations.selected_id() != Some(installation_id.as_str()) {
                    return Err(
                        "select this game installation in the library before launching".to_owned(),
                    );
                }
                let Some(installation) = self
                    .installations
                    .list()
                    .into_iter()
                    .find(|item| item.id == installation_id)
                else {
                    return Err("select a saved game installation before launching".to_owned());
                };
                let duplicate_steam_app_installs = self
                    .installations
                    .list()
                    .iter()
                    .filter(|item| {
                        item.source.as_str() == "steam"
                            && item.provider_product_id == installation.provider_product_id
                            && item.is_present()
                    })
                    .count()
                    > 1;
                if !installation.is_present()
                    || !installation.can_open_through_steam()
                    || duplicate_steam_app_installs
                {
                    return Err(if duplicate_steam_app_installs {
                        "multiple Steam installations are registered; Waypoint cannot choose the intended one for the standard launcher handoff".to_owned()
                    } else {
                        "this installation has no available standard Steam launcher route"
                            .to_owned()
                    });
                }
                Ok(json!({
                    "installation_id": installation_id,
                    "provider_product_id": installation.provider_product_id,
                    "uri": format!("steam://rungameid/{}", installation.provider_product_id.as_deref().unwrap_or_default()),
                    "handoff_only": true,
                    "game_process_tracked": false,
                    "modded_launch_available": false
                }))
            }
            Command::RecordStandardLaunchHandoff {
                installation_id,
                handed_off,
            } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if !self
                    .installations
                    .list()
                    .iter()
                    .any(|item| item.id == installation_id)
                {
                    return Err(
                        "game installation is no longer saved in the Waypoint library".to_owned(),
                    );
                }
                let (level, code, message) = if handed_off {
                    (
                        LogLevel::Info,
                        "standard_launch_handed_off",
                        "The operating system received the standard Steam launch request. This does not confirm game startup.",
                    )
                } else {
                    (
                        LogLevel::Warning,
                        "standard_launch_handoff_failed",
                        "The operating system did not accept the standard Steam launch request.",
                    )
                };
                self.diagnostics
                    .record(
                        level,
                        LogComponent::Manager,
                        code,
                        message,
                        Default::default(),
                    )
                    .map_err(|error| error.to_string())?;
                Ok(json!({"recorded": true}))
            }
            Command::ListProfiles => self.list_profiles(),
            Command::OpenMods => {
                let target = self.current_profile_target();
                if target == ProfileTarget::Unassigned && self.installations.selected_id().is_some()
                {
                    return Err("selected installation is unavailable".to_owned());
                }
                if self
                    .profiles
                    .active_profile_for(&target)
                    .map_err(|error| error.to_string())?
                    .is_none()
                {
                    let existing = self
                        .profiles
                        .list()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .find(|profile| profile.target == target);
                    if let Some(profile) = existing {
                        self.profiles
                            .select(&profile.id)
                            .map_err(|error| error.to_string())?;
                    } else {
                        self.create_profile("Default".to_owned(), Some(target))?;
                    }
                }
                self.list_profiles()
            }
            Command::ClearRecentActivity => {
                self.diagnostics
                    .record(
                        LogLevel::Info,
                        LogComponent::Manager,
                        "activity_cleared",
                        "Recent activity hidden.",
                        BTreeMap::new(),
                    )
                    .map_err(|error| error.to_string())?;
                Ok(json!([]))
            }
            Command::CreateProfile { name, target } => self.create_profile(name, target),
            Command::SetProfileTarget {
                profile_id,
                target,
                expected_revision,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm the profile scope change before continuing".to_owned());
                }
                self.validate_profile_target(&target)?;
                let revision = self
                    .profiles
                    .set_target(&profile_id, target.clone(), expected_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "target": target, "revision": revision}))
            }
            Command::SelectProfile { profile_id } => {
                self.profiles
                    .select(&profile_id)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id}))
            }
            Command::CloneProfile { source_id, name } => self.clone_profile(source_id, name),
            Command::RenameProfile {
                profile_id,
                name,
                expected_revision,
            } => {
                let revision = self
                    .profiles
                    .rename(&profile_id, name, expected_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision}))
            }
            Command::DeleteProfile {
                profile_id,
                expected_revision,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm profile deletion before continuing".to_owned());
                }
                let revision = self
                    .profiles
                    .delete(&profile_id, expected_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision}))
            }
            Command::ListProfileHistory { profile_id } => {
                let history = self
                    .profiles
                    .history(&profile_id)
                    .map_err(|error| error.to_string())?;
                serde_json::to_value(
                    history
                        .iter()
                        .map(|entry| {
                            json!({
                                "revision": entry.revision,
                                "deleted": entry.deleted
                            })
                        })
                        .collect::<Vec<_>>(),
                )
                .map_err(|error| error.to_string())
            }
            Command::RestoreProfile {
                profile_id,
                source_revision,
                expected_current_revision,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm profile restoration before continuing".to_owned());
                }
                let revision = self
                    .profiles
                    .restore(&profile_id, source_revision, expected_current_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision}))
            }
            Command::ExportProfileBundle { .. }
            | Command::PreviewProfileBundle { .. }
            | Command::ImportProfileBundle { .. }
            | Command::ListDownloads
            | Command::CancelDownload { .. }
            | Command::ListStagedUpdates
            | Command::RecoverStagedUpdate { .. } => {
                Err("file operation requires worker dispatch".into())
            }
            Command::ExportProfile { profile_id } => {
                let bytes = self
                    .profiles
                    .export(&profile_id)
                    .map_err(|error| error.to_string())?;
                let archive_json = String::from_utf8(bytes)
                    .map_err(|_| "profile archive encoding is invalid".to_owned())?;
                Ok(json!({"profile_id": profile_id, "archive_json": archive_json}))
            }
            Command::PreviewProfileImport { archive_json } => {
                let source_preview = self
                    .profiles
                    .preview_import(archive_json.as_bytes())
                    .map_err(|error| error.to_string())?;
                let target = self.resolve_import_target(source_preview.source_target())?;
                let preview = self
                    .profiles
                    .preview_import_for_target(archive_json.as_bytes(), target)
                    .map_err(|error| error.to_string())?;
                let source_target_display_name =
                    self.profile_target_display_name(preview.source_target());
                let target_display_name =
                    self.profile_target_display_name(&preview.profile().target);
                Ok(json!({
                    "profile_id": preview.profile().id,
                    "name": preview.profile().name,
                    "mod_count": preview.profile().mods.len(),
                    "existing_revision": preview.existing_revision(),
                    "source_target": preview.source_target(),
                    "source_target_display_name": source_target_display_name,
                    "target": preview.profile().target,
                    "target_display_name": target_display_name,
                    "scope_changed": preview.source_target() != &preview.profile().target
                }))
            }
            Command::CommitProfileImport {
                archive_json,
                resolution,
                target,
            } => {
                let source_preview = self
                    .profiles
                    .preview_import(archive_json.as_bytes())
                    .map_err(|error| error.to_string())?;
                let target = match target {
                    Some(target) => target,
                    None => self.resolve_import_target(source_preview.source_target())?,
                };
                self.validate_import_profile_target(&target)?;
                let preview = self
                    .profiles
                    .preview_import_for_target(archive_json.as_bytes(), target.clone())
                    .map_err(|error| error.to_string())?;
                let resolution = match resolution {
                    ImportResolutionRequest::UseArchiveId => ImportResolution::UseArchiveId,
                    ImportResolutionRequest::KeepBoth { new_id } => {
                        ImportResolution::KeepBoth(new_id)
                    }
                    ImportResolutionRequest::ReplaceExisting { expected_revision } => {
                        ImportResolution::ReplaceExisting { expected_revision }
                    }
                };
                let (profile_id, revision) = self
                    .profiles
                    .commit_import(preview, resolution)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision, "target": target}))
            }
            Command::ReviewLocalPackage { .. } => {
                Err("local package review must run outside the manager state lock".to_owned())
            }
            Command::CancelLocalPackageReview { review_id } => {
                let cancelled = self.pending_package_reviews.remove(&review_id).is_some();
                Ok(json!({"review_id": review_id, "cancelled": cancelled}))
            }
            Command::ImportLocalPackage { .. } => {
                Err("local package import must run outside the manager state lock".to_owned())
            }
            Command::ListProfileMods { profile_id } => self.list_profile_mods(&profile_id),
            Command::PreviewProfileModUpdates {
                profile_id,
                expected_revision,
                updates,
            } => {
                let (profile, current_revision) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed since update candidates were loaded (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                self.catalogs.preview_profile_mod_updates(
                    &profile,
                    current_revision,
                    updates,
                    now_unix_seconds(),
                )
            }
            Command::SetProfileModConfig {
                profile_id,
                package_id,
                config_json,
                expected_revision,
            } => {
                self.set_profile_mod_config(profile_id, package_id, config_json, expected_revision)
            }
            Command::ClearProfileModConfig {
                profile_id,
                package_id,
                expected_revision,
            } => self.clear_profile_mod_config(profile_id, package_id, expected_revision),
            Command::SetProfileModEnabled {
                profile_id,
                package_id,
                enabled,
                expected_revision,
            } => self.set_profile_mod_enabled(profile_id, package_id, enabled, expected_revision),
            Command::SetProfileModPin {
                profile_id,
                package_id,
                version,
                expected_revision,
            } => self.set_profile_mod_policy(
                profile_id,
                package_id,
                version,
                expected_revision,
                true,
            ),
            Command::SetProfileModIgnore {
                profile_id,
                package_id,
                version,
                expected_revision,
            } => self.set_profile_mod_policy(
                profile_id,
                package_id,
                version,
                expected_revision,
                false,
            ),
            Command::SetProfileLoadOrder {
                profile_id,
                order,
                expected_revision,
            } => self.set_profile_load_order(profile_id, order, expected_revision),
            Command::RemoveProfileMod {
                profile_id,
                package_id,
                expected_revision,
                confirmed,
            } => self.remove_profile_mod(profile_id, package_id, expected_revision, confirmed),
            Command::SyncProfileFolder {
                profile_id,
                folder_path,
            } => {
                let (profile, _) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                self.validate_import_profile_target(&profile.target)?;
                let result = self
                    .profiles
                    .sync_to_folder(&profile_id, PathBuf::from(folder_path))
                    .map_err(|error| error.to_string())?;
                folder_sync_result(profile_id, result)
            }
            Command::ResolveProfileFolderSync {
                profile_id,
                folder_path,
                resolution,
            } => {
                let (profile, _) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                self.validate_import_profile_target(&profile.target)?;
                let resolution = match resolution {
                    FolderSyncResolutionRequest::UseLocal => FolderSyncResolution::UseLocal,
                    FolderSyncResolutionRequest::UseShared => FolderSyncResolution::UseShared,
                };
                let result = self
                    .profiles
                    .resolve_folder_sync(&profile_id, PathBuf::from(folder_path), resolution)
                    .map_err(|error| error.to_string())?;
                folder_sync_result(profile_id, result)
            }
            Command::GetSettings => {
                let settings = self.settings.load().map_err(|error| error.to_string())?;
                serde_json::to_value(settings).map_err(|error| error.to_string())
            }
            Command::SaveSettings { settings } => {
                self.settings
                    .save(&settings)
                    .map_err(|error| error.to_string())?;
                serde_json::to_value(settings).map_err(|error| error.to_string())
            }
            Command::GetOnboarding => self.onboarding_json(),
            Command::BeginOrResumeOnboarding => {
                let step = self
                    .onboarding
                    .begin_or_resume()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                Ok(json!({"step": step}))
            }
            Command::AdvanceOnboarding => {
                if self.onboarding.step == waypoint_application::OnboardingStep::GameSelection {
                    let selected_installation_id = self
                        .onboarding
                        .selected_installation_id
                        .as_deref()
                        .ok_or_else(|| {
                            "choose an installation before continuing setup".to_owned()
                        })?;
                    self.installations
                        .reload()
                        .map_err(|error| error.to_string())?;
                    let selected_installation_is_present =
                        self.installations.list().iter().any(|installation| {
                            installation.id == selected_installation_id && installation.is_present()
                        });
                    if !selected_installation_is_present {
                        return Err(
                            "choose a currently present installation before continuing setup"
                                .to_owned(),
                        );
                    }
                }
                let step = self
                    .onboarding
                    .advance()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                Ok(json!({"step": step}))
            }
            Command::SkipOnboarding => {
                self.onboarding
                    .skip_for_now()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ResetOnboarding => {
                self.onboarding.reset();
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ChooseOnboardingInstallation { installation_id } => {
                if let Some(selected_installation_id) = &installation_id {
                    self.installations
                        .reload()
                        .map_err(|error| error.to_string())?;
                    let installation_is_present =
                        self.installations.list().iter().any(|installation| {
                            installation.id == *selected_installation_id
                                && installation.is_present()
                        });
                    if !installation_is_present {
                        return Err("select a present installation from the library".to_owned());
                    }
                    self.installations
                        .select(selected_installation_id)
                        .map_err(|error| error.to_string())?;
                }
                self.onboarding
                    .choose_installation(installation_id)
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ChooseOnboardingProfile { profile_id } => {
                let (profile, _) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                let expected_target = self
                    .onboarding
                    .selected_installation_id
                    .as_ref()
                    .and_then(|installation_id| {
                        self.profile_target_for_installation(installation_id)
                    })
                    .unwrap_or(ProfileTarget::Unassigned);
                if profile.target != expected_target {
                    return Err(
                        "choose a profile assigned to the installation selected in setup"
                            .to_owned(),
                    );
                }
                self.onboarding
                    .choose_profile(profile_id)
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::MarkSetupReviewed => {
                self.onboarding
                    .mark_setup_reviewed()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ListRecentActivity { limit } => serde_json::to_value(
                self.diagnostics
                    .recent(limit.min(MAX_ACTIVITY_EVENTS))
                    .take_while(|event| event.code != "activity_cleared")
                    .cloned()
                    .collect::<Vec<_>>(),
            )
            .map_err(|error| error.to_string()),
            Command::ListPackageRecovery | Command::PreviewPackageRecovery { .. } => Err(
                "package recovery inspection must run outside the manager state lock".to_owned(),
            ),
            Command::DiscardPackageRecovery { .. } | Command::RestorePackageRecovery { .. } => {
                Err("package recovery actions must run outside the manager state lock".to_owned())
            }
            Command::ListCatalogs => self.catalogs.list(now_unix_seconds()),
            Command::AddCustomCatalog {
                id,
                name,
                index_url,
                confirmed,
            } => {
                let source = CatalogSource::user_added(id, name, index_url, confirmed)
                    .map_err(|error| error.to_string())?;
                self.catalogs.add_custom_source(source, now_unix_seconds())
            }
            Command::SetCatalogEnabled { id, enabled } => {
                self.catalogs.set_enabled(&id, enabled, now_unix_seconds())
            }
            Command::RemoveCustomCatalog { id, confirmed } => {
                if !confirmed {
                    return Err("confirm custom catalog removal before continuing".to_owned());
                }
                self.catalogs.remove_custom_source(&id)
            }
            Command::RefreshCatalog { .. } => {
                Err("catalog refresh must run outside the manager state lock".to_owned())
            }
            Command::SearchCatalogs {
                query,
                source_id,
                game_id,
                installed_filter,
            } => self.search_catalogs(query, source_id, game_id, installed_filter),
            Command::GetCatalogPackage {
                catalog_id,
                package_id,
            } => self
                .catalogs
                .package_detail_snapshot(&catalog_id, &package_id, now_unix_seconds())?
                .finish(),
            Command::PreviewCatalogPackageInstall {
                catalog_id,
                package_id,
                version,
                profile_id,
                expected_revision,
            } => {
                let (profile, current_revision) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed before dependency review (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                let plan = self.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                if plan.is_empty() || plan.len() > MAX_CATALOG_INSTALL_PLAN_REVIEW_PACKAGES {
                    return Err(format!(
                        "catalog install plan exceeds the {MAX_CATALOG_INSTALL_PLAN_REVIEW_PACKAGES} package review limit"
                    ));
                }
                let plan_sha256 = catalog_install_plan_sha256(&plan, &profile)?;
                Ok(json!({
                    "catalog_id": catalog_id,
                    "package_id": package_id,
                    "version": version,
                    "profile_id": profile_id,
                    "revision": current_revision,
                    "plan_sha256": plan_sha256,
                    "plan_packages": catalog_install_plan_preview(&plan, &profile),
                    "game_files_modified": false
                }))
            }
            Command::DownloadCatalogPackage { .. } => {
                Err("catalog package downloads must run outside the manager state lock".to_owned())
            }
            Command::CheckAppUpdate | Command::StageAppUpdate { .. } => {
                Err("app update commands must run outside the manager state lock".to_owned())
            }
            Command::PreviewDiagnostics => {
                let preview = self
                    .diagnostics
                    .preview_bundle()
                    .map_err(|error| error.to_string())?;
                let bundle: Value = serde_json::from_slice(preview.save_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(bundle)
            }
        }
    }

    fn search_catalogs(
        &self,
        query: String,
        source_id: Option<CatalogId>,
        game_id: Option<GameId>,
        installed_filter: String,
    ) -> Result<Value, String> {
        if query.len() > MAX_SEARCH_QUERY_BYTES || query.chars().any(char::is_control) {
            return Err(format!(
                "catalog search query must be at most {MAX_SEARCH_QUERY_BYTES} bytes and contain no control characters"
            ));
        }
        let installed_filter = match installed_filter.as_str() {
            "all" => InstalledFilter::All,
            "installed" => InstalledFilter::Installed,
            "available" => InstalledFilter::Available,
            _ => return Err("catalog installed filter is invalid".to_owned()),
        };
        let installed = self
            .profiles
            .active_profile_for(&self.current_profile_target())
            .map_err(|error| error.to_string())?
            .map(|(profile, _)| profile.mods.into_keys().collect::<BTreeSet<_>>())
            .unwrap_or_default();
        let query = PackageSearch {
            text: query,
            source: source_id,
            game: game_id,
            installed,
            installed_filter,
        };
        let (hits, truncated) = self.catalogs.manager.search_limited(
            &query,
            now_unix_seconds(),
            DEFAULT_CACHE_TTL_SECONDS,
            MAX_CATALOG_SEARCH_RESULTS,
        );
        let sources = self
            .catalogs
            .manager
            .sources()
            .map(|source| (source.id.clone(), source))
            .collect::<BTreeMap<_, _>>();
        let results = hits
            .iter()
            .filter_map(|hit| {
                let source = sources.get(hit.catalog)?;
                Some(json!({
                    "catalog_id": hit.catalog,
                    "catalog_name": source.name,
                    "origin": hit.origin,
                    "freshness": self.catalogs.display_freshness(hit.catalog, hit.freshness),
                    "package": {
                        "id": &hit.package.id,
                        "name": &hit.package.name,
                        "author": &hit.package.author,
                        "description": &hit.package.description
                    }
                }))
            })
            .collect::<Vec<_>>();
        Ok(json!({"results": results, "truncated": truncated}))
    }

    fn list_profile_mods(&self, profile_id: &ProfileId) -> Result<Value, String> {
        let (profile, revision) = self
            .profiles
            .get(profile_id)
            .map_err(|error| error.to_string())?;
        let positions = profile
            .load_order
            .iter()
            .enumerate()
            .map(|(index, package_id)| (package_id.clone(), index))
            .collect::<BTreeMap<_, _>>();
        let update_candidates = self
            .catalogs
            .profile_mod_update_candidates(&profile, now_unix_seconds());
        let mut mods = Vec::with_capacity(profile.mods.len());
        for (package_id, entry) in &profile.mods {
            let source = serde_json::to_value(&entry.source).map_err(|error| error.to_string())?;
            let update_candidate = update_candidates.get(package_id);
            let config_json = profile
                .mod_config
                .get(package_id)
                .map(serde_json::to_string_pretty)
                .transpose()
                .map_err(|_| "package configuration cannot be encoded".to_owned())?
                .unwrap_or_else(|| "{}".to_owned());
            mods.push(json!({
                "package_id": package_id,
                "version": entry.version,
                "enabled": entry.enabled,
                "source": source,
                "dependencies": entry.dependencies,
                "pinned_version": entry.pinned_version,
                "ignored_version": entry.ignored_version,
                "update_candidate": update_candidate,
                "load_order_index": positions.get(package_id),
                "has_config_override": profile.mod_config.contains_key(package_id),
                "config_json": config_json
            }));
        }
        Ok(json!({"profile_id": profile.id, "revision": revision, "mods": mods}))
    }

    fn set_profile_mod_config(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        config_json: String,
        expected_revision: u64,
    ) -> Result<Value, String> {
        if config_json.len() > MAX_MOD_CONFIG_BYTES {
            return Err(format!(
                "package configuration exceeds the {} byte limit",
                MAX_MOD_CONFIG_BYTES
            ));
        }
        let config: Value = serde_json::from_str(&config_json)
            .map_err(|error| format!("package configuration is not valid JSON: {error}"))?;
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        if profile.mod_config.get(&package_id) == Some(&config) {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "has_config_override": true
            }));
        }
        profile
            .set_mod_config(&package_id, config)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "has_config_override": true
        }))
    }

    fn clear_profile_mod_config(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        if !profile.mods.contains_key(&package_id) {
            return Err("package is not present in the selected profile".to_owned());
        }
        if !profile.mod_config.contains_key(&package_id) {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "has_config_override": false
            }));
        }
        profile.mod_config.remove(&package_id);
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "has_config_override": false
        }))
    }

    fn profile_for_update(
        &self,
        profile_id: &ProfileId,
        expected_revision: u64,
    ) -> Result<Profile, String> {
        let (profile, actual_revision) = self
            .profiles
            .get(profile_id)
            .map_err(|error| error.to_string())?;
        if actual_revision != expected_revision {
            return Err(format!(
                "profile changed since it was opened (expected revision {expected_revision}, current revision {actual_revision})"
            ));
        }
        Ok(profile)
    }

    fn set_profile_mod_enabled(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        enabled: bool,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let previously_enabled = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?
            .enabled;
        if previously_enabled == enabled {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "enabled": enabled,
                "load_order": profile.load_order
            }));
        }
        profile
            .set_enabled(&package_id, enabled)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile.clone(), expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "enabled": enabled,
            "load_order": profile.load_order
        }))
    }

    fn set_profile_mod_policy(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        version: Option<Version>,
        expected_revision: u64,
        pin: bool,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get_mut(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let existing = if pin {
            &mut entry.pinned_version
        } else {
            &mut entry.ignored_version
        };
        if *existing == version {
            return Ok(if pin {
                json!({
                    "profile_id": profile_id,
                    "revision": expected_revision,
                    "package_id": package_id,
                    "pinned_version": version
                })
            } else {
                json!({
                    "profile_id": profile_id,
                    "revision": expected_revision,
                    "package_id": package_id,
                    "ignored_version": version
                })
            });
        }
        *existing = version.clone();
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(if pin {
            json!({
                "profile_id": profile_id,
                "revision": revision,
                "package_id": package_id,
                "pinned_version": version
            })
        } else {
            json!({
                "profile_id": profile_id,
                "revision": revision,
                "package_id": package_id,
                "ignored_version": version
            })
        })
    }

    fn set_profile_load_order(
        &self,
        profile_id: ProfileId,
        order: Vec<PackageId>,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        if profile.load_order == order {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "load_order": order
            }));
        }
        profile
            .set_load_order(order)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile.clone(), expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "load_order": profile.load_order
        }))
    }

    fn remove_profile_mod(
        &mut self,
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
        confirmed: bool,
    ) -> Result<Value, String> {
        if !confirmed {
            return Err("confirm package removal from this profile before continuing".to_owned());
        }
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let removed = profile
            .remove_mod(&package_id)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;

        let store_cleanup_status = match removed.source {
            PackageSource::Catalog { .. } => "not-local",
            PackageSource::Local { .. } => "retained-profile-history",
        };
        if store_cleanup_status == "retained-profile-history" {
            let _ = self.diagnostics.record(
                LogLevel::Info,
                LogComponent::Package,
                "local_package_store_retained",
                "Profile entry was removed; the private package copy was retained for profile history and reuse.",
                Default::default(),
            );
        }
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "removed": true,
            "store_cleanup_status": store_cleanup_status,
            "recovery_operation": null
        }))
    }

    fn overview(&self) -> Result<Value, String> {
        let manifest =
            CompatibilityManifest::from_json(include_bytes!("../../../support/compatibility.json"))
                .map_err(|error| error.to_string())?;
        let runtime_verified_cells = manifest
            .cells
            .iter()
            .filter(|cell| cell.status == waypoint_compatibility::EvidenceStatus::RuntimeVerified)
            .count();
        let profiles = self.profiles.list().map_err(|error| error.to_string())?;
        let game_installation_count = self.installations.list().len();
        let settings = self.settings.load().map_err(|error| error.to_string())?;
        let onboarding_step = self.onboarding.step;
        Ok(json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "data_directory_ready": self.root.is_dir(),
            "profile_count": profiles.len(),
            "game_installation_count": game_installation_count,
            "game_installation_registry_available": self.installations.is_available(),
            "active_profile": profiles.iter().find(|profile| profile.is_active).map(|profile| &profile.id),
            "appearance": settings.appearance,
            "update_channel": settings.update_channel,
            "runtime_verified_cells": runtime_verified_cells,
            "modded_launch_available": false,
            "onboarding_step": onboarding_step
        }))
    }

    fn list_game_installations(&mut self) -> Result<Value, String> {
        self.installations
            .reload()
            .map_err(|error| error.to_string())?;
        let installations = self.installations.list();
        let selected_id = self.installations.selected_id();
        Ok(json!({
            "installations": installations.iter().map(|installation| {
                let duplicate_steam_app_installs = installations.iter()
                    .filter(|candidate| {
                        candidate.source.as_str() == "steam"
                            && candidate.provider_product_id == installation.provider_product_id
                            && candidate.is_present()
                    })
                    .count() > 1;
                game_installation_json(
                    installation,
                    selected_id == Some(installation.id.as_str()),
                    !duplicate_steam_app_installs,
                )
            }).collect::<Vec<_>>()
        }))
    }

    fn discover_games(&mut self) -> Result<Value, String> {
        let discovery = self.installations.discover_known_providers();
        for warning in &discovery.warnings {
            let _ = self.diagnostics.record(
                LogLevel::Warning,
                LogComponent::Manager,
                warning,
                "A local game-store metadata source could not be fully read; other discovery results were preserved.",
                Default::default(),
            );
        }
        let discovered = discovery.installations;
        let all_installations = self.installations.list();
        Ok(json!({
            "installations": discovered.iter().map(|installation| {
                let duplicate_steam_app_installs = all_installations.iter()
                    .filter(|candidate| {
                        candidate.source.as_str() == "steam"
                            && candidate.provider_product_id == installation.provider_product_id
                            && candidate.is_present()
                    })
                    .count() > 1;
                game_installation_json(
                    installation,
                    self.installations.selected_id() == Some(installation.id.as_str()),
                    !duplicate_steam_app_installs,
                )
            }).collect::<Vec<_>>(),
            "total_installations": all_installations.len(),
            "provider_warnings": discovery.warnings,
            "game_files_modified": false,
            "modded_launch_available": false
        }))
    }

    fn add_game_installation(&mut self, path: String) -> Result<Value, String> {
        let installation = self
            .installations
            .add_manual(PathBuf::from(path))
            .map_err(|error| error.to_string())?;
        let selected = self.installations.selected_id() == Some(installation.id.as_str());
        Ok(game_installation_json(&installation, selected, false))
    }

    fn list_profiles(&self) -> Result<Value, String> {
        let current_target = self.current_profile_target();
        let profiles = self.profiles.list().map_err(|error| error.to_string())?;
        let installation_names = self
            .installations
            .list()
            .into_iter()
            .map(|installation| (installation.id, installation.display_name))
            .collect::<BTreeMap<_, _>>();
        serde_json::to_value(
            profiles
                .iter()
                .map(|profile| {
                    let target_display_name = match &profile.target {
                        ProfileTarget::Unassigned => None,
                        ProfileTarget::Installation { installation_id } => installation_names
                            .get(installation_id)
                            .cloned()
                            .or_else(|| Some(installation_id.clone())),
                        ProfileTarget::Game { game_id } => Some(game_id.to_string()),
                    };
                    json!({
                        "id": profile.id,
                        "name": profile.name,
                        "target": profile.target,
                        "target_display_name": target_display_name,
                        "revision": profile.revision,
                        "installed_package_count": profile.installed_package_count,
                        "enabled_package_count": profile.enabled_package_count,
                        "is_current": profile.is_active && profile.target == current_target,
                        "is_active": profile.is_active
                    })
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|error| error.to_string())
    }

    fn create_profile(
        &mut self,
        name: String,
        target: Option<ProfileTarget>,
    ) -> Result<Value, String> {
        let target = target.unwrap_or_else(|| self.current_profile_target());
        self.validate_profile_target(&target)?;
        let id = profile_id_from_name(&name, &target, &self.profiles)?;
        let mut profile =
            Profile::new(id.clone(), name.trim().to_owned()).map_err(|error| error.to_string())?;
        profile.target = target.clone();
        profile.validate().map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .create(profile)
            .map_err(|error| error.to_string())?;
        if self
            .profiles
            .active_profile_for(&target)
            .map_err(|error| error.to_string())?
            .is_none()
        {
            self.profiles
                .select(&id)
                .map_err(|error| error.to_string())?;
        }
        Ok(json!({"profile_id": id, "target": target, "revision": revision}))
    }

    fn clone_profile(&self, source_id: ProfileId, name: String) -> Result<Value, String> {
        let (source, _) = self
            .profiles
            .get(&source_id)
            .map_err(|error| error.to_string())?;
        let new_id = profile_id_from_name(&name, &source.target, &self.profiles)?;
        let profile = self
            .profiles
            .clone_profile(&source_id, new_id.clone(), name.trim().to_owned())
            .map_err(|error| error.to_string())?;
        Ok(json!({"profile_id": profile.id, "revision": 1}))
    }

    fn current_profile_target(&self) -> ProfileTarget {
        let Some(installation_id) = self.installations.selected_id() else {
            return ProfileTarget::Unassigned;
        };
        let Some(installation) =
            self.installations.list().into_iter().find(|installation| {
                installation.id == installation_id && installation.is_present()
            })
        else {
            return ProfileTarget::Unassigned;
        };
        if installation.identity_status == waypoint_discovery::IdentityStatus::GameValidated
            && installation.identity_adapter.is_some()
        {
            if let Some(game_id) = installation
                .game_id
                .and_then(|value| GameId::new(value).ok())
            {
                return ProfileTarget::Game { game_id };
            }
        }
        ProfileTarget::Installation {
            installation_id: installation.id,
        }
    }

    fn profile_target_for_installation(&self, installation_id: &str) -> Option<ProfileTarget> {
        let installation =
            self.installations.list().into_iter().find(|installation| {
                installation.id == installation_id && installation.is_present()
            })?;
        if installation.identity_status == waypoint_discovery::IdentityStatus::GameValidated
            && installation.identity_adapter.is_some()
        {
            if let Some(game_id) = installation
                .game_id
                .and_then(|value| GameId::new(value).ok())
            {
                return Some(ProfileTarget::Game { game_id });
            }
        }
        Some(ProfileTarget::Installation {
            installation_id: installation.id,
        })
    }

    fn resolve_import_target(&mut self, source: &ProfileTarget) -> Result<ProfileTarget, String> {
        match source {
            ProfileTarget::Unassigned => Ok(ProfileTarget::Unassigned),
            ProfileTarget::Installation { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let found = self.installations.list().iter().any(|installation| {
                    installation.id == *installation_id && installation.is_present()
                });
                Ok(if found {
                    source.clone()
                } else {
                    self.current_profile_target()
                })
            }
            ProfileTarget::Game { game_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let found = self.installations.list().iter().any(|installation| {
                    installation.is_present()
                        && installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.identity_status
                            == waypoint_discovery::IdentityStatus::GameValidated
                        && installation.identity_adapter.is_some()
                });
                Ok(if found {
                    source.clone()
                } else {
                    self.current_profile_target()
                })
            }
        }
    }

    fn validate_import_profile_target(&mut self, target: &ProfileTarget) -> Result<(), String> {
        target.validate().map_err(|error| error.to_string())?;
        match target {
            ProfileTarget::Unassigned => Ok(()),
            ProfileTarget::Installation { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if self.installations.list().iter().any(|installation| {
                    installation.id == *installation_id && installation.is_present()
                }) {
                    Ok(())
                } else {
                    Err(
                        "profile archive targets an installation not registered on this device"
                            .to_owned(),
                    )
                }
            }
            ProfileTarget::Game { game_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if self.installations.list().iter().any(|installation| {
                    installation.is_present()
                        && installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.identity_status
                            == waypoint_discovery::IdentityStatus::GameValidated
                        && installation.identity_adapter.is_some()
                }) {
                    Ok(())
                } else {
                    Err(
                        "game-scoped profile import requires a locally verified game identity"
                            .to_owned(),
                    )
                }
            }
        }
    }

    fn profile_target_display_name(&self, target: &ProfileTarget) -> Option<String> {
        match target {
            ProfileTarget::Unassigned => None,
            ProfileTarget::Game { game_id } => self
                .installations
                .list()
                .into_iter()
                .find(|installation| {
                    installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.is_present()
                })
                .map(|installation| installation.display_name)
                .or_else(|| Some(game_id.to_string())),
            ProfileTarget::Installation { installation_id } => self
                .installations
                .list()
                .into_iter()
                .find(|installation| installation.id == *installation_id)
                .map(|installation| installation.display_name)
                .or_else(|| Some(installation_id.clone())),
        }
    }

    fn validate_profile_target(&mut self, target: &ProfileTarget) -> Result<(), String> {
        match target {
            ProfileTarget::Unassigned => Ok(()),
            ProfileTarget::Installation { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let exists = self.installations.list().iter().any(|installation| {
                    installation.id == *installation_id && installation.is_present()
                });
                if !exists {
                    Err(
                        "profile target must be a present installation in the Waypoint library"
                            .to_owned(),
                    )
                } else if self.installations.selected_id() != Some(installation_id.as_str()) {
                    Err(
                        "select the target installation in the Library before assigning a profile"
                            .to_owned(),
                    )
                } else {
                    Ok(())
                }
            }
            ProfileTarget::Game { game_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let identity_verified = self.installations.list().iter().any(|installation| {
                    self.installations.selected_id() == Some(installation.id.as_str())
                        && installation.is_present()
                        && installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.identity_status
                            == waypoint_discovery::IdentityStatus::GameValidated
                        && installation.identity_adapter.is_some()
                });
                if identity_verified {
                    Ok(())
                } else {
                    Err("game-scoped profiles require a verified game identity".to_owned())
                }
            }
        }
    }

    fn onboarding_json(&self) -> Result<Value, String> {
        serde_json::to_value(&self.onboarding).map_err(|error| error.to_string())
    }

    fn save_onboarding(&self) -> Result<(), String> {
        self.onboarding
            .validate()
            .map_err(|error| error.to_string())?;
        let bytes =
            serde_json::to_vec_pretty(&self.onboarding).map_err(|error| error.to_string())?;
        write_atomic(&self.root, &self.onboarding_path, &bytes)
    }
}

fn folder_sync_result(profile_id: ProfileId, result: FolderSyncOutcome) -> Result<Value, String> {
    let result = match result {
        FolderSyncOutcome::Published { shared_revision } => json!({
            "status": "published",
            "shared_revision": shared_revision
        }),
        FolderSyncOutcome::Pulled {
            shared_revision,
            local_revision,
        } => json!({
            "status": "pulled",
            "shared_revision": shared_revision,
            "local_revision": local_revision
        }),
        FolderSyncOutcome::Unchanged { shared_revision } => json!({
            "status": "unchanged",
            "shared_revision": shared_revision
        }),
        FolderSyncOutcome::Conflict {
            shared_revision,
            local_copy,
            shared_copy,
        } => json!({
            "status": "conflict",
            "shared_revision": shared_revision,
            "local_copy": local_copy.to_string_lossy().into_owned(),
            "shared_copy": shared_copy.map(|path| path.to_string_lossy().into_owned())
        }),
    };
    Ok(json!({"profile_id": profile_id, "sync": result}))
}

#[unsafe(no_mangle)]
pub extern "C" fn waypoint_core_abi_version() -> u32 {
    ABI_VERSION
}

/// # Safety
/// `data_directory` must point to `length` readable UTF-8 bytes for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_create(
    data_directory: *const u8,
    length: usize,
) -> *mut c_void {
    if data_directory.is_null() || length == 0 || length > 32 * 1024 {
        return ptr::null_mut();
    }
    let result = std::panic::catch_unwind(|| {
        // SAFETY: pointer validity and length are part of this function's C ABI contract.
        let bytes = unsafe { slice::from_raw_parts(data_directory, length) };
        let path = std::str::from_utf8(bytes).ok()?;
        let core = CoreHandle::open(PathBuf::from(path)).ok()?;
        Some(Box::into_raw(Box::new(core)).cast())
    });
    result.ok().flatten().unwrap_or(ptr::null_mut())
}

/// # Safety
/// `handle` must be a live pointer returned by `waypoint_core_create` and must
/// not be used again after this function returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_destroy(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the caller guarantees this is a live, uniquely owned handle.
        drop(unsafe { Box::from_raw(handle.cast::<CoreHandle>()) });
    });
}

/// # Safety
/// `handle` must be live; `request` must point to `length` readable bytes for
/// this call. The caller owns the returned buffer and must release it once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_dispatch(
    handle: *mut c_void,
    request: *const u8,
    length: usize,
) -> ByteBuffer {
    if handle.is_null() || request.is_null() || length == 0 || length > MAX_REQUEST_BYTES {
        return make_buffer(error_json("invalid_request", "request buffer is invalid"));
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: pointer validity and length are part of this function's C ABI contract.
        let bytes = unsafe { slice::from_raw_parts(request, length) };
        dispatch_bytes(handle.cast::<CoreHandle>(), bytes)
    }));
    match result {
        Ok(bytes) => make_buffer(bytes),
        Err(_) => make_buffer(error_json(
            "internal_error",
            "Waypoint could not complete the request",
        )),
    }
}

/// # Safety
/// `buffer` must be a buffer previously returned by `waypoint_core_dispatch`;
/// do not free it more than once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_buffer_free(buffer: ByteBuffer) {
    if buffer.data.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the buffer is created from a boxed slice in `make_buffer`.
        let slice = ptr::slice_from_raw_parts_mut(buffer.data, buffer.length);
        drop(unsafe { Box::from_raw(slice) });
    });
}

fn dispatch_bytes(handle: *mut CoreHandle, bytes: &[u8]) -> Vec<u8> {
    // SAFETY: the C ABI caller guarantees a live handle for this call.
    let core = unsafe { &*handle };
    dispatch_core(core, bytes)
}

fn dispatch_core(core: &CoreHandle, bytes: &[u8]) -> Vec<u8> {
    let parsed = serde_json::from_slice::<Request>(bytes);
    let request = match parsed {
        Ok(request) => request,
        Err(_) => return error_json("invalid_request", "request JSON is invalid"),
    };
    if request.schema_version != ABI_VERSION
        || request.request_id.is_empty()
        || request.request_id.len() > 128
        || request.request_id.chars().any(char::is_control)
    {
        return encode_response(Response {
            schema_version: ABI_VERSION,
            request_id: request.request_id,
            success: false,
            result: None,
            error: Some(FfiError {
                code: "unsupported_request",
                message: "request version or ID is not supported".to_owned(),
            }),
        });
    }
    let Request {
        request_id,
        command,
        ..
    } = request;
    if matches!(
        &command,
        Command::ListDownloads
            | Command::CancelDownload { .. }
            | Command::ExportProfileBundle { .. }
            | Command::PreviewProfileBundle { .. }
            | Command::ImportProfileBundle { .. }
            | Command::ListStagedUpdates
            | Command::RecoverStagedUpdate { .. }
    ) {
        return match portable::run(core, command) {
            Ok(result) => encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            }),
            Err(message) => encode_operation_error(request_id, message),
        };
    }
    if let Command::GetCatalogPackage {
        catalog_id,
        package_id,
    } = &command
    {
        let snapshot = match core.state.lock() {
            Ok(state) => {
                state
                    .catalogs
                    .package_detail_snapshot(catalog_id, package_id, now_unix_seconds())
            }
            Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
        };
        let result = snapshot.and_then(CatalogPackageDetailSnapshot::finish);
        let response = match result {
            Ok(result) => Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            },
            Err(message) => Response {
                schema_version: ABI_VERSION,
                request_id,
                success: false,
                result: None,
                error: Some(FfiError {
                    code: "operation_failed",
                    message,
                }),
            },
        };
        return encode_response(response);
    }
    if matches!(
        &command,
        Command::CheckAppUpdate | Command::StageAppUpdate { .. }
    ) {
        return dispatch_app_update(core, request_id, command);
    }
    if matches!(
        &command,
        Command::ListPackageRecovery
            | Command::PreviewPackageRecovery { .. }
            | Command::DiscardPackageRecovery { .. }
            | Command::RestorePackageRecovery { .. }
    ) {
        return dispatch_package_recovery(core, request_id, command);
    }
    if let Command::RefreshCatalog { id } = &command {
        return dispatch_catalog_refresh(core, request_id, id.clone());
    }
    if let Command::DownloadCatalogPackage {
        catalog_id,
        package_id,
        version,
        profile_id,
        expected_revision,
        expected_plan_sha256,
        confirmed,
    } = &command
    {
        return dispatch_catalog_package_download(
            core,
            request_id,
            catalog_id.clone(),
            PackageTarget {
                package_id: package_id.clone(),
                version: version.clone(),
                profile_id: profile_id.clone(),
                expected_revision: *expected_revision,
            },
            expected_plan_sha256.clone(),
            *confirmed,
        );
    }
    if let Command::ReviewLocalPackage { archive_path } = &command {
        return dispatch_local_package_review(core, request_id, archive_path.clone());
    }
    let command = match command {
        Command::ImportLocalPackage {
            review_id,
            profile_id,
            expected_revision,
            package_id,
            version,
            confirmed,
        } => {
            return dispatch_local_package_import(
                core,
                request_id,
                review_id,
                PackageTarget {
                    profile_id,
                    expected_revision,
                    package_id,
                    version,
                },
                confirmed,
            );
        }
        command => command,
    };

    let activity = command.activity_metadata();
    let response = match core.state.lock() {
        Ok(mut state) => match state.dispatch(command) {
            Ok(result) => {
                if let Some((component, code, message)) = activity {
                    let _ = state.diagnostics.record(
                        LogLevel::Info,
                        component,
                        code,
                        message,
                        Default::default(),
                    );
                }
                Response {
                    schema_version: ABI_VERSION,
                    request_id,
                    success: true,
                    result: Some(result),
                    error: None,
                }
            }
            Err(message) => {
                let _ = state.diagnostics.record(
                    LogLevel::Error,
                    LogComponent::Manager,
                    "manager_request_failed",
                    "The manager operation failed.",
                    Default::default(),
                );
                Response {
                    schema_version: ABI_VERSION,
                    request_id,
                    success: false,
                    result: None,
                    error: Some(FfiError {
                        code: "operation_failed",
                        message,
                    }),
                }
            }
        },
        Err(_) => Response {
            schema_version: ABI_VERSION,
            request_id,
            success: false,
            result: None,
            error: Some(FfiError {
                code: "manager_busy",
                message: "Waypoint manager state is unavailable".to_owned(),
            }),
        },
    };
    encode_response(response)
}

fn dispatch_local_package_review(
    core: &CoreHandle,
    request_id: String,
    archive_path: String,
) -> Vec<u8> {
    let (archive_path, file_name) = match validate_local_archive_path(&archive_path) {
        Ok(selection) => selection,
        Err(message) => return encode_operation_error(request_id, message),
    };
    let preview = match PackageStore::review_archive(&archive_path) {
        Ok(preview) => preview,
        Err(error) => return encode_operation_error(request_id, error.to_string()),
    };
    let now = now_unix_seconds();
    let review_id = format!(
        "review-{:x}-{:x}",
        now,
        NEXT_PACKAGE_REVIEW_ID.fetch_add(1, Ordering::Relaxed)
    );
    let suggestions = waypoint_packages::local_suggestions(&archive_path, &preview);
    let entries = match serde_json::to_value(&preview.entries) {
        Ok(entries) => entries,
        Err(_) => {
            return encode_operation_error(
                request_id,
                "package archive preview could not be encoded".to_owned(),
            );
        }
    };
    let result = match core.state.lock() {
        Ok(mut state) => {
            state
                .pending_package_reviews
                .retain(|_, review| review.expires_at_unix_seconds > now);
            if state.pending_package_reviews.len() >= MAX_PENDING_PACKAGE_REVIEWS {
                Err(
                    "too many package reviews are open; import one or review again later"
                        .to_owned(),
                )
            } else {
                state.pending_package_reviews.insert(
                    review_id.clone(),
                    PendingPackageReview {
                        archive_path,
                        file_name: file_name.clone(),
                        archive_sha256: preview.archive_sha256.clone(),
                        archive_bytes: preview.archive_bytes,
                        uncompressed_bytes: preview.uncompressed_bytes,
                        expires_at_unix_seconds: now.saturating_add(PACKAGE_REVIEW_TTL_SECONDS),
                    },
                );
                Ok(json!({
                    "review_id": review_id,
                    "suggestions": suggestions,
                    "file_name": file_name,
                    "archive_sha256": preview.archive_sha256,
                    "archive_bytes": preview.archive_bytes,
                    "uncompressed_bytes": preview.uncompressed_bytes,
                    "entries": entries
                }))
            }
        }
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => encode_operation_error(request_id, message),
    }
}

fn dispatch_local_package_import(
    core: &CoreHandle,
    request_id: String,
    review_id: String,
    target: PackageTarget,
    confirmed: bool,
) -> Vec<u8> {
    let PackageTarget {
        profile_id,
        expected_revision,
        package_id,
        version,
    } = target;
    if !confirmed {
        return local_package_import_error(
            core,
            request_id,
            "confirm local package import before continuing".to_owned(),
        );
    }

    let _import_permit = match core.begin_package_import() {
        Ok(permit) => permit,
        Err(message) => return local_package_import_error(core, request_id, message),
    };

    let reservation = match core.state.lock() {
        Ok(mut state) => (|| {
            let now = now_unix_seconds();
            state
                .pending_package_reviews
                .retain(|_, review| review.expires_at_unix_seconds > now);
            validate_local_package_profile(&state, &profile_id, expected_revision, &package_id)?;
            state
                .pending_package_reviews
                .remove(&review_id)
                .ok_or_else(|| {
                    "local package review expired or was already used; review it again".to_owned()
                })
        })(),
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    let pending = match reservation {
        Ok(pending) => pending,
        Err(message) => return local_package_import_error(core, request_id, message),
    };

    // Re-read and stage the user-selected archive without holding the shared
    // manager-state mutex. The digest checks bind this work to the reviewed ZIP.
    let preview = match PackageStore::review_archive(&pending.archive_path) {
        Ok(preview) => preview,
        Err(error) => {
            return local_package_import_error(core, request_id, error.to_string());
        }
    };
    if preview.archive_sha256 != pending.archive_sha256
        || preview.archive_bytes != pending.archive_bytes
        || preview.uncompressed_bytes != pending.uncompressed_bytes
    {
        return local_package_import_error(
            core,
            request_id,
            "archive changed after review or failed its content check".to_owned(),
        );
    }

    let staged = match core.packages.stage_archive(
        &pending.archive_path,
        &preview,
        package_id.clone(),
        version.clone(),
    ) {
        Ok(staged) => staged,
        Err(error) => {
            return local_package_import_error(core, request_id, error.to_string());
        }
    };

    let precommit_check = match core.state.lock() {
        Ok(state) => {
            validate_local_package_profile(&state, &profile_id, expected_revision, &package_id)
        }
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    if let Err(message) = precommit_check {
        let message = match core.packages.discard_staged(staged) {
            Ok(()) => message,
            Err(cleanup_error) => format!(
                "{message}; uncommitted package staging could not be removed: {cleanup_error}"
            ),
        };
        return local_package_import_error(core, request_id, message);
    }

    // Commit performs a full staged/existing-tree verification and stays outside
    // CoreState. A final revision check below protects the profile write.
    let (commit, reused_existing) = match core.packages.commit_or_reuse(staged) {
        Ok(result) => result,
        Err(error) => {
            return local_package_import_error(core, request_id, error.to_string());
        }
    };

    let result = match core.state.lock() {
        Ok(mut state) => {
            let profile = validate_local_package_profile(
                &state,
                &profile_id,
                expected_revision,
                &package_id,
            );
            match profile {
                Err(message) => Err(format!(
                    "{message}; verified package data remains in Waypoint storage for reuse"
                )),
                Ok(mut profile) => {
                    let upsert_result = profile.upsert_mod(
                        package_id.clone(),
                        ModEntry {
                            version: version.clone(),
                            enabled: false,
                            source: PackageSource::Local {
                                sha256: pending.archive_sha256.clone(),
                                original_filename: pending.file_name,
                            },
                            dependencies: Vec::new(),
                            pinned_version: None,
                            ignored_version: None,
                        },
                    );
                    match upsert_result {
                        Err(error) => Err(format!(
                            "profile update failed: {error}; verified package data remains in Waypoint storage for reuse"
                        )),
                        Ok(()) => match state.profiles.save(profile, expected_revision) {
                            Ok(revision) => {
                                let _ = state.diagnostics.record(
                                    LogLevel::Info,
                                    LogComponent::Package,
                                    "local_package_imported",
                                    "Local package was imported into a profile.",
                                    Default::default(),
                                );
                                Ok(json!({
                                    "profile_id": profile_id,
                                    "revision": revision,
                                    "package_id": package_id,
                                    "version": version,
                                    "enabled": false,
                                    "source_sha256": pending.archive_sha256,
                                    "reused_existing": reused_existing,
                                    "cleanup_pending": commit.cleanup_pending
                                }))
                            }
                            Err(error) => {
                                let _ = state.diagnostics.record(
                                    LogLevel::Warning,
                                    LogComponent::Package,
                                    "local_package_profile_save_failed",
                                    "Profile save failed after package commit; package data was preserved in Waypoint storage.",
                                    Default::default(),
                                );
                                Err(format!(
                                    "profile save failed: {error}; verified package data remains in Waypoint storage for reuse"
                                ))
                            }
                        },
                    }
                }
            }
        }
        Err(_) => Err(
            "Waypoint manager state is unavailable; verified package data remains in Waypoint storage for reuse"
                .to_owned(),
        ),
    };

    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => local_package_import_error(core, request_id, message),
    }
}

fn validate_local_package_profile(
    state: &CoreState,
    profile_id: &ProfileId,
    expected_revision: u64,
    package_id: &PackageId,
) -> Result<Profile, String> {
    let profile = state.profile_for_update(profile_id, expected_revision)?;
    if profile.mods.contains_key(package_id) {
        return Err("this package ID is already present in the selected profile".to_owned());
    }
    Ok(profile)
}

fn local_package_import_error(core: &CoreHandle, request_id: String, message: String) -> Vec<u8> {
    if let Ok(mut state) = core.state.lock() {
        let _ = state.diagnostics.record(
            LogLevel::Error,
            LogComponent::Package,
            "local_package_import_failed",
            "Local package import failed.",
            Default::default(),
        );
    }
    encode_operation_error(request_id, message)
}

fn dispatch_catalog_refresh(core: &CoreHandle, request_id: String, id: CatalogId) -> Vec<u8> {
    let _refresh_permit = match core.begin_catalog_refresh(&id) {
        Ok(permit) => permit,
        Err(message) => return encode_operation_error(request_id, message),
    };
    let source = match core.state.lock() {
        Ok(state) => match state.catalogs.source_snapshot(&id) {
            Ok(source) => source,
            Err(message) => return encode_operation_error(request_id, message),
        },
        Err(_) => {
            return encode_operation_error(
                request_id,
                "Waypoint manager state is unavailable".to_owned(),
            );
        }
    };
    if !source.enabled {
        return encode_operation_error(request_id, "catalog source is disabled".to_owned());
    }
    let attempted_at_unix_seconds = now_unix_seconds();
    match core.state.lock() {
        Ok(mut state) => {
            state
                .catalogs
                .record_refresh_attempt(&id, attempted_at_unix_seconds, "running", None)
        }
        Err(_) => {
            return encode_operation_error(
                request_id,
                "Waypoint manager state is unavailable".to_owned(),
            );
        }
    }

    // CatalogFetcher uses a blocking HTTPS client; network access must stay
    // outside the shared state lock and callers should invoke this request from
    // a manager worker thread rather than a native UI event loop.
    let index = match CatalogFetcher::new().and_then(|fetcher| fetcher.fetch_index(&source)) {
        Ok(index) => index,
        Err(error) => {
            let error_code = match &error {
                waypoint_catalogs::CatalogFetchError::Network(_) => "network-failure",
                waypoint_catalogs::CatalogFetchError::Catalog(_) => "catalog-validation-failure",
                waypoint_catalogs::CatalogFetchError::Artifact(_) => "catalog-fetch-failure",
            };
            record_catalog_refresh_failure(core, &id, attempted_at_unix_seconds, error_code);
            return encode_operation_error(request_id, error.to_string());
        }
    };
    let fetched_at_unix_seconds = now_unix_seconds();
    let result = match core.state.lock() {
        Ok(mut state) => {
            state.catalogs.record_refresh_attempt(
                &id,
                attempted_at_unix_seconds,
                "succeeded",
                None,
            );
            match state
                .catalogs
                .commit_refresh(&source, index, fetched_at_unix_seconds)
            {
                Ok(result) => {
                    let _ = state.diagnostics.record(
                        LogLevel::Info,
                        LogComponent::Catalog,
                        "catalog_refreshed",
                        "Catalog index refreshed.",
                        Default::default(),
                    );
                    Ok(result)
                }
                Err(message) => {
                    state.catalogs.record_refresh_attempt(
                        &id,
                        attempted_at_unix_seconds,
                        "failed",
                        Some("cache-commit-failure"),
                    );
                    let _ = state.diagnostics.record(
                        LogLevel::Error,
                        LogComponent::Catalog,
                        "catalog_refresh_failed",
                        "Catalog index refresh failed.",
                        Default::default(),
                    );
                    Err(message)
                }
            }
        }
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };

    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => encode_operation_error(request_id, message),
    }
}

fn dispatch_catalog_package_download(
    core: &CoreHandle,
    request_id: String,
    catalog_id: CatalogId,
    target: PackageTarget,
    expected_plan_sha256: String,
    confirmed: bool,
) -> Vec<u8> {
    let PackageTarget {
        profile_id,
        expected_revision,
        package_id,
        version,
    } = target;
    if !confirmed {
        return catalog_package_download_error(
            core,
            request_id,
            "review the package and confirm download before continuing".to_owned(),
        );
    }
    let _package_permit = match core.begin_package_import() {
        Ok(permit) => permit,
        Err(message) => return catalog_package_download_error(core, request_id, message),
    };

    let plan_result = match core.state.lock() {
        Ok(state) => state
            .profiles
            .get(&profile_id)
            .map_err(|error| error.to_string())
            .and_then(|(profile, current_revision)| {
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed since package review (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                let plan = state.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                waypoint_domain::validate_sha256(&expected_plan_sha256)
                    .map_err(|_| "reviewed update plan checksum is invalid".to_owned())?;
                let current_sha256 = catalog_install_plan_sha256(&plan, &profile)?;
                if current_sha256 != expected_plan_sha256 {
                    return Err(
                        "the reviewed update plan changed; refresh and review it again".to_owned(),
                    );
                }
                Ok(plan)
            }),
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    let plan = match plan_result {
        Ok(plan) => plan,
        Err(message) => return catalog_package_download_error(core, request_id, message),
    };

    let fetcher = match CatalogFetcher::new() {
        Ok(fetcher) => fetcher,
        Err(error) => return catalog_package_download_error(core, request_id, error.to_string()),
    };
    let total = plan.iter().map(|item| item.artifact.size_bytes).sum();
    let transfer = match core.transfers.begin("packages", total) {
        Ok(transfer) => transfer,
        Err(message) => return catalog_package_download_error(core, request_id, message),
    };
    let mut staged = Vec::new();
    let mut reused_packages = 0_usize;
    for item in &plan {
        match core
            .packages
            .has_verified_version(&item.release.package_id, &item.release.version)
        {
            Ok(true) => {
                transfer.advance(item.artifact.size_bytes);
                reused_packages = reused_packages.saturating_add(1);
                continue;
            }
            Ok(false) => {}
            Err(error) => {
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }

        let artifact = &item.artifact;
        let package_id = item.release.package_id.clone();
        let version = item.release.version.clone();
        match core.packages.stage_catalog_download(
            package_id,
            version,
            artifact.size_bytes,
            &artifact.sha256,
            |output| {
                fetcher
                    .stream_artifact(artifact, &mut transfers::TrackedWriter(output, &transfer))
                    .map(|_| ())
            },
        ) {
            Ok(package) => staged.push(package),
            Err(error) => {
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }
    }

    if !transfer.finish() {
        let _ = discard_catalog_staging(core, &mut staged);
        return catalog_package_download_error(core, request_id, "download cancelled".into());
    }

    // Catalog refreshes and profile edits can run while network I/O is in
    // progress. Bind the commit to the reviewed metadata and revision again.
    let plan_is_current = match core.state.lock() {
        Ok(state) => match state.profiles.get(&profile_id) {
            Ok((profile, current_revision)) if current_revision == expected_revision => state
                .catalogs
                .install_artifact_plan(&catalog_id, &package_id, &version, &profile)
                .is_ok_and(|current| current == plan),
            _ => false,
        },
        Err(_) => false,
    };
    if !plan_is_current {
        let message = discard_catalog_staging(core, &mut staged)
            .map(|cleanup| format!(
                "catalog data or profile changed during download; review the package again; {cleanup}"
            ))
            .unwrap_or_else(|| {
                "catalog data or profile changed during download; review the package again".to_owned()
            });
        return catalog_package_download_error(core, request_id, message);
    }

    let mut committed_packages = 0_usize;
    let mut cleanup_pending = false;
    while let Some(package) = staged.pop() {
        match core.packages.commit_or_reuse(package) {
            Ok((commit, was_reused)) => {
                if !was_reused {
                    committed_packages = committed_packages.saturating_add(1);
                }
                cleanup_pending |= commit.cleanup_pending;
            }
            Err(error) => {
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }
    }

    let result = match core.state.lock() {
        Ok(mut state) => {
            let profile_result = (|| {
                let (mut profile, current_revision) = state
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed while catalog packages were downloaded; verified files remain in Waypoint storage (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                let current_plan = state.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                if current_plan != plan {
                    return Err("catalog data changed during download; verified files remain in Waypoint storage and the package must be reviewed again".to_owned());
                }

                let changed = apply_catalog_install_plan_to_profile(&mut profile, &plan)
                    .map_err(|error| format!(
                        "verified packages were stored, but profile changes were rejected: {error}"
                    ))?;

                let revision = if changed {
                    state
                        .profiles
                        .save(profile, expected_revision)
                        .map_err(|error| format!(
                            "verified packages were stored, but profile changes could not be saved: {error}"
                        ))?
                } else {
                    expected_revision
                };
                Ok(json!({
                    "profile_id": profile_id,
                    "revision": revision,
                    "root_package_id": package_id,
                    "root_version": version,
                    "package_count": plan.len(),
                    "downloaded_count": committed_packages,
                    "reused_count": reused_packages,
                    "cleanup_pending": cleanup_pending,
                    "game_files_modified": false,
                    "modded_launch_available": false
                }))
            })();

            if profile_result.is_ok() {
                let _ = state.diagnostics.record(
                    LogLevel::Info,
                    LogComponent::Package,
                    "catalog_packages_staged",
                    "Catalog package artifacts were verified and added to a profile.",
                    Default::default(),
                );
            }
            profile_result
        }
        Err(_) => Err(
            "verified packages were stored, but Waypoint manager state is unavailable".to_owned(),
        ),
    };

    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => catalog_package_download_error(core, request_id, message),
    }
}

fn discard_catalog_staging(core: &CoreHandle, staged: &mut Vec<StagedPackage>) -> Option<String> {
    let mut failures = Vec::new();
    for package in staged.drain(..) {
        if let Err(error) = core.packages.discard_staged(package) {
            failures.push(error.to_string());
        }
    }
    (!failures.is_empty()).then(|| {
        format!(
            "uncommitted package staging needs Recovery review: {}",
            failures.join("; ")
        )
    })
}

fn catalog_package_download_error(
    core: &CoreHandle,
    request_id: String,
    message: String,
) -> Vec<u8> {
    if let Ok(mut state) = core.state.lock() {
        let _ = state.diagnostics.record(
            LogLevel::Error,
            LogComponent::Package,
            "catalog_package_download_failed",
            "Catalog package download or profile staging failed.",
            Default::default(),
        );
    }
    encode_operation_error(request_id, message)
}

fn record_catalog_refresh_failure(
    core: &CoreHandle,
    id: &CatalogId,
    attempted_at_unix_seconds: u64,
    error_code: &'static str,
) {
    if let Ok(mut state) = core.state.lock() {
        state.catalogs.record_refresh_attempt(
            id,
            attempted_at_unix_seconds,
            "failed",
            Some(error_code),
        );
        let _ = state.diagnostics.record(
            LogLevel::Error,
            LogComponent::Catalog,
            "catalog_refresh_failed",
            "Catalog index refresh failed.",
            Default::default(),
        );
    }
}

fn encode_operation_error(request_id: String, message: String) -> Vec<u8> {
    encode_response(Response {
        schema_version: ABI_VERSION,
        request_id,
        success: false,
        result: None,
        error: Some(FfiError {
            code: "operation_failed",
            message,
        }),
    })
}

fn dispatch_package_recovery(core: &CoreHandle, request_id: String, command: Command) -> Vec<u8> {
    let _operation_guard = match core.begin_package_import() {
        Ok(guard) => guard,
        Err(message) => return encode_operation_error(request_id, message),
    };

    let result = match command {
        Command::ListPackageRecovery => core
            .packages
            .pending_operation_summaries()
            .and_then(|operations| {
                serde_json::to_value(operations).map_err(waypoint_packages::PackageError::from)
            })
            .map_err(|error| error.to_string()),
        Command::PreviewPackageRecovery { operation_id } => core
            .packages
            .preview_pending_operation(&operation_id)
            .and_then(|preview| serde_json::to_value(preview).map_err(Into::into))
            .map_err(|error: waypoint_packages::PackageError| error.to_string()),
        Command::DiscardPackageRecovery {
            operation_id,
            confirmed,
        } => {
            if !confirmed {
                Err(
                    "review and confirm removal of the selected incomplete staging operation"
                        .to_owned(),
                )
            } else {
                match core.packages.preview_pending_operation(&operation_id) {
                    Ok(preview) if preview.kind == "interrupted-uninstall" => Err(
                        "an interrupted uninstall is preserved for restore and cannot be discarded here".to_owned(),
                    ),
                    Ok(preview) => core
                        .packages
                        .discard_pending_operation(&operation_id)
                        .map(|()| json!({"operation_id": operation_id, "discarded": true, "preview": preview}))
                        .map_err(|error| error.to_string()),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        Command::RestorePackageRecovery {
            operation_id,
            confirmed,
        } => {
            if !confirmed {
                Err("review and confirm restoration of the selected package operation".to_owned())
            } else {
                match core.packages.preview_pending_operation(&operation_id) {
                    Ok(preview) if preview.kind == "interrupted-uninstall" && preview.can_restore => core
                        .packages
                        .restore_pending_uninstall(&operation_id)
                        .map(|()| json!({"operation_id": operation_id, "restored": true, "preview": preview}))
                        .map_err(|error| error.to_string()),
                    Ok(_) => Err("the selected operation is not a verified, restorable uninstall".to_owned()),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        _ => Err("unsupported package recovery request".to_owned()),
    };

    match result {
        Ok(result) => {
            if let Ok(mut state) = core.state.lock() {
                let activity = match &result {
                    Value::Array(_) => None,
                    Value::Object(object)
                        if object.get("restored").and_then(Value::as_bool) == Some(true) =>
                    {
                        Some((
                            "package_uninstall_restored",
                            "An interrupted package removal was restored.",
                        ))
                    }
                    Value::Object(object)
                        if object.get("discarded").and_then(Value::as_bool) == Some(true) =>
                    {
                        Some((
                            "package_staging_discarded",
                            "Reviewed incomplete package staging was discarded.",
                        ))
                    }
                    _ => None,
                };
                if let Some((code, message)) = activity {
                    let _ = state.diagnostics.record(
                        LogLevel::Info,
                        LogComponent::Recovery,
                        code,
                        message,
                        Default::default(),
                    );
                }
            }
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            if let Ok(mut state) = core.state.lock() {
                let _ = state.diagnostics.record(
                    LogLevel::Error,
                    LogComponent::Recovery,
                    "package_recovery_failed",
                    "A package-store recovery operation failed.",
                    Default::default(),
                );
            }
            encode_operation_error(request_id, message)
        }
    }
}

fn dispatch_app_update(core: &CoreHandle, request_id: String, command: Command) -> Vec<u8> {
    let (settings, data_root) = match core.state.lock() {
        Ok(state) => match state.settings.load() {
            Ok(settings) => (settings, state.root.clone()),
            Err(error) => {
                return encode_update_error(request_id, error.to_string());
            }
        },
        Err(_) => {
            return encode_update_error(request_id, "Waypoint manager state is unavailable".into());
        }
    };

    let outcome = match command {
        Command::CheckAppUpdate => check_app_update(&settings),
        Command::StageAppUpdate {
            expected_tag,
            expected_sha256,
            expected_size,
            confirmed,
        } => stage_app_update(
            &core.transfers,
            &settings,
            &data_root,
            &expected_tag,
            &expected_sha256,
            expected_size,
            confirmed,
        ),
        _ => Err("unsupported app update request".to_owned()),
    };

    match outcome {
        Ok((result, event_code, fields)) => {
            record_update_event(core, LogLevel::Info, event_code, fields);
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            record_update_event(
                core,
                LogLevel::Error,
                "app_update_operation_failed",
                BTreeMap::new(),
            );
            encode_update_error(request_id, message)
        }
    }
}

fn check_app_update(
    settings: &UserSettings,
) -> Result<(Value, &'static str, BTreeMap<String, String>), String> {
    let platform_target = current_update_platform_target()?;
    let nightly_run = current_nightly_run();
    if settings.update_channel == waypoint_settings::UpdateChannel::Nightly && nightly_run.is_none()
    {
        return Err("this build has no nightly sequence number for update comparison".to_owned());
    }
    let checker = UpdateChecker::new().map_err(|error| error.to_string())?;
    let update = checker
        .check(
            settings.update_channel,
            env!("CARGO_PKG_VERSION"),
            nightly_run,
            platform_target,
        )
        .map_err(|error| error.to_string())?;
    let fields = update
        .as_ref()
        .map(|update| BTreeMap::from([("tag".to_owned(), update.tag.clone())]))
        .unwrap_or_default();
    let result = match update {
        Some(update) => json!({
            "status": "update-available",
            "update": available_update_json(&update)
        }),
        None => json!({
            "status": "up-to-date",
            "channel": settings.update_channel
        }),
    };
    Ok((result, "app_update_checked", fields))
}

fn stage_app_update(
    transfers: &transfers::Transfers,
    settings: &UserSettings,
    data_root: &Path,
    expected_tag: &str,
    expected_sha256: &str,
    expected_size: u64,
    confirmed: bool,
) -> Result<(Value, &'static str, BTreeMap<String, String>), String> {
    if !confirmed {
        return Err("confirm downloading the selected Waypoint update".to_owned());
    }
    if expected_tag.trim().is_empty() || expected_tag.len() > 64 {
        return Err("selected update tag is invalid; check for updates again".to_owned());
    }
    waypoint_domain::validate_sha256(expected_sha256)
        .map_err(|_| "selected update checksum is invalid; check for updates again".to_owned())?;
    if expected_size == 0 || expected_size > waypoint_updates::MAX_UPDATE_ASSET_BYTES {
        return Err("selected update size is invalid; check for updates again".to_owned());
    }
    let platform_target = current_update_platform_target()?;
    let nightly_run = current_nightly_run();
    if settings.update_channel == waypoint_settings::UpdateChannel::Nightly && nightly_run.is_none()
    {
        return Err("this build has no nightly sequence number for update comparison".to_owned());
    }
    let checker = UpdateChecker::new().map_err(|error| error.to_string())?;
    let update = checker
        .check(
            settings.update_channel,
            env!("CARGO_PKG_VERSION"),
            nightly_run,
            platform_target,
        )
        .map_err(|error| error.to_string())?
        .filter(|update| update.tag == expected_tag)
        .ok_or_else(|| "selected update is no longer the latest; check again".to_owned())?;
    if update.asset.sha256 != expected_sha256 || update.asset.size_bytes != expected_size {
        return Err(
            "the selected update asset changed after the check; check for updates again".to_owned(),
        );
    }
    let transfer = transfers.begin("manager", expected_size)?;
    let staged = checker
        .stage_download_with_progress(
            &update,
            data_root.join("updates"),
            platform_target,
            |bytes| transfer.advance(bytes),
            || transfer.finish(),
        )
        .map_err(|error| error.to_string())?;
    let mut fields = BTreeMap::new();
    fields.insert("tag".to_owned(), staged.tag.clone());
    fields.insert("sha256".to_owned(), staged.sha256.clone());
    Ok((staged_update_json(&staged), "app_update_staged", fields))
}

fn available_update_json(update: &AvailableUpdate) -> Value {
    json!({
        "tag": update.tag,
        "version": update.version.as_ref().map(ToString::to_string),
        "channel": update.channel,
        "release_notes": update.release_notes,
        "published_at": update.published_at,
        "source": "GitHub Releases",
        "asset": {
            "name": update.asset.name,
            "download_url": update.asset.download_url.as_str(),
            "size_bytes": update.asset.size_bytes,
            "sha256": update.asset.sha256,
            "signature_status": "unsigned"
        }
    })
}

fn staged_update_json(update: &StagedUpdate) -> Value {
    json!({
        "tag": update.tag,
        "platform_target": update.platform_target,
        "path": update.path.to_string_lossy(),
        "size_bytes": update.size_bytes,
        "sha256": update.sha256,
        "integrity_status": "sha256-verified",
        "signature_status": "unsigned"
    })
}

fn record_update_event(
    core: &CoreHandle,
    level: LogLevel,
    code: &str,
    fields: BTreeMap<String, String>,
) {
    if let Ok(mut state) = core.state.lock() {
        let _ = state.diagnostics.record(
            level,
            LogComponent::Update,
            code,
            "Waypoint app update operation completed.",
            fields,
        );
    }
}

fn encode_update_error(request_id: String, message: String) -> Vec<u8> {
    encode_response(Response {
        schema_version: ABI_VERSION,
        request_id,
        success: false,
        result: None,
        error: Some(FfiError {
            code: "operation_failed",
            message,
        }),
    })
}

fn current_update_platform_target() -> Result<&'static str, String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return Ok("windows-x86_64");
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return Ok("macos-arm64");
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        return Ok("linux-x86_64");
    }
    #[allow(unreachable_code)]
    Err("app updates are not published for this platform and architecture".to_owned())
}

fn current_nightly_run() -> Option<u64> {
    option_env!("WAYPOINT_BUILD_RUN_NUMBER")
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse().ok())
}

fn encode_response(response: Response) -> Vec<u8> {
    match serde_json::to_vec(&response) {
        Ok(bytes) if bytes.len() <= MAX_RESPONSE_BYTES => bytes,
        _ => {
            let fallback = Response {
                schema_version: ABI_VERSION,
                request_id: response.request_id.chars().take(128).collect(),
                success: false,
                result: None,
                error: Some(FfiError {
                    code: "response_too_large",
                    message: "response exceeds the supported size limit".to_owned(),
                }),
            };
            serde_json::to_vec(&fallback).unwrap_or_else(|_| {
                br#"{"schema_version":6,"request_id":"","success":false,"result":null,"error":{"code":"internal_error","message":"response encoding failed"}}"#.to_vec()
            })
        }
    }
}

fn error_json(code: &'static str, message: &str) -> Vec<u8> {
    encode_response(Response {
        schema_version: ABI_VERSION,
        request_id: String::new(),
        success: false,
        result: None,
        error: Some(FfiError {
            code,
            message: message.to_owned(),
        }),
    })
}

fn make_buffer(bytes: Vec<u8>) -> ByteBuffer {
    let boxed = bytes.into_boxed_slice();
    let length = boxed.len();
    let data = Box::into_raw(boxed).cast::<u8>();
    ByteBuffer { data, length }
}

fn profile_id_from_name(
    name: &str,
    target: &ProfileTarget,
    store: &FileProfileStore,
) -> Result<ProfileId, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err("profile name must contain 1 to 80 characters".to_owned());
    }
    let normalized = name
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_lowercase() || character.is_ascii_digit() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    let normalized = normalized
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if normalized.is_empty() {
        return Err("profile name must include an ASCII letter or digit".to_owned());
    }
    let scope_suffix = if matches!(target, ProfileTarget::Unassigned) {
        String::new()
    } else {
        let digest = waypoint_packages::sha256_hex(target.selection_key().as_bytes());
        format!("-{}", &digest[..16])
    };
    let mut duplicate_index = 1_u64;
    loop {
        let duplicate_suffix = if duplicate_index == 1 {
            String::new()
        } else {
            format!("-{duplicate_index}")
        };
        let suffix = format!("{scope_suffix}{duplicate_suffix}");
        let base_length = 80_usize.saturating_sub(suffix.len());
        let base = normalized.chars().take(base_length).collect::<String>();
        let candidate = ProfileId::new(format!("{base}{suffix}"))
            .map_err(|_| "profile name must include an ASCII letter or digit".to_owned())?;
        if !store
            .is_identifier_reserved(&candidate)
            .map_err(|error| error.to_string())?
        {
            return Ok(candidate);
        }
        duplicate_index = duplicate_index
            .checked_add(1)
            .ok_or_else(|| "no unused profile ID is available".to_owned())?;
    }
}

fn load_onboarding(path: &Path) -> Result<OnboardingRecord, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(OnboardingRecord::new()),
        Err(_) => Err("cannot read onboarding state".to_owned()),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err("onboarding state file is unsafe".to_owned())
        }
        Ok(metadata) if metadata.len() > MAX_ONBOARDING_BYTES => {
            Err("onboarding state file is too large".to_owned())
        }
        Ok(_) => {
            let bytes = fs::read(path).map_err(|_| "cannot read onboarding state".to_owned())?;
            let value: Value = serde_json::from_slice(&bytes)
                .map_err(|_| "onboarding state file is invalid".to_owned())?;
            let version = value
                .get("schema_version")
                .and_then(Value::as_u64)
                .ok_or_else(|| "onboarding state file is invalid".to_owned())?;
            let record: OnboardingRecord = if version == 1 {
                // Version 1 stored a game ID, which cannot distinguish multiple
                // installations. Restart setup at installation selection while
                // preserving manager profiles and game files.
                let mut migrated = OnboardingRecord::new();
                match value.get("status").and_then(Value::as_str) {
                    Some("in-progress") | Some("complete") => {
                        migrated.status = waypoint_application::OnboardingStatus::InProgress;
                        migrated.step = waypoint_application::OnboardingStep::GameSelection;
                    }
                    Some("skipped") => {
                        migrated.status = waypoint_application::OnboardingStatus::Skipped;
                        migrated.step = waypoint_application::OnboardingStep::GameSelection;
                    }
                    Some("not-started") => {}
                    _ => return Err("onboarding state file is invalid".to_owned()),
                }
                migrated
            } else if version == waypoint_application::ONBOARDING_SCHEMA_VERSION as u64 {
                serde_json::from_value(value)
                    .map_err(|_| "onboarding state file is invalid".to_owned())?
            } else {
                return Err("onboarding state file is invalid".to_owned());
            };
            record
                .validate()
                .map_err(|_| "onboarding state file is invalid".to_owned())?;
            Ok(record)
        }
    }
}

fn write_atomic(root: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_ONBOARDING_BYTES {
        return Err("onboarding state is too large".to_owned());
    }
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("onboarding state path is unsafe".to_owned());
        }
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = root.join(format!("onboarding-{timestamp}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|_| "cannot stage onboarding state".to_owned())?;
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("cannot write onboarding state".to_owned());
    }
    drop(file);
    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("cannot commit onboarding state".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use waypoint_application::OnboardingStep;
    use waypoint_catalogs::{
        CATALOG_SCHEMA_VERSION, DownloadArtifact, GameTarget, PackageDependency, PackageListing,
        PackageRelease, TargetArchitecture, TargetOperatingSystem,
    };
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    #[test]
    fn abi_version_is_explicit_and_stable() {
        assert_eq!(waypoint_core_abi_version(), 6);
    }

    #[test]
    fn profile_names_generate_safe_ids() {
        let root = test_root("profile-name");
        let store = FileProfileStore::open(&root).unwrap();
        let parse = |name| profile_id_from_name(name, &ProfileTarget::Unassigned, &store);
        assert_eq!(parse("My Profile").unwrap().as_str(), "my-profile");
        assert!(parse("---").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_onboarding_is_initialized_for_each_data_root() {
        let root = std::env::temp_dir().join(format!(
            "waypoint-ffi-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let state = CoreState::open(root.clone()).unwrap();
        assert_eq!(state.onboarding.step, OnboardingStep::Welcome);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_game_selection_migrates_to_installation_selection_without_claiming_completion() {
        let root = test_root("onboarding-v1-migration");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("onboarding.json");
        fs::write(
            &path,
            br#"{"schema_version":1,"status":"complete","step":"ready","selected_game":"legacy-game","selected_profile":"default","setup_reviewed":true}"#,
        )
        .unwrap();

        let migrated = load_onboarding(&path).expect("migrate legacy setup state");
        assert_eq!(
            migrated.status,
            waypoint_application::OnboardingStatus::InProgress
        );
        assert_eq!(migrated.step, OnboardingStep::GameSelection);
        assert_eq!(migrated.selected_installation_id, None);
        assert_eq!(migrated.selected_profile, None);
        migrated.validate().expect("migrated record is valid");

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn successful_profile_changes_are_listed_and_persisted_as_activity() {
        let root = std::env::temp_dir().join(format!(
            "waypoint-activity-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let manager = ManagerClient::open(&root).unwrap();

        manager
            .request(json!({"type": "create-profile", "name": "Primary"}))
            .unwrap();
        let events = manager
            .request(json!({"type": "list-recent-activity", "limit": 10}))
            .unwrap();
        let events = events.as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["code"], "profile_created");

        drop(manager);
        let reopened = ManagerClient::open(&root).unwrap();
        let events = reopened
            .request(json!({"type": "list-recent-activity", "limit": 10}))
            .unwrap();
        assert_eq!(events[0]["code"], "profile_created");

        reopened
            .request(json!({"type":"clear-recent-activity"}))
            .unwrap();
        let events = reopened
            .request(json!({"type":"list-recent-activity","limit":10}))
            .unwrap();
        assert_eq!(events, json!([]));
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opening_mods_reuses_a_default_without_assigning_another_games_mods() {
        let root = test_root("mods-workspace");
        let manager = ManagerClient::open(root.join("app-data")).unwrap();
        for game in ["first", "second"] {
            let path = root.join(game);
            fs::create_dir_all(&path).unwrap();
            let installation = manager
                .request(json!({"type":"add-game-installation","path":path}))
                .unwrap();
            manager
                .request(
                    json!({"type":"select-game-installation","installation_id":installation["id"]}),
                )
                .unwrap();
            let profiles = manager.request(json!({"type":"open-mods"})).unwrap();
            let repeated = manager.request(json!({"type":"open-mods"})).unwrap();
            assert_eq!(profiles, repeated);
            let mut current = profiles
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["is_current"] == true);
            let active = current.next().unwrap();
            assert_eq!(active["target"]["installation_id"], installation["id"]);
            assert!(current.next().is_none());
        }
        drop(manager);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profiles_and_active_selection_are_scoped_to_the_selected_installation() {
        let root = test_root("profile-installation-scope");
        let game_a = root.join("games/game-a");
        let game_b = root.join("games/game-b");
        fs::create_dir_all(&game_a).unwrap();
        fs::create_dir_all(&game_b).unwrap();
        let manager = ManagerClient::open(root.join("app-data")).unwrap();
        let installation_a = manager
            .request(json!({
                "type":"add-game-installation",
                "path":game_a.to_string_lossy()
            }))
            .unwrap();
        let installation_b = manager
            .request(json!({
                "type":"add-game-installation",
                "path":game_b.to_string_lossy()
            }))
            .unwrap();
        let installation_a_id = installation_a["id"].as_str().unwrap();
        let installation_b_id = installation_b["id"].as_str().unwrap();

        manager
            .request(json!({
                "type":"select-game-installation",
                "installation_id":installation_a_id
            }))
            .unwrap();
        let profile_a = manager
            .request(json!({"type":"create-profile","name":"Shared setup"}))
            .unwrap();
        manager
            .request(json!({
                "type":"select-game-installation",
                "installation_id":installation_b_id
            }))
            .unwrap();
        let profile_b = manager
            .request(json!({"type":"create-profile","name":"Shared setup"}))
            .unwrap();

        assert_ne!(profile_a["profile_id"], profile_b["profile_id"]);
        assert_eq!(profile_a["target"]["installation_id"], installation_a_id);
        assert_eq!(profile_b["target"]["installation_id"], installation_b_id);
        let profiles = manager.request(json!({"type":"list-profiles"})).unwrap();
        let rows = profiles.as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row["is_active"] == true));

        let scoped = manager.request(json!({"type":"open-mods"})).unwrap();
        assert_eq!(scoped, profiles);
        let current: Vec<_> = rows
            .iter()
            .filter(|row| row["is_current"] == true)
            .collect();
        assert_eq!(current.len(), 1);
        assert_eq!(current[0]["id"], profile_b["profile_id"]);

        let moved = manager
            .request(json!({
                "type":"set-profile-target",
                "profile_id":profile_a["profile_id"],
                "target":{"kind":"unassigned"},
                "expected_revision":1,
                "confirmed":true
            }))
            .unwrap();
        assert_eq!(moved["revision"], 2);
        assert_eq!(moved["target"]["kind"], "unassigned");

        drop(manager);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn catalog_source_commands_require_confirmation_and_persist_user_choice() {
        let root = test_root("catalog-source");
        let manager = ManagerClient::open(&root).unwrap();

        let initial = manager.request(json!({"type": "list-catalogs"})).unwrap();
        assert_eq!(initial["catalogs"].as_array().unwrap().len(), 1);

        let unconfirmed = manager.request(json!({
            "type": "add-custom-catalog",
            "id": "sample-source",
            "name": "Sample source",
            "index_url": "https://mods.example.org/index.json",
            "confirmed": false
        }));
        assert!(unconfirmed.unwrap_err().contains("confirmation"));

        let added = manager
            .request(json!({
                "type": "add-custom-catalog",
                "id": "sample-source",
                "name": "Sample source",
                "index_url": "https://mods.example.org/index.json",
                "confirmed": true
            }))
            .unwrap();
        assert_eq!(added["catalog"]["id"], "sample-source");
        assert_eq!(added["catalog"]["origin"], "user-added");
        assert_eq!(added["catalog"]["freshness"], "missing");
        assert_eq!(added["catalog"]["last_refresh_status"], "not-checked");
        assert!(added["catalog"]["last_refresh_attempt_at_unix_seconds"].is_null());
        assert!(added["catalog"]["last_refresh_error_code"].is_null());

        let attempted_at = now_unix_seconds();
        manager
            .core
            .state
            .lock()
            .unwrap()
            .catalogs
            .record_refresh_attempt(
                &CatalogId::new("sample-source").unwrap(),
                attempted_at,
                "failed",
                Some("network-failure"),
            );
        let failed_refresh = manager.request(json!({"type": "list-catalogs"})).unwrap();
        assert_eq!(
            failed_refresh["catalogs"][0]["last_refresh_status"],
            "failed"
        );
        assert_eq!(
            failed_refresh["catalogs"][0]["last_refresh_attempt_at_unix_seconds"],
            attempted_at
        );
        assert_eq!(
            failed_refresh["catalogs"][0]["last_refresh_error_code"],
            "network-failure"
        );

        let disabled = manager
            .request(json!({
                "type": "set-catalog-enabled",
                "id": "sample-source",
                "enabled": false
            }))
            .unwrap();
        assert_eq!(disabled["catalog"]["enabled"], false);

        drop(manager);
        let reopened = ManagerClient::open(&root).unwrap();
        let list = reopened.request(json!({"type": "list-catalogs"})).unwrap();
        assert_eq!(list["catalogs"][0]["id"], "sample-source");
        assert_eq!(list["catalogs"][0]["enabled"], false);
        assert_eq!(list["catalogs"][0]["last_refresh_status"], "not-checked");
        assert!(
            reopened
                .request(json!({
                    "type": "remove-custom-catalog",
                    "id": "sample-source",
                    "confirmed": false
                }))
                .is_err()
        );

        let removed = reopened
            .request(json!({
                "type": "remove-custom-catalog",
                "id": "sample-source",
                "confirmed": true
            }))
            .unwrap();
        assert_eq!(removed["removed_catalog_id"], "sample-source");
        let list = reopened.request(json!({"type": "list-catalogs"})).unwrap();
        assert_eq!(list["catalogs"].as_array().unwrap().len(), 1);

        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn catalog_refresh_is_single_flight_per_source_until_permit_drops() {
        let root = test_root("catalog-refresh-single-flight");
        let manager = ManagerClient::open(&root).unwrap();
        let catalog_id = CatalogId::new("sample-source").unwrap();

        let permit = manager
            .core
            .begin_catalog_refresh(&catalog_id)
            .expect("first refresh claims the source");
        assert!(
            manager
                .core
                .begin_catalog_refresh(&catalog_id)
                .err()
                .unwrap()
                .contains("already running")
        );
        drop(permit);
        assert!(manager.core.begin_catalog_refresh(&catalog_id).is_ok());

        drop(manager);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cached_catalog_indexes_survive_reopen_and_disable_without_being_deleted() {
        let root = test_root("catalog-cache");
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let mut diagnostics =
            DiagnosticLog::open(root.join("diagnostics"), RedactionRules::for_current_user())
                .unwrap();
        let mut catalogs = CatalogStore::open(&root, &mut diagnostics).unwrap();
        let catalog_id = CatalogId::new("sample-source").unwrap();
        let source = CatalogSource::user_added(
            catalog_id.clone(),
            "Sample source",
            "https://mods.example.org/index.json",
            true,
        )
        .unwrap();
        let now = now_unix_seconds();
        catalogs.add_custom_source(source, now).unwrap();
        let source_snapshot = catalogs.source_snapshot(&catalog_id).unwrap();
        let result = catalogs
            .commit_refresh(
                &source_snapshot,
                CatalogIndex {
                    schema_version: waypoint_catalogs::CATALOG_SCHEMA_VERSION,
                    catalog_id: catalog_id.clone(),
                    generated_at_unix_seconds: now,
                    packages: Vec::new(),
                },
                now,
            )
            .unwrap();
        assert_eq!(result["package_count"], 0);
        catalogs.set_enabled(&catalog_id, false, now).unwrap();
        drop(catalogs);
        drop(diagnostics);

        let mut reopened_diagnostics =
            DiagnosticLog::open(root.join("diagnostics"), RedactionRules::for_current_user())
                .unwrap();
        let reopened = CatalogStore::open(&root, &mut reopened_diagnostics).unwrap();
        let list = reopened.list(now).unwrap();
        let source = &list["catalogs"][0];
        assert_eq!(source["enabled"], false);
        assert_eq!(source["cached_package_count"], 0);
        assert_eq!(source["fetched_at_unix_seconds"], now);
        assert_eq!(source["freshness"], "fresh");

        drop(reopened);
        drop(reopened_diagnostics);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn catalog_search_and_detail_return_nested_validated_package_listings() {
        let root = test_root("catalog-detail");
        let mut state = CoreState::open(root.clone()).unwrap();
        let catalog_id = CatalogId::new("sample-source").unwrap();
        let package_id = PackageId::new("sample-mod").unwrap();
        let source = CatalogSource::user_added(
            catalog_id.clone(),
            "Sample source",
            "https://mods.example.org/index.json",
            true,
        )
        .unwrap();
        state
            .catalogs
            .add_custom_source(source, now_unix_seconds())
            .unwrap();
        let source_snapshot = state.catalogs.source_snapshot(&catalog_id).unwrap();
        state
            .catalogs
            .commit_refresh(
                &source_snapshot,
                sample_catalog_index(catalog_id.clone()),
                now_unix_seconds(),
            )
            .unwrap();

        let results = state
            .dispatch(Command::SearchCatalogs {
                query: "sample".to_owned(),
                source_id: Some(catalog_id.clone()),
                game_id: Some(GameId::new("sample-game").unwrap()),
                installed_filter: "all".to_owned(),
            })
            .unwrap();
        assert_eq!(results["truncated"], false);
        assert_eq!(results["results"].as_array().unwrap().len(), 1);
        assert_eq!(results["results"][0]["catalog_name"], "Sample source");
        assert_eq!(results["results"][0]["package"]["author"], "Waypoint team");

        let detail = state
            .dispatch(Command::GetCatalogPackage {
                catalog_id: catalog_id.clone(),
                package_id,
            })
            .unwrap();
        assert_eq!(detail["catalog_id"], "sample-source");
        assert_eq!(detail["freshness"], "fresh");
        assert_eq!(detail["package"]["releases"][0]["version"], "1.2.3");
        assert_eq!(
            detail["package"]["releases"][0]["resolution_preview"]["status"],
            "ready"
        );
        assert_eq!(
            detail["package"]["releases"][0]["resolution_preview"]["packages"][0]["catalog_freshness"],
            "fresh"
        );
        let expected_sha256 = "a".repeat(64);
        assert_eq!(
            detail["package"]["releases"][0]["artifacts"][0]["sha256"].as_str(),
            Some(expected_sha256.as_str())
        );

        drop(state);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_package_review_import_profile_edits_and_removal_preserve_store_history() {
        let root = test_root("local-package-lifecycle");
        fs::create_dir_all(&root).unwrap();
        let archive_path = root.join("sample-mod.zip");
        write_test_zip(&archive_path);
        let data_root = root.join("app-data");
        let manager = ManagerClient::open(&data_root).unwrap();
        manager
            .request(json!({"type":"create-profile","name":"Primary"}))
            .unwrap();

        let preview = manager
            .request(json!({
                "type":"review-local-package",
                "archive_path":archive_path.to_string_lossy()
            }))
            .unwrap();
        assert_eq!(preview["file_name"], "sample-mod.zip");
        assert_eq!(preview["entries"].as_array().unwrap().len(), 1);
        assert_eq!(preview["entries"][0]["relative_path"], "mods/mod.json");

        let imported = manager
            .request(json!({
                "type":"import-local-package",
                "review_id":preview["review_id"],
                "profile_id":"primary",
                "expected_revision":1,
                "package_id":"sample-mod",
                "version":"1.2.3",
                "confirmed":true
            }))
            .unwrap();
        assert_eq!(imported["revision"], 2);
        assert_eq!(imported["enabled"], false);
        assert_eq!(imported["source_sha256"], preview["archive_sha256"]);
        assert_eq!(imported["reused_existing"], false);

        let profile_mods = manager
            .request(json!({"type":"list-profile-mods","profile_id":"primary"}))
            .unwrap();
        assert_eq!(profile_mods["revision"], 2);
        assert_eq!(profile_mods["mods"][0]["source"]["kind"], "local");
        assert_eq!(profile_mods["mods"][0]["load_order_index"], Value::Null);
        assert_eq!(profile_mods["mods"][0]["has_config_override"], false);
        assert_eq!(profile_mods["mods"][0]["config_json"], "{}");

        let config = r#"{"known":true,"future":{"x":1}}"#;
        let saved_config = manager
            .request(json!({
                "type":"set-profile-mod-config",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "config_json":config,
                "expected_revision":2
            }))
            .unwrap();
        assert_eq!(saved_config["revision"], 3);
        assert_eq!(saved_config["has_config_override"], true);
        let configured_mods = manager
            .request(json!({"type":"list-profile-mods","profile_id":"primary"}))
            .unwrap();
        let preserved_config: Value =
            serde_json::from_str(configured_mods["mods"][0]["config_json"].as_str().unwrap())
                .unwrap();
        assert_eq!(preserved_config, json!({"known":true,"future":{"x":1}}));

        let cleared_config = manager
            .request(json!({
                "type":"clear-profile-mod-config",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "expected_revision":3
            }))
            .unwrap();
        assert_eq!(cleared_config["revision"], 4);
        assert_eq!(cleared_config["has_config_override"], false);

        let enabled = manager
            .request(json!({
                "type":"set-profile-mod-enabled",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "enabled":true,
                "expected_revision":4
            }))
            .unwrap();
        assert_eq!(enabled["revision"], 5);
        assert_eq!(enabled["load_order"], json!(["sample-mod"]));
        let pinned = manager
            .request(json!({
                "type":"set-profile-mod-pin",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "version":"1.2.3",
                "expected_revision":5
            }))
            .unwrap();
        assert_eq!(pinned["revision"], 6);
        let ignored = manager
            .request(json!({
                "type":"set-profile-mod-ignore",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "version":"1.2.4",
                "expected_revision":6
            }))
            .unwrap();
        assert_eq!(ignored["revision"], 7);
        let ordered = manager
            .request(json!({
                "type":"set-profile-load-order",
                "profile_id":"primary",
                "order":["sample-mod"],
                "expected_revision":7
            }))
            .unwrap();
        // Reapplying the existing order does not create a new revision.
        assert_eq!(ordered["revision"], 7);
        assert!(
            manager
                .request(json!({
                    "type":"set-profile-load-order",
                    "profile_id":"primary",
                    "order":[],
                    "expected_revision":7
                }))
                .is_err()
        );

        let removed = manager
            .request(json!({
                "type":"remove-profile-mod",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "expected_revision":7,
                "confirmed":true
            }))
            .unwrap();
        assert_eq!(removed["revision"], 8);
        assert_eq!(removed["store_cleanup_status"], "retained-profile-history");

        let restored = manager
            .request(json!({
                "type":"restore-profile",
                "profile_id":"primary",
                "source_revision":2,
                "expected_current_revision":8,
                "confirmed":true
            }))
            .unwrap();
        assert_eq!(restored["revision"], 9);
        let store_package_directory = data_root.join("packages/sample-mod");
        let version_directory = fs::read_dir(&store_package_directory)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            fs::read_to_string(version_directory.join("mods/mod.json")).unwrap(),
            "{\"enabled\":true}"
        );

        assert!(
            manager
                .request(json!({
                    "type":"set-profile-mod-enabled",
                    "profile_id":"primary",
                    "package_id":"sample-mod",
                    "enabled":false,
                    "expected_revision":7
                }))
                .is_err()
        );

        manager
            .request(json!({"type":"create-profile","name":"Second"}))
            .unwrap();
        let second_review = manager
            .request(json!({
                "type":"review-local-package",
                "archive_path":archive_path.to_string_lossy()
            }))
            .unwrap();
        let second_import = manager
            .request(json!({
                "type":"import-local-package",
                "review_id":second_review["review_id"],
                "profile_id":"second",
                "expected_revision":1,
                "package_id":"sample-mod",
                "version":"1.2.3",
                "confirmed":true
            }))
            .unwrap();
        assert_eq!(second_import["reused_existing"], true);

        drop(manager);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_sync_commands_use_an_explicit_selected_path_and_return_status() {
        let root = std::env::temp_dir().join(format!(
            "waypoint-folder-sync-ffi-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sync_folder = root.join("user-selected-sync");
        fs::create_dir_all(&sync_folder).unwrap();
        let manager = ManagerClient::open(root.join("app-data")).unwrap();
        manager
            .request(json!({"type": "create-profile", "name": "Primary"}))
            .unwrap();

        let result = manager
            .request(json!({
                "type": "sync-profile-folder",
                "profile_id": "primary",
                "folder_path": sync_folder.to_string_lossy()
            }))
            .unwrap();
        assert_eq!(result["sync"]["status"], "published");
        assert_eq!(result["sync"]["shared_revision"], 1);
        assert!(
            sync_folder
                .join("waypoint-sync/waypoint-profile-primary.json")
                .is_file()
        );

        drop(manager);
        fs::remove_dir_all(root).unwrap();
    }

    fn test_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "waypoint-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn write_test_zip(path: &Path) {
        use std::io::Write as _;

        let file = fs::File::create(path).unwrap();
        let mut archive = ZipWriter::new(file);
        archive
            .start_file(
                "mods/mod.json",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        archive.write_all(b"{\"enabled\":true}").unwrap();
        archive.finish().unwrap();
    }

    fn sample_catalog_index(catalog_id: CatalogId) -> CatalogIndex {
        CatalogIndex {
            schema_version: CATALOG_SCHEMA_VERSION,
            catalog_id,
            generated_at_unix_seconds: now_unix_seconds(),
            packages: vec![
                PackageListing {
                    id: PackageId::new("sample-mod").unwrap(),
                    name: "Sample Mod".to_owned(),
                    author: "Waypoint team".to_owned(),
                    description: "A catalog package used to verify the manager contract."
                        .to_owned(),
                    readme_url: Some("https://mods.example.org/sample-mod/readme".to_owned()),
                    releases: vec![PackageRelease {
                        version: waypoint_domain::Version::new("1.2.3").unwrap(),
                        release_notes: "Initial release".to_owned(),
                        dependencies: vec![PackageDependency {
                            package_id: PackageId::new("base-library").unwrap(),
                            version_requirement: ">=1.0.0".to_owned(),
                        }],
                        conflicts: Vec::new(),
                        targets: vec![GameTarget {
                            game_id: GameId::new("sample-game").unwrap(),
                            game_builds: vec!["build-1".to_owned()],
                            runtimes: vec!["mono".to_owned()],
                            operating_system: TargetOperatingSystem::Linux,
                            architecture: TargetArchitecture::X86_64,
                        }],
                        artifacts: vec![DownloadArtifact {
                            filename: "sample-mod.zip".to_owned(),
                            download_url: "https://downloads.example.org/sample-mod.zip".to_owned(),
                            size_bytes: 1_024,
                            sha256: "a".repeat(64),
                            operating_system: TargetOperatingSystem::Linux,
                            architecture: TargetArchitecture::X86_64,
                        }],
                    }],
                },
                PackageListing {
                    id: PackageId::new("base-library").unwrap(),
                    name: "Base Library".to_owned(),
                    author: "Waypoint team".to_owned(),
                    description: "A required library for catalog detail coverage.".to_owned(),
                    readme_url: None,
                    releases: vec![PackageRelease {
                        version: waypoint_domain::Version::new("1.0.0").unwrap(),
                        release_notes: "Initial release".to_owned(),
                        dependencies: Vec::new(),
                        conflicts: Vec::new(),
                        targets: vec![GameTarget {
                            game_id: GameId::new("sample-game").unwrap(),
                            game_builds: vec!["build-1".to_owned()],
                            runtimes: vec!["mono".to_owned()],
                            operating_system: TargetOperatingSystem::Linux,
                            architecture: TargetArchitecture::X86_64,
                        }],
                        artifacts: vec![DownloadArtifact {
                            filename: "base-library.zip".to_owned(),
                            download_url: "https://downloads.example.org/base-library.zip"
                                .to_owned(),
                            size_bytes: 1_024,
                            sha256: "b".repeat(64),
                            operating_system: TargetOperatingSystem::Linux,
                            architecture: TargetArchitecture::X86_64,
                        }],
                    }],
                },
            ],
        }
    }
}
