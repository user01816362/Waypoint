//! Shared atomic file persistence, bounded regular-file reads, and digest helpers.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const MAX_TEMP_ATTEMPTS: usize = 16;

/// Atomically write `contents` to `path` via a unique temporary file in the same
/// directory, `sync_all`, rename, and parent-directory sync.
///
/// Rejects symlinks and non-regular files at `path` when present. On POSIX
/// platforms, `fs::rename` replaces the destination atomically without deleting
/// it first.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "destination path is not a regular file",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let parent = parent_directory(path);
    let (temp, mut file) = create_unique_temp_file(parent, path)?;
    let write_result = file.write_all(contents).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }

    #[cfg(unix)]
    let rename_result = fs::rename(&temp, path);

    #[cfg(not(unix))]
    let rename_result = replace_on_non_unix(&temp, path, parent);

    if let Err(error) = rename_result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    sync_directory(parent);
    Ok(())
}

/// Write `contents` to a brand-new immutable file at `path`, failing with
/// `ErrorKind::AlreadyExists` if `path` already exists.
///
/// Uses `hard_link` where supported and falls back cleanly to checking absence
/// plus `rename` on filesystems that reject hard links (such as FAT32, exFAT,
/// and many SMB/FUSE mounts).
pub fn write_new_immutable(path: &Path, contents: &[u8]) -> io::Result<()> {
    ensure_destination_absent(path)?;
    let parent = parent_directory(path);
    let (temp, mut file) = create_unique_temp_file(parent, path)?;
    let write_result = file.write_all(contents).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    let publish_result = publish_new_immutable_file(&temp, path);
    let _ = fs::remove_file(&temp);
    publish_result
}

/// Publish an already-written, already-synced temporary file to `destination`
/// without overwriting an existing entry.
///
/// Falls back to `rename` (or exclusive copy if cross-device) when `hard_link`
/// is unsupported by the underlying filesystem.
pub fn publish_new_immutable_file(temp: &Path, destination: &Path) -> io::Result<()> {
    ensure_destination_absent(destination)?;
    let parent = parent_directory(destination);
    match fs::hard_link(temp, destination) {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            sync_directory(parent);
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(error),
        Err(error) if is_hard_link_fallback_error(&error) => {
            ensure_destination_absent(destination)?;
            match fs::rename(temp, destination) {
                Ok(()) => {
                    sync_directory(parent);
                    Ok(())
                }
                Err(rename_error) if is_cross_device_error(&rename_error) => {
                    copy_new_exclusive(temp, destination)?;
                    let _ = fs::remove_file(temp);
                    sync_directory(parent);
                    Ok(())
                }
                Err(rename_error) => Err(rename_error),
            }
        }
        Err(error) => Err(error),
    }
}

/// Read a regular (non-symlink) file up to `max_bytes`, returning
/// `ErrorKind::InvalidData` if the file exceeds `max_bytes` even if it grows
/// after the metadata check.
pub fn read_bounded_regular_file(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not a regular file",
        ));
    }
    if metadata.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds maximum allowed size",
        ));
    }
    let file = File::open(path)?;
    let opened = file.metadata()?;
    if !opened.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not a regular file",
        ));
    }
    if opened.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds maximum allowed size",
        ));
    }
    let initial_capacity = usize::try_from(opened.len().min(max_bytes)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(initial_capacity);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds maximum allowed size",
        ));
    }
    Ok(bytes)
}

/// Validate that `a` and `b` are 64-character ASCII hexadecimal SHA-256 digests
/// and compare them case-insensitively.
pub fn sha256_eq(a: &str, b: &str) -> bool {
    crate::validate_sha256(a).is_ok()
        && crate::validate_sha256(b).is_ok()
        && a.eq_ignore_ascii_case(b)
}

/// Best-effort durability sync for a parent directory after rename/unlink.
#[cfg(unix)]
pub fn sync_directory(dir: &Path) {
    if let Ok(file) = File::open(dir) {
        let _ = file.sync_all();
    }
}

/// Best-effort durability sync for a parent directory (no-op on non-Unix).
#[cfg(not(unix))]
pub fn sync_directory(_dir: &Path) {}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn ensure_destination_absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination already exists",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn create_unique_temp_file(parent: &Path, destination: &Path) -> io::Result<(PathBuf, File)> {
    let base_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("file");
    let pid = std::process::id();
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{base_name}.waypoint-{pid}-{nanos}-{seq}.tmp"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a unique temporary filename",
    ))
}

#[cfg(not(unix))]
fn replace_on_non_unix(temp: &Path, path: &Path, parent: &Path) -> io::Result<()> {
    match fs::rename(temp, path) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::AlreadyExists | io::ErrorKind::PermissionDenied
            ) && path.exists() =>
        {
            let base_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("file");
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let seq = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let backup = parent.join(format!(
                ".{base_name}.waypoint-bak-{}-{nanos}-{seq}.tmp",
                std::process::id()
            ));
            fs::rename(path, &backup)?;
            match fs::rename(temp, path) {
                Ok(()) => {
                    let _ = fs::remove_file(&backup);
                    Ok(())
                }
                Err(replace_error) => {
                    let _ = fs::rename(&backup, path);
                    Err(replace_error)
                }
            }
        }
        Err(error) => Err(error),
    }
}

fn copy_new_exclusive(source: &Path, destination: &Path) -> io::Result<()> {
    let mut reader = File::open(source)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut writer = options.open(destination)?;
    let result = io::copy(&mut reader, &mut writer).and_then(|_| writer.sync_all());
    drop(writer);
    if let Err(error) = result {
        let _ = fs::remove_file(destination);
        return Err(error);
    }
    Ok(())
}

fn is_hard_link_fallback_error(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidInput
    ) {
        return true;
    }
    #[cfg(unix)]
    if matches!(error.raw_os_error(), Some(1 | 18 | 22 | 31 | 38 | 45 | 95)) {
        return true;
    }
    #[cfg(windows)]
    if matches!(error.raw_os_error(), Some(1 | 5 | 17 | 50)) {
        return true;
    }
    false
}

#[cfg(unix)]
fn is_cross_device_error(error: &io::Error) -> bool {
    error.raw_os_error() == Some(18)
}

#[cfg(windows)]
fn is_cross_device_error(error: &io::Error) -> bool {
    error.raw_os_error() == Some(17)
}

#[cfg(not(any(unix, windows)))]
fn is_cross_device_error(_error: &io::Error) -> bool {
    false
}
