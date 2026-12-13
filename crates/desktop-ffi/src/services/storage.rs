use super::*;

pub(crate) fn ensure_catalog_directory(root: &Path) -> Result<PathBuf, String> {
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

pub(crate) fn validate_local_archive_path(value: &str) -> Result<(PathBuf, String), String> {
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

pub(crate) fn read_bounded_regular_file(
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

pub(crate) fn write_catalog_file(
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

pub(crate) fn remove_regular_file_if_present(path: &Path, label: &str) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(format!("cannot inspect {label}")),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(format!("{label} path is unsafe"))
        }
        Ok(_) => fs::remove_file(path).map_err(|_| format!("cannot remove {label}")),
    }
}

pub(crate) fn catalog_cache_path(directory: &Path, id: &CatalogId) -> PathBuf {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(id.as_str().len() * 2);
    for byte in id.as_str().bytes() {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    directory.join(format!("cache-{encoded}.json"))
}

pub(crate) fn freshness_name(freshness: CacheFreshness) -> &'static str {
    match freshness {
        CacheFreshness::Fresh { .. } => "fresh",
        CacheFreshness::Stale { .. } => "stale",
        CacheFreshness::ClockSkew => "clock-skew",
    }
}

pub(crate) fn current_catalog_target() -> Option<(TargetOperatingSystem, TargetArchitecture)> {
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

pub(crate) fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
