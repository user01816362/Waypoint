//! Isolated, revisioned profiles with explicit import conflicts and folder sync.

mod conflicts;
mod management;
mod revisions;
mod selection;
mod share_code;
mod storage;
mod sync;
mod sync_files;
mod transfer;

pub use share_code::{MAX_SHARE_CODE_BYTES, MAX_SHARE_CODE_DECOMPRESSED_BYTES, SHARE_CODE_PREFIX};

use conflicts::new_sync_archive;
use conflicts::pending_shared_branches;
use conflicts::serialize_sync_archive;
use conflicts::write_conflict_copy;
use conflicts::write_shared_revision_snapshot;
use revisions::ensure_child_directory;
use revisions::ensure_size;
use revisions::read_json;
use revisions::revision_from_filename;
use revisions::selection_sequence_from_filename;
use revisions::write_immutable_json;
use storage::read_regular_file;
use storage::replace_file_safely;
use storage::restore_recovery_file;
use sync_files::acquire_sync_lock;
use sync_files::install_shared_archive;
use sync_files::new_folder_sync_state;
use sync_files::read_shared_archive;
use sync_files::read_sync_state;
use sync_files::validate_managed_directory;
use sync_files::write_sync_state;

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use waypoint_domain::{
    DomainError, IdentifierError, PROFILE_SCHEMA_VERSION, Profile, ProfileId, ProfileTarget,
    fs_atomic,
};

