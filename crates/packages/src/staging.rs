use super::*;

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
        if !fs_atomic::is_non_symlink_regular_file(&metadata) {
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

    /// Allocate a fresh staging operation identifier so callers can track an
    /// in-flight staging directory before it is created on disk.
    pub fn reserve_operation_id(&self) -> String {
        new_operation_id()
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
        let operation_id = self.reserve_operation_id();
        self.stage_catalog_download_with_id(
            &operation_id,
            package_id,
            version,
            expected_archive_bytes,
            expected_sha256,
            download,
        )
    }

    /// Stream a catalog package directly into a caller-reserved staging
    /// operation directory, then verify its declared size and SHA-256 before
    /// reviewing and extracting it.
    pub fn stage_catalog_download_with_id<F, E>(
        &self,
        operation_id: &str,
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
        self.stage_catalog_download_with_id_optional_sha256(
            operation_id,
            package_id,
            version,
            expected_archive_bytes,
            Some(expected_sha256),
            download,
        )
    }

    /// Stream a catalog package from a `Read` source into a fresh staging
    /// operation directory, enforcing declared byte bounds and ZIP validation
    /// even when the upstream catalog omits a pre-download SHA-256 digest.
    pub fn stage_catalog_download_with_optional_sha256<R: Read>(
        &self,
        id: &PackageId,
        version: &Version,
        expected_archive_bytes: u64,
        expected_sha256: Option<&str>,
        mut reader: R,
    ) -> Result<StagedPackage, PackageError> {
        let operation_id = self.reserve_operation_id();
        self.stage_catalog_download_with_id_optional_sha256(
            &operation_id,
            id.clone(),
            version.clone(),
            expected_archive_bytes,
            expected_sha256,
            |writer| {
                io::copy(&mut reader, writer)?;
                Ok::<(), io::Error>(())
            },
        )
    }

    /// Stream a catalog package into a caller-reserved staging operation
    /// directory with an optional expected archive SHA-256 digest.
    pub fn stage_catalog_download_with_id_optional_sha256<F, E>(
        &self,
        operation_id: &str,
        package_id: PackageId,
        version: Version,
        expected_archive_bytes: u64,
        expected_sha256: Option<&str>,
        download: F,
    ) -> Result<StagedPackage, PackageError>
    where
        F: FnOnce(&mut dyn Write) -> Result<(), E>,
        E: fmt::Display,
    {
        validate_operation_id(operation_id)?;
        if operation_id.starts_with("uninstall-") {
            return Err(PackageError::InvalidOperationId);
        }
        if let Some(expected_sha256) = expected_sha256 {
            waypoint_domain::validate_sha256(expected_sha256)?;
        }
        if expected_archive_bytes == 0 {
            return Err(PackageError::InvalidArchive("archive is empty"));
        }
        if expected_archive_bytes > MAX_ARCHIVE_BYTES {
            return Err(PackageError::ArchiveTooLarge {
                actual: expected_archive_bytes,
                limit: MAX_ARCHIVE_BYTES,
            });
        }

        let staging_directory = self.root.join(".staging");
        let operation_directory = staging_directory.join(operation_id);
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
            if review.archive_bytes != expected_archive_bytes {
                return Err(PackageError::IntegrityMismatch);
            }
            if expected_sha256.is_some_and(|expected| {
                !waypoint_domain::sha256_eq(&review.archive_sha256, expected)
            }) {
                return Err(PackageError::IntegrityMismatch);
            }

            Self::finish_stage_archive(
                &archive_path,
                &review,
                package_id,
                version,
                operation_id,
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
        let mut archive_output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&archive_copy)?;
        let (archive_bytes, archive_sha256) = copy_and_hash(
            fs_atomic::open_regular_file_nofollow(archive_path)?,
            &mut archive_output,
            MAX_ARCHIVE_BYTES,
        )?;
        archive_output.sync_all()?;
        drop(archive_output);
        if archive_bytes != review.archive_bytes
            || !waypoint_domain::sha256_eq(&archive_sha256, &review.archive_sha256)
        {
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
            sync_directory(&payload);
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
}
