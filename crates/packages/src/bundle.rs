//! Portable profile ZIPs. Archive names never become filesystem destinations.
//! The reviewed ownership documents map numbered blobs to package files.

use super::*;
use waypoint_domain::{PackageSource, Profile, fs_atomic, sha256_eq};
use zip::write::SimpleFileOptions;

const MAX_PROFILE: u64 = 8 * 1024 * 1024;
const MAX_PACKAGES: usize = 128;

#[derive(Clone, Debug, Serialize)]
pub struct BundlePreview {
    pub profile_json: String,
    pub sha256: String,
    pub packages: Vec<OwnershipManifest>,
    pub total_bytes: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BundleIndex {
    format_version: u32,
    packages: Vec<OwnershipManifest>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileDocument {
    format_version: u32,
    profile: Profile,
}

fn decode_profile(bytes: &[u8]) -> Result<Profile, PackageError> {
    if bytes.len() as u64 > MAX_PROFILE {
        return Err(PackageError::InvalidArchive("profile exceeds size limit"));
    }
    let document: ProfileDocument = serde_json::from_slice(bytes)?;
    if !matches!(document.format_version, 1 | 2) {
        return Err(PackageError::InvalidArchive("unsupported profile version"));
    }
    document.profile.validate()?;
    Ok(document.profile)
}

fn local_version<'a>(profile: &'a Profile, id: &PackageId) -> Result<&'a Version, PackageError> {
    profile
        .mods
        .get(id)
        .filter(|entry| matches!(&entry.source, PackageSource::Local { .. }))
        .map(|entry| &entry.version)
        .ok_or(PackageError::InvalidArchive(
            "package is not local to this profile",
        ))
}

fn check_index(index: &BundleIndex, profile: &Profile) -> Result<u64, PackageError> {
    if index.format_version != 1 || index.packages.len() > MAX_PACKAGES {
        return Err(PackageError::InvalidArchive(
            "unsupported bundle size or version",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut bytes = 0_u64;
    let mut entries = 2;
    for manifest in &index.packages {
        validate_manifest(manifest)?;
        if !ids.insert(&manifest.package_id)
            || local_version(profile, &manifest.package_id)? != &manifest.version
        {
            return Err(PackageError::OwnershipManifestInvalid);
        }
        entries += manifest.files.len() + manifest.directories.len();
        if entries > MAX_ARCHIVE_ENTRIES {
            return Err(PackageError::TooManyEntries);
        }
        for file in &manifest.files {
            bytes += file.size_bytes;
            if bytes > MAX_ARCHIVE_BYTES {
                return Err(PackageError::UncompressedLimitExceeded);
            }
        }
    }
    Ok(bytes)
}

fn check_file(file: &OwnedFile, actual: (u64, String)) -> Result<(), PackageError> {
    if actual.0 != file.size_bytes || !sha256_eq(&actual.1, &file.sha256) {
        return Err(PackageError::IntegrityMismatch);
    }
    Ok(())
}

impl PackageStore {
    fn bundle_directory(&self, id: &PackageId, version: &Version) -> PathBuf {
        self.root
            .join(id.as_str())
            .join(version_key(version.as_str()))
    }

    /// Publish a complete archive without overwriting a pre-existing destination.
    pub fn export_bundle(
        &self,
        path: &Path,
        profile_json: &[u8],
        profile: &Profile,
        selected: &[PackageId],
    ) -> Result<BundlePreview, PackageError> {
        if !path.is_absolute() || selected.len() > MAX_PACKAGES {
            return Err(PackageError::InvalidArchive(
                "invalid bundle destination or selection",
            ));
        }
        if &decode_profile(profile_json)? != profile {
            return Err(PackageError::IntegrityMismatch);
        }
        let mut index = BundleIndex {
            format_version: 1,
            packages: Vec::new(),
        };
        let mut remaining = MAX_OWNERSHIP_BYTES as u64;
        for id in selected {
            let version = local_version(profile, id)?;
            if !self.has_verified_version(id, version)? {
                return Err(PackageError::InvalidStorePath);
            }
            let root = self.bundle_directory(id, version);
            let manifest = read_manifest(&root)?;
            if &manifest.package_id != id || &manifest.version != version {
                return Err(PackageError::OwnershipManifestInvalid);
            }
            remaining = remaining
                .checked_sub(fs::metadata(root.join(OWNERSHIP_FILE))?.len())
                .ok_or(PackageError::OwnershipManifestInvalid)?;
            index.packages.push(manifest);
        }
        check_index(&index, profile)?;
        let metadata = serde_json::to_vec(&index)?;
        if metadata.len() > MAX_OWNERSHIP_BYTES {
            return Err(PackageError::OwnershipManifestInvalid);
        }
        let temp = path.with_file_name(format!(".waypoint-{}.tmp", new_operation_id()));
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| {
            let mut writer = zip::ZipWriter::new(output);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            writer.start_file("profile.json", options)?;
            writer.write_all(profile_json)?;
            writer.start_file("bundle.json", options)?;
            writer.write_all(&metadata)?;
            for manifest in &index.packages {
                let root = self.bundle_directory(&manifest.package_id, &manifest.version);
                for (number, file) in manifest.files.iter().enumerate() {
                    let child = safe_child(&root, &file.relative_path)?;
                    let input = fs_atomic::open_regular_file_nofollow(&child)?;
                    writer.start_file(
                        format!("packages/{}/{number}", manifest.package_id),
                        options,
                    )?;
                    check_file(file, copy_and_hash(input, &mut writer, file.size_bytes)?)?;
                }
            }
            writer.finish()?.sync_all()?;
            let preview = Self::preview_bundle(&temp)?;
            fs_atomic::publish_new_immutable_file(&temp, path)?;
            Ok(preview)
        })();
        let _ = fs::remove_file(&temp);
        result
    }

    pub fn preview_bundle(path: &Path) -> Result<BundlePreview, PackageError> {
        read_bundle(path, None, None)
    }

    /// Validate and stage every package before promoting any immutable version.
    /// The caller saves the reviewed profile only after successful promotion.
    pub fn import_bundle_packages(
        &self,
        path: &Path,
        expected_sha256: &str,
    ) -> Result<BundlePreview, PackageError> {
        let mut staging = BundleStaging {
            store: self,
            operations: Vec::new(),
        };
        let preview = read_bundle(path, Some(expected_sha256), Some(&mut staging))?;
        for (operation_id, manifest) in staging.operations.iter().zip(&preview.packages) {
            self.commit_or_reuse(StagedPackage {
                operation_id: operation_id.clone(),
                package_id: manifest.package_id.clone(),
                version: manifest.version.clone(),
                manifest: manifest.clone(),
            })?;
        }
        Ok(preview)
    }
}

struct BundleStaging<'a> {
    store: &'a PackageStore,
    operations: Vec<String>,
}

impl Drop for BundleStaging<'_> {
    fn drop(&mut self) {
        for id in &self.operations {
            let _ = fs::remove_dir_all(self.store.root.join(".staging").join(id));
        }
    }
}

