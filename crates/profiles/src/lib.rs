//! Isolated, revisioned profiles with explicit import conflicts and folder sync.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use waypoint_domain::{
    DomainError, IdentifierError, PROFILE_SCHEMA_VERSION, Profile, ProfileId, ProfileTarget,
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

fn validate_managed_directory(path: &Path) -> Result<(), ProfileStoreError> {
    let mut count = 0_usize;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(entry.path()));
        }
        count += 1;
        if count > MAX_SYNC_DIRECTORY_ENTRIES {
            return Err(ProfileStoreError::CorruptStore(
                "profile sync storage contains too many entries".into(),
            ));
        }
    }
    Ok(())
}

fn acquire_sync_lock(path: PathBuf) -> Result<SharedFolderLock, ProfileStoreError> {
    let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(ProfileStoreError::SyncBusy(path));
        }
        Err(error) => return Err(error.into()),
    };
    let lock = SharedFolderLock(path);
    let mut file = file;
    if let Err(error) = file
        .write_all(std::process::id().to_string().as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(lock);
        return Err(error.into());
    }
    Ok(lock)
}

fn read_shared_archive(
    directory: &Path,
    path: &Path,
    expected_id: &ProfileId,
) -> Result<Option<ReadSharedArchive>, ProfileStoreError> {
    restore_recovery_file(directory, path, MAX_PROFILE_BYTES)?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !metadata.is_file() {
        return Err(ProfileStoreError::UnsafeSyncPath(path.to_path_buf()));
    }
    ensure_size(metadata.len())?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?
        .take(MAX_PROFILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure_size(bytes.len() as u64)?;
    let archive: FolderSyncArchive = serde_json::from_slice(&bytes)?;
    if !matches!(archive.format_version, 1 | ARCHIVE_FORMAT_VERSION)
        || archive.shared_revision == 0
        || archive.shared_revision > MAX_EXTERNAL_PROFILE_REVISION
        || archive.profile.id != *expected_id
    {
        return Err(ProfileStoreError::CorruptStore(
            "shared profile identity or format is invalid".into(),
        ));
    }
    archive.profile.validate()?;
    if archive.profile_sha256 != profile_digest(&archive.profile)? {
        return Err(ProfileStoreError::CorruptStore(
            "shared profile failed its integrity check".into(),
        ));
    }
    Ok(Some(ReadSharedArchive { archive, bytes }))
}

fn read_sync_state(
    path: &Path,
    expected_id: &ProfileId,
    expected_folder_key: &str,
) -> Result<Option<FolderSyncState>, ProfileStoreError> {
    restore_recovery_file(
        path.parent().unwrap_or(Path::new(".")),
        path,
        MAX_SYNC_STATE_BYTES,
    )?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !metadata.is_file() {
        return Err(ProfileStoreError::UnsafeSyncPath(path.to_path_buf()));
    }
    if metadata.len() > MAX_SYNC_STATE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual: metadata.len(),
            limit: MAX_SYNC_STATE_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?
        .take(MAX_SYNC_STATE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SYNC_STATE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual: bytes.len() as u64,
            limit: MAX_SYNC_STATE_BYTES,
        });
    }
    let state: FolderSyncState = serde_json::from_slice(&bytes)?;
    if !matches!(state.format_version, 1 | ARCHIVE_FORMAT_VERSION)
        || state.profile_id != *expected_id
        || state.folder_key != expected_folder_key
        || !is_sha256(&state.local_profile_sha256)
        || !is_sha256(&state.shared_file_sha256)
        || state.shared_revision == 0
        || state.shared_revision > MAX_SHARED_PROFILE_REVISION
        || !is_sha256(&state.shared_profile_sha256)
    {
        return Err(ProfileStoreError::CorruptStore(
            "profile sync state is invalid".into(),
        ));
    }
    state.shared_profile.validate()?;
    if state.shared_profile.id != *expected_id
        || state.shared_profile_sha256 != profile_digest(&state.shared_profile)?
    {
        return Err(ProfileStoreError::CorruptStore(
            "saved shared profile recovery copy is invalid".into(),
        ));
    }
    Ok(Some(state))
}

fn write_sync_state(path: &Path, state: &FolderSyncState) -> Result<(), ProfileStoreError> {
    let bytes = serde_json::to_vec_pretty(state)?;
    if bytes.len() as u64 > MAX_SYNC_STATE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual: bytes.len() as u64,
            limit: MAX_SYNC_STATE_BYTES,
        });
    }
    replace_file_safely(
        path.parent().unwrap_or(Path::new(".")),
        path,
        &bytes,
        MAX_SYNC_STATE_BYTES,
    )
}

fn new_folder_sync_state(
    id: &ProfileId,
    folder_key: String,
    local_profile_sha256: String,
    shared_file_sha256: String,
    shared_archive: &FolderSyncArchive,
) -> Result<FolderSyncState, ProfileStoreError> {
    Ok(FolderSyncState {
        format_version: ARCHIVE_FORMAT_VERSION,
        profile_id: id.clone(),
        folder_key,
        local_profile_sha256,
        shared_file_sha256,
        shared_revision: shared_archive.shared_revision,
        shared_profile_sha256: profile_digest(&shared_archive.profile)?,
        shared_profile: shared_archive.profile.clone(),
    })
}

fn install_shared_archive(
    directory: &Path,
    path: &Path,
    expected_previous_digest: Option<&str>,
    bytes: &[u8],
) -> Result<(), ProfileStoreError> {
    ensure_size(bytes.len() as u64)?;
    let next_archive: FolderSyncArchive = serde_json::from_slice(bytes)?;
    if !matches!(next_archive.format_version, 1 | ARCHIVE_FORMAT_VERSION)
        || next_archive.shared_revision == 0
        || next_archive.shared_revision > MAX_SHARED_PROFILE_REVISION
    {
        return Err(ProfileStoreError::CorruptStore(
            "new shared profile archive is invalid".into(),
        ));
    }
    next_archive.profile.validate()?;
    if next_archive.profile_sha256 != profile_digest(&next_archive.profile)? {
        return Err(ProfileStoreError::CorruptStore(
            "new shared profile failed its integrity check".into(),
        ));
    }
    restore_recovery_file(directory, path, MAX_PROFILE_BYTES)?;
    let previous = read_regular_file(path)?;
    match (expected_previous_digest, previous.as_deref()) {
        (None, None) => {}
        (Some(expected), Some(current)) if bytes_digest(current) == expected => {
            let current_archive: FolderSyncArchive = serde_json::from_slice(current)?;
            if !matches!(current_archive.format_version, 1 | ARCHIVE_FORMAT_VERSION)
                || current_archive.shared_revision == 0
                || current_archive.shared_revision > MAX_EXTERNAL_PROFILE_REVISION
                || current_archive.profile.id != next_archive.profile.id
            {
                return Err(ProfileStoreError::CorruptStore(
                    "shared profile changed to an invalid revision".into(),
                ));
            }
            current_archive.profile.validate()?;
            if current_archive.profile_sha256 != profile_digest(&current_archive.profile)? {
                return Err(ProfileStoreError::CorruptStore(
                    "current shared profile failed its integrity check".into(),
                ));
            }
            write_shared_revision_snapshot(directory, &current_archive)?;
        }
        _ => {
            return Err(ProfileStoreError::CorruptStore(
                "shared profile changed during synchronization; retry after reviewing the current copy"
                    .into(),
            ));
        }
    }
    // Preserve the candidate before updating the shared head. Two devices may
    // not observe each other's lock file immediately through a sync provider;
    // revision snapshots keep both branches available if their writes race.
    write_shared_revision_snapshot(directory, &next_archive)?;
    replace_file_safely(directory, path, bytes, MAX_PROFILE_BYTES)?;
    if read_regular_file(path)?.as_deref() != Some(bytes) {
        return Err(ProfileStoreError::CorruptStore(
            concat!(
                "shared profile changed while committing; this copy is preserved as a revision ",
                "snapshot; retry sync to review the conflict"
            )
            .into(),
        ));
    }
    Ok(())
}

fn read_regular_file(path: &Path) -> Result<Option<Vec<u8>>, ProfileStoreError> {
    read_regular_file_bounded(path, MAX_PROFILE_BYTES)
}

