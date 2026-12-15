use super::*;

impl PackageStore {
    /// List abandoned staging operations for the Recovery screen. This does not
    /// remove any files or mutate an active profile.
    pub fn pending_operations(&self) -> Result<Vec<String>, PackageError> {
        let staging = self.root.join(".staging");
        ensure_real_directory(&staging)?;
        let mut operations = Vec::new();
        for entry in fs::read_dir(staging)? {
            let entry = entry?;
            let metadata = match fs::symlink_metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(PackageError::Io(error)),
            };
            if !metadata.file_type().is_symlink()
                && metadata.is_file()
                && is_benign_os_metadata_file(&entry.file_name())
            {
                continue;
            }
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
        let mut summaries = Vec::new();
        for operation_id in self.pending_operations()? {
            if let Some(summary) = self.pending_operation_summary(&operation_id)? {
                summaries.push(summary);
            }
        }
        Ok(summaries)
    }

    /// Return one bounded manifest summary without hashing its tree.
    /// Returns `Ok(None)` if the staging directory disappeared concurrently.
    pub fn pending_operation_summary(
        &self,
        operation_id: &str,
    ) -> Result<Option<PendingOperationPreview>, PackageError> {
        match self.preview_pending_operation_internal(operation_id, false) {
            Ok(preview) => Ok(Some(preview)),
            Err(PackageError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(PackageError::PendingOperationNotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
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
                if fs::symlink_metadata(&operation)
                    .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                {
                    return Err(PackageError::PendingOperationNotFound(
                        operation_id.to_owned(),
                    ));
                }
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

    pub(super) fn package_directory(&self, package_id: &PackageId, version: &Version) -> PathBuf {
        self.root
            .join(package_id.as_str())
            .join(version_key(version.as_str()))
    }
}

fn is_benign_os_metadata_file(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        name == ".DS_Store"
            || name.eq_ignore_ascii_case("Thumbs.db")
            || name.eq_ignore_ascii_case("desktop.ini")
    })
}
