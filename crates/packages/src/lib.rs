//! Safe package review, immutable storage in Waypoint-owned application data,
//! and optional user-confirmed transactional game-folder deployment.
//!
//! Package review, staging, and store operations remain confined to
//! Waypoint-owned data. Explicit game-folder deployment applies
//! Thunderstore/BepInEx/MelonLoader layout normalization, protects player save
//! directories, backs up overwritten files, and supports vanilla restore;
//! verified modded-launch game adapters remain separate and fail closed in
//! `support/compatibility.json`.

mod commit;
mod config_files;
mod configuration;
mod conflicts;
mod deploy;
mod extraction;
mod layout;
mod metadata;
mod ownership;
mod recovery;
mod staging;
mod zip_validation;

pub use commit::StoredPackageSummary;
pub use config_files::{
    ALLOWED_INSTALLATION_CONFIG_DIRS, ConfigFileEntry, ConfigValueKind, ParsedConfigFile,
    apply_cfg_ini_edits, list_directory_config_files, parse_cfg_ini,
    write_installation_config_file,
};
pub use conflicts::ProfileFileConflict;
pub use deploy::{
    DeploymentBackup, DeploymentEngine, DeploymentFile, DeploymentJournal, DeploymentPhase,
    DeploymentPlan, DeploymentVerification, PROTECTED_SAVE_PREFIXES, RestoreOutcome,
    is_protected_save_path,
};
pub use layout::PackageLayout;

use extraction::create_directory_tree;
use extraction::extract_archive;
use extraction::safe_child;
pub use metadata::LocalSuggestions;
use metadata::inspect_archive;
pub use metadata::is_local_library;
use metadata::library_name;
pub use metadata::local_suggestions;
use ownership::existing_owned_directories;
use ownership::modified_owned_files;
use ownership::read_manifest;
use ownership::validate_manifest;
use ownership::verify_package_tree;
use zip_validation::inspect_open_archive;
use zip_validation::is_windows_reserved_name;
use zip_validation::preflight_archive;
use zip_validation::preflight_archive_file;
use zip_validation::validate_archive_path;

mod bundle;
pub use bundle::BundlePreview;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use waypoint_domain::{
    DomainError, PackageId, Version,
    fs_atomic::{self, sync_directory},
    validate_relative_path,
};
use zip::{ZipArchive, result::ZipError};

pub const OWNERSHIP_FILE: &str = ".waypoint-package.json";
pub const OWNERSHIP_SCHEMA_VERSION: u32 = 1;
pub const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ARCHIVE_ENTRIES: usize = 10_000;
pub const MAX_CENTRAL_DIRECTORY_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_TOTAL_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_OWNERSHIP_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_PENDING_OPERATIONS: usize = 256;
const IO_BUFFER_BYTES: usize = 64 * 1024;

static NEXT_OPERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveEntryPreview {
    pub relative_path: String,
    pub uncompressed_bytes: u64,
    pub is_directory: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivePreview {
    pub archive_sha256: String,
    pub archive_bytes: u64,
    pub uncompressed_bytes: u64,
    pub entries: Vec<ArchiveEntryPreview>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnedFile {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnershipManifest {
    pub schema_version: u32,
    pub package_id: PackageId,
    pub version: Version,
    pub files: Vec<OwnedFile>,
    pub directories: Vec<String>,
}

#[derive(Debug)]
pub enum PackageError {
    Io(io::Error),
    Zip(ZipError),
    Json(serde_json::Error),
    Domain(DomainError),
    InvalidArchive(&'static str),
    DownloadFailed(String),
    ArchiveTooLarge { actual: u64, limit: u64 },
    TooManyEntries,
    TooManyPendingOperations,
    UncompressedLimitExceeded,
    IntegrityMismatch,
    UnsupportedEntry,
    InvalidStorePath,
    InvalidOperationId,
    AlreadyInstalled,
    StagedPackageMismatch,
    OwnershipManifestInvalid,
    ModifiedOwnedFiles(Vec<String>),
    PendingOperationNotFound(String),
    PendingUninstall(String),
}

impl fmt::Display for PackageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "package file operation failed: {error}"),
            Self::Zip(error) => write!(formatter, "package archive is invalid: {error}"),
            Self::Json(error) => write!(formatter, "package ownership data is invalid: {error}"),
            Self::Domain(error) => write!(formatter, "package identity is invalid: {error}"),
            Self::InvalidArchive(reason) => {
                write!(formatter, "package archive is invalid: {reason}")
            }
            Self::DownloadFailed(reason) => {
                write!(formatter, "catalog download failed: {reason}")
            }
            Self::ArchiveTooLarge { actual, limit } => {
                write!(formatter, "archive is {actual} bytes; the limit is {limit}")
            }
            Self::TooManyEntries => formatter.write_str("archive contains too many entries"),
            Self::TooManyPendingOperations => {
                formatter.write_str("package store has too many pending recovery operations")
            }
            Self::UncompressedLimitExceeded => {
                formatter.write_str("archive exceeds the uncompressed size limit")
            }
            Self::IntegrityMismatch => {
                formatter.write_str("archive changed after review or failed its content check")
            }
            Self::UnsupportedEntry => formatter
                .write_str("archive contains an encrypted, symbolic-link, or special-file entry"),
            Self::InvalidStorePath => formatter.write_str("package store path is not safe"),
            Self::InvalidOperationId => formatter.write_str("staging operation ID is invalid"),
            Self::AlreadyInstalled => {
                formatter.write_str("this package version is already installed")
            }
            Self::StagedPackageMismatch => {
                formatter.write_str("staged package identity or contents do not match")
            }
            Self::OwnershipManifestInvalid => {
                formatter.write_str("package ownership record is invalid")
            }
            Self::ModifiedOwnedFiles(files) => write!(
                formatter,
                "package contains modified files and was preserved: {}",
                files.join(", ")
            ),
            Self::PendingOperationNotFound(id) => {
                write!(formatter, "staging operation {id} was not found")
            }
            Self::PendingUninstall(id) => write!(
                formatter,
                "package removal is incomplete; recovery operation {id} is available"
            ),
        }
    }
}