fn read_regular_file_bounded(
    path: &Path,
    max_size: u64,
) -> Result<Option<Vec<u8>>, ProfileStoreError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !metadata.is_file() {
        return Err(ProfileStoreError::UnsafeSyncPath(path.to_path_buf()));
    }
    if metadata.len() > max_size {
        return Err(ProfileStoreError::TooLarge {
            actual: metadata.len(),
            limit: max_size,
        });
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?
        .take(max_size + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_size {
        return Err(ProfileStoreError::TooLarge {
            actual: bytes.len() as u64,
            limit: max_size,
        });
    }
    Ok(Some(bytes))
}

fn replace_file_safely(
    directory: &Path,
    destination: &Path,
    bytes: &[u8],
    max_size: u64,
) -> Result<(), ProfileStoreError> {
    let _ = read_regular_file_bounded(destination, max_size)?;
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(".waypoint-{}-{sequence}.tmp", std::process::id()));
    let backup = recovery_path(destination);
    if read_regular_file_bounded(&backup, max_size)?.is_some() {
        if !destination.exists() {
            fs::rename(&backup, destination)?;
        } else {
            fs::remove_file(&backup)?;
        }
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    drop(file);

    if destination.exists() {
        fs::rename(destination, &backup)?;
    }
    if let Err(error) = fs::rename(&temporary, destination) {
        if backup.exists() {
            let _ = fs::rename(&backup, destination);
        }
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    if backup.exists() {
        fs::remove_file(backup)?;
    }
    Ok(())
}

fn recovery_path(destination: &Path) -> PathBuf {
    let name = destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    destination.with_file_name(format!(".{name}.waypoint-recovery"))
}

fn restore_recovery_file(
    directory: &Path,
    destination: &Path,
    max_size: u64,
) -> Result<(), ProfileStoreError> {
    let backup = recovery_path(destination);
    let Some(_) = read_regular_file_bounded(&backup, max_size)? else {
        return Ok(());
    };
    if read_regular_file_bounded(destination, max_size)?.is_some() {
        fs::remove_file(backup)?;
        return Ok(());
    }
    if !destination.starts_with(directory) {
        return Err(ProfileStoreError::UnsafeSyncPath(destination.to_path_buf()));
    }
    fs::rename(backup, destination)?;
    Ok(())
}

fn new_sync_archive(
    shared_revision: u64,
    profile: Profile,
) -> Result<FolderSyncArchive, ProfileStoreError> {
    if shared_revision == 0 || shared_revision > MAX_SHARED_PROFILE_REVISION {
        return Err(ProfileStoreError::CorruptStore(
            "shared profile revision is outside the supported range".into(),
        ));
    }
    Ok(FolderSyncArchive {
        format_version: ARCHIVE_FORMAT_VERSION,
        shared_revision,
        profile_sha256: profile_digest(&profile)?,
        profile,
    })
}

fn serialize_sync_archive(archive: &FolderSyncArchive) -> Result<Vec<u8>, ProfileStoreError> {
    let bytes = serde_json::to_vec_pretty(archive)?;
    ensure_size(bytes.len() as u64)?;
    Ok(bytes)
}

fn write_conflict_copy(
    directory: &Path,
    id: &ProfileId,
    source: &str,
    profile: &Profile,
) -> Result<PathBuf, ProfileStoreError> {
    let profile_bytes = serde_json::to_vec(profile)?;
    let hash = bytes_digest(&profile_bytes);
    let name = format!(
        "waypoint-profile-{}.conflict-{source}-{}.json",
        id.as_str(),
        &hash[..12]
    );
    let path = directory.join(name);
    let archive = ProfileArchive {
        format_version: ARCHIVE_FORMAT_VERSION,
        profile: profile.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&archive)?;
    ensure_size(bytes.len() as u64)?;
    if let Some(existing) = read_regular_file(&path)? {
        if existing == bytes {
            return Ok(path);
        }
        return Err(ProfileStoreError::CorruptStore(
            "a profile conflict copy path contains different data".into(),
        ));
    }
    write_immutable_bytes(directory, &path, &bytes)?;
    Ok(path)
}

fn write_shared_revision_snapshot(
    directory: &Path,
    archive: &FolderSyncArchive,
) -> Result<(), ProfileStoreError> {
    let profile_archive = ProfileArchive {
        format_version: ARCHIVE_FORMAT_VERSION,
        profile: archive.profile.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&profile_archive)?;
    ensure_size(bytes.len() as u64)?;
    let hash = profile_digest(&archive.profile)?;
    let name = format!(
        "waypoint-profile-{}.revision-{}-{}.json",
        archive.profile.id.as_str(),
        archive.shared_revision,
        &hash[..12]
    );
    let path = directory.join(name);
    if let Some(existing) = read_regular_file(&path)? {
        if existing == bytes {
            return Ok(());
        }
        return Err(ProfileStoreError::CorruptStore(
            "a shared profile revision snapshot path contains different data".into(),
        ));
    }
    write_immutable_bytes(directory, &path, &bytes)
}

fn pending_shared_branches(
    directory: &Path,
    id: &ProfileId,
    minimum_revision: u64,
    baseline_profile_sha256: &str,
) -> Result<PendingSharedSnapshots, ProfileStoreError> {
    let prefix = format!("waypoint-profile-{}.revision-", id.as_str());
    let mut branches: Vec<SharedProfileBranch> = Vec::new();
    let mut hashes: Vec<String> = Vec::new();
    let mut highest_revision = minimum_revision;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(entry.path()));
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(snapshot_name) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Some((revision_text, hash_prefix)) = snapshot_name
            .strip_suffix(".json")
            .and_then(|suffix| suffix.split_once('-'))
        else {
            continue;
        };
        let revision = revision_text.parse::<u64>().map_err(|_| {
            ProfileStoreError::CorruptStore("shared profile snapshot revision is invalid".into())
        })?;
        if revision == 0 || revision > MAX_EXTERNAL_PROFILE_REVISION {
            return Err(ProfileStoreError::CorruptStore(
                "shared profile snapshot revision is invalid".into(),
            ));
        }
        if revision < minimum_revision {
            continue;
        }
        highest_revision = highest_revision.max(revision);
        if hash_prefix.len() != 12 || !is_lower_hex(hash_prefix) {
            return Err(ProfileStoreError::CorruptStore(
                "shared profile snapshot filename is invalid".into(),
            ));
        }
        let bytes = read_regular_file(&entry.path())?.ok_or_else(|| {
            ProfileStoreError::CorruptStore("shared profile snapshot disappeared".into())
        })?;
        let snapshot: ProfileArchive = serde_json::from_slice(&bytes)?;
        if !matches!(snapshot.format_version, 1 | ARCHIVE_FORMAT_VERSION)
            || snapshot.profile.id != *id
        {
            return Err(ProfileStoreError::CorruptStore(
                "shared profile snapshot identity or format is invalid".into(),
            ));
        }
        snapshot.profile.validate()?;
        let hash = profile_digest(&snapshot.profile)?;
        if !hash.starts_with(hash_prefix) {
            return Err(ProfileStoreError::CorruptStore(
                "shared profile snapshot failed its integrity check".into(),
            ));
        }
        if hash != baseline_profile_sha256 {
            if !hashes.contains(&hash) {
                if branches.len() >= MAX_SYNC_CONFLICT_BRANCHES {
                    return Err(ProfileStoreError::CorruptStore(
                        "too many concurrent shared profile branches need review".into(),
                    ));
                }
                hashes.push(hash);
                branches.push(SharedProfileBranch {
                    profile: snapshot.profile,
                });
            }
        }
    }
    Ok(PendingSharedSnapshots {
        branches,
        highest_revision,
    })
}

fn write_immutable_bytes(
    directory: &Path,
    destination: &Path,
    bytes: &[u8],
) -> Result<(), ProfileStoreError> {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(".waypoint-{}-{sequence}.tmp", std::process::id()));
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

