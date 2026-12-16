use super::*;

pub(super) fn validate_managed_directory(path: &Path) -> Result<(), ProfileStoreError> {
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

const STALE_SYNC_LOCK_SECONDS: u64 = 5 * 60;
const MAX_SYNC_LOCK_BYTES: u64 = 128;

pub(super) fn acquire_sync_lock(path: PathBuf) -> Result<SharedFolderLock, ProfileStoreError> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if !reclaim_stale_sync_lock(&path)? {
                return Err(ProfileStoreError::SyncBusy(path));
            }
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(retry_error) if retry_error.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(ProfileStoreError::SyncBusy(path));
                }
                Err(retry_error) => return Err(retry_error.into()),
            }
        }
        Err(error) => return Err(error.into()),
    };
    let parent = path.parent().map(Path::to_path_buf);
    let lock = SharedFolderLock(path);
    let now_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let payload = format!("{}:{now_seconds}\n", std::process::id());
    if let Err(error) = file
        .write_all(payload.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(lock);
        return Err(error.into());
    }
    if let Some(parent) = parent {
        fs_atomic::sync_directory(&parent);
    }
    Ok(lock)
}

fn reclaim_stale_sync_lock(path: &Path) -> Result<bool, ProfileStoreError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !fs_atomic::is_non_symlink_regular_file(&metadata) {
        return Err(ProfileStoreError::UnsafeSyncPath(path.to_path_buf()));
    }
    let now_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let embedded_timestamp = fs_atomic::open_regular_file_nofollow(path)
        .ok()
        .and_then(|file| {
            let mut bytes = Vec::new();
            let mut limited = file.take(MAX_SYNC_LOCK_BYTES);
            limited.read_to_end(&mut bytes).ok()?;
            let text = std::str::from_utf8(&bytes).ok()?;
            let (_, ts_part) = text.trim().split_once(':')?;
            ts_part.parse::<u64>().ok()
        });
    let is_stale = match embedded_timestamp {
        Some(timestamp) => now_seconds.saturating_sub(timestamp) > STALE_SYNC_LOCK_SECONDS,
        None => metadata
            .modified()
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age.as_secs() > STALE_SYNC_LOCK_SECONDS),
    };
    if !is_stale {
        return Ok(false);
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn read_shared_archive(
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
    if !fs_atomic::is_non_symlink_regular_file(&metadata) {
        return Err(ProfileStoreError::UnsafeSyncPath(path.to_path_buf()));
    }
    ensure_size(metadata.len())?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs_atomic::open_regular_file_nofollow(path)?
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

pub(super) fn read_sync_state(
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
    if !fs_atomic::is_non_symlink_regular_file(&metadata) {
        return Err(ProfileStoreError::UnsafeSyncPath(path.to_path_buf()));
    }
    if metadata.len() > MAX_SYNC_STATE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual: metadata.len(),
            limit: MAX_SYNC_STATE_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs_atomic::open_regular_file_nofollow(path)?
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

pub(super) fn write_sync_state(
    path: &Path,
    state: &FolderSyncState,
) -> Result<(), ProfileStoreError> {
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

pub(super) fn new_folder_sync_state(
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

pub(super) fn install_shared_archive(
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
