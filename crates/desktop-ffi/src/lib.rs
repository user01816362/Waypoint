#![allow(unsafe_code)]

//! Narrow versioned JSON C ABI for native desktop shells.

use std::{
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

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use waypoint_application::OnboardingRecord;
use waypoint_compatibility::CompatibilityManifest;
use waypoint_diagnostics::{DiagnosticLog, LogComponent, LogLevel, RedactionRules};
use waypoint_domain::{GameId, Profile, ProfileId};
use waypoint_profiles::{FileProfileStore, ImportResolution};
use waypoint_settings::{SettingsStore, UserSettings};

pub const ABI_VERSION: u32 = 1;
const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_ONBOARDING_BYTES: u64 = 1024 * 1024;
static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

struct CoreState {
    root: PathBuf,
    profiles: FileProfileStore,
    settings: SettingsStore,
    diagnostics: DiagnosticLog,
    onboarding_path: PathBuf,
    onboarding: OnboardingRecord,
}

pub struct CoreHandle {
    state: Mutex<CoreState>,
}

/// Safe in-process client for Rust shells. It uses the same versioned JSON
/// command contract as the Swift and C++ shells.
#[derive(Clone)]
pub struct ManagerClient {
    core: Arc<CoreHandle>,
}

impl ManagerClient {
    pub fn open(data_directory: impl Into<PathBuf>) -> Result<Self, String> {
        let state = CoreState::open(data_directory.into())?;
        Ok(Self {
            core: Arc::new(CoreHandle {
                state: Mutex::new(state),
            }),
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
    ListProfiles,
    CreateProfile {
        name: String,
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
    ExportProfile {
        profile_id: ProfileId,
    },
    PreviewProfileImport {
        archive_json: String,
    },
    CommitProfileImport {
        archive_json: String,
        resolution: ImportResolutionRequest,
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
    ChooseOnboardingGame {
        game_id: Option<GameId>,
    },
    ChooseOnboardingProfile {
        profile_id: ProfileId,
    },
    MarkSetupReviewed,
    PreviewDiagnostics,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum ImportResolutionRequest {
    UseArchiveId,
    KeepBoth { new_id: ProfileId },
    ReplaceExisting { expected_revision: u64 },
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
        let diagnostics = DiagnosticLog::open(
            root.join("diagnostics"),
            RedactionRules::for_current_user(),
        )
        .map_err(|error| error.to_string())?;
        let onboarding_path = root.join("onboarding.json");
        let onboarding = load_onboarding(&onboarding_path)?;
        Ok(Self {
            root,
            profiles,
            settings,
            diagnostics,
            onboarding_path,
            onboarding,
        })
    }

    fn dispatch(&mut self, command: Command) -> Result<Value, String> {
        match command {
            Command::GetOverview => self.overview(),
            Command::ListProfiles => self.list_profiles(),
            Command::CreateProfile { name } => self.create_profile(name),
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
                let preview = self
                    .profiles
                    .preview_import(archive_json.as_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(json!({
                    "profile_id": preview.profile().id,
                    "name": preview.profile().name,
                    "mod_count": preview.profile().mods.len(),
                    "existing_revision": preview.existing_revision()
                }))
            }
            Command::CommitProfileImport {
                archive_json,
                resolution,
            } => {
                let preview = self
                    .profiles
                    .preview_import(archive_json.as_bytes())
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
                Ok(json!({"profile_id": profile_id, "revision": revision}))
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
            Command::ChooseOnboardingGame { game_id } => {
                self.onboarding
                    .choose_game(game_id)
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ChooseOnboardingProfile { profile_id } => {
                self.profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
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
        let settings = self.settings.load().map_err(|error| error.to_string())?;
        let onboarding_step = self.onboarding.step;
        Ok(json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "data_directory_ready": self.root.is_dir(),
            "profile_count": profiles.len(),
            "active_profile": profiles.iter().find(|profile| profile.is_active).map(|profile| &profile.id),
            "appearance": settings.appearance,
            "update_channel": settings.update_channel,
            "runtime_verified_cells": runtime_verified_cells,
            "modded_launch_available": false,
            "onboarding_step": onboarding_step
        }))
    }

    fn list_profiles(&self) -> Result<Value, String> {
        let profiles = self.profiles.list().map_err(|error| error.to_string())?;
        serde_json::to_value(
            profiles
                .iter()
                .map(|profile| {
                    json!({
                        "id": profile.id,
                        "name": profile.name,
                        "revision": profile.revision,
                        "installed_package_count": profile.installed_package_count,
                        "enabled_package_count": profile.enabled_package_count,
                        "is_active": profile.is_active
                    })
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|error| error.to_string())
    }

    fn create_profile(&self, name: String) -> Result<Value, String> {
        let id = profile_id_from_name(&name)?;
        let profile =
            Profile::new(id.clone(), name.trim().to_owned()).map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .create(profile)
            .map_err(|error| error.to_string())?;
        if self
            .profiles
            .active_profile()
            .map_err(|error| error.to_string())?
            .is_none()
        {
            self.profiles
                .select(&id)
                .map_err(|error| error.to_string())?;
        }
        Ok(json!({"profile_id": id, "revision": revision}))
    }

    fn clone_profile(&self, source_id: ProfileId, name: String) -> Result<Value, String> {
        let new_id = profile_id_from_name(&name)?;
        let profile = self
            .profiles
            .clone_profile(&source_id, new_id.clone(), name.trim().to_owned())
            .map_err(|error| error.to_string())?;
        Ok(json!({"profile_id": profile.id, "revision": 1}))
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
        let state = CoreState::open(PathBuf::from(path)).ok()?;
        Some(
            Box::into_raw(Box::new(CoreHandle {
                state: Mutex::new(state),
            }))
            .cast(),
        )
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
    let response = match core.state.lock() {
        Ok(mut state) => match state.dispatch(request.command) {
            Ok(result) => Response {
                schema_version: ABI_VERSION,
                request_id: request.request_id,
                success: true,
                result: Some(result),
                error: None,
            },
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
                    request_id: request.request_id,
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
            request_id: request.request_id,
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

fn encode_response(response: Response) -> Vec<u8> {
    serde_json::to_vec(&response)
        .unwrap_or_else(|_| error_json("internal_error", "response encoding failed"))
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

fn profile_id_from_name(name: &str) -> Result<ProfileId, String> {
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
    let id = normalized
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    ProfileId::new(id).map_err(|_| "profile name must include an ASCII letter or digit".to_owned())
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
            let record: OnboardingRecord = serde_json::from_slice(&bytes)
                .map_err(|_| "onboarding state file is invalid".to_owned())?;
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

    #[test]
    fn abi_version_is_explicit_and_stable() {
        assert_eq!(waypoint_core_abi_version(), 1);
    }

    #[test]
    fn profile_names_generate_safe_ids() {
        assert_eq!(
            profile_id_from_name("My Profile").unwrap().as_str(),
            "my-profile"
        );
        assert!(profile_id_from_name("---").is_err());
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
}