impl BundleStaging<'_> {
    fn begin(&mut self, manifest: &OwnershipManifest) -> Result<PathBuf, PackageError> {
        let id = &manifest.package_id;
        let version = &manifest.version;
        if self.store.has_verified_version(id, version)?
            && read_manifest(&self.store.bundle_directory(id, version))? != *manifest
        {
            return Err(PackageError::AlreadyInstalled);
        }
        let operation = new_operation_id();
        let directory = self.store.root.join(".staging").join(&operation);
        fs::create_dir(&directory)?;
        self.operations.push(operation);
        let root = directory.join("payload");
        fs::create_dir(&root)?;
        let mut record = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(OWNERSHIP_FILE))?;
        record.write_all(&serde_json::to_vec(manifest)?)?;
        record.sync_all()?;
        for directory in &manifest.directories {
            create_directory_tree(&root, &root.join(directory))?;
        }
        Ok(root)
    }
}

fn read_bundle(
    path: &Path,
    expected: Option<&str>,
    mut staging: Option<&mut BundleStaging<'_>>,
) -> Result<BundlePreview, PackageError> {
    if !path.is_absolute() {
        return Err(PackageError::InvalidStorePath);
    }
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
    let mut input = fs_atomic::open_regular_file_nofollow(path)?;
    let (archive_bytes, archive_sha256) = copy_and_hash(&mut input, io::sink(), MAX_ARCHIVE_BYTES)?;
    if archive_bytes != file_size {
        return Err(PackageError::IntegrityMismatch);
    }
    if expected.is_some_and(|digest| !sha256_eq(digest, &archive_sha256)) {
        return Err(PackageError::IntegrityMismatch);
    }
    preflight_archive_file(&mut input)?;
    input.seek(SeekFrom::Start(0))?;
    let mut archive = ZipArchive::new(&mut input)?;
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
    let mut read_header = |index: usize, name: &str, limit: u64| -> Result<Vec<u8>, PackageError> {
        let entry = archive.by_index(index)?;
        if entry.encrypted() || entry.is_symlink() || !entry.is_file() {
            return Err(PackageError::UnsupportedEntry);
        }
        if validate_archive_path(entry.name()?.as_ref(), false)? != name || entry.size() > limit {
            return Err(PackageError::InvalidArchive("invalid bundle header"));
        }
        let mut data = Vec::new();
        let size = entry.size();
        if copy_and_hash(entry, &mut data, size)?.0 != size {
            return Err(PackageError::IntegrityMismatch);
        }
        Ok(data)
    };
    let profile_bytes = read_header(0, "profile.json", MAX_PROFILE)?;
    let profile = decode_profile(&profile_bytes)?;
    let index: BundleIndex =
        serde_json::from_slice(&read_header(1, "bundle.json", MAX_OWNERSHIP_BYTES as u64)?)?;
    let total_bytes = check_index(&index, &profile)?;
    let mut position = 2;
    for manifest in &index.packages {
        let root = staging
            .as_deref_mut()
            .map(|stage| stage.begin(manifest))
            .transpose()?;
        for (number, file) in manifest.files.iter().enumerate() {
            let entry = archive.by_index(position)?;
            position += 1;
            if entry.encrypted() || entry.is_symlink() || !entry.is_file() {
                return Err(PackageError::UnsupportedEntry);
            }
            if validate_archive_path(entry.name()?.as_ref(), false)?
                != format!("packages/{}/{number}", manifest.package_id)
                || entry.size() != file.size_bytes
            {
                return Err(PackageError::IntegrityMismatch);
            }
            if let Some(root) = &root {
                let output = root.join(&file.relative_path);
                if let Some(parent) = output.parent() {
                    create_directory_tree(root, parent)?;
                }
                let mut writer = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(output)?;
                check_file(file, copy_and_hash(entry, &mut writer, file.size_bytes)?)?;
                writer.sync_all()?;
            } else {
                check_file(file, copy_and_hash(entry, io::sink(), file.size_bytes)?)?;
            }
        }
        if let Some(root) = &root {
            verify_package_tree(root, manifest)?;
        }
    }
    if position != archive.len() {
        return Err(PackageError::IntegrityMismatch);
    }
    Ok(BundlePreview {
        profile_json: String::from_utf8(profile_bytes)
            .map_err(|_| PackageError::InvalidArchive("profile encoding"))?,
        sha256: archive_sha256,
        packages: index.packages,
        total_bytes,
    })
}
