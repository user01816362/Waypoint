//! Safe package review and storage in Waypoint-owned application data.
//!
//! This crate never writes to a game directory. A future, verified game adapter
//! must consume the staged package through its own explicit install contract.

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
use waypoint_domain::{DomainError, PackageId, Version, validate_relative_path};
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

impl PackageStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, PackageError> {
        let root = root.as_ref();
        create_owned_directory(root)?;
        let root = fs::canonicalize(root)?;
        create_owned_directory(&root.join(".staging"))?;
        Ok(Self { root })
    }

    pub fn review_archive(path: impl AsRef<Path>) -> Result<ArchivePreview, PackageError> {
        let path = path.as_ref();
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(PackageError::InvalidArchive("input is not a regular file"));
        }
        let file_size = metadata.len();
        if file_size == 0 {
            return Err(PackageError::InvalidArchive("archive is empty"));
        }
        if file_size > MAX_ARCHIVE_BYTES {
            return Err(PackageError::ArchiveTooLarge {
                actual: file_size,
                limit: MAX_ARCHIVE_BYTES,
            });
        }
        let (hashed_bytes, archive_sha256) = hash_path(path, MAX_ARCHIVE_BYTES)?;
        if hashed_bytes != file_size {
            return Err(PackageError::IntegrityMismatch);
        }
        let entries = if is_local_library(path) {
            if file_size > MAX_FILE_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
            vec![ArchiveEntryPreview {
                relative_path: library_name(path)?,
                uncompressed_bytes: file_size,
                is_directory: false,
            }]
        } else {
            inspect_archive(path)?
        };
        let uncompressed_bytes = entries
            .iter()
            .filter(|entry| !entry.is_directory)
            .try_fold(0_u64, |total, entry| {
                total.checked_add(entry.uncompressed_bytes)
            })
            .ok_or(PackageError::UncompressedLimitExceeded)?;
        if uncompressed_bytes > MAX_TOTAL_UNCOMPRESSED_BYTES {
            return Err(PackageError::UncompressedLimitExceeded);
        }
        Ok(ArchivePreview {
            archive_sha256,
            archive_bytes: file_size,
            uncompressed_bytes,
            entries,
        })
    }

    /// Copy the reviewed archive into private staging, verify the reviewed digest,
    /// extract with per-file and total bounds, and create an ownership record.
    pub fn stage_archive(
        &self,
        archive_path: impl AsRef<Path>,
        review: &ArchivePreview,
        package_id: PackageId,
        version: Version,
    ) -> Result<StagedPackage, PackageError> {
        self.stage_archive_with_digest(archive_path.as_ref(), review, package_id, version)
    }

    /// Stage a downloaded catalog artifact only when its reviewed digest matches
    /// the digest supplied by validated catalog metadata.
    pub fn stage_verified_archive(
        &self,
        archive_path: impl AsRef<Path>,
        review: &ArchivePreview,
        package_id: PackageId,
        version: Version,
        expected_sha256: &str,
    ) -> Result<StagedPackage, PackageError> {
        waypoint_domain::validate_sha256(expected_sha256)?;
        if !review.archive_sha256.eq_ignore_ascii_case(expected_sha256) {
            return Err(PackageError::IntegrityMismatch);
        }
        self.stage_archive_with_digest(archive_path.as_ref(), review, package_id, version)
    }

    /// Stream a catalog package directly into a fresh operation directory, then
    /// verify its declared size and SHA-256 before reviewing and extracting it.
    ///
    /// The writer refuses bytes beyond the catalog's declared size, so a broken
    /// response cannot grow the staging archive past its review limit. The
    /// archive is extracted from that same file; no second full-size copy is
    /// created.
    pub fn stage_catalog_download<F, E>(
        &self,
        package_id: PackageId,
        version: Version,
        expected_archive_bytes: u64,
        expected_sha256: &str,
        download: F,
    ) -> Result<StagedPackage, PackageError>
    where
        F: FnOnce(&mut dyn Write) -> Result<(), E>,
        E: fmt::Display,
    {
        waypoint_domain::validate_sha256(expected_sha256)?;
        if expected_archive_bytes == 0 {
            return Err(PackageError::InvalidArchive("archive is empty"));
        }
        if expected_archive_bytes > MAX_ARCHIVE_BYTES {
            return Err(PackageError::ArchiveTooLarge {
                actual: expected_archive_bytes,
                limit: MAX_ARCHIVE_BYTES,
            });
        }

        let operation_id = new_operation_id();
        let staging_directory = self.root.join(".staging");
        let operation_directory = staging_directory.join(&operation_id);
        fs::create_dir(&operation_directory)?;
        sync_directory(&staging_directory);

        let result = (|| {
            let archive_path = operation_directory.join("source.zip");
            let mut archive_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&archive_path)?;
            let mut bounded_writer = BoundedArchiveWriter::new(
                &mut archive_file,
                expected_archive_bytes.min(MAX_ARCHIVE_BYTES),
            );
            download(&mut bounded_writer)
                .map_err(|error| PackageError::DownloadFailed(error.to_string()))?;
            bounded_writer.flush()?;
            let streamed_bytes = bounded_writer.bytes_written();
            archive_file.sync_all()?;

            let actual_bytes = archive_file.metadata()?.len();
            drop(archive_file);
            if streamed_bytes != expected_archive_bytes || actual_bytes != expected_archive_bytes {
                return Err(PackageError::IntegrityMismatch);
            }

            let review = Self::review_archive(&archive_path)?;
            if review.archive_bytes != expected_archive_bytes
                || !review.archive_sha256.eq_ignore_ascii_case(expected_sha256)
            {
                return Err(PackageError::IntegrityMismatch);
            }

            Self::finish_stage_archive(
                &archive_path,
                &review,
                package_id,
                version,
                &operation_id,
                &operation_directory,
            )
        })();

        if result.is_err() {
            let _ = fs::remove_dir_all(&operation_directory);
            sync_directory(&staging_directory);
        }
        result
    }

    /// Discard one staged package that has not been committed.
    ///
    /// The operation identifier is private to a `StagedPackage` created by this
    /// store, so this can remove only its manager-owned staging directory.
    pub fn discard_staged(&self, staged: StagedPackage) -> Result<(), PackageError> {
        validate_operation_id(&staged.operation_id)?;
        if staged.manifest.package_id != staged.package_id
            || staged.manifest.version != staged.version
        {
            return Err(PackageError::StagedPackageMismatch);
        }
        let operation_directory = self.root.join(".staging").join(&staged.operation_id);
        ensure_real_directory(&operation_directory)?;
        fs::remove_dir_all(operation_directory)?;
        sync_directory(&self.root.join(".staging"));
        Ok(())
    }

    fn stage_archive_with_digest(
        &self,
        archive_path: &Path,
        review: &ArchivePreview,
        package_id: PackageId,
        version: Version,
    ) -> Result<StagedPackage, PackageError> {
        let operation_id = new_operation_id();
        let operation_directory = self.root.join(".staging").join(&operation_id);
        fs::create_dir(&operation_directory)?;
        let result = Self::stage_archive_inner(
            archive_path,
            review,
            package_id,
            version,
            &operation_id,
            &operation_directory,
        );
        if result.is_err() {
            let _ = fs::remove_dir_all(&operation_directory);
        }
        result
    }

    fn stage_archive_inner(
        archive_path: &Path,
        review: &ArchivePreview,
        package_id: PackageId,
        version: Version,
        operation_id: &str,
        operation_directory: &Path,
    ) -> Result<StagedPackage, PackageError> {
        let archive_copy = operation_directory.join("source.zip");
        let (archive_bytes, archive_sha256) = copy_and_hash(
            File::open(archive_path)?,
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&archive_copy)?,
            MAX_ARCHIVE_BYTES,
        )?;
        if archive_bytes != review.archive_bytes || archive_sha256 != review.archive_sha256 {
            return Err(PackageError::IntegrityMismatch);
        }

        if is_local_library(archive_path) {
            let relative_path = library_name(archive_path)?;
            let [entry] = review.entries.as_slice() else {
                return Err(PackageError::IntegrityMismatch);
            };
            if entry.relative_path != relative_path
                || entry.is_directory
                || entry.uncompressed_bytes != archive_bytes
                || archive_bytes > MAX_FILE_BYTES
            {
                return Err(PackageError::IntegrityMismatch);
            }
            let payload = operation_directory.join("payload");
            fs::create_dir(&payload)?;
            fs::rename(archive_copy, payload.join(&relative_path))?;
            return Self::finish_payload(
                package_id,
                version,
                operation_id,
                &payload,
                vec![OwnedFile {
                    relative_path,
                    size_bytes: archive_bytes,
                    sha256: archive_sha256,
                }],
                Vec::new(),
            );
        }

        Self::finish_stage_archive(
            &archive_copy,
            review,
            package_id,
            version,
            operation_id,
            operation_directory,
        )
    }

    fn finish_stage_archive(
        archive_path: &Path,
        review: &ArchivePreview,
        package_id: PackageId,
        version: Version,
        operation_id: &str,
        operation_directory: &Path,
    ) -> Result<StagedPackage, PackageError> {
        let payload_directory = operation_directory.join("payload");
        fs::create_dir(&payload_directory)?;
        let entries = inspect_archive(archive_path)?;
        if entries != review.entries {
            return Err(PackageError::IntegrityMismatch);
        }
        let (files, directories) = extract_archive(archive_path, &payload_directory, &entries)?;
        if directories.len() > MAX_ARCHIVE_ENTRIES * 32 {
            return Err(PackageError::TooManyEntries);
        }
        fs::remove_file(archive_path)?;
        Self::finish_payload(
            package_id,
            version,
            operation_id,
            &payload_directory,
            files,
            directories,
        )
    }

    fn finish_payload(
        package_id: PackageId,
        version: Version,
        operation_id: &str,
        payload_directory: &Path,
        files: Vec<OwnedFile>,
        directories: Vec<String>,
    ) -> Result<StagedPackage, PackageError> {
        let manifest = OwnershipManifest {
            schema_version: OWNERSHIP_SCHEMA_VERSION,
            package_id: package_id.clone(),
            version: version.clone(),
            files,
            directories,
        };
        validate_manifest(&manifest)?;
        let manifest_path = payload_directory.join(OWNERSHIP_FILE);
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        if manifest_bytes.len() > MAX_OWNERSHIP_BYTES {
            return Err(PackageError::OwnershipManifestInvalid);
        }
        let mut manifest_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&manifest_path)?;
        manifest_file.write_all(&manifest_bytes)?;
        manifest_file.sync_all()?;
        verify_package_tree(payload_directory, &manifest)?;
        Ok(StagedPackage {
            operation_id: operation_id.to_owned(),
            package_id,
            version,
            manifest,
        })
    }

    /// Atomically move a validated staged version into the manager-owned store.
    /// Versions are immutable and installed side by side, so rollback does not
    /// require overwriting or deleting another version.
    pub fn commit(&self, staged: StagedPackage) -> Result<CommitResult, PackageError> {
        self.commit_inner(staged, false).map(|(result, _)| result)
    }

    /// Commit a staged version, reusing an existing version only when its
    /// validated ownership manifest and complete file tree are identical.
    pub fn commit_or_reuse(
        &self,
        staged: StagedPackage,
    ) -> Result<(CommitResult, bool), PackageError> {
        self.commit_inner(staged, true)
    }

    /// Check whether an immutable version already exists with a valid ownership
    /// record and an unchanged, complete file tree. Existing files are never
    /// trusted based on the directory name alone.
    pub fn has_verified_version(
        &self,
        package_id: &PackageId,
        version: &Version,
    ) -> Result<bool, PackageError> {
        let package_parent = self.root.join(package_id.as_str());
        let parent_metadata = match fs::symlink_metadata(&package_parent) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(PackageError::Io(error)),
        };
        if parent_metadata.file_type().is_symlink() || !parent_metadata.is_dir() {
            return Err(PackageError::InvalidStorePath);
        }
        let directory = package_parent.join(version_key(version.as_str()));
        let metadata = match fs::symlink_metadata(&directory) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(PackageError::Io(error)),
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(PackageError::InvalidStorePath);
        }
        let manifest = read_manifest(&directory)?;
        if manifest.package_id != *package_id || manifest.version != *version {
            return Err(PackageError::OwnershipManifestInvalid);
        }
        validate_manifest(&manifest)?;
        verify_package_tree(&directory, &manifest)?;
        Ok(true)
    }

    fn commit_inner(
        &self,
        staged: StagedPackage,
        allow_reuse: bool,
    ) -> Result<(CommitResult, bool), PackageError> {
        validate_operation_id(&staged.operation_id)?;
        if staged.manifest.package_id != staged.package_id
            || staged.manifest.version != staged.version
        {
            return Err(PackageError::StagedPackageMismatch);
        }
        let operation_directory = self.root.join(".staging").join(&staged.operation_id);
        ensure_real_directory(&operation_directory)?;
        let payload_directory = operation_directory.join("payload");
        ensure_real_directory(&payload_directory)?;
        verify_package_tree(&payload_directory, &staged.manifest)?;

        let package_directory = self.root.join(staged.package_id.as_str());
        create_owned_directory(&package_directory)?;
        let destination = package_directory.join(version_key(staged.version.as_str()));
        match fs::symlink_metadata(&destination) {
            Ok(metadata) => {
                if !allow_reuse || metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(PackageError::AlreadyInstalled);
                }
                let existing_manifest = read_manifest(&destination)?;
                if existing_manifest != staged.manifest {
                    return Err(PackageError::AlreadyInstalled);
                }
                verify_package_tree(&destination, &staged.manifest)
                    .map_err(|_| PackageError::AlreadyInstalled)?;
                let cleanup_pending = fs::remove_dir_all(&operation_directory).is_err();
                return Ok((
                    CommitResult {
                        installed_directory: destination,
                        cleanup_pending,
                    },
                    true,
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(PackageError::Io(error)),
        }
        fs::rename(&payload_directory, &destination)?;
        sync_directory(&package_directory);
        let cleanup_pending = fs::remove_dir_all(&operation_directory).is_err();
        Ok((
            CommitResult {
                installed_directory: destination,
                cleanup_pending,
            },
            false,
        ))
    }

    /// Remove only unchanged files recorded by this store's validated manifest.
    /// If any owned file has changed, the entire package is preserved for review.
    pub fn uninstall(
        &self,
        package_id: &PackageId,
        version: &Version,
    ) -> Result<UninstallResult, PackageError> {
        let directory = self.package_directory(package_id, version);
        ensure_real_directory(&directory)?;
        let manifest = read_manifest(&directory)?;
        if manifest.package_id != *package_id || manifest.version != *version {
            return Err(PackageError::OwnershipManifestInvalid);
        }
        validate_manifest(&manifest)?;
        let modified = modified_owned_files(&directory, &manifest)?;
        if !modified.is_empty() {
            return Err(PackageError::ModifiedOwnedFiles(modified));
        }
        verify_package_tree(&directory, &manifest)?;
        let owned_directories = existing_owned_directories(&directory, &manifest.directories)?;
        let package_parent = directory.parent().ok_or(PackageError::InvalidStorePath)?;
        let staging = self.root.join(".staging");
        ensure_real_directory(&staging)?;
        let operation_id = format!("uninstall-{}", new_operation_id());
        validate_operation_id(&operation_id)?;
        let operation_directory = staging.join(&operation_id);
        fs::rename(&directory, &operation_directory)?;
        sync_directory(package_parent);
        sync_directory(&staging);
        if fs::remove_dir_all(&operation_directory).is_err() {
            return Err(PackageError::PendingUninstall(operation_id));
        }
        sync_directory(&staging);
        let removed_directories = owned_directories.len() + 1;
        let _ = fs::remove_dir(package_parent);
        Ok(UninstallResult {
            removed_files: manifest.files.len(),
            removed_directories,
        })
    }

    /// List abandoned staging operations for the Recovery screen. This does not
    /// remove any files or mutate an active profile.
    pub fn pending_operations(&self) -> Result<Vec<String>, PackageError> {
        let staging = self.root.join(".staging");
        ensure_real_directory(&staging)?;
        let mut operations = Vec::new();
        for entry in fs::read_dir(staging)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(PackageError::InvalidStorePath);
            }
            let operation_id = entry.file_name().to_string_lossy().into_owned();
            validate_operation_id(&operation_id)?;
            if operations.len() == MAX_PENDING_OPERATIONS {
                return Err(PackageError::TooManyPendingOperations);
            }
            operations.push(operation_id);
        }
        operations.sort();
        Ok(operations)
    }

    /// Return bounded manifest summaries for the recovery list without hashing
    /// every pending tree. A selected operation must use the full preview before
    /// the UI offers a destructive confirmation.
    pub fn pending_operation_summaries(
        &self,
    ) -> Result<Vec<PendingOperationPreview>, PackageError> {
        self.pending_operations()?
            .iter()
            .map(|operation_id| self.preview_pending_operation_internal(operation_id, false))
            .collect()
    }

    /// Inspect one abandoned operation without exposing filesystem paths.
    /// Only a complete, verified interrupted uninstall can be restored.
    pub fn preview_pending_operation(
        &self,
        operation_id: &str,
    ) -> Result<PendingOperationPreview, PackageError> {
        self.preview_pending_operation_internal(operation_id, true)
    }

    fn preview_pending_operation_internal(
        &self,
        operation_id: &str,
        verify_uninstall: bool,
    ) -> Result<PendingOperationPreview, PackageError> {
        validate_operation_id(operation_id)?;
        let operation = self.root.join(".staging").join(operation_id);
        ensure_real_directory(&operation)?;

        let (kind, manifest_directory) = if operation_id.starts_with("uninstall-") {
            ("interrupted-uninstall", operation.clone())
        } else {
            ("incomplete-staging", operation.join("payload"))
        };

        let manifest = match read_manifest(&manifest_directory) {
            Ok(manifest) => manifest,
            Err(_) => {
                return Ok(PendingOperationPreview {
                    operation_id: operation_id.to_owned(),
                    kind: kind.to_owned(),
                    package_id: None,
                    version: None,
                    affected_files: Vec::new(),
                    total_file_count: 0,
                    affected_files_truncated: false,
                    total_file_bytes: 0,
                    can_restore: false,
                    reason_code: Some("ownership-record-missing".to_owned()),
                });
            }
        };

        const MAX_PREVIEW_FILES: usize = 100;
        let total_file_count = manifest.files.len();
        let files = manifest
            .files
            .iter()
            .take(MAX_PREVIEW_FILES)
            .map(|file| file.relative_path.clone())
            .collect::<Vec<_>>();
        let affected_files_truncated = total_file_count > files.len();
        let total_file_bytes = manifest
            .files
            .iter()
            .try_fold(0_u64, |total, file| total.checked_add(file.size_bytes))
            .ok_or(PackageError::OwnershipManifestInvalid)?;

        if kind == "interrupted-uninstall" {
            let destination = self.package_directory(&manifest.package_id, &manifest.version);
            if fs::symlink_metadata(&destination).is_ok() {
                return Ok(PendingOperationPreview {
                    operation_id: operation_id.to_owned(),
                    kind: kind.to_owned(),
                    package_id: Some(manifest.package_id),
                    version: Some(manifest.version),
                    affected_files: files,
                    total_file_count,
                    affected_files_truncated,
                    total_file_bytes,
                    can_restore: false,
                    reason_code: Some("destination-exists".to_owned()),
                });
            }
            if verify_uninstall && verify_package_tree(&operation, &manifest).is_err() {
                return Ok(PendingOperationPreview {
                    operation_id: operation_id.to_owned(),
                    kind: kind.to_owned(),
                    package_id: Some(manifest.package_id),
                    version: Some(manifest.version),
                    affected_files: files,
                    total_file_count,
                    affected_files_truncated,
                    total_file_bytes,
                    can_restore: false,
                    reason_code: Some("ownership-verification-failed".to_owned()),
                });
            }
            return Ok(PendingOperationPreview {
                operation_id: operation_id.to_owned(),
                kind: kind.to_owned(),
                package_id: Some(manifest.package_id),
                version: Some(manifest.version),
                affected_files: files,
                total_file_count,
                affected_files_truncated,
                total_file_bytes,
                can_restore: true,
                reason_code: if verify_uninstall {
                    None
                } else {
                    Some("verification-required".to_owned())
                },
            });
        }

        Ok(PendingOperationPreview {
            operation_id: operation_id.to_owned(),
            kind: kind.to_owned(),
            package_id: Some(manifest.package_id),
            version: Some(manifest.version),
            affected_files: files,
            total_file_count,
            affected_files_truncated,
            total_file_bytes,
            can_restore: false,
            reason_code: Some("incomplete-staging".to_owned()),
        })
    }

    /// Discard a selected abandoned staging directory after explicit recovery
    /// confirmation. The path is confined to the store's private staging root.
    pub fn discard_pending_operation(&self, operation_id: &str) -> Result<(), PackageError> {
        validate_operation_id(operation_id)?;
        let staging = self.root.join(".staging");
        ensure_real_directory(&staging)?;
        let operation = staging.join(operation_id);
        match fs::symlink_metadata(&operation) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
                fs::remove_dir_all(operation)?;
                sync_directory(&staging);
                Ok(())
            }
            Ok(_) => Err(PackageError::InvalidStorePath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(
                PackageError::PendingOperationNotFound(operation_id.to_owned()),
            ),
            Err(error) => Err(PackageError::Io(error)),
        }
    }

    /// Restore an interrupted uninstall when its owned package tree is intact.
    pub fn restore_pending_uninstall(&self, operation_id: &str) -> Result<(), PackageError> {
        validate_operation_id(operation_id)?;
        if !operation_id.starts_with("uninstall-") {
            return Err(PackageError::InvalidOperationId);
        }
        let staging = self.root.join(".staging");
        ensure_real_directory(&staging)?;
        let operation = staging.join(operation_id);
        ensure_real_directory(&operation)?;
        let manifest = read_manifest(&operation)?;
        verify_package_tree(&operation, &manifest)?;

        let package_parent = self.root.join(manifest.package_id.as_str());
        create_owned_directory(&package_parent)?;
        let destination = package_parent.join(version_key(manifest.version.as_str()));
        if destination.exists() || fs::symlink_metadata(&destination).is_ok() {
            return Err(PackageError::AlreadyInstalled);
        }
        fs::rename(&operation, &destination)?;
        sync_directory(&staging);
        sync_directory(&package_parent);
        Ok(())
    }

    fn package_directory(&self, package_id: &PackageId, version: &Version) -> PathBuf {
        self.root
            .join(package_id.as_str())
            .join(version_key(version.as_str()))
    }
}

