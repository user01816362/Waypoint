#![allow(unsafe_code)]

//! Narrow versioned JSON C ABI for native desktop shells.

mod protocol;
mod services;
use protocol::messages::{
    Command, FfiError, FolderSyncResolutionRequest, ImportResolutionRequest, Request, Response,
};
mod catalog;
mod workspace;

use catalog::downloads::dispatch_catalog_package_download;
use catalog::downloads::dispatch_catalog_refresh;
use catalog::install_plan::apply_catalog_install_plan_to_profile;
use catalog::install_plan::catalog_install_plan_preview;
use catalog::install_plan::catalog_install_plan_sha256;
use protocol::routing::dispatch_core;
use services::onboarding::load_onboarding;
use services::onboarding::write_atomic;
use services::recovery::dispatch_package_recovery;
use services::storage::catalog_cache_path;
use services::storage::current_catalog_target;
use services::storage::ensure_catalog_directory;
use services::storage::freshness_name;
use services::storage::now_unix_seconds;
use services::storage::read_bounded_regular_file;
use services::storage::remove_regular_file_if_present;
use services::storage::validate_local_archive_path;
use services::storage::write_catalog_file;
use services::updates::current_update_platform_target;
use services::updates::dispatch_app_update;
use services::updates::staged_update_json;
use workspace::local_import::dispatch_local_package_import;
use workspace::local_import::dispatch_local_package_review;
use workspace::profiles::folder_sync_result;
#[cfg(test)]
use workspace::profiles::profile_id_from_name;

mod config_fields;
mod portable;
mod transfers;

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    fs,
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
    packages: Arc<PackageStore>,
    root: PathBuf,
    profiles: FileProfileStore,
    settings: SettingsStore,
    diagnostics: DiagnosticLog,
    catalogs: CatalogStore,
    compatibility: CompatibilityManifest,
    installations: InstallationRegistry,
    pending_package_reviews: BTreeMap<String, PendingPackageReview>,
    onboarding_path: PathBuf,
    onboarding: OnboardingRecord,
}

struct PendingPackageReview {
    profile_id: ProfileId,
    revision: u64,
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

pub struct CoreHandle {
    transfers: transfers::Transfers,
    state: Mutex<CoreState>,
    packages: Arc<PackageStore>,
    package_imports: Mutex<()>,
    refreshing_catalogs: Mutex<BTreeSet<CatalogId>>,
    active_staging: Mutex<BTreeSet<String>>,
}

struct ActiveStagingGuard<'a> {
    active_staging: &'a Mutex<BTreeSet<String>>,
    operation_id: String,
}

impl Drop for ActiveStagingGuard<'_> {
    fn drop(&mut self) {
        let mut active = self
            .active_staging
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.remove(&self.operation_id);
    }
}

struct CatalogRefreshPermit<'a> {
    refreshing_catalogs: &'a Mutex<BTreeSet<CatalogId>>,
    catalog_id: CatalogId,
}

impl Drop for CatalogRefreshPermit<'_> {
    fn drop(&mut self) {
        let mut refreshing = self
            .refreshing_catalogs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        refreshing.remove(&self.catalog_id);
    }
}

impl CoreHandle {
    fn open(data_directory: PathBuf) -> Result<Self, String> {
        let state = CoreState::open(data_directory)?;
        let packages = Arc::clone(&state.packages);
        Ok(Self {
            transfers: transfers::Transfers::default(),
            state: Mutex::new(state),
            packages,
            package_imports: Mutex::new(()),
            refreshing_catalogs: Mutex::new(BTreeSet::new()),
            active_staging: Mutex::new(BTreeSet::new()),
        })
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, CoreState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                let _ = guard.diagnostics.record(
                    LogLevel::Warning,
                    LogComponent::Manager,
                    "manager_state_lock_recovered",
                    "Recovered manager state lock after an unexpected error.",
                    Default::default(),
                );
                guard
            }
        }
    }

    fn begin_package_import(&self) -> std::sync::MutexGuard<'_, ()> {
        // PackageStore is shared outside CoreState so archive I/O and tree
        // verification do not block unrelated manager commands. Serialize its
        // import transactions independently to avoid conflicting commits.
        self.package_imports
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn begin_catalog_refresh(
        &self,
        catalog_id: &CatalogId,
    ) -> Result<CatalogRefreshPermit<'_>, String> {
        let mut refreshing = self
            .refreshing_catalogs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !refreshing.insert(catalog_id.clone()) {
            return Err("a refresh for this catalog is already running".to_owned());
        }
        Ok(CatalogRefreshPermit {
            refreshing_catalogs: &self.refreshing_catalogs,
            catalog_id: catalog_id.clone(),
        })
    }

    fn register_active_staging(&self, operation_id: String) -> ActiveStagingGuard<'_> {
        let mut active = self
            .active_staging
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.insert(operation_id.clone());
        ActiveStagingGuard {
            active_staging: &self.active_staging,
            operation_id,
        }
    }

    fn is_active_staging(&self, operation_id: &str) -> bool {
        let active = self
            .active_staging
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.contains(operation_id)
    }

    fn active_staging_snapshot(&self) -> BTreeSet<String> {
        let active = self
            .active_staging
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.clone()
    }
}

/// Safe in-process client for Rust shells. It uses the same versioned JSON
/// command contract as the Swift and C++ shells.
#[derive(Clone)]
pub struct ManagerClient {
    core: Arc<CoreHandle>,
    translate: Option<fn(&str) -> String>,
}

impl ManagerClient {
    pub fn open(data_directory: impl Into<PathBuf>) -> Result<Self, String> {
        Ok(Self {
            core: Arc::new(CoreHandle::open(data_directory.into())?),
            translate: None,
        })
    }

    pub fn localized(mut self, translate: fn(&str) -> String) -> Self {
        self.translate = Some(translate);
        self
    }

    fn error(&self, code: &str, detail: &str) -> String {
        match self.translate {
            Some(translate) => translate(code),
            None => detail.to_owned(),
        }
    }

    pub fn request(&self, command: Value) -> Result<Value, String> {
        let request_id = NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
        let request = json!({
            "schema_version": ABI_VERSION,
            "request_id": format!("rust-{request_id}"),
            "command": command
        });
        let bytes = serde_json::to_vec(&request)
            .map_err(|_| self.error("invalid_request", "cannot encode manager request"))?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(self.error(
                "response_too_large",
                "manager request exceeds the supported size",
            ));
        }
        let response = dispatch_core(&self.core, &bytes);
        let response: Value = serde_json::from_slice(&response)
            .map_err(|_| self.error("internal_error", "manager returned an invalid response"))?;
        if response.get("success").and_then(Value::as_bool) == Some(true) {
            return Ok(response.get("result").cloned().unwrap_or(Value::Null));
        }
        Err(self.error(
            response
                .pointer("/error/code")
                .and_then(Value::as_str)
                .unwrap_or("operation_failed"),
            response
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("manager request failed"),
        ))
    }
}

#[repr(C)]
pub struct ByteBuffer {
    pub data: *mut u8,
    pub length: usize,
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

fn encode_response(mut response: Response) -> Vec<u8> {
    if let Some(error) = &mut response.error {
        if error.code == "operation_failed" {
            error.code = protocol::errors::presentation_code(&error.message);
        }
    }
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
                format!(
                    r#"{{"schema_version":{ABI_VERSION},"request_id":"","success":false,"result":null,"error":{{"code":"internal_error","message":"response encoding failed"}}}}"#
                )
                .into_bytes()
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

#[cfg(test)]
mod tests;