impl FileProfileStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ProfileStoreError> {
        fs::create_dir_all(root.as_ref())?;
        let root = fs::canonicalize(root.as_ref())?;
        let profiles_dir = ensure_child_directory(&root, "profiles")?;
        let active_dir = ensure_child_directory(&root, "active")?;
        let sync_state_dir = ensure_child_directory(&root, "sync-state")?;
        Ok(Self {
            root,
            profiles_dir,
            active_dir,
            sync_state_dir,
        })
    }

    pub fn list(&self) -> Result<Vec<ProfileSummary>, ProfileStoreError> {
        let active_ids = self.active_profile_ids()?;
        let mut summaries = Vec::new();
        let mut profile_directory_count = 0;
        for entry in fs::read_dir(&self.profiles_dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            if !file_type.is_dir() {
                continue;
            }
            profile_directory_count += 1;
            if profile_directory_count > MAX_PROFILE_COUNT {
                return Err(ProfileStoreError::TooManyProfiles);
            }
            let name = entry.file_name().into_string().map_err(|_| {
                ProfileStoreError::CorruptStore("profile directory name is not UTF-8".into())
            })?;
            let id = ProfileId::new(name)?;
            let latest = self.latest_revision(&id)?.ok_or_else(|| {
                ProfileStoreError::CorruptStore(format!("profile directory {id} has no revisions"))
            })?;
            if let ProfileRevisionState::Present(profile) = latest.state {
                let enabled_package_count =
                    profile.mods.values().filter(|entry| entry.enabled).count();
                summaries.push(ProfileSummary {
                    id: profile.id.clone(),
                    name: profile.name,
                    target: profile.target.clone(),
                    revision: latest.revision,
                    installed_package_count: profile.mods.len(),
                    enabled_package_count,
                    is_active: active_ids
                        .get(&profile.target.selection_key())
                        .and_then(Option::as_ref)
                        == Some(&profile.id),
                });
            }
        }
        summaries.sort_by_cached_key(|summary| summary.name.to_lowercase());
        Ok(summaries)
    }

    pub fn get(&self, id: &ProfileId) -> Result<(Profile, u64), ProfileStoreError> {
        let latest = self
            .latest_revision(id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        match latest.state {
            ProfileRevisionState::Present(profile) => Ok((profile, latest.revision)),
            ProfileRevisionState::Deleted => Err(ProfileStoreError::NotFound(id.clone())),
        }
    }

    /// Deleted profile IDs remain reserved because their revision history is
    /// retained and IDs identify those immutable records.
    pub fn is_identifier_reserved(&self, id: &ProfileId) -> Result<bool, ProfileStoreError> {
        Ok(self.latest_revision(id)?.is_some())
    }

    pub fn create(&self, profile: Profile) -> Result<u64, ProfileStoreError> {
        let mut profile = profile;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        profile.validate()?;
        let id = profile.id.clone();
        if self.latest_revision(&id)?.is_some() {
            return Err(ProfileStoreError::AlreadyExists(id));
        }
        let revision = ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id,
            revision: 1,
            state: ProfileRevisionState::Present(profile),
        };
        self.write_revision(&revision)?;
        Ok(1)
    }

    pub fn clone_profile(
        &self,
        source_id: &ProfileId,
        new_id: ProfileId,
        new_name: impl Into<String>,
    ) -> Result<Profile, ProfileStoreError> {
        let (mut profile, _) = self.get(source_id)?;
        profile.id = new_id;
        profile.name = new_name.into();
        profile.validate()?;
        self.create(profile.clone())?;
        Ok(profile)
    }

    pub fn save(&self, profile: Profile, expected_revision: u64) -> Result<u64, ProfileStoreError> {
        let mut profile = profile;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        profile.validate()?;
        let id = profile.id.clone();
        let latest = self
            .latest_revision(&id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        if latest.revision != expected_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_revision,
                actual: latest.revision,
            });
        }
        if matches!(latest.state, ProfileRevisionState::Deleted) {
            return Err(ProfileStoreError::NotFound(id));
        }
        let next = expected_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id,
            revision: next,
            state: ProfileRevisionState::Present(profile),
        })?;
        Ok(next)
    }

    pub fn rename(
        &self,
        id: &ProfileId,
        name: impl Into<String>,
        expected_revision: u64,
    ) -> Result<u64, ProfileStoreError> {
        let (mut profile, _) = self.get(id)?;
        profile.name = name.into();
        self.save(profile, expected_revision)
    }

    pub fn set_target(
        &self,
        id: &ProfileId,
        target: ProfileTarget,
        expected_revision: u64,
    ) -> Result<u64, ProfileStoreError> {
        target.validate()?;
        let (mut profile, actual_revision) = self.get(id)?;
        if actual_revision != expected_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_revision,
                actual: actual_revision,
            });
        }
        if profile.target == target {
            return Ok(actual_revision);
        }

        let previous_target = profile.target.clone();
        let was_active = self.active_profile_id_for(&previous_target)?.as_ref() == Some(id);
        let target_has_active = self.active_profile_for(&target)?.is_some();
        let preselected_target = was_active && !target_has_active;
        if preselected_target {
            // Publish the new selection before the profile revision. Until the
            // revision commits, readers ignore this pointer because the profile
            // still belongs to its previous target.
            self.write_active_selection(&target, Some(id.clone()))?;
        }
        profile.target = target.clone();
        let revision = match self.save(profile, expected_revision) {
            Ok(revision) => revision,
            Err(error) => {
                if preselected_target {
                    let _ = self.write_active_selection(&target, None);
                }
                return Err(error);
            }
        };
        if was_active {
            // Failure to append the old-scope tombstone cannot undo the
            // committed move. active_profile_for also scrubs pointers whose
            // profile now belongs to another target.
            let _ = self.write_active_selection(&previous_target, None);
        }
        Ok(revision)
    }

    pub fn delete(&self, id: &ProfileId, expected_revision: u64) -> Result<u64, ProfileStoreError> {
        let latest = self
            .latest_revision(id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        if latest.revision != expected_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_revision,
                actual: latest.revision,
            });
        }
        if matches!(latest.state, ProfileRevisionState::Deleted) {
            return Err(ProfileStoreError::NotFound(id.clone()));
        }
        let (profile, _) = self.get(id)?;
        let next = expected_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id.clone(),
            revision: next,
            state: ProfileRevisionState::Deleted,
        })?;
        if self.active_profile_id_for(&profile.target)?.as_ref() == Some(id) {
            self.write_active_selection(&profile.target, None)?;
        }
        Ok(next)
    }

    pub fn select(&self, id: &ProfileId) -> Result<(), ProfileStoreError> {
        let (profile, _) = self.get(id)?;
        self.write_active_selection(&profile.target, Some(id.clone()))
    }

    pub fn active_profile(&self) -> Result<Option<(Profile, u64)>, ProfileStoreError> {
        self.active_profile_for(&ProfileTarget::Unassigned)
    }

    pub fn active_profile_for(
        &self,
        target: &ProfileTarget,
    ) -> Result<Option<(Profile, u64)>, ProfileStoreError> {
        match self.active_profile_id_for(target)? {
            Some(id) => match self.get(&id) {
                Ok((profile, revision)) if &profile.target == target => {
                    Ok(Some((profile, revision)))
                }
                Ok(_) | Err(ProfileStoreError::NotFound(_)) => {
                    self.write_active_selection(target, None)?;
                    Ok(None)
                }
                Err(error) => Err(error),
            },
            None => Ok(None),
        }
    }

    pub fn export(&self, id: &ProfileId) -> Result<Vec<u8>, ProfileStoreError> {
        let (mut profile, _) = self.get(id)?;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        let bytes = serde_json::to_vec_pretty(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile,
        })?;
        ensure_size(bytes.len() as u64)?;
        Ok(bytes)
    }

    /// Synchronize one profile with an explicitly selected local folder.
    /// This operation never modifies game files and refuses divergent edits.
    pub fn sync_to_folder(
        &self,
        id: &ProfileId,
        selected_folder: impl AsRef<Path>,
    ) -> Result<FolderSyncOutcome, ProfileStoreError> {
        self.get(id)?;
        let (folder, folder_key, shared_path, state_path, lock_path) =
            self.folder_sync_paths(id, selected_folder.as_ref())?;
        let lock = acquire_sync_lock(lock_path)?;
        let (local_profile, local_revision) = self.get(id)?;
        let local_profile_hash = profile_digest(&local_profile)?;
        let shared = read_shared_archive(&folder, &shared_path, id)?;
        if let Some(shared) = &shared
            && shared.archive.profile.target != local_profile.target
        {
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        }
        let state = read_sync_state(&state_path, id, &folder_key)?;

        let Some(shared) = shared else {
            if let Some(state) = state {
                let pending = pending_shared_branches(
                    &folder,
                    id,
                    state.shared_revision,
                    &state.shared_profile_sha256,
                )?;
                let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
                let shared_copy =
                    write_conflict_copy(&folder, id, "shared", &state.shared_profile)?;
                for branch in pending.branches {
                    write_conflict_copy(&folder, id, "shared", &branch.profile)?;
                }
                return Ok(FolderSyncOutcome::Conflict {
                    shared_revision: Some(state.shared_revision),
                    local_copy,
                    shared_copy: Some(shared_copy),
                });
            }
            let pending = pending_shared_branches(&folder, id, 0, &local_profile_hash)?;
            if !pending.branches.is_empty() {
                let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
                let mut shared_copy = None;
                for branch in pending.branches {
                    let copy = write_conflict_copy(&folder, id, "shared", &branch.profile)?;
                    if shared_copy.is_none() {
                        shared_copy = Some(copy);
                    }
                }
                return Ok(FolderSyncOutcome::Conflict {
                    shared_revision: None,
                    local_copy,
                    shared_copy,
                });
            }
            let next_shared_revision =
                pending.highest_revision.checked_add(1).ok_or_else(|| {
                    ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                })?;
            let archive = new_sync_archive(next_shared_revision, local_profile)?;
            let archive_bytes = serialize_sync_archive(&archive)?;
            install_shared_archive(&folder, &shared_path, None, &archive_bytes)?;
            let shared_hash = bytes_digest(&archive_bytes);
            let state =
                new_folder_sync_state(id, folder_key, local_profile_hash, shared_hash, &archive)?;
            write_sync_state(&state_path, &state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Published {
                shared_revision: next_shared_revision,
            });
        };

        let shared_hash = bytes_digest(&shared.bytes);
        let shared_profile_hash = profile_digest(&shared.archive.profile)?;
        let pending = pending_shared_branches(
            &folder,
            id,
            shared.archive.shared_revision,
            &shared.archive.profile_sha256,
        )?;
        if !pending.branches.is_empty() {
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            for branch in pending.branches {
                write_conflict_copy(&folder, id, "shared", &branch.profile)?;
            }
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        }
        let Some(state) = state else {
            if local_profile_hash == shared_profile_hash {
                let state = new_folder_sync_state(
                    id,
                    folder_key,
                    local_profile_hash,
                    shared_hash,
                    &shared.archive,
                )?;
                write_sync_state(&state_path, &state)?;
                drop(lock);
                return Ok(FolderSyncOutcome::Unchanged {
                    shared_revision: shared.archive.shared_revision,
                });
            }
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        };

        let local_unchanged = local_profile_hash == state.local_profile_sha256;
        let shared_unchanged = shared_hash == state.shared_file_sha256;
        if local_profile_hash == shared_profile_hash {
            let state = new_folder_sync_state(
                id,
                folder_key,
                local_profile_hash,
                shared_hash,
                &shared.archive,
            )?;
            write_sync_state(&state_path, &state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Unchanged {
                shared_revision: shared.archive.shared_revision,
            });
        }

        if !shared_unchanged && shared.archive.shared_revision <= state.shared_revision {
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        }

        if local_unchanged && !shared_unchanged {
            let next_state = new_folder_sync_state(
                id,
                folder_key,
                shared_profile_hash,
                shared_hash,
                &shared.archive,
            )?;
            let revision = self.save(shared.archive.profile, local_revision)?;
            write_sync_state(&state_path, &next_state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Pulled {
                shared_revision: shared.archive.shared_revision,
                local_revision: revision,
            });
        }

        if !local_unchanged && shared_unchanged {
            let next_shared_revision = shared
                .archive
                .shared_revision
                .max(pending.highest_revision)
                .checked_add(1)
                .ok_or_else(|| {
                    ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                })?;
            let archive = new_sync_archive(next_shared_revision, local_profile)?;
            let archive_bytes = serialize_sync_archive(&archive)?;
            install_shared_archive(&folder, &shared_path, Some(&shared_hash), &archive_bytes)?;
            let next_shared_hash = bytes_digest(&archive_bytes);
            let next_state = new_folder_sync_state(
                id,
                folder_key,
                local_profile_hash,
                next_shared_hash,
                &archive,
            )?;
            write_sync_state(&state_path, &next_state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Published {
                shared_revision: next_shared_revision,
            });
        }

        let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
        let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
        drop(lock);
        Ok(FolderSyncOutcome::Conflict {
            shared_revision: Some(shared.archive.shared_revision),
            local_copy,
            shared_copy: Some(shared_copy),
        })
    }

    /// Resolve a previously detected divergence only after the caller has
    /// explicitly selected which copy should become authoritative.
    pub fn resolve_folder_sync(
        &self,
        id: &ProfileId,
        selected_folder: impl AsRef<Path>,
        resolution: FolderSyncResolution,
    ) -> Result<FolderSyncOutcome, ProfileStoreError> {
        self.get(id)?;
        let (folder, folder_key, shared_path, state_path, lock_path) =
            self.folder_sync_paths(id, selected_folder.as_ref())?;
        let lock = acquire_sync_lock(lock_path)?;
        let (local_profile, local_revision) = self.get(id)?;
        let local_profile_hash = profile_digest(&local_profile)?;
        let shared = read_shared_archive(&folder, &shared_path, id)?;
        let Some(shared) = shared else {
            let state = read_sync_state(&state_path, id, &folder_key)?;
            let pending = if let Some(state) = state.as_ref() {
                pending_shared_branches(
                    &folder,
                    id,
                    state.shared_revision,
                    &state.shared_profile_sha256,
                )?
            } else {
                pending_shared_branches(&folder, id, 0, &local_profile_hash)?
            };
            write_conflict_copy(&folder, id, "local", &local_profile)?;
            if let Some(state) = state.as_ref() {
                write_conflict_copy(&folder, id, "shared", &state.shared_profile)?;
            }
            for branch in pending.branches {
                write_conflict_copy(&folder, id, "shared", &branch.profile)?;
            }
            match resolution {
                FolderSyncResolution::UseLocal => {
                    if state.is_none() && pending.highest_revision == 0 {
                        return Err(ProfileStoreError::InvalidResolution(
                            "there is no prior sync or saved branch to resolve; run profile sync first",
                        ));
                    }
                    let next_shared_revision =
                        pending.highest_revision.checked_add(1).ok_or_else(|| {
                            ProfileStoreError::CorruptStore(
                                "shared profile revision overflowed".into(),
                            )
                        })?;
                    let archive = new_sync_archive(next_shared_revision, local_profile)?;
                    let archive_bytes = serialize_sync_archive(&archive)?;
                    install_shared_archive(&folder, &shared_path, None, &archive_bytes)?;
                    let next_state = new_folder_sync_state(
                        id,
                        folder_key,
                        local_profile_hash,
                        bytes_digest(&archive_bytes),
                        &archive,
                    )?;
                    write_sync_state(&state_path, &next_state)?;
                    drop(lock);
                    return Ok(FolderSyncOutcome::Published {
                        shared_revision: next_shared_revision,
                    });
                }
                FolderSyncResolution::UseShared => {
                    return Err(ProfileStoreError::InvalidResolution(
                        "the shared profile is missing; choose the local copy or restore a saved profile archive",
                    ));
                }
            }
        };
        let shared_profile_hash = profile_digest(&shared.archive.profile)?;
        let pending = pending_shared_branches(
            &folder,
            id,
            shared.archive.shared_revision,
            &shared.archive.profile_sha256,
        )?;
        if local_profile_hash == shared_profile_hash && pending.branches.is_empty() {
            let next_state = new_folder_sync_state(
                id,
                folder_key,
                local_profile_hash,
                bytes_digest(&shared.bytes),
                &shared.archive,
            )?;
            write_sync_state(&state_path, &next_state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Unchanged {
                shared_revision: shared.archive.shared_revision,
            });
        }

        // Preserve both choices before applying the user's explicit resolution.
        write_conflict_copy(&folder, id, "local", &local_profile)?;
        write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
        let latest_branch_revision = pending.highest_revision;
        for branch in pending.branches {
            write_conflict_copy(&folder, id, "shared", &branch.profile)?;
        }
        match resolution {
            FolderSyncResolution::UseLocal => {
                let next_shared_revision = shared
                    .archive
                    .shared_revision
                    .max(latest_branch_revision)
                    .checked_add(1)
                    .ok_or_else(|| {
                        ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                    })?;
                let archive = new_sync_archive(next_shared_revision, local_profile)?;
                let archive_bytes = serialize_sync_archive(&archive)?;
                install_shared_archive(
                    &folder,
                    &shared_path,
                    Some(&bytes_digest(&shared.bytes)),
                    &archive_bytes,
                )?;
                let next_state = new_folder_sync_state(
                    id,
                    folder_key,
                    local_profile_hash,
                    bytes_digest(&archive_bytes),
                    &archive,
                )?;
                write_sync_state(&state_path, &next_state)?;
                drop(lock);
                Ok(FolderSyncOutcome::Published {
                    shared_revision: next_shared_revision,
                })
            }
            FolderSyncResolution::UseShared => {
                let mut shared_profile = shared.archive.profile.clone();
                // Installation IDs are local to each device. Sync profile
                // content while retaining the scope already reviewed locally.
                shared_profile.target = local_profile.target.clone();
                shared_profile.schema_version = PROFILE_SCHEMA_VERSION;
                shared_profile.validate()?;
                let mapped_profile_hash = profile_digest(&shared_profile)?;
                let next_shared_revision = shared
                    .archive
                    .shared_revision
                    .max(latest_branch_revision)
                    .checked_add(1)
                    .ok_or_else(|| {
                        ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                    })?;
                let archive = new_sync_archive(next_shared_revision, shared_profile.clone())?;
                let archive_bytes = serialize_sync_archive(&archive)?;
                install_shared_archive(
                    &folder,
                    &shared_path,
                    Some(&bytes_digest(&shared.bytes)),
                    &archive_bytes,
                )?;
                if local_profile_hash != shared_profile_hash {
                    self.save(shared_profile, local_revision)?;
                }
                let next_state = new_folder_sync_state(
                    id,
                    folder_key,
                    mapped_profile_hash,
                    bytes_digest(&archive_bytes),
                    &archive,
                )?;
                write_sync_state(&state_path, &next_state)?;
                drop(lock);
                Ok(FolderSyncOutcome::Published {
                    shared_revision: next_shared_revision,
                })
            }
        }
    }

    fn folder_sync_paths(
        &self,
        id: &ProfileId,
        selected_folder: &Path,
    ) -> Result<(PathBuf, String, PathBuf, PathBuf, PathBuf), ProfileStoreError> {
        let metadata = fs::symlink_metadata(selected_folder)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(ProfileStoreError::UnsafeSyncPath(
                selected_folder.to_path_buf(),
            ));
        }
        let folder = fs::canonicalize(selected_folder)?;
        let sync_directory = ensure_child_directory(&folder, "waypoint-sync")?;
        validate_managed_directory(&sync_directory)?;
        let folder_key = hex_digest(folder.to_string_lossy().as_bytes());
        let shared_path = sync_directory.join(format!("waypoint-profile-{}.json", id.as_str()));
        let state_path = self
            .sync_state_dir
            .join(format!("{}-{folder_key}.json", id.as_str()));
        validate_managed_directory(&self.sync_state_dir)?;
        let lock_path = sync_directory.join(format!(".waypoint-profile-{}.lock", id.as_str()));
        Ok((
            sync_directory,
            folder_key,
            shared_path,
            state_path,
            lock_path,
        ))
    }

    pub fn preview_import(&self, bytes: &[u8]) -> Result<ImportPreview, ProfileStoreError> {
        ensure_size(bytes.len() as u64)?;
        let archive: ProfileArchive = serde_json::from_slice(bytes)?;
        if !matches!(archive.format_version, 1 | ARCHIVE_FORMAT_VERSION) {
            return Err(ProfileStoreError::CorruptStore(
                "unsupported profile archive version".into(),
            ));
        }
        archive.profile.validate()?;
        let existing_revision = self
            .latest_revision(&archive.profile.id)?
            .filter(|latest| matches!(latest.state, ProfileRevisionState::Present(_)))
            .map(|latest| latest.revision);
        Ok(ImportPreview {
            source_target: archive.profile.target.clone(),
            profile: archive.profile,
            existing_revision,
        })
    }

    /// Preview an archive after the user-facing import flow has chosen a local
    /// destination scope. The original scope remains available for the review
    /// screen, while the committed profile receives only the explicit target.
    pub fn preview_import_for_target(
        &self,
        bytes: &[u8],
        target: ProfileTarget,
    ) -> Result<ImportPreview, ProfileStoreError> {
        target.validate()?;
        let mut preview = self.preview_import(bytes)?;
        preview.profile.target = target;
        preview.profile.schema_version = PROFILE_SCHEMA_VERSION;
        preview.profile.validate()?;
        Ok(preview)
    }

    pub fn commit_import(
        &self,
        preview: ImportPreview,
        resolution: ImportResolution,
    ) -> Result<(ProfileId, u64), ProfileStoreError> {
        let archive_id = preview.profile.id.clone();
        let now = self.latest_revision(&archive_id)?;
        let current_revision = now
            .as_ref()
            .filter(|latest| matches!(latest.state, ProfileRevisionState::Present(_)))
            .map(|latest| latest.revision);
        if current_revision != preview.existing_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: preview.existing_revision.unwrap_or(0),
                actual: current_revision.unwrap_or(0),
            });
        }

        match resolution {
            ImportResolution::UseArchiveId => {
                if preview.existing_revision.is_some() {
                    return Err(ProfileStoreError::InvalidResolution(
                        "the profile ID already exists; choose replace or keep both",
                    ));
                }
                self.create(preview.profile)?;
                Ok((archive_id, 1))
            }
            ImportResolution::KeepBoth(new_id) => {
                if new_id == archive_id || self.latest_revision(&new_id)?.is_some() {
                    return Err(ProfileStoreError::InvalidResolution(
                        "choose a new, unused profile ID",
                    ));
                }
                let mut profile = preview.profile;
                profile.id = new_id.clone();
                profile.validate()?;
                self.create(profile)?;
                Ok((new_id, 1))
            }
            ImportResolution::ReplaceExisting { expected_revision } => {
                if preview.existing_revision != Some(expected_revision) {
                    return Err(ProfileStoreError::InvalidResolution(
                        "replacement requires the revision shown in the import preview",
                    ));
                }
                let next = expected_revision.checked_add(1).ok_or_else(|| {
                    ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
                })?;
                let mut profile = preview.profile;
                profile.schema_version = PROFILE_SCHEMA_VERSION;
                profile.validate()?;
                self.write_revision(&ProfileRevision {
                    document_version: PROFILE_DOCUMENT_VERSION,
                    profile_id: archive_id.clone(),
                    revision: next,
                    state: ProfileRevisionState::Present(profile),
                })?;
                Ok((archive_id, next))
            }
        }
    }

    pub fn history(&self, id: &ProfileId) -> Result<Vec<ProfileHistoryEntry>, ProfileStoreError> {
        let directory = self.profile_directory(id)?;
        let mut revisions = Vec::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            let Some(revision) = revision_from_filename(&entry.file_name())? else {
                continue;
            };
            if revisions.len() >= MAX_REVISION_FILES {
                return Err(ProfileStoreError::CorruptStore(
                    "too many profile revisions".into(),
                ));
            }
            revisions.push(revision);
        }
        revisions.sort_unstable_by(|left, right| right.cmp(left));
        revisions.truncate(MAX_PROFILE_HISTORY_REVISIONS);
        revisions.reverse();
        let mut history = Vec::with_capacity(revisions.len());
        for revision in revisions {
            let record = self.read_revision_file(id, revision)?;
            history.push(ProfileHistoryEntry {
                revision,
                deleted: matches!(record.state, ProfileRevisionState::Deleted),
            });
        }
        Ok(history)
    }

    pub fn restore(
        &self,
        id: &ProfileId,
        source_revision: u64,
        expected_current_revision: u64,
    ) -> Result<u64, ProfileStoreError> {
        let current = self
            .latest_revision(id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        if current.revision != expected_current_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_current_revision,
                actual: current.revision,
            });
        }
        let previous = self.read_revision_file(id, source_revision)?;
        let ProfileRevisionState::Present(mut profile) = previous.state else {
            return Err(ProfileStoreError::InvalidResolution(
                "cannot restore a deleted revision",
            ));
        };
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        profile.validate()?;
        let next = expected_current_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id.clone(),
            revision: next,
            state: ProfileRevisionState::Present(profile),
        })?;
        Ok(next)
    }

    fn active_profile_id_for(
        &self,
        target: &ProfileTarget,
    ) -> Result<Option<ProfileId>, ProfileStoreError> {
        Ok(self
            .active_profile_ids()?
            .get(&target.selection_key())
            .cloned()
            .flatten())
    }

    fn active_profile_ids(&self) -> Result<BTreeMap<String, Option<ProfileId>>, ProfileStoreError> {
        let mut latest = BTreeMap::<String, ActiveSelection>::new();
        let mut count = 0;
        for entry in fs::read_dir(&self.active_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            let Some(sequence) = selection_sequence_from_filename(&entry.file_name())? else {
                continue;
            };
            count += 1;
            if count > MAX_REVISION_FILES {
                return Err(ProfileStoreError::CorruptStore(
                    "too many active-profile records".into(),
                ));
            }
            let record: ActiveSelection = read_json(&entry.path())?;
            if record.document_version != PROFILE_DOCUMENT_VERSION
                || record.sequence != sequence
                || (!record.scope_key.is_empty() && !is_valid_profile_scope_key(&record.scope_key))
            {
                return Err(ProfileStoreError::CorruptStore(
                    "invalid active-profile record".into(),
                ));
            }
            // Older records omitted the scope and represented one global
            // selection. Migrate that selection to Unassigned only.
            let scope_key = if record.scope_key.is_empty() {
                ProfileTarget::Unassigned.selection_key()
            } else {
                record.scope_key.clone()
            };
            if latest
                .get(&scope_key)
                .is_none_or(|current| current.sequence < sequence)
            {
                latest.insert(scope_key, record);
            }
        }
        Ok(latest
            .into_iter()
            .map(|(scope, selection)| (scope, selection.profile_id))
            .collect())
    }

    fn write_active_selection(
        &self,
        target: &ProfileTarget,
        profile_id: Option<ProfileId>,
    ) -> Result<(), ProfileStoreError> {
        target.validate()?;
        let sequence = self.next_selection_sequence()?;
        let record = ActiveSelection {
            document_version: PROFILE_DOCUMENT_VERSION,
            sequence,
            scope_key: target.selection_key(),
            profile_id,
        };
        write_immutable_json(
            &self.active_dir,
            &format!("selection-{sequence:020}.json"),
            &record,
        )
    }

    fn next_selection_sequence(&self) -> Result<u64, ProfileStoreError> {
        let mut maximum = 0;
        let mut count = 0;
        for entry in fs::read_dir(&self.active_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            if let Some(sequence) = selection_sequence_from_filename(&entry.file_name())? {
                count += 1;
                if count > MAX_REVISION_FILES {
                    return Err(ProfileStoreError::CorruptStore(
                        "too many active-profile records".into(),
                    ));
                }
                maximum = maximum.max(sequence);
            }
        }
        maximum.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("active-profile sequence counter overflowed".into())
        })
    }

    fn latest_revision(&self, id: &ProfileId) -> Result<Option<LatestRevision>, ProfileStoreError> {
        let directory = self.profile_directory(id)?;
        if !directory.exists() {
            return Ok(None);
        }
        let mut latest_revision = None;
        let mut count = 0;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            let Some(revision) = revision_from_filename(&entry.file_name())? else {
                continue;
            };
            count += 1;
            if count > MAX_REVISION_FILES {
                return Err(ProfileStoreError::CorruptStore(
                    "too many profile revisions".into(),
                ));
            }
            latest_revision =
                Some(latest_revision.map_or(revision, |current: u64| current.max(revision)));
        }
        latest_revision
            .map(|revision| {
                self.read_revision_file(id, revision)
                    .map(|record| LatestRevision {
                        revision,
                        state: record.state,
                    })
            })
            .transpose()
    }

    fn read_revision_file(
        &self,
        id: &ProfileId,
        revision: u64,
    ) -> Result<ProfileRevision, ProfileStoreError> {
        let path = self
            .profile_directory(id)?
            .join(revision_filename(revision));
        let record: ProfileRevision = read_json(&path)?;
        if record.document_version != PROFILE_DOCUMENT_VERSION
            || record.revision != revision
            || &record.profile_id != id
        {
            return Err(ProfileStoreError::CorruptStore(format!(
                "revision {revision} does not match its profile directory"
            )));
        }
        if let ProfileRevisionState::Present(profile) = &record.state {
            profile.validate()?;
            if &profile.id != id {
                return Err(ProfileStoreError::CorruptStore(format!(
                    "profile identity does not match revision {revision}"
                )));
            }
        }
        Ok(record)
    }

    fn profile_directory(&self, id: &ProfileId) -> Result<PathBuf, ProfileStoreError> {
        let path = self.profiles_dir.join(id.as_str());
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error.into()),
        };
        if metadata.file_type().is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(path));
        }
        if !metadata.is_dir() {
            return Err(ProfileStoreError::CorruptStore(
                "profile path is not a directory".into(),
            ));
        }
        let canonical = fs::canonicalize(&path)?;
        if !canonical.starts_with(&self.root) {
            return Err(ProfileStoreError::CorruptStore(
                "profile path escaped the profile store".into(),
            ));
        }
        Ok(canonical)
    }

    fn write_revision(&self, record: &ProfileRevision) -> Result<(), ProfileStoreError> {
        let directory = self.profile_directory(&record.profile_id)?;
        if !directory.exists() {
            match fs::create_dir(&directory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        let directory = self.profile_directory(&record.profile_id)?;
        let serialized_size = serde_json::to_vec(record)?.len() as u64;
        ensure_size(serialized_size)?;
        prune_profile_history(&directory, serialized_size)?;
        let filename = revision_filename(record.revision);
        write_immutable_json(&directory, &filename, record)
    }
}

fn prune_profile_history(
    directory: &Path,
    next_revision_bytes: u64,
) -> Result<(), ProfileStoreError> {
    let mut revisions = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = entry.file_type()?;
        if metadata.is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(entry.path()));
        }
        let Some(revision) = revision_from_filename(&entry.file_name())? else {
            continue;
        };
        revisions.push((revision, entry.metadata()?.len(), entry.path()));
        if revisions.len() > MAX_REVISION_FILES {
            return Err(ProfileStoreError::CorruptStore(
                "too many profile revisions".into(),
            ));
        }
    }
    revisions.sort_unstable_by_key(|revision| std::cmp::Reverse(revision.0));

    let mut retained_count = 0;
    let mut retained_bytes = 0_u64;
    let max_previous_count = MAX_PROFILE_HISTORY_REVISIONS.saturating_sub(1);
    let max_previous_bytes = MAX_PROFILE_HISTORY_BYTES.saturating_sub(next_revision_bytes);
    for (_, file_bytes, path) in revisions {
        let next_total = retained_bytes.checked_add(file_bytes);
        let keep = retained_count < max_previous_count
            && next_total.is_some_and(|total| total <= max_previous_bytes);
        if keep {
            retained_count += 1;
            retained_bytes = next_total.unwrap_or(retained_bytes);
        } else {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn ensure_child_directory(root: &Path, name: &str) -> Result<PathBuf, ProfileStoreError> {
    let path = root.join(name);
    match fs::create_dir(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path));
    }
    if !metadata.is_dir() {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} is not a directory",
            path.display()
        )));
    }
    let canonical = fs::canonicalize(&path)?;
    if !canonical.starts_with(root) {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} escaped the profile store",
            path.display()
        )));
    }
    Ok(canonical)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, ProfileStoreError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !metadata.is_file() {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    ensure_size(metadata.len())?;
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
    ensure_size(bytes.len() as u64)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn write_immutable_json<T: Serialize>(
    directory: &Path,
    filename: &str,
    value: &T,
) -> Result<(), ProfileStoreError> {
    let destination = directory.join(filename);
    if destination.exists() {
        return Err(ProfileStoreError::CorruptStore(format!(
            "immutable record already exists: {}",
            destination.display()
        )));
    }
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure_size(bytes.len() as u64)?;
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(".waypoint-{}-{sequence}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let write_result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    if let Err(error) = fs::hard_link(&temporary, &destination) {
        let _ = fs::remove_file(&temporary);
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(ProfileStoreError::CorruptStore(format!(
                "immutable record already exists: {}",
                destination.display()
            )));
        }
        return Err(error.into());
    }
    let _ = fs::remove_file(temporary);
    Ok(())
}