impl std::error::Error for PackageError {}

impl From<io::Error> for PackageError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ZipError> for PackageError {
    fn from(error: ZipError) -> Self {
        Self::Zip(error)
    }
}

impl From<serde_json::Error> for PackageError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<DomainError> for PackageError {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedPackage {
    operation_id: String,
    pub package_id: PackageId,
    pub version: Version,
    pub manifest: OwnershipManifest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitResult {
    pub installed_directory: PathBuf,
    /// Cleanup can be retried from Recovery if the process exits before it runs.
    pub cleanup_pending: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UninstallResult {
    pub removed_files: usize,
    pub removed_directories: usize,
}

/// A bounded, path-free summary for the manager's recovery screen.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingOperationPreview {
    pub operation_id: String,
    pub kind: String,
    pub package_id: Option<PackageId>,
    pub version: Option<Version>,
    pub affected_files: Vec<String>,
    pub total_file_count: usize,
    pub affected_files_truncated: bool,
    pub total_file_bytes: u64,
    pub can_restore: bool,
    pub reason_code: Option<String>,
}

/// A filesystem-backed store rooted in the manager's private application data.
/// Callers must provide the OS-specific Waypoint data directory, never a game path.
pub struct PackageStore {
    root: PathBuf,
}

fn create_owned_directory(path: &Path) -> Result<(), PackageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => Ok(()),
        Ok(_) => Err(PackageError::InvalidStorePath),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(path)?;
            ensure_real_directory(path)
        }
        Err(error) => Err(PackageError::Io(error)),
    }
}

fn ensure_real_directory(path: &Path) -> Result<(), PackageError> {
    let metadata = fs::symlink_metadata(path)?;
    if fs_atomic::is_non_symlink_directory(&metadata) {
        Ok(())
    } else {
        Err(PackageError::InvalidStorePath)
    }
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, PackageError> {
    let file = fs_atomic::open_regular_file_nofollow(path)?;
    let size = file.metadata()?.len();
    if size > limit {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    Ok(bytes)
}

fn hash_path(path: &Path, limit: u64) -> Result<(u64, String), PackageError> {
    let file = fs_atomic::open_regular_file_nofollow(path)?;
    copy_and_hash(file, io::sink(), limit)
}

fn copy_and_hash<R: Read, W: Write>(
    mut reader: R,
    mut writer: W,
    limit: u64,
) -> Result<(u64, String), PackageError> {
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; IO_BUFFER_BYTES];
    let mut total = 0_u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(PackageError::ArchiveTooLarge {
                actual: u64::MAX,
                limit,
            })?;
        if total > limit {
            return Err(PackageError::ArchiveTooLarge {
                actual: total,
                limit,
            });
        }
        hasher.update(&buffer[..read]);
        writer.write_all(&buffer[..read])?;
    }
    Ok((total, to_hex(&hasher.finalize())))
}

fn to_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Return a lowercase SHA-256 digest for package and review identifiers.
pub fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

fn version_key(version: &str) -> String {
    sha256_hex(version.as_bytes())
}

fn new_operation_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = NEXT_OPERATION.fetch_add(1, Ordering::Relaxed);
    format!("{:x}-{:x}-{:x}", std::process::id(), timestamp, counter)
}

fn validate_operation_id(operation_id: &str) -> Result<(), PackageError> {
    if operation_id.is_empty()
        || operation_id.len() > 80
        || !operation_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(PackageError::InvalidOperationId);
    }
    Ok(())
}

struct BoundedArchiveWriter<'a> {
    file: &'a mut File,
    limit: u64,
    remaining: u64,
}

impl<'a> BoundedArchiveWriter<'a> {
    fn new(file: &'a mut File, limit: u64) -> Self {
        Self {
            file,
            limit,
            remaining: limit,
        }
    }

    fn bytes_written(&self) -> u64 {
        self.limit - self.remaining
    }
}

impl Write for BoundedArchiveWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if buffer.len() as u64 > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "catalog response exceeds its declared archive size",
            ));
        }
        let written = self.file.write(buffer)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests;