#[derive(Default, Deserialize)]
struct LocalManifest {
    #[serde(default, rename = "FullName", alias = "full_name")]
    full_name: Option<String>,
    name: Option<String>,
    author: Option<String>,
    description: Option<String>,
    version_number: Option<String>,
    version: Option<String>,
    dependencies: Option<Vec<String>>,
}

#[derive(Default, Serialize)]
pub struct LocalSuggestions {
    package_id: String,
    version: String,
    details: String,
}

fn read_local_manifest(path: &Path, preview: &ArchivePreview) -> Option<LocalManifest> {
    const LIMIT: u64 = 64 * 1024;
    let mut candidates = preview.entries.iter().enumerate().filter(|(_, entry)| {
        !entry.is_directory
            && entry
                .relative_path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("manifest.json"))
    });
    let (index, entry) = candidates.next()?;
    if candidates.next().is_some() || entry.uncompressed_bytes > LIMIT {
        return None;
    }
    preflight_archive(path).ok()?;
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let member = zip.by_index(index).ok()?;
    let raw_name = member.name().ok()?;
    let member_name: &str = raw_name.as_ref();
    if member_name != entry.relative_path || member.size() != entry.uncompressed_bytes {
        return None;
    }
    let mut bytes = Vec::new();
    member.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != entry.uncompressed_bytes {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn display_field(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= 512
        && !value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }))
    .then_some(value)
}

