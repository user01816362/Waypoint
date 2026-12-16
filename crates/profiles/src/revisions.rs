use super::*;

impl FileProfileStore {
    pub(super) fn latest_revision(
        &self,
        id: &ProfileId,
    ) -> Result<Option<LatestRevision>, ProfileStoreError> {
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

    pub(super) fn read_revision_file(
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

    pub(super) fn profile_directory(&self, id: &ProfileId) -> Result<PathBuf, ProfileStoreError> {
        let path = self.profiles_dir.join(id.as_str());
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error.into()),
        };
        if metadata.file_type().is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(path));
        }
        if !fs_atomic::is_non_symlink_directory(&metadata) {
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

    pub(super) fn write_revision(&self, record: &ProfileRevision) -> Result<(), ProfileStoreError> {
        let directory = self.profile_directory(&record.profile_id)?;
        if !directory.exists() {
            match fs::create_dir(&directory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        let directory = self.profile_directory(&record.profile_id)?;
        let bytes = serde_json::to_vec_pretty(record)?;
        ensure_size(bytes.len() as u64)?;
        let filename = revision_filename(record.revision);
        write_immutable_bytes_strict(&directory, &filename, &bytes)?;
        let _ = prune_profile_history(&directory, record.revision);
        Ok(())
    }
}

fn prune_profile_history(
    directory: &Path,
    committed_revision: u64,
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
    let mut pruned = false;
    for (revision, file_bytes, path) in revisions {
        let next_total = retained_bytes.checked_add(file_bytes);
        let keep = revision == committed_revision
            || (retained_count < MAX_PROFILE_HISTORY_REVISIONS
                && next_total.is_some_and(|total| total <= MAX_PROFILE_HISTORY_BYTES));
        if keep {
            retained_count += 1;
            retained_bytes = next_total.unwrap_or(retained_bytes);
        } else {
            fs::remove_file(path)?;
            pruned = true;
        }
    }
    if pruned {
        fs_atomic::sync_directory(directory);
    }
    Ok(())
}

pub(super) fn ensure_child_directory(
    root: &Path,
    name: &str,
) -> Result<PathBuf, ProfileStoreError> {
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
    if !fs_atomic::is_non_symlink_directory(&metadata) {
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

pub(super) fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, ProfileStoreError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !fs_atomic::is_non_symlink_regular_file(&metadata) {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    ensure_size(metadata.len())?;
    let file = fs_atomic::open_regular_file_nofollow(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
    ensure_size(bytes.len() as u64)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn write_immutable_json<T: Serialize>(
    directory: &Path,
    filename: &str,
    value: &T,
) -> Result<(), ProfileStoreError> {
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure_size(bytes.len() as u64)?;
    write_immutable_bytes_strict(directory, filename, &bytes)
}

pub(super) fn write_immutable_bytes_strict(
    directory: &Path,
    filename: &str,
    bytes: &[u8],
) -> Result<(), ProfileStoreError> {
    let destination = directory.join(filename);
    if let Err(error) = fs_atomic::write_new_immutable(&destination, bytes) {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(ProfileStoreError::CorruptStore(format!(
                "immutable record already exists: {}",
                destination.display()
            )));
        }
        return Err(error.into());
    }
    Ok(())
}

pub(super) fn ensure_size(actual: u64) -> Result<(), ProfileStoreError> {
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

pub(super) fn revision_from_filename(
    name: &std::ffi::OsStr,
) -> Result<Option<u64>, ProfileStoreError> {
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

pub(super) fn selection_sequence_from_filename(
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
