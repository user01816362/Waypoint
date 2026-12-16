use super::*;

const MAX_STORED_PACKAGE_VERSIONS: usize = 10_000;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredPackageSummary {
    pub package_id: PackageId,
    pub version: Version,
    pub file_count: usize,
    pub total_bytes: u64,
}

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
        if !fs_atomic::is_non_symlink_directory(&parent_metadata) {
            return Err(PackageError::InvalidStorePath);
        }
        let directory = package_parent.join(version_key(version.as_str()));
        let metadata = match fs::symlink_metadata(&directory) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(PackageError::Io(error)),
        };
        if !fs_atomic::is_non_symlink_directory(&metadata) {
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
                if !allow_reuse || !fs_atomic::is_non_symlink_directory(&metadata) {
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

    /// Walk the manager-owned package store and return bounded, sorted
    /// summaries for every installed package version.
    pub fn list_installed_versions(&self) -> Result<Vec<StoredPackageSummary>, PackageError> {
        ensure_real_directory(&self.root)?;
        let mut versions = Vec::new();

        for package_entry in fs::read_dir(&self.root)? {
            let package_entry = package_entry?;
            let package_name_os = package_entry.file_name();
            let Some(package_name) = package_name_os.to_str() else {
                continue;
            };
            if package_name.starts_with('.') {
                continue;
            }
            let package_path = package_entry.path();
            let package_meta = fs::symlink_metadata(&package_path)?;
            if fs_atomic::is_non_symlink_regular_file(&package_meta) {
                continue;
            }
            if !fs_atomic::is_non_symlink_directory(&package_meta) {
                return Err(PackageError::InvalidStorePath);
            }

            for version_entry in fs::read_dir(&package_path)? {
                let version_entry = version_entry?;
                let version_name_os = version_entry.file_name();
                let Some(version_dir_name) = version_name_os.to_str() else {
                    continue;
                };
                if version_dir_name.starts_with('.') {
                    continue;
                }
                let version_path = version_entry.path();
                let version_meta = fs::symlink_metadata(&version_path)?;
                if fs_atomic::is_non_symlink_regular_file(&version_meta) {
                    continue;
                }
                if !fs_atomic::is_non_symlink_directory(&version_meta) {
                    return Err(PackageError::InvalidStorePath);
                }

                if versions.len() >= MAX_STORED_PACKAGE_VERSIONS {
                    return Err(PackageError::TooManyEntries);
                }

                let manifest = read_manifest(&version_path)?;
                if manifest.package_id.as_str() != package_name
                    || version_key(manifest.version.as_str()) != version_dir_name
                {
                    return Err(PackageError::OwnershipManifestInvalid);
                }
                let file_count = manifest.files.len();
                let total_bytes = manifest
                    .files
                    .iter()
                    .try_fold(0_u64, |acc, file| acc.checked_add(file.size_bytes))
                    .ok_or(PackageError::OwnershipManifestInvalid)?;
                versions.push(StoredPackageSummary {
                    package_id: manifest.package_id,
                    version: manifest.version,
                    file_count,
                    total_bytes,
                });
            }
        }

        versions.sort_by(|left, right| {
            left.package_id
                .cmp(&right.package_id)
                .then_with(|| left.version.cmp(&right.version))
        });
        Ok(versions)
    }

    /// Verify an installed package's ownership manifest and complete file tree,
    /// then return deployment descriptors for all non-manifest owned files.
    pub fn verified_deployment_entries(
        &self,
        id: &PackageId,
        version: &Version,
    ) -> Result<Vec<DeploymentFile>, PackageError> {
        let parent = self.root.join(id.as_str());
        ensure_real_directory(&parent)?;
        let directory = parent.join(version_key(version.as_str()));
        ensure_real_directory(&directory)?;
        let manifest = read_manifest(&directory)?;
        if manifest.package_id != *id || manifest.version != *version {
            return Err(PackageError::OwnershipManifestInvalid);
        }
        validate_manifest(&manifest)?;
        verify_package_tree(&directory, &manifest)?;

        let layout = PackageLayout::detect(&manifest.files);
        let mut seen_mapped = BTreeSet::new();
        let mut entries = Vec::with_capacity(manifest.files.len());
        for file in manifest.files {
            let Some(deploy_path) = layout.map_deploy_path(id, &file.relative_path) else {
                continue;
            };
            let normalized = validate_archive_path(&deploy_path, false)?;
            if normalized != deploy_path {
                return Err(PackageError::InvalidArchive(
                    "mapped deployment path is not normalized",
                ));
            }
            if !seen_mapped.insert(deploy_path.to_lowercase()) {
                return Err(PackageError::InvalidArchive(
                    "package contains files that map to colliding deployment paths",
                ));
            }
            let source_path = safe_child(&directory, &file.relative_path)?;
            entries.push(DeploymentFile {
                relative_path: deploy_path,
                source_path,
                expected_sha256: file.sha256,
                size_bytes: file.size_bytes,
            });
        }
        entries.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
        Ok(entries)
    }
}