/// Suggestions are editable and never confer catalog identity or update rights.
pub fn local_suggestions(path: &Path, preview: &ArchivePreview) -> LocalSuggestions {
    let manifest = read_local_manifest(path, preview).unwrap_or_default();
    let name = manifest.name.as_deref().and_then(display_field);
    let author = manifest.author.as_deref().and_then(display_field);
    let id = manifest
        .full_name
        .as_deref()
        .and_then(display_field)
        .or(name)
        .or_else(|| path.file_stem()?.to_str())
        .unwrap_or_default();
    let normalized = id
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let package_id = PackageId::new(normalized)
        .map(|id| id.to_string())
        .unwrap_or_default();
    let declared = match (manifest.version_number, manifest.version) {
        (Some(a), Some(b)) if a != b => None,
        (a, b) => a.or(b),
    };
    let version = declared
        .and_then(|v| Version::new(v).ok())
        .map(|v| v.as_str().to_owned())
        .unwrap_or_default();
    let mut lines = Vec::new();
    let title = [name, author]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    if !title.is_empty() {
        lines.push(title);
    }
    if let Some(description) = manifest.description.as_deref().and_then(display_field) {
        lines.push(description.to_owned());
    }
    if let Some(deps) = manifest.dependencies {
        let names = deps
            .iter()
            .filter_map(|d| display_field(d))
            .take(8)
            .collect::<Vec<_>>();
        if !names.is_empty() {
            lines.push(format!("dependencies = {}", names.join(", ")));
        }
    }
    let details = if lines.is_empty() {
        String::new()
    } else {
        format!("manifest.json\n{}", lines.join("\n"))
    };
    LocalSuggestions {
        package_id,
        version,
        details,
    }
}

