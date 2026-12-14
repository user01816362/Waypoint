use super::*;

impl PackageStore {
    /// Atomically move a validated staged version into the manager-owned store.
    /// Versions are immutable and installed side by side, so rollback does not
    /// require overwriting or deleting another version.
    pub fn commit(&self, staged: StagedPackage) -> Result<CommitResult, PackageError> {
        self.commit_inner(&staged, false).map(|(result, _)| result)
    }

    /// Commit a staged version, reusing an existing version only when its
    /// validated ownership manifest and complete file tree are identical.
    pub fn commit_or_reuse(
        &self,
        staged: StagedPackage,
    ) -> Result<(CommitResult, bool), PackageError> {
        let result = self.commit_inner(&staged, true);
        if result.is_err() {
            // Consume only the failed staging operation. The installed version
            // stays intact and any cleanup failure remains visible in Recovery.
            let _ = self.discard_staged(staged);
        }
        result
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
        staged: &StagedPackage,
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
}
