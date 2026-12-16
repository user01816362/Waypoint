use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileFileConflict {
    pub relative_path: String,
    pub packages: Vec<PackageId>,
    pub winning_package_id: PackageId,
    pub identical_content: bool,
}

impl PackageStore {
    /// Verify that an installed package exists in the store with an intact
    /// ownership manifest and unmodified file tree.
    pub fn verify_installed_package(
        &self,
        id: &PackageId,
        version: &Version,
    ) -> Result<(), PackageError> {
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
        Ok(())
    }

    /// Detect overlapping file paths across enabled packages ordered in profile
    /// load order. Missing or corrupt packages are skipped gracefully so listing
    /// profile mods never fails.
    pub fn profile_file_conflicts(
        &self,
        enabled_load_order: &[(PackageId, Version)],
    ) -> Vec<ProfileFileConflict> {
        let mut by_path = BTreeMap::<String, (String, Vec<(PackageId, String)>)>::new();
        let mut seen_packages = BTreeSet::new();

        for (package_id, version) in enabled_load_order {
            if !seen_packages.insert(package_id.clone()) {
                continue;
            }
            let parent = self.root.join(package_id.as_str());
            if ensure_real_directory(&parent).is_err() {
                continue;
            }
            let directory = parent.join(version_key(version.as_str()));
            if ensure_real_directory(&directory).is_err() {
                continue;
            }
            let Ok(manifest) = read_manifest(&directory) else {
                continue;
            };
            if manifest.package_id != *package_id || manifest.version != *version {
                continue;
            }
            let layout = PackageLayout::detect(&manifest.files);
            for file in &manifest.files {
                let Some(deploy_path) = layout.map_deploy_path(package_id, &file.relative_path)
                else {
                    continue;
                };
                let folded = deploy_path.to_lowercase();
                let entry = by_path
                    .entry(folded)
                    .or_insert_with(|| (deploy_path, Vec::new()));
                if !entry.1.iter().any(|(owner, _)| owner == package_id) {
                    entry.1.push((package_id.clone(), file.sha256.clone()));
                }
            }
        }

        let mut conflicts = Vec::new();
        for (relative_path, owners) in by_path.into_values() {
            if owners.len() < 2 {
                continue;
            }
            let first_digest = &owners[0].1;
            let identical_content = owners
                .iter()
                .all(|(_, digest)| waypoint_domain::sha256_eq(first_digest, digest));
            let packages: Vec<PackageId> = owners.into_iter().map(|(id, _)| id).collect();
            let Some(winning_package_id) = packages.last().cloned() else {
                continue;
            };
            conflicts.push(ProfileFileConflict {
                relative_path,
                packages,
                winning_package_id,
                identical_content,
            });
        }
        conflicts
    }
}
