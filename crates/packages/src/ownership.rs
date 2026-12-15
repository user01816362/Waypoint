use super::*;

const MAX_TREE_DEPTH: usize = 64;
const MAX_TREE_ENTRIES: usize = MAX_ARCHIVE_ENTRIES + 1;

pub(super) fn validate_manifest(manifest: &OwnershipManifest) -> Result<(), PackageError> {
    if manifest.schema_version != OWNERSHIP_SCHEMA_VERSION
        || manifest.files.len() > MAX_ARCHIVE_ENTRIES
        || manifest.directories.len() > MAX_ARCHIVE_ENTRIES * 32
    {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    let mut seen = BTreeSet::new();
    let mut total_bytes = 0_u64;
    for file in &manifest.files {
        let normalized = validate_archive_path(&file.relative_path, false)?;
        total_bytes = total_bytes
            .checked_add(file.size_bytes)
            .ok_or(PackageError::OwnershipManifestInvalid)?;
        if normalized != file.relative_path
            || total_bytes > MAX_TOTAL_UNCOMPRESSED_BYTES
            || file.relative_path.eq_ignore_ascii_case(OWNERSHIP_FILE)
            || file.size_bytes > MAX_FILE_BYTES
            || waypoint_domain::validate_sha256(&file.sha256).is_err()
            || !seen.insert(file.relative_path.to_lowercase())
        {
            return Err(PackageError::OwnershipManifestInvalid);
        }
    }
    for directory in &manifest.directories {
        let normalized = validate_archive_path(directory, true)?;
        if normalized != *directory
            || directory.eq_ignore_ascii_case(OWNERSHIP_FILE)
            || !seen.insert(directory.to_lowercase())
        {
            return Err(PackageError::OwnershipManifestInvalid);
        }
    }
    Ok(())
}

pub(super) fn verify_package_tree(
    root: &Path,
    manifest: &OwnershipManifest,
) -> Result<(), PackageError> {
    ensure_real_directory(root)?;
    let expected: BTreeSet<_> = manifest
        .files
        .iter()
        .map(|file| file.relative_path.to_lowercase())
        .chain(std::iter::once(OWNERSHIP_FILE.to_lowercase()))
        .collect();
    let mut actual = BTreeSet::new();
    collect_tree_files(root, root, 0, &mut actual)?;
    if actual != expected {
        return Err(PackageError::StagedPackageMismatch);
    }
    for file in &manifest.files {
        let path = safe_child(root, &file.relative_path)?;
        let (size, digest) = hash_path(&path, MAX_FILE_BYTES)?;
        if size != file.size_bytes || !waypoint_domain::sha256_eq(&digest, &file.sha256) {
            return Err(PackageError::StagedPackageMismatch);
        }
    }
    let manifest_path = root.join(OWNERSHIP_FILE);
    let bytes = read_limited(&manifest_path, MAX_OWNERSHIP_BYTES as u64)?;
    let stored: OwnershipManifest = serde_json::from_slice(&bytes)?;
    if &stored != manifest {
        return Err(PackageError::StagedPackageMismatch);
    }
    Ok(())
}

fn collect_tree_files(
    root: &Path,
    directory: &Path,
    depth: usize,
    output: &mut BTreeSet<String>,
) -> Result<(), PackageError> {
    if depth > MAX_TREE_DEPTH {
        return Err(PackageError::InvalidStorePath);
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(PackageError::InvalidStorePath);
        }
        if metadata.is_dir() {
            collect_tree_files(root, &path, depth + 1, output)?;
        } else if metadata.is_file() {
            if output.len() >= MAX_TREE_ENTRIES {
                return Err(PackageError::TooManyEntries);
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|_| PackageError::InvalidStorePath)?
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
                .to_lowercase();
            if !output.insert(relative) {
                return Err(PackageError::StagedPackageMismatch);
            }
        } else {
            return Err(PackageError::InvalidStorePath);
        }
    }
    Ok(())
}

pub(super) fn read_manifest(directory: &Path) -> Result<OwnershipManifest, PackageError> {
    let path = directory.join(OWNERSHIP_FILE);
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_OWNERSHIP_BYTES as u64
    {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    let manifest: OwnershipManifest =
        serde_json::from_slice(&read_limited(&path, MAX_OWNERSHIP_BYTES as u64)?)?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

pub(super) fn modified_owned_files(
    directory: &Path,
    manifest: &OwnershipManifest,
) -> Result<Vec<String>, PackageError> {
    let mut modified = Vec::new();
    for file in &manifest.files {
        let path = match safe_child(directory, &file.relative_path) {
            Ok(path) => path,
            Err(PackageError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                modified.push(file.relative_path.clone());
                continue;
            }
            Err(error) => return Err(error),
        };
        match hash_path(&path, MAX_FILE_BYTES) {
            Ok((size, digest)) => {
                if size != file.size_bytes || !waypoint_domain::sha256_eq(&digest, &file.sha256) {
                    modified.push(file.relative_path.clone());
                }
            }
            Err(PackageError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                modified.push(file.relative_path.clone());
            }
            Err(error) => return Err(error),
        }
    }
    Ok(modified)
}

pub(super) fn existing_owned_directories(
    root: &Path,
    directories: &[String],
) -> Result<Vec<PathBuf>, PackageError> {
    let mut paths = Vec::with_capacity(directories.len());
    for relative in directories {
        validate_relative_path(relative)?;
        let mut current = root.to_path_buf();
        let components: Vec<_> = Path::new(relative).components().collect();
        let mut missing = false;
        for (index, component) in components.iter().enumerate() {
            let Component::Normal(name) = component else {
                return Err(PackageError::InvalidStorePath);
            };
            current.push(name);
            match fs::symlink_metadata(&current) {
                Ok(metadata) if !metadata.file_type().is_symlink() && metadata.is_dir() => {}
                Ok(_) => return Err(PackageError::InvalidStorePath),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    missing = true;
                    break;
                }
                Err(error) => return Err(PackageError::Io(error)),
            }
            if index + 1 == components.len() {
                paths.push((relative.matches('/').count(), current.clone()));
            }
        }
        if missing {
            continue;
        }
    }
    paths.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
    Ok(paths.into_iter().map(|(_, path)| path).collect())
}