fn ensure_size(actual: u64) -> Result<(), ProfileStoreError> {
    if actual > MAX_PROFILE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual,
            limit: MAX_PROFILE_BYTES,
        });
    }
    Ok(())
}

fn revision_filename(revision: u64) -> String {
    format!("revision-{revision:020}.json")
}

fn revision_from_filename(name: &std::ffi::OsStr) -> Result<Option<u64>, ProfileStoreError> {
    let Some(name) = name.to_str() else {
        return Ok(None);
    };
    let Some(number) = name
        .strip_prefix("revision-")
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return Ok(None);
    };
    number
        .parse::<u64>()
        .map(Some)
        .map_err(|_| ProfileStoreError::CorruptStore("profile revision filename is invalid".into()))
}

fn selection_sequence_from_filename(
    name: &std::ffi::OsStr,
) -> Result<Option<u64>, ProfileStoreError> {
    let Some(name) = name.to_str() else {
        return Ok(None);
    };
    let Some(number) = name
        .strip_prefix("selection-")
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return Ok(None);
    };
    number
        .parse::<u64>()
        .map(Some)
        .map_err(|_| ProfileStoreError::CorruptStore("active selection filename is invalid".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };
    use waypoint_domain::{CatalogId, ModEntry, PackageSource, Version};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "waypoint-profile-tests-{}-{timestamp}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn profile(id: &str, name: &str) -> Profile {
        Profile::new(ProfileId::new(id).expect("valid ID"), name).expect("valid profile")
    }

    fn store(directory: &TestDirectory) -> FileProfileStore {
        FileProfileStore::open(&directory.0).expect("open profile store")
    }

    fn profile_store(path: &Path) -> FileProfileStore {
        FileProfileStore::open(path).expect("open profile store")
    }

    #[test]
    fn profile_revisions_are_persisted_and_stale_writes_conflict() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        assert_eq!(store.create(profile("main", "Main")).expect("create"), 1);
        let (mut loaded, revision) = store.get(&id).expect("read profile");
        loaded.name = "Updated".to_owned();
        assert_eq!(store.save(loaded.clone(), revision).expect("save"), 2);
        assert!(matches!(
            store.save(loaded, revision),
            Err(ProfileStoreError::RevisionConflict { .. })
        ));
        assert_eq!(store.get(&id).expect("read latest").0.name, "Updated");
        let reopened = FileProfileStore::open(&directory.0).expect("reopen store");
        assert_eq!(reopened.get(&id).expect("read after reopen").1, 2);
    }

    #[test]
    fn imports_preview_collisions_and_require_an_explicit_choice() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Original")).expect("create");
        let archive = serde_json::to_vec(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile: profile("main", "Imported"),
        })
        .expect("serialize archive");
        let preview = store.preview_import(&archive).expect("preview");
        assert_eq!(preview.existing_revision(), Some(1));
        assert!(matches!(
            store.commit_import(preview.clone(), ImportResolution::UseArchiveId),
            Err(ProfileStoreError::InvalidResolution(_))
        ));
        let (imported_id, revision) = store
            .commit_import(
                preview,
                ImportResolution::ReplaceExisting {
                    expected_revision: 1,
                },
            )
            .expect("explicit replace");
        assert_eq!(imported_id, id);
        assert_eq!(revision, 2);
        assert_eq!(store.get(&id).expect("read").0.name, "Imported");
    }

    #[test]
    fn archive_import_preserves_source_scope_and_commits_the_reviewed_local_target() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let mut imported = profile("shared", "Shared profile");
        imported.target = ProfileTarget::Installation {
            installation_id: "install-111111111111111111111111".to_owned(),
        };
        let archive = serde_json::to_vec(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile: imported,
        })
        .expect("serialize scoped archive");
        let local_target = ProfileTarget::Installation {
            installation_id: "install-222222222222222222222222".to_owned(),
        };

        let preview = store
            .preview_import_for_target(&archive, local_target.clone())
            .expect("review archive for local target");
        assert_eq!(
            preview.source_target(),
            &ProfileTarget::Installation {
                installation_id: "install-111111111111111111111111".to_owned(),
            }
        );
        assert_eq!(preview.profile().target, local_target);
        let (id, revision) = store
            .commit_import(preview, ImportResolution::UseArchiveId)
            .expect("commit reviewed archive");
        assert_eq!(revision, 1);
        assert_eq!(
            store.get(&id).expect("read imported profile").0.target,
            local_target
        );
    }

    #[test]
    fn keep_both_creates_a_separate_profile_and_leaves_source_unchanged() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        store.create(profile("main", "Original")).expect("create");
        let archive = store
            .export(&ProfileId::new("main").expect("valid ID"))
            .expect("export");
        let preview = store.preview_import(&archive).expect("preview");
        let copy = ProfileId::new("main-copy").expect("valid ID");
        store
            .commit_import(preview, ImportResolution::KeepBoth(copy.clone()))
            .expect("keep both");
        assert_eq!(store.get(&copy).expect("copy exists").0.name, "Original");
        assert_eq!(store.list().expect("list").len(), 2);
    }

    #[test]
    fn folder_sync_publishes_pulls_and_preserves_divergent_conflict_copies() {
        let directory = TestDirectory::new();
        let shared = directory.0.join("shared");
        let first = profile_store(&directory.0.join("device-one"));
        let second = profile_store(&directory.0.join("device-two"));
        fs::create_dir(&shared).expect("create shared folder");
        let id = ProfileId::new("main").expect("valid ID");
        first
            .create(profile("main", "Initial"))
            .expect("create first profile");
        second
            .create(profile("main", "Initial"))
            .expect("create second profile");

        assert_eq!(
            first
                .sync_to_folder(&id, &shared)
                .expect("publish initial profile"),
            FolderSyncOutcome::Published { shared_revision: 1 }
        );
        assert_eq!(
            second
                .sync_to_folder(&id, &shared)
                .expect("establish second baseline"),
            FolderSyncOutcome::Unchanged { shared_revision: 1 }
        );

        first
            .rename(&id, "First update", 1)
            .expect("edit first profile");
        assert_eq!(
            first
                .sync_to_folder(&id, &shared)
                .expect("publish first update"),
            FolderSyncOutcome::Published { shared_revision: 2 }
        );
        assert_eq!(
            second
                .sync_to_folder(&id, &shared)
                .expect("pull first update"),
            FolderSyncOutcome::Pulled {
                shared_revision: 2,
                local_revision: 2
            }
        );
        assert_eq!(
            second.get(&id).expect("read second profile").0.name,
            "First update"
        );

        first
            .rename(&id, "First branch", 2)
            .expect("edit first branch");
        second
            .rename(&id, "Second branch", 2)
            .expect("edit second branch");
        first
            .sync_to_folder(&id, &shared)
            .expect("publish first branch");
        let competing_archive = new_sync_archive(3, profile("main", "Second branch"))
            .expect("prepare concurrent branch snapshot");
        write_shared_revision_snapshot(&shared.join("waypoint-sync"), &competing_archive)
            .expect("retain concurrent candidate");
        let outcome = second
            .sync_to_folder(&id, &shared)
            .expect("detect divergent edits");
        let FolderSyncOutcome::Conflict {
            shared_revision: Some(3),
            local_copy,
            shared_copy: Some(shared_copy),
        } = outcome
        else {
            panic!("expected conflict with both recovery copies");
        };
        assert!(local_copy.is_file());
        assert!(shared_copy.is_file());
        let shared_conflicts = fs::read_dir(shared.join("waypoint-sync"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("waypoint-profile-main.conflict-shared-")
            })
            .count();
        assert_eq!(shared_conflicts, 2);
        assert_eq!(
            second.get(&id).expect("local copy remains").0.name,
            "Second branch"
        );

        assert_eq!(
            second
                .resolve_folder_sync(&id, &shared, FolderSyncResolution::UseLocal)
                .expect("explicitly choose local branch"),
            FolderSyncOutcome::Published { shared_revision: 4 }
        );
        assert_eq!(
            second
                .sync_to_folder(&id, &shared)
                .expect("verify resolved baseline"),
            FolderSyncOutcome::Unchanged { shared_revision: 4 }
        );
        let archive_bytes = fs::read(shared.join("waypoint-sync/waypoint-profile-main.json"))
            .expect("read shared archive");
        let archive: FolderSyncArchive = serde_json::from_slice(&archive_bytes).unwrap();
        assert_eq!(archive.profile.name, "Second branch");
    }

    #[test]
    fn folder_sync_never_replaces_the_devices_installation_scope() {
        let directory = TestDirectory::new();
        let shared = directory.0.join("shared-scoped");
        let first = profile_store(&directory.0.join("scope-device-one"));
        let second = profile_store(&directory.0.join("scope-device-two"));
        fs::create_dir(&shared).expect("create shared folder");
        let id = ProfileId::new("shared-profile").expect("valid ID");
        let first_target = ProfileTarget::Installation {
            installation_id: "install-111111111111111111111111".to_owned(),
        };
        let second_target = ProfileTarget::Installation {
            installation_id: "install-222222222222222222222222".to_owned(),
        };
        let mut first_profile = profile("shared-profile", "Initial");
        first_profile.target = first_target;
        let mut second_profile = profile("shared-profile", "Initial");
        second_profile.target = second_target.clone();
        first.create(first_profile).expect("create first profile");
        second
            .create(second_profile)
            .expect("create second profile");
        first
            .sync_to_folder(&id, &shared)
            .expect("publish source profile");

        assert!(matches!(
            second
                .sync_to_folder(&id, &shared)
                .expect("report scope conflict"),
            FolderSyncOutcome::Conflict { .. }
        ));
        assert_eq!(
            second.get(&id).expect("scope remains local").0.target,
            second_target
        );
        second
            .resolve_folder_sync(&id, &shared, FolderSyncResolution::UseShared)
            .expect("adopt shared content within local scope");
        assert_eq!(
            second.get(&id).expect("scope remains local").0.target,
            second_target
        );
        assert_eq!(
            second
                .sync_to_folder(&id, &shared)
                .expect("verify synchronized scope"),
            FolderSyncOutcome::Unchanged { shared_revision: 2 }
        );
    }

    #[test]
    fn folder_sync_rejects_symlinked_selected_directories_and_corrupt_shared_files() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store
            .create(profile("main", "Main"))
            .expect("create profile");
        let selected = directory.0.join("selected");
        fs::create_dir(&selected).expect("create selected folder");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let alias = directory.0.join("selected-alias");
            symlink(&selected, &alias).expect("create selected folder symlink");
            assert!(matches!(
                store.sync_to_folder(&id, alias),
                Err(ProfileStoreError::UnsafeSyncPath(_))
            ));
        }

        store
            .sync_to_folder(&id, &selected)
            .expect("publish profile");
        let remote = selected.join("waypoint-sync/waypoint-profile-main.json");
        fs::write(&remote, b"not a profile archive").expect("corrupt shared archive");
        assert!(matches!(
            store.sync_to_folder(&id, &selected),
            Err(ProfileStoreError::Json(_))
        ));
        assert_eq!(fs::read(remote).unwrap(), b"not a profile archive");
    }

    #[test]
    fn folder_sync_remote_deletion_keeps_the_last_shared_copy_and_requires_choice() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        let selected = directory.0.join("selected");
        fs::create_dir(&selected).expect("create selected folder");
        store
            .create(profile("main", "Shared base"))
            .expect("create profile");
        store
            .sync_to_folder(&id, &selected)
            .expect("publish profile");
        store.rename(&id, "Local edit", 1).expect("edit profile");
        let shared = selected.join("waypoint-sync/waypoint-profile-main.json");
        fs::remove_file(&shared).expect("simulate removed shared file");
        let abandoned = new_sync_archive(2, profile("main", "Abandoned branch"))
            .expect("prepare orphan revision");
        write_shared_revision_snapshot(&selected.join("waypoint-sync"), &abandoned)
            .expect("retain orphan revision");

        let outcome = store
            .sync_to_folder(&id, &selected)
            .expect("report deletion conflict");
        let FolderSyncOutcome::Conflict {
            shared_revision: Some(1),
            shared_copy: Some(shared_copy),
            ..
        } = outcome
        else {
            panic!("expected a deletion conflict with the retained shared copy");
        };
        let shared_archive: ProfileArchive =
            serde_json::from_slice(&fs::read(shared_copy).unwrap()).unwrap();
        assert_eq!(shared_archive.profile.name, "Shared base");

        assert!(matches!(
            store.resolve_folder_sync(&id, &selected, FolderSyncResolution::UseShared),
            Err(ProfileStoreError::InvalidResolution(_))
        ));
        assert_eq!(
            store
                .resolve_folder_sync(&id, &selected, FolderSyncResolution::UseLocal)
                .expect("explicitly republish local edit"),
            FolderSyncOutcome::Published { shared_revision: 3 }
        );
    }

    #[test]
    fn initial_folder_sync_inspects_saved_branches_before_publishing() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        let selected = directory.0.join("selected");
        fs::create_dir(&selected).expect("create selected folder");
        let sync_directory = selected.join("waypoint-sync");
        fs::create_dir(&sync_directory).expect("create sync storage");
        store
            .create(profile("main", "Local choice"))
            .expect("create profile");
        let abandoned =
            new_sync_archive(1, profile("main", "Saved branch")).expect("prepare candidate");
        write_shared_revision_snapshot(&sync_directory, &abandoned)
            .expect("retain candidate before first sync");

        assert!(matches!(
            store
                .sync_to_folder(&id, &selected)
                .expect("detect saved branch"),
            FolderSyncOutcome::Conflict {
                shared_revision: None,
                ..
            }
        ));
        assert_eq!(
            store
                .resolve_folder_sync(&id, &selected, FolderSyncResolution::UseLocal)
                .expect("publish chosen local branch above candidate"),
            FolderSyncOutcome::Published { shared_revision: 2 }
        );
    }

    #[test]
    fn folder_sync_detects_and_supersedes_an_uncommitted_future_revision() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        let selected = directory.0.join("selected");
        fs::create_dir(&selected).expect("create selected folder");
        store
            .create(profile("main", "Base"))
            .expect("create profile");
        store.sync_to_folder(&id, &selected).expect("publish base");
        store
            .rename(&id, "Local choice", 1)
            .expect("edit local profile");

        let abandoned = new_sync_archive(2, profile("main", "Abandoned branch"))
            .expect("prepare interrupted candidate");
        write_shared_revision_snapshot(&selected.join("waypoint-sync"), &abandoned)
            .expect("retain interrupted candidate");

        let outcome = store
            .sync_to_folder(&id, &selected)
            .expect("detect pending candidate");
        assert!(matches!(
            outcome,
            FolderSyncOutcome::Conflict {
                shared_revision: Some(1),
                ..
            }
        ));
        assert_eq!(
            store
                .resolve_folder_sync(&id, &selected, FolderSyncResolution::UseLocal)
                .expect("choose local branch and advance past candidate"),
            FolderSyncOutcome::Published { shared_revision: 3 }
        );
        assert_eq!(
            store
                .sync_to_folder(&id, &selected)
                .expect("confirm resolved head"),
            FolderSyncOutcome::Unchanged { shared_revision: 3 }
        );
        let remote = selected.join("waypoint-sync/waypoint-profile-main.json");
        let archive: FolderSyncArchive =
            serde_json::from_slice(&fs::read(remote).unwrap()).unwrap();
        assert_eq!(archive.profile.name, "Local choice");
    }

    #[test]
    fn restore_appends_a_new_revision_without_erasing_history() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Before")).expect("create");
        store.rename(&id, "After", 1).expect("rename");
        assert_eq!(store.restore(&id, 1, 2).expect("restore"), 3);
        assert_eq!(store.get(&id).expect("read").0.name, "Before");
        assert_eq!(store.history(&id).expect("history").len(), 3);
    }

    #[test]
    fn profile_history_keeps_a_bounded_recent_window() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Revision 1")).expect("create");
        for revision in 1..=MAX_PROFILE_HISTORY_REVISIONS + 4 {
            store
                .rename(&id, format!("Revision {}", revision + 1), revision as u64)
                .expect("save next revision");
        }
        let history = store.history(&id).expect("read recent history");
        assert_eq!(history.len(), MAX_PROFILE_HISTORY_REVISIONS);
        assert!(history[0].revision > 1);
        assert_eq!(
            store.get(&id).expect("read latest").1,
            (MAX_PROFILE_HISTORY_REVISIONS + 5) as u64
        );
    }

    #[test]
    fn deleting_a_profile_does_not_touch_sibling_game_data() {
        let directory = TestDirectory::new();
        let outside = directory.0.join("game-save.dat");
        fs::write(&outside, b"player save").expect("write sentinel");
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Main")).expect("create");
        store.delete(&id, 1).expect("delete profile");
        assert_eq!(fs::read(outside).expect("save remains"), b"player save");
        assert!(store.get(&id).is_err());
    }

    #[test]
    fn selecting_and_deleting_the_active_profile_clears_selection() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Main")).expect("create");
        store.select(&id).expect("select");
        assert!(store.active_profile().expect("active query").is_some());
        store.delete(&id, 1).expect("delete");
        assert!(store.active_profile().expect("active query").is_none());
    }

    #[test]
    fn active_profiles_are_isolated_by_target_and_legacy_selection_stays_unassigned() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let first_target = ProfileTarget::Installation {
            installation_id: format!("install-{}", "a".repeat(24)),
        };
        let second_target = ProfileTarget::Installation {
            installation_id: format!("install-{}", "b".repeat(24)),
        };
        let first_id = ProfileId::new("first-game").expect("valid ID");
        let second_id = ProfileId::new("second-game").expect("valid ID");
        let mut first = profile("first-game", "First game");
        first.target = first_target.clone();
        let mut second = profile("second-game", "Second game");
        second.target = second_target.clone();
        store.create(first).expect("create first target profile");
        store.create(second).expect("create second target profile");

        store.select(&first_id).expect("select first target");
        store.select(&second_id).expect("select second target");
        assert_eq!(
            store
                .active_profile_for(&first_target)
                .expect("query first target")
                .expect("first profile remains active")
                .0
                .id,
            first_id
        );
        assert_eq!(
            store
                .active_profile_for(&second_target)
                .expect("query second target")
                .expect("second profile active")
                .0
                .id,
            second_id
        );
        assert_eq!(
            store
                .list()
                .expect("list profiles")
                .into_iter()
                .filter(|summary| summary.is_active)
                .count(),
            2
        );

        let unassigned_id = ProfileId::new("legacy-profile").expect("valid ID");
        store
            .create(profile("legacy-profile", "Legacy profile"))
            .expect("create legacy profile");
        fs::write(
            store.active_dir.join("selection-00000000000000000003.json"),
            format!("{{\"document_version\":1,\"sequence\":3,\"profile_id\":\"{unassigned_id}\"}}"),
        )
        .expect("write pre-scope selection record");
        assert_eq!(
            store
                .active_profile_for(&ProfileTarget::Unassigned)
                .expect("legacy selection query")
                .expect("legacy selection migrates to unassigned")
                .0
                .id,
            unassigned_id
        );
        assert!(
            store
                .active_profile_for(&first_target)
                .expect("first target remains independent")
                .is_some()
        );
    }

    #[test]
    fn profile_mod_state_serializes_dependency_and_update_preferences() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let mut profile = profile("main", "Main");
        let package = waypoint_domain::PackageId::new("sample-mod").expect("valid package ID");
        profile
            .upsert_mod(
                package,
                ModEntry {
                    version: Version::new("1.0.0").expect("version"),
                    enabled: true,
                    source: PackageSource::Catalog {
                        catalog_id: CatalogId::new("official").expect("catalog"),
                    },
                    dependencies: Vec::new(),
                    pinned_version: Some(Version::new("1.0.0").expect("version")),
                    ignored_version: None,
                },
            )
            .expect("upsert enabled package");
        profile.validate().expect("valid profile");
        store.create(profile).expect("create");
        assert_eq!(store.list().expect("list")[0].enabled_package_count, 1);
    }
}
