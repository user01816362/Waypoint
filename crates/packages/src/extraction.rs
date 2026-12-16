use super::*;

pub(super) fn extract_archive(
    archive_path: &Path,
    payload_directory: &Path,
    entries: &[ArchiveEntryPreview],
) -> Result<(Vec<OwnedFile>, Vec<String>), PackageError> {
    let mut archive = ZipArchive::new(fs_atomic::open_regular_file_nofollow(archive_path)?)?;
    let mut owned_files = Vec::with_capacity(entries.len());
    let mut owned_directories = BTreeSet::new();
    for (index, expected) in entries.iter().enumerate() {
        let mut entry = archive.by_index(index)?;
        let relative_path = entry
            .enclosed_name()
            .ok_or(PackageError::InvalidArchive("entry path is not enclosed"))?;
        let normalized = validate_archive_path(entry.name()?.as_ref(), entry.is_dir())?;
        if normalized != expected.relative_path
            || entry.size() != expected.uncompressed_bytes
            || entry.is_dir() != expected.is_directory
        {
            return Err(PackageError::IntegrityMismatch);
        }
        let output_path = payload_directory.join(relative_path);
        if expected.is_directory {
            create_directory_tree(payload_directory, &output_path)?;
            add_owned_directories(&expected.relative_path, true, &mut owned_directories);
            continue;
        }
        if let Some(parent) = output_path.parent() {
            create_directory_tree(payload_directory, parent)?;
        }
        add_owned_directories(&expected.relative_path, false, &mut owned_directories);
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0_u8; IO_BUFFER_BYTES];
        let mut written = 0_u64;
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            written = written
                .checked_add(read as u64)
                .ok_or(PackageError::UncompressedLimitExceeded)?;
            if written > expected.uncompressed_bytes || written > MAX_FILE_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
            hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
        }
        if written != expected.uncompressed_bytes {
            return Err(PackageError::IntegrityMismatch);
        }
        output.sync_all()?;
        owned_files.push(OwnedFile {
            relative_path: expected.relative_path.clone(),
            size_bytes: written,
            sha256: to_hex(&hasher.finalize()),
        });
    }
    Ok((owned_files, owned_directories.into_iter().collect()))
}

fn add_owned_directories(path: &str, include_leaf: bool, directories: &mut BTreeSet<String>) {
    let components: Vec<_> = path.split('/').collect();
    let directory_count = if include_leaf {
        components.len()
    } else {
        components.len().saturating_sub(1)
    };
    for count in 1..=directory_count {
        directories.insert(components[..count].join("/"));
    }
}

pub(super) fn create_directory_tree(root: &Path, destination: &Path) -> Result<(), PackageError> {
    let relative = destination
        .strip_prefix(root)
        .map_err(|_| PackageError::InvalidStorePath)?;
    let mut current = root.to_path_buf();
    ensure_real_directory(&current)?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(PackageError::InvalidStorePath);
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => {}
            Ok(_) => return Err(PackageError::InvalidStorePath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&current)?,
            Err(error) => return Err(PackageError::Io(error)),
        }
    }
    Ok(())
}

pub(super) fn safe_child(root: &Path, relative_path: &str) -> Result<PathBuf, PackageError> {
    validate_relative_path(relative_path)?;
    let path = root.join(relative_path);
    if !path.starts_with(root) {
        return Err(PackageError::InvalidStorePath);
    }
    let mut current = root.to_path_buf();
    let components: Vec<_> = Path::new(relative_path).components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err(PackageError::InvalidStorePath);
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current)?;
        let is_leaf = index + 1 == components.len();
        let valid = if is_leaf {
            fs_atomic::is_non_symlink_regular_file(&metadata)
                || fs_atomic::is_non_symlink_directory(&metadata)
        } else {
            fs_atomic::is_non_symlink_directory(&metadata)
        };
        if !valid {
            return Err(PackageError::InvalidStorePath);
        }
    }
    Ok(path)
}
