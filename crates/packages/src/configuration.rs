use super::*;

impl PackageStore {
    /// Only interpret a root-level, owned file. Imported profile references may
    /// have no local payload yet, so absence alone is not an error.
    pub fn configuration_schema(
        &self,
        id: &PackageId,
        version: &Version,
    ) -> Result<Option<Vec<u8>>, PackageError> {
        const NAME: &str = "waypoint.config.json";
        const LIMIT: u64 = 64 * 1024;
        let parent = self.root.join(id.as_str());
        let directory = parent.join(version_key(version.as_str()));
        let path = directory.join(NAME);
        for component in [&parent, &directory, &path] {
            let metadata = match fs::symlink_metadata(component) {
                Ok(value) => value,
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(err) => return Err(err.into()),
            };
            let valid = if component.as_path() == path.as_path() {
                fs_atomic::is_non_symlink_regular_file(&metadata) && metadata.len() <= LIMIT
            } else {
                fs_atomic::is_non_symlink_directory(&metadata)
            };
            if !valid {
                return Err(PackageError::InvalidStorePath);
            }
        }
        let manifest = read_manifest(&directory)?;
        let owned = manifest
            .files
            .iter()
            .find(|file| file.relative_path == NAME)
            .ok_or(PackageError::OwnershipManifestInvalid)?;
        let mut bytes = Vec::new();
        fs_atomic::open_regular_file_nofollow(&path)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if manifest.package_id != *id
            || manifest.version != *version
            || owned.size_bytes > LIMIT
            || owned.size_bytes != bytes.len() as u64
            || sha256_hex(&bytes) != owned.sha256
        {
            return Err(PackageError::IntegrityMismatch);
        }
        Ok(Some(bytes))
    }
}