pub fn is_local_library(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["dll", "dylib", "so"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

fn library_name(path: &Path) -> Result<String, PackageError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(PackageError::InvalidArchive("invalid library filename"))?;
    validate_archive_path(name, false)
}

fn inspect_archive(path: &Path) -> Result<Vec<ArchiveEntryPreview>, PackageError> {
    preflight_archive(path)?;
    inspect_open_archive(ZipArchive::new(File::open(path)?)?)
}

/// Bound central-directory metadata before constructing ZipArchive, which keeps
/// the library's in-memory entry index bounded for hostile local archives.
fn preflight_archive(path: &Path) -> Result<(), PackageError> {
    const EOCD_SIGNATURE: u32 = 0x0605_4b50;
    const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
    const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
    const CENTRAL_FILE_SIGNATURE: u32 = 0x0201_4b50;
    const CENTRAL_DIRECTORY_SIGNATURE: u32 = 0x0505_4b50;
    const EOCD_FIXED_BYTES: usize = 22;
    const ZIP64_LOCATOR_BYTES: u64 = 20;
    const ZIP64_EOCD_FIXED_BYTES: u64 = 56;
    const MAX_COMMENT_BYTES: u64 = u16::MAX as u64;

    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    if file_len < EOCD_FIXED_BYTES as u64 {
        return Err(PackageError::InvalidArchive("end record is missing"));
    }
    let tail_len = file_len.min(EOCD_FIXED_BYTES as u64 + MAX_COMMENT_BYTES) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0; tail_len];
    file.read_exact(&mut tail)?;

    let candidates: Vec<usize> = (0..=tail.len() - EOCD_FIXED_BYTES)
        .rev()
        .filter(|offset| {
            read_u32(&tail[*offset..*offset + 4]) == Some(EOCD_SIGNATURE)
                && read_u16(&tail[*offset + 20..*offset + 22]).is_some_and(|comment| {
                    *offset + EOCD_FIXED_BYTES + usize::from(comment) == tail.len()
                })
        })
        .collect();
    if candidates.len() != 1 {
        return Err(PackageError::InvalidArchive(
            "end record is missing or ambiguous",
        ));
    }
    let eocd_offset = candidates[0];
    let eocd_absolute = tail_start + eocd_offset as u64;
    let eocd = &tail[eocd_offset..eocd_offset + EOCD_FIXED_BYTES];
    let disk_number =
        read_u16(&eocd[4..6]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let directory_disk =
        read_u16(&eocd[6..8]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let entries_on_disk =
        read_u16(&eocd[8..10]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let legacy_entry_count =
        read_u16(&eocd[10..12]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let legacy_directory_size =
        read_u32(&eocd[12..16]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    let legacy_directory_offset =
        read_u32(&eocd[16..20]).ok_or(PackageError::InvalidArchive("bad end record"))?;
    if disk_number != 0 || directory_disk != 0 || entries_on_disk != legacy_entry_count {
        return Err(PackageError::InvalidArchive(
            "multi-volume archives are unsupported",
        ));
    }

    let locator_offset = eocd_absolute.checked_sub(ZIP64_LOCATOR_BYTES);
    let mut locator = [0_u8; ZIP64_LOCATOR_BYTES as usize];
    let has_zip64_locator = if let Some(offset) = locator_offset {
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut locator)?;
        read_u32(&locator[..4]) == Some(ZIP64_LOCATOR_SIGNATURE)
    } else {
        false
    };

    let (entry_count, directory_size, directory_end) = if has_zip64_locator {
        let locator_absolute = locator_offset.ok_or(PackageError::InvalidArchive(
            "ZIP64 locator position is invalid",
        ))?;
        if read_u32(&locator[4..8]) != Some(0) || read_u32(&locator[16..20]) != Some(1) {
            return Err(PackageError::InvalidArchive(
                "multi-volume ZIP64 is unsupported",
            ));
        }
        let zip64_offset =
            read_u64(&locator[8..16]).ok_or(PackageError::InvalidArchive("bad ZIP64 locator"))?;
        let mut zip64_end = [0_u8; ZIP64_EOCD_FIXED_BYTES as usize];
        file.seek(SeekFrom::Start(zip64_offset))?;
        file.read_exact(&mut zip64_end)?;
        if read_u32(&zip64_end[..4]) != Some(ZIP64_EOCD_SIGNATURE) {
            return Err(PackageError::InvalidArchive("ZIP64 end record is invalid"));
        }
        let record_size = read_u64(&zip64_end[4..12])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let record_end = zip64_offset
            .checked_add(12)
            .and_then(|start| start.checked_add(record_size))
            .ok_or(PackageError::InvalidArchive("ZIP64 record size overflows"))?;
        if record_size < 44 || record_end != locator_absolute {
            return Err(PackageError::InvalidArchive(
                "ZIP64 end record size is invalid",
            ));
        }
        let disk_number = read_u32(&zip64_end[16..20])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let directory_disk = read_u32(&zip64_end[20..24])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let entries_on_disk = read_u64(&zip64_end[24..32])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let entry_count = read_u64(&zip64_end[32..40])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        let directory_size = read_u64(&zip64_end[40..48])
            .ok_or(PackageError::InvalidArchive("bad ZIP64 end record"))?;
        if disk_number != 0 || directory_disk != 0 || entries_on_disk != entry_count {
            return Err(PackageError::InvalidArchive(
                "multi-volume ZIP64 is unsupported",
            ));
        }
        if (legacy_entry_count != u16::MAX && u64::from(legacy_entry_count) != entry_count)
            || (legacy_directory_size != u32::MAX
                && u64::from(legacy_directory_size) != directory_size)
        {
            return Err(PackageError::InvalidArchive(
                "ZIP64 and legacy end records disagree",
            ));
        }
        (entry_count, directory_size, zip64_offset)
    } else {
        if legacy_entry_count == u16::MAX
            || legacy_directory_size == u32::MAX
            || legacy_directory_offset == u32::MAX
        {
            return Err(PackageError::InvalidArchive("ZIP64 locator is missing"));
        }
        (
            u64::from(legacy_entry_count),
            u64::from(legacy_directory_size),
            eocd_absolute,
        )
    };

    if entry_count == 0 {
        return Err(PackageError::InvalidArchive("archive has no entries"));
    }
    if entry_count > MAX_ARCHIVE_ENTRIES as u64 {
        return Err(PackageError::TooManyEntries);
    }
    if directory_size > MAX_CENTRAL_DIRECTORY_BYTES {
        return Err(PackageError::InvalidArchive(
            "central directory exceeds the metadata limit",
        ));
    }
    let directory_start =
        directory_end
            .checked_sub(directory_size)
            .ok_or(PackageError::InvalidArchive(
                "central directory bounds are invalid",
            ))?;
    let directory_limit =
        directory_start
            .checked_add(directory_size)
            .ok_or(PackageError::InvalidArchive(
                "central directory bounds overflow",
            ))?;
    if directory_limit != directory_end || directory_limit > file_len {
        return Err(PackageError::InvalidArchive(
            "central directory bounds are invalid",
        ));
    }

    file.seek(SeekFrom::Start(directory_start))?;
    let mut offset = directory_start;
    for _ in 0..entry_count {
        if offset
            .checked_add(46)
            .is_none_or(|end| end > directory_limit)
        {
            return Err(PackageError::InvalidArchive(
                "central directory entry is truncated",
            ));
        }
        let mut header = [0_u8; 46];
        file.read_exact(&mut header)?;
        if read_u32(&header[..4]) != Some(CENTRAL_FILE_SIGNATURE)
            || read_u16(&header[34..36]).is_none_or(|disk| disk != 0)
        {
            return Err(PackageError::InvalidArchive(
                "central directory entry is invalid",
            ));
        }
        let name_bytes = u64::from(read_u16(&header[28..30]).unwrap_or_default());
        let extra_bytes = u64::from(read_u16(&header[30..32]).unwrap_or_default());
        let comment_bytes = u64::from(read_u16(&header[32..34]).unwrap_or_default());
        let record_bytes = 46_u64 + name_bytes + extra_bytes + comment_bytes;
        offset = offset
            .checked_add(record_bytes)
            .ok_or(PackageError::InvalidArchive(
                "central directory entry size overflows",
            ))?;
        if offset > directory_limit {
            return Err(PackageError::InvalidArchive(
                "central directory entry is truncated",
            ));
        }
        file.seek(SeekFrom::Start(offset))?;
    }
    if offset < directory_limit {
        let mut signature = [0_u8; 6];
        file.read_exact(&mut signature)?;
        let signed_data_bytes = read_u16(&signature[4..6]).ok_or(PackageError::InvalidArchive(
            "bad central directory signature",
        ))?;
        let signature_end = offset.checked_add(6 + u64::from(signed_data_bytes)).ok_or(
            PackageError::InvalidArchive("central directory signature overflows"),
        )?;
        if read_u32(&signature[..4]) != Some(CENTRAL_DIRECTORY_SIGNATURE)
            || signature_end != directory_limit
        {
            return Err(PackageError::InvalidArchive(
                "central directory contains unsupported trailing data",
            ));
        }
        offset = signature_end;
    }
    if offset != directory_limit {
        return Err(PackageError::InvalidArchive(
            "central directory length is inconsistent",
        ));
    }
    Ok(())
}

fn read_u16(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn read_u64(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

fn inspect_open_archive<R: Read + Seek>(
    mut archive: ZipArchive<R>,
) -> Result<Vec<ArchiveEntryPreview>, PackageError> {
    if archive.is_empty() {
        return Err(PackageError::InvalidArchive("archive has no entries"));
    }
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(PackageError::TooManyEntries);
    }
    if archive.has_duplicate_names() {
        return Err(PackageError::InvalidArchive(
            "archive has duplicate entry names",
        ));
    }
    if archive.has_overlapping_entries()? {
        return Err(PackageError::InvalidArchive(
            "archive has overlapping entries",
        ));
    }

    let mut entries = Vec::with_capacity(archive.len());
    let mut paths = BTreeMap::<String, bool>::new();
    let mut total_bytes = 0_u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        if entry.encrypted() || entry.is_symlink() || (!entry.is_dir() && !entry.is_file()) {
            return Err(PackageError::UnsupportedEntry);
        }
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170000;
            if !matches!(file_type, 0 | 0o100000 | 0o040000)
                || (file_type == 0o040000 && !entry.is_dir())
                || (file_type == 0o100000 && !entry.is_file())
            {
                return Err(PackageError::UnsupportedEntry);
            }
        }
        let name = entry.name()?.clone();
        let path = validate_archive_path(&name, entry.is_dir())?;
        let folded_path = path.to_lowercase();
        if folded_path == OWNERSHIP_FILE.to_lowercase() {
            return Err(PackageError::InvalidArchive(
                "archive uses a reserved Waypoint ownership filename",
            ));
        }
        if paths.insert(folded_path.clone(), entry.is_dir()).is_some() {
            return Err(PackageError::InvalidArchive(
                "archive contains paths that collide on supported platforms",
            ));
        }
        if !entry.is_dir() {
            let size = entry.size();
            if size > MAX_FILE_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
            total_bytes = total_bytes
                .checked_add(size)
                .ok_or(PackageError::UncompressedLimitExceeded)?;
            if total_bytes > MAX_TOTAL_UNCOMPRESSED_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
        } else if entry.size() != 0 {
            return Err(PackageError::InvalidArchive(
                "directory entries must not contain file data",
            ));
        }
        entries.push(ArchiveEntryPreview {
            relative_path: path,
            uncompressed_bytes: entry.size(),
            is_directory: entry.is_dir(),
        });
    }

    for path in paths.keys() {
        let mut parent_path = Path::new(path.as_str()).parent();
        while let Some(ancestor_path) = parent_path {
            let ancestor_key = ancestor_path.to_string_lossy().to_lowercase();
            if paths
                .get(&ancestor_key)
                .is_some_and(|parent_is_directory| !parent_is_directory)
            {
                return Err(PackageError::InvalidArchive(
                    "a file path is also used as a directory",
                ));
            }
            parent_path = ancestor_path.parent();
        }
    }
    Ok(entries)
}

fn validate_archive_path(name: &str, is_directory: bool) -> Result<String, PackageError> {
    if name.is_empty()
        || name.len() > 1024
        || name.starts_with('/')
        || name.starts_with("\\\\")
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
    {
        return Err(PackageError::InvalidArchive("entry path is not portable"));
    }
    let trimmed = if is_directory {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    let components: Vec<_> = trimmed.split('/').collect();
    if components.is_empty()
        || components.len() > 32
        || components.iter().any(|component| {
            component.is_empty()
                || *component == "."
                || *component == ".."
                || component.len() > 255
                || component.ends_with('.')
                || component.ends_with(' ')
                || component
                    .chars()
                    .any(|character| matches!(character, '<' | '>' | '"' | '|' | '?' | '*'))
                || is_windows_reserved_name(component)
        })
    {
        return Err(PackageError::InvalidArchive(
            "entry path contains an unsafe component",
        ));
    }
    let path = components.join("/");
    validate_relative_path(&path)?;
    let enclosed = Path::new(&path);
    if enclosed.is_absolute()
        || !enclosed
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(PackageError::InvalidArchive(
            "entry path escapes its package",
        ));
    }
    Ok(path)
}

fn is_windows_reserved_name(component: &str) -> bool {
    let base = component
        .split('.')
        .next()
        .unwrap_or(component)
        .to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
}

fn extract_archive(
    archive_path: &Path,
    payload_directory: &Path,
    entries: &[ArchiveEntryPreview],
) -> Result<(Vec<OwnedFile>, Vec<String>), PackageError> {
    let mut archive = ZipArchive::new(File::open(archive_path)?)?;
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

fn create_directory_tree(root: &Path, destination: &Path) -> Result<(), PackageError> {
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
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err(PackageError::InvalidStorePath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&current)?,
            Err(error) => return Err(PackageError::Io(error)),
        }
    }
    Ok(())
}

fn safe_child(root: &Path, relative_path: &str) -> Result<PathBuf, PackageError> {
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
        if metadata.file_type().is_symlink() || (index + 1 < components.len() && !metadata.is_dir())
        {
            return Err(PackageError::InvalidStorePath);
        }
    }
    Ok(path)
}

fn validate_manifest(manifest: &OwnershipManifest) -> Result<(), PackageError> {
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

fn verify_package_tree(root: &Path, manifest: &OwnershipManifest) -> Result<(), PackageError> {
    ensure_real_directory(root)?;
    let expected: BTreeSet<_> = manifest
        .files
        .iter()
        .map(|file| file.relative_path.to_lowercase())
        .chain(std::iter::once(OWNERSHIP_FILE.to_lowercase()))
        .collect();
    let mut actual = BTreeSet::new();
    collect_tree_files(root, root, &mut actual)?;
    if actual != expected {
        return Err(PackageError::StagedPackageMismatch);
    }
    for file in &manifest.files {
        let path = safe_child(root, &file.relative_path)?;
        let (size, digest) = hash_path(&path, MAX_FILE_BYTES)?;
        if size != file.size_bytes || digest != file.sha256 {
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
    output: &mut BTreeSet<String>,
) -> Result<(), PackageError> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(PackageError::InvalidStorePath);
        }
        if metadata.is_dir() {
            collect_tree_files(root, &path, output)?;
        } else if metadata.is_file() {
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

fn read_manifest(directory: &Path) -> Result<OwnershipManifest, PackageError> {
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

fn modified_owned_files(
    directory: &Path,
    manifest: &OwnershipManifest,
) -> Result<Vec<String>, PackageError> {
    let mut modified = Vec::new();
    for file in &manifest.files {
        let path = safe_child(directory, &file.relative_path)?;
        let (size, digest) = hash_path(&path, MAX_FILE_BYTES)?;
        if size != file.size_bytes || digest != file.sha256 {
            modified.push(file.relative_path.clone());
        }
    }
    Ok(modified)
}

fn existing_owned_directories(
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

fn create_owned_directory(path: &Path) -> Result<(), PackageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(()),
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
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        Ok(())
    } else {
        Err(PackageError::InvalidStorePath)
    }
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, PackageError> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if size > limit {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn hash_path(path: &Path, limit: u64) -> Result<(u64, String), PackageError> {
    let file = File::open(path)?;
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

#[cfg(unix)]
fn sync_directory(directory: &Path) {
    if let Ok(file) = File::open(directory) {
        let _ = file.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_directory(_directory: &Path) {}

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
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = new_operation_id();
        let path = std::env::temp_dir().join(format!("waypoint-{name}-{unique}"));
        fs::create_dir(&path).expect("create temporary test directory");
        path
    }

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(cursor);
        for (name, contents) in entries {
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            writer.start_file(*name, options).expect("start zip entry");
            writer.write_all(contents).expect("write zip entry");
        }
        writer.finish().expect("finish zip archive").into_inner()
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        fs::write(path, make_zip(entries)).expect("write archive");
    }

    fn identity() -> (PackageId, Version) {
        (
            PackageId::new("sample-mod").expect("valid package ID"),
            Version::new("1.2.0+build.3").expect("valid version"),
        )
    }

    #[test]
    fn local_metadata_is_optional_and_conflicts_do_not_invent_versions() {
        let root = temp_dir("metadata");
        let path = root.join("bundle.zip");
        let read =
            || local_suggestions(&path, &PackageStore::review_archive(&path).expect("review"));
        let manifest = br#"{"name":"Example","FullName":"Studio-Example","version_number":"1.2.3","author":"Studio","dependencies":["Base-1"]}"#;
        write_zip(&path, &[("Example/manifest.json", manifest)]);
        let info = read();
        assert_eq!(info.package_id, "studio-example");
        assert_eq!(info.version, "1.2.3");
        assert!(info.details.contains("Base-1"));
        write_zip(
            &path,
            &[("a/manifest.json", manifest), ("b/manifest.json", manifest)],
        );
        assert_eq!(read().package_id, "bundle");
        assert!(read().version.is_empty());
        write_zip(
            &path,
            &[("manifest.json", br#"{"version":"1","version_number":"2"}"#)],
        );
        assert!(read().version.is_empty());
        write_zip(&path, &[("manifest.json", b"invalid json")]);
        assert!(read().version.is_empty());
        fs::remove_dir_all(root).expect("clean fixture");
    }

    #[test]
    fn loose_libraries_are_copied_only_after_matching_review() {
        for name in ["mod.DLL", "mod.dylib", "mod.so"] {
            let root = temp_dir("local-library");
            let path = root.join(name);
            fs::write(&path, b"original").expect("local package fixture");
            let store = PackageStore::open(root.join("managed")).expect("local package fixture");
            let preview = PackageStore::review_archive(&path).expect("local package fixture");
            let (id, version) = identity();
            fs::write(&path, b"modified").expect("local package fixture");
            assert!(
                store
                    .stage_archive(&path, &preview, id.clone(), version.clone())
                    .is_err()
            );
            fs::write(&path, b"original").expect("local package fixture");
            let staged = store
                .stage_archive(&path, &preview, id, version)
                .expect("local package fixture");
            let package = store.commit(staged).expect("local package fixture");
            assert_eq!(
                fs::read(package.installed_directory.join(name)).expect("local package fixture"),
                b"original"
            );
            assert!(path.is_file());
            fs::remove_dir_all(root).expect("local package fixture");
        }
    }

    #[test]
    fn review_stage_commit_and_uninstall_are_ownership_limited() {
        let root = temp_dir("package-store");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("Assets/mod.json", b"{\"enabled\":true}")]);
        let preview = PackageStore::review_archive(&archive_path).expect("review safe archive");
        assert_eq!(preview.entries.len(), 1);
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let (package_id, version) = identity();
        let staged = store
            .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
            .expect("stage reviewed archive");
        let committed = store.commit(staged).expect("commit immutable version");
        assert!(
            committed
                .installed_directory
                .join("Assets/mod.json")
                .is_file()
        );
        let result = store
            .uninstall(&package_id, &version)
            .expect("uninstall owned files");
        assert_eq!(result.removed_files, 1);
        assert!(!committed.installed_directory.exists());
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn identical_immutable_versions_can_be_reused_across_profiles() {
        let root = temp_dir("package-reuse");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("Assets/mod.json", b"{\"enabled\":true}")]);
        let preview = PackageStore::review_archive(&archive_path).expect("review archive");
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let (package_id, version) = identity();

        let first = store
            .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
            .expect("stage first version");
        let first_commit = store.commit(first).expect("commit first version");
        let second = store
            .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
            .expect("stage second copy");
        let (second_commit, reused) = store
            .commit_or_reuse(second)
            .expect("reuse identical immutable version");

        assert!(reused);
        assert_eq!(
            second_commit.installed_directory,
            first_commit.installed_directory
        );
        assert!(!second_commit.cleanup_pending);
        store
            .uninstall(&package_id, &version)
            .expect("remove test package");
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn discard_staged_removes_only_the_uncommitted_operation() {
        let root = temp_dir("discard-staged");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("Assets/mod.json", b"{}")]);
        let preview = PackageStore::review_archive(&archive_path).expect("review archive");
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let (package_id, version) = identity();
        let staged = store
            .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
            .expect("stage package");

        assert_eq!(
            store
                .pending_operations()
                .expect("list staging operations")
                .len(),
            1
        );
        let mut operation_ids = store.pending_operations().expect("list staging operations");
        let operation_id = operation_ids.remove(0);
        let mut summaries = store
            .pending_operation_summaries()
            .expect("list recovery summaries");
        let summary = summaries.remove(0);
        assert_eq!(summary.reason_code.as_deref(), Some("incomplete-staging"));
        let recovery = store
            .preview_pending_operation(&operation_id)
            .expect("preview incomplete package staging");
        assert_eq!(recovery.kind, "incomplete-staging");
        assert_eq!(recovery.package_id.as_ref(), Some(&package_id));
        assert_eq!(recovery.affected_files, vec!["Assets/mod.json".to_owned()]);
        assert!(!recovery.can_restore);
        store
            .discard_staged(staged)
            .expect("discard staged package");
        assert!(
            store
                .pending_operations()
                .expect("list staging operations")
                .is_empty()
        );
        assert!(!store.package_directory(&package_id, &version).exists());
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn catalog_download_streams_into_staging_and_is_extractable() {
        let root = temp_dir("catalog-stream");
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let archive = make_zip(&[("Assets/mod.json", b"{\"enabled\":true}")]);
        let expected_sha256 = sha256_hex(&archive);
        let (package_id, version) = identity();

        let staged = store
            .stage_catalog_download(
                package_id.clone(),
                version.clone(),
                archive.len() as u64,
                &expected_sha256,
                |writer| writer.write_all(&archive),
            )
            .expect("stream and stage reviewed catalog package");

        assert_eq!(staged.package_id, package_id);
        assert_eq!(staged.version, version);
        assert_eq!(staged.manifest.files.len(), 1);
        assert_eq!(staged.manifest.files[0].relative_path, "Assets/mod.json");
        assert!(
            store
                .root
                .join(".staging")
                .join(&staged.operation_id)
                .join("payload/Assets/mod.json")
                .is_file()
        );
        assert!(
            !store
                .root
                .join(".staging")
                .join(&staged.operation_id)
                .join("source.zip")
                .exists()
        );

        store
            .discard_staged(staged)
            .expect("discard staged package");
        assert!(
            store
                .pending_operations()
                .expect("list remaining operations")
                .is_empty()
        );
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn catalog_download_rejects_size_or_digest_mismatch_and_cleans_staging() {
        let root = temp_dir("catalog-integrity");
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let archive = make_zip(&[("mod.json", b"safe")]);
        let expected_sha256 = sha256_hex(&archive);
        let (package_id, version) = identity();

        let too_short = store.stage_catalog_download(
            package_id.clone(),
            version.clone(),
            archive.len() as u64 - 1,
            &expected_sha256,
            |writer| writer.write_all(&archive),
        );
        assert!(matches!(too_short, Err(PackageError::DownloadFailed(_))));
        assert!(
            store
                .pending_operations()
                .expect("read staging after size rejection")
                .is_empty()
        );

        let wrong_digest = "0".repeat(64);
        let rejected = store.stage_catalog_download(
            package_id,
            version,
            archive.len() as u64,
            &wrong_digest,
            |writer| writer.write_all(&archive),
        );
        assert!(matches!(rejected, Err(PackageError::IntegrityMismatch)));
        assert!(
            store
                .pending_operations()
                .expect("read staging after digest rejection")
                .is_empty()
        );
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn recovery_preview_allows_restore_only_for_verified_interrupted_uninstall() {
        let root = temp_dir("preview-uninstall");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("mod.json", b"original")]);
        let archive = PackageStore::review_archive(&archive_path).expect("review archive");
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let (package_id, version) = identity();
        let staged = store
            .stage_archive(&archive_path, &archive, package_id.clone(), version.clone())
            .expect("stage package");
        let committed = store.commit(staged).expect("commit package");

        let operation_id = "uninstall-test-1";
        let operation_path = store.root.join(".staging").join(operation_id);
        fs::rename(&committed.installed_directory, &operation_path)
            .expect("simulate interrupted uninstall move");
        let mut summaries = store
            .pending_operation_summaries()
            .expect("list recovery summaries");
        let summary = summaries.remove(0);
        assert_eq!(summary.kind, "interrupted-uninstall");
        assert!(summary.can_restore);
        assert_eq!(
            summary.reason_code.as_deref(),
            Some("verification-required")
        );
        let preview = store
            .preview_pending_operation(operation_id)
            .expect("preview interrupted uninstall");
        assert_eq!(preview.kind, "interrupted-uninstall");
        assert_eq!(preview.package_id.as_ref(), Some(&package_id));
        assert!(preview.can_restore);
        assert_eq!(preview.affected_files, vec!["mod.json".to_owned()]);

        store
            .restore_pending_uninstall(operation_id)
            .expect("restore verified package");
        assert!(store.package_directory(&package_id, &version).is_dir());
        assert!(store.pending_operations().expect("list pending").is_empty());
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn archive_change_after_review_is_rejected_and_staging_is_cleaned() {
        let root = temp_dir("review-change");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("mod.json", b"first")]);
        let preview = PackageStore::review_archive(&archive_path).expect("review archive");
        write_zip(&archive_path, &[("mod.json", b"changed")]);
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let (package_id, version) = identity();
        assert!(matches!(
            store.stage_archive(&archive_path, &preview, package_id, version),
            Err(PackageError::IntegrityMismatch)
        ));
        assert!(
            store
                .pending_operations()
                .expect("read pending state")
                .is_empty()
        );
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn traversal_and_windows_path_entries_are_rejected_before_extraction() {
        let root = temp_dir("unsafe-path");
        let archive_path = root.join("bad.zip");
        write_zip(&archive_path, &[("../escape.txt", b"unsafe")]);
        assert!(matches!(
            PackageStore::review_archive(&archive_path),
            Err(PackageError::InvalidArchive(_))
        ));
        write_zip(&archive_path, &[("C:/outside.txt", b"unsafe")]);
        assert!(matches!(
            PackageStore::review_archive(&archive_path),
            Err(PackageError::InvalidArchive(_))
        ));
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn file_and_directory_path_collisions_are_rejected_in_either_archive_order() {
        let root = temp_dir("path-collision");
        let archive_path = root.join("collision.zip");
        for entries in [
            vec![("node", b"file".as_slice()), ("node/child.txt", b"child")],
            vec![("node/child.txt", b"child".as_slice()), ("node", b"file")],
        ] {
            write_zip(&archive_path, &entries);
            assert!(matches!(
                PackageStore::review_archive(&archive_path),
                Err(PackageError::InvalidArchive(_))
            ));
        }
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn modified_owned_file_is_preserved_on_uninstall() {
        let root = temp_dir("modified-file");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("mod.json", b"original")]);
        let preview = PackageStore::review_archive(&archive_path).expect("review archive");
        let store = PackageStore::open(root.join("managed")).expect("open store");
        let (package_id, version) = identity();
        let staged = store
            .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
            .expect("stage archive");
        let committed = store.commit(staged).expect("commit package");
        fs::write(committed.installed_directory.join("mod.json"), b"user edit")
            .expect("change owned file");
        assert!(matches!(
            store.uninstall(&package_id, &version),
            Err(PackageError::ModifiedOwnedFiles(_))
        ));
        assert!(committed.installed_directory.join("mod.json").exists());
        fs::remove_dir_all(root).expect("clean test data");
    }

    #[test]
    fn interrupted_uninstall_can_restore_the_complete_owned_tree() {
        let root = temp_dir("restore-uninstall");
        let archive_path = root.join("mod.zip");
        write_zip(&archive_path, &[("mod.json", b"original")]);
        let preview = PackageStore::review_archive(&archive_path).expect("review archive");
        let store_root = root.join("managed");
        let store = PackageStore::open(&store_root).expect("open store");
        let (package_id, version) = identity();
        let staged = store
            .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
            .expect("stage archive");
        let committed = store.commit(staged).expect("commit package");
        let operation_id = format!("uninstall-{}", new_operation_id());
        let pending = store_root.join(".staging").join(&operation_id);
        fs::rename(&committed.installed_directory, &pending).expect("quarantine uninstall");

        assert_eq!(
            store
                .pending_operations()
                .expect("list recovery operations"),
            vec![operation_id.clone()]
        );
        store
            .restore_pending_uninstall(&operation_id)
            .expect("restore intact package");
        assert!(committed.installed_directory.join("mod.json").is_file());
        assert!(
            store
                .pending_operations()
                .expect("list remaining recovery operations")
                .is_empty()
        );
        fs::remove_dir_all(root).expect("clean test data");
    }
}
