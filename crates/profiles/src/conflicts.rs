use super::*;

pub(super) fn new_sync_archive(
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

pub(super) fn serialize_sync_archive(
    archive: &FolderSyncArchive,
) -> Result<Vec<u8>, ProfileStoreError> {
    let bytes = serde_json::to_vec_pretty(archive)?;
    ensure_size(bytes.len() as u64)?;
    Ok(bytes)
}

pub(super) fn write_conflict_copy(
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

pub(super) fn write_shared_revision_snapshot(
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

pub(super) fn pending_shared_branches(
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
        if hash != baseline_profile_sha256 && !hashes.contains(&hash) {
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
    Ok(PendingSharedSnapshots {
        branches,
        highest_revision,
    })
}