const PROFILE_DOCUMENT_VERSION: u32 = 1;
const ARCHIVE_FORMAT_VERSION: u32 = 2;
pub const MAX_PROFILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SYNC_STATE_BYTES: u64 = MAX_PROFILE_BYTES * 2;
const MAX_PROFILE_COUNT: usize = 10_000;
const MAX_REVISION_FILES: usize = 100_000;
const MAX_PROFILE_HISTORY_REVISIONS: usize = 64;
const MAX_PROFILE_HISTORY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SYNC_DIRECTORY_ENTRIES: usize = 10_000;
const MAX_SYNC_CONFLICT_BRANCHES: usize = 8;
const MAX_SHARED_PROFILE_REVISION: u64 = 9_999_999_999;
const MAX_EXTERNAL_PROFILE_REVISION: u64 = MAX_SHARED_PROFILE_REVISION - 1;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderSyncOutcome {
    Published {
        shared_revision: u64,
    },
    Pulled {
        shared_revision: u64,
        local_revision: u64,
    },
    Unchanged {
        shared_revision: u64,
    },
    Conflict {
        shared_revision: Option<u64>,
        local_copy: PathBuf,
        shared_copy: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderSyncResolution {
    UseLocal,
    UseShared,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileSummary {
    pub id: ProfileId,
    pub name: String,
    pub target: ProfileTarget,
    pub revision: u64,
    pub installed_package_count: usize,
    pub enabled_package_count: usize,
    pub is_active: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileHistoryEntry {
    pub revision: u64,
    pub deleted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportPreview {
    profile: Profile,
    source_target: ProfileTarget,
    existing_revision: Option<u64>,
}

impl ImportPreview {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn existing_revision(&self) -> Option<u64> {
        self.existing_revision
    }

    pub fn source_target(&self) -> &ProfileTarget {
        &self.source_target
    }

    pub fn with_target(mut self, target: ProfileTarget) -> Result<Self, ProfileStoreError> {
        target.validate()?;
        self.profile.target = target;
        self.profile.schema_version = PROFILE_SCHEMA_VERSION;
        self.profile.validate()?;
        Ok(self)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportResolution {
    UseArchiveId,
    KeepBoth(ProfileId),
    ReplaceExisting { expected_revision: u64 },
}

#[derive(Debug)]
pub enum ProfileStoreError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Domain(DomainError),
    Identifier(IdentifierError),
    TooLarge { actual: u64, limit: u64 },
    TooManyProfiles,
    NotFound(ProfileId),
    AlreadyExists(ProfileId),
    RevisionConflict { expected: u64, actual: u64 },
    InvalidResolution(&'static str),
    CorruptStore(String),
    SymlinkRejected(PathBuf),
    UnsafeSyncPath(PathBuf),
    SyncBusy(PathBuf),
}

impl std::fmt::Display for ProfileStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "profile storage failed: {error}"),
            Self::Json(error) => write!(formatter, "profile data is invalid: {error}"),
            Self::Domain(error) => write!(formatter, "profile data is invalid: {error}"),
            Self::Identifier(error) => write!(formatter, "profile identity is invalid: {error}"),
            Self::TooLarge { actual, limit } => {
                write!(
                    formatter,
                    "profile data is {actual} bytes; limit is {limit}"
                )
            }
            Self::TooManyProfiles => {
                formatter.write_str("profile storage contains too many profiles")
            }
            Self::NotFound(id) => write!(formatter, "profile {id} was not found"),
            Self::AlreadyExists(id) => write!(formatter, "profile {id} already exists"),
            Self::RevisionConflict { expected, actual } => write!(
                formatter,
                "profile changed since it was opened (expected revision {expected}, current revision {actual})"
            ),
            Self::InvalidResolution(reason) => write!(
                formatter,
                "profile import needs an explicit resolution: {reason}"
            ),
            Self::CorruptStore(reason) => {
                write!(formatter, "profile storage is inconsistent: {reason}")
            }
            Self::SymlinkRejected(path) => write!(
                formatter,
                "profile storage contains a symbolic link: {}",
                path.display()
            ),
            Self::UnsafeSyncPath(path) => write!(
                formatter,
                "selected profile sync folder is not a safe directory: {}",
                path.display()
            ),
            Self::SyncBusy(path) => write!(
                formatter,
                "another profile sync is in progress or needs recovery: {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ProfileStoreError {}

impl From<std::io::Error> for ProfileStoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

struct ReadSharedArchive {
    archive: FolderSyncArchive,
    bytes: Vec<u8>,
}

struct SharedProfileBranch {
    profile: Profile,
}

struct PendingSharedSnapshots {
    branches: Vec<SharedProfileBranch>,
    highest_revision: u64,
}

fn write_immutable_bytes(
    directory: &Path,
    destination: &Path,
    bytes: &[u8],
) -> Result<(), ProfileStoreError> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(
        ".waypoint-{}-{nanos}-{sequence}.tmp",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    drop(file);
    if let Err(error) = fs::rename(&temporary, destination) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    fs_atomic::sync_directory(directory);
    Ok(())
}

fn profile_digest(profile: &Profile) -> Result<String, ProfileStoreError> {
    Ok(bytes_digest(&serde_json::to_vec(profile)?))
}

fn bytes_digest(bytes: &[u8]) -> String {
    hex_digest(bytes)
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn is_valid_profile_scope_key(value: &str) -> bool {
    if value == "unassigned" {
        return true;
    }
    if let Some(installation_id) = value.strip_prefix("installation:") {
        let Some(digest) = installation_id.strip_prefix("install-") else {
            return false;
        };
        return digest.len() == 24
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    }
    let Some(game_id) = value.strip_prefix("game:") else {
        return false;
    };
    let Some(first) = game_id.as_bytes().first() else {
        return false;
    };
    game_id.len() <= 80
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && game_id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

fn is_lower_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

impl From<serde_json::Error> for ProfileStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<DomainError> for ProfileStoreError {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

impl From<IdentifierError> for ProfileStoreError {
    fn from(error: IdentifierError) -> Self {
        Self::Identifier(error)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileRevision {
    document_version: u32,
    profile_id: ProfileId,
    revision: u64,
    state: ProfileRevisionState,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", content = "profile", rename_all = "kebab-case")]
enum ProfileRevisionState {
    Present(Profile),
    Deleted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActiveSelection {
    document_version: u32,
    sequence: u64,
    #[serde(default)]
    scope_key: String,
    profile_id: Option<ProfileId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileArchive {
    format_version: u32,
    profile: Profile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderSyncArchive {
    format_version: u32,
    shared_revision: u64,
    profile_sha256: String,
    profile: Profile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderSyncState {
    format_version: u32,
    profile_id: ProfileId,
    folder_key: String,
    local_profile_sha256: String,
    shared_file_sha256: String,
    shared_revision: u64,
    shared_profile_sha256: String,
    shared_profile: Profile,
}

struct SharedFolderLock(PathBuf);

impl Drop for SharedFolderLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Clone, Debug)]
struct LatestRevision {
    revision: u64,
    state: ProfileRevisionState,
}

/// A file-backed profile repository. Writes append immutable revisions under
/// `profiles/<id>/`; delete operations never traverse into a game installation.
pub struct FileProfileStore {
    root: PathBuf,
    profiles_dir: PathBuf,
    active_dir: PathBuf,
    sync_state_dir: PathBuf,
}

#[cfg(test)]
mod tests;
