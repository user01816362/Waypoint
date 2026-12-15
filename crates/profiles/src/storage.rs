use super::*;

pub(super) fn read_regular_file(path: &Path) -> Result<Option<Vec<u8>>, ProfileStoreError> {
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

pub(super) fn replace_file_safely(
    directory: &Path,
    destination: &Path,
    bytes: &[u8],
    max_size: u64,
) -> Result<(), ProfileStoreError> {
    let _ = read_regular_file_bounded(destination, max_size)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(
        ".waypoint-{}-{nanos}-{sequence}.tmp",
        std::process::id()
    ));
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

    #[cfg(unix)]
    {
        if let Err(error) = fs::rename(&temporary, destination) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
        fs_atomic::sync_directory(directory);
        Ok(())
    }

    #[cfg(not(unix))]
    {
        match fs::rename(&temporary, destination) {
            Ok(()) => {
                fs_atomic::sync_directory(directory);
                Ok(())
            }
            Err(_) => {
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
                fs_atomic::sync_directory(directory);
                Ok(())
            }
        }
    }
}

fn recovery_path(destination: &Path) -> PathBuf {
    let name = destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    destination.with_file_name(format!(".{name}.waypoint-recovery"))
}

pub(super) fn restore_recovery_file(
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
