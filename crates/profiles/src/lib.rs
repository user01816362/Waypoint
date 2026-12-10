//! Persistent, isolated profiles with explicit import conflicts and revision history.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use waypoint_domain::{DomainError, IdentifierError, Profile, ProfileId};

const PROFILE_DOCUMENT_VERSION: u32 = 1;
const ARCHIVE_FORMAT_VERSION: u32 = 1;
pub const MAX_PROFILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PROFILE_COUNT: usize = 10_000;
const MAX_REVISION_FILES: usize = 100_000;
const MAX_PROFILE_HISTORY_REVISIONS: usize = 64;
const MAX_PROFILE_HISTORY_BYTES: u64 = 64 * 1024 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileSummary {
    pub id: ProfileId,
    pub name: String,
    pub revision: u64,
    pub installed_package_count: usize,
    pub enabled_package_count: usize,
    pub is_active: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileHistoryEntry {
    pub revision: u64,
    pub deleted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportPreview {
    profile: Profile,
    existing_revision: Option<u64>,
}

impl ImportPreview {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn existing_revision(&self) -> Option<u64> {
        self.existing_revision
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportResolution {
    UseArchiveId,
    KeepBoth(ProfileId),
    ReplaceExisting { expected_revision: u64 },
}

#[derive(Debug)]
pub enum ProfileStoreError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Domain(DomainError),
    Identifier(IdentifierError),
    TooLarge { actual: u64, limit: u64 },
    TooManyProfiles,
    NotFound(ProfileId),
    AlreadyExists(ProfileId),
    RevisionConflict { expected: u64, actual: u64 },
    InvalidResolution(&'static str),
    CorruptStore(String),
    SymlinkRejected(PathBuf),
}

impl std::fmt::Display for ProfileStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "profile storage failed: {error}"),
            Self::Json(error) => write!(formatter, "profile data is invalid: {error}"),
            Self::Domain(error) => write!(formatter, "profile data is invalid: {error}"),
            Self::Identifier(error) => write!(formatter, "profile identity is invalid: {error}"),
            Self::TooLarge { actual, limit } => {
                write!(
                    formatter,
                    "profile data is {actual} bytes; limit is {limit}"
                )
            }
            Self::TooManyProfiles => {
                formatter.write_str("profile storage contains too many profiles")
            }
            Self::NotFound(id) => write!(formatter, "profile {id} was not found"),
            Self::AlreadyExists(id) => write!(formatter, "profile {id} already exists"),
            Self::RevisionConflict { expected, actual } => write!(
                formatter,
                "profile changed since it was opened (expected revision {expected}, current revision {actual})"
            ),
            Self::InvalidResolution(reason) => write!(
                formatter,
                "profile import needs an explicit resolution: {reason}"
            ),
            Self::CorruptStore(reason) => {
                write!(formatter, "profile storage is inconsistent: {reason}")
            }
            Self::SymlinkRejected(path) => write!(
                formatter,
                "profile storage contains a symbolic link: {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ProfileStoreError {}

impl From<std::io::Error> for ProfileStoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for ProfileStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<DomainError> for ProfileStoreError {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

impl From<IdentifierError> for ProfileStoreError {
    fn from(error: IdentifierError) -> Self {
        Self::Identifier(error)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileRevision {
    document_version: u32,
    profile_id: ProfileId,
    revision: u64,
    state: ProfileRevisionState,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", content = "profile", rename_all = "kebab-case")]
enum ProfileRevisionState {
    Present(Profile),
    Deleted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActiveSelection {
    document_version: u32,
    sequence: u64,
    profile_id: Option<ProfileId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileArchive {
    format_version: u32,
    profile: Profile,
}

#[derive(Clone, Debug)]
struct LatestRevision {
    revision: u64,
    state: ProfileRevisionState,
}

/// A file-backed profile repository. Writes append immutable revisions under
/// `profiles/<id>/`; delete operations never traverse into a game installation.
pub struct FileProfileStore {
    root: PathBuf,
    profiles_dir: PathBuf,
    active_dir: PathBuf,
}

impl FileProfileStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ProfileStoreError> {
        fs::create_dir_all(root.as_ref())?;
        let root = fs::canonicalize(root.as_ref())?;
        let profiles_dir = ensure_child_directory(&root, "profiles")?;
        let active_dir = ensure_child_directory(&root, "active")?;
        Ok(Self {
            root,
            profiles_dir,
            active_dir,
        })
    }

    pub fn list(&self) -> Result<Vec<ProfileSummary>, ProfileStoreError> {
        let active_id = self.active_profile_id()?;
        let mut summaries = Vec::new();
        let mut profile_directory_count = 0;
        for entry in fs::read_dir(&self.profiles_dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            if !file_type.is_dir() {
                continue;
            }
            profile_directory_count += 1;
            if profile_directory_count > MAX_PROFILE_COUNT {
                return Err(ProfileStoreError::TooManyProfiles);
            }
            let name = entry.file_name().into_string().map_err(|_| {
                ProfileStoreError::CorruptStore("profile directory name is not UTF-8".into())
            })?;
            let id = ProfileId::new(name)?;
            let latest = self.latest_revision(&id)?.ok_or_else(|| {
                ProfileStoreError::CorruptStore(format!("profile directory {id} has no revisions"))
            })?;
            if let ProfileRevisionState::Present(profile) = latest.state {
                let enabled_package_count =
                    profile.mods.values().filter(|entry| entry.enabled).count();
                summaries.push(ProfileSummary {
                    id: profile.id.clone(),
                    name: profile.name,
                    revision: latest.revision,
                    installed_package_count: profile.mods.len(),
                    enabled_package_count,
                    is_active: active_id.as_ref() == Some(&profile.id),
                });
            }
        }
        summaries.sort_by_cached_key(|summary| summary.name.to_lowercase());
        Ok(summaries)
    }

    pub fn get(&self, id: &ProfileId) -> Result<(Profile, u64), ProfileStoreError> {
        let latest = self
            .latest_revision(id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        match latest.state {
            ProfileRevisionState::Present(profile) => Ok((profile, latest.revision)),
            ProfileRevisionState::Deleted => Err(ProfileStoreError::NotFound(id.clone())),
        }
    }

    pub fn create(&self, profile: Profile) -> Result<u64, ProfileStoreError> {
        profile.validate()?;
        let id = profile.id.clone();
        if self.latest_revision(&id)?.is_some() {
            return Err(ProfileStoreError::AlreadyExists(id));
        }
        let revision = ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id,
            revision: 1,
            state: ProfileRevisionState::Present(profile),
        };
        self.write_revision(&revision)?;
        Ok(1)
    }

    pub fn clone_profile(
        &self,
        source_id: &ProfileId,
        new_id: ProfileId,
        new_name: impl Into<String>,
    ) -> Result<Profile, ProfileStoreError> {
        let (mut profile, _) = self.get(source_id)?;
        profile.id = new_id;
        profile.name = new_name.into();
        profile.validate()?;
        self.create(profile.clone())?;
        Ok(profile)
    }

    pub fn save(&self, profile: Profile, expected_revision: u64) -> Result<u64, ProfileStoreError> {
        profile.validate()?;
        let id = profile.id.clone();
        let latest = self
            .latest_revision(&id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        if latest.revision != expected_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_revision,
                actual: latest.revision,
            });
        }
        if matches!(latest.state, ProfileRevisionState::Deleted) {
            return Err(ProfileStoreError::NotFound(id));
        }
        let next = expected_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id,
            revision: next,
            state: ProfileRevisionState::Present(profile),
        })?;
        Ok(next)
    }

    pub fn rename(
        &self,
        id: &ProfileId,
        name: impl Into<String>,
        expected_revision: u64,
    ) -> Result<u64, ProfileStoreError> {
        let (mut profile, _) = self.get(id)?;
        profile.name = name.into();
        self.save(profile, expected_revision)
    }

    pub fn delete(&self, id: &ProfileId, expected_revision: u64) -> Result<u64, ProfileStoreError> {
        let latest = self
            .latest_revision(id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        if latest.revision != expected_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_revision,
                actual: latest.revision,
            });
        }
        if matches!(latest.state, ProfileRevisionState::Deleted) {
            return Err(ProfileStoreError::NotFound(id.clone()));
        }
        let next = expected_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id.clone(),
            revision: next,
            state: ProfileRevisionState::Deleted,
        })?;
        if self.active_profile_id()?.as_ref() == Some(id) {
            self.write_active_selection(None)?;
        }
        Ok(next)
    }

    pub fn select(&self, id: &ProfileId) -> Result<(), ProfileStoreError> {
        self.get(id)?;
        self.write_active_selection(Some(id.clone()))
    }

    pub fn active_profile(&self) -> Result<Option<(Profile, u64)>, ProfileStoreError> {
        match self.active_profile_id()? {
            Some(id) => match self.get(&id) {
                Ok(profile) => Ok(Some(profile)),
                Err(ProfileStoreError::NotFound(_)) => Ok(None),
                Err(error) => Err(error),
            },
            None => Ok(None),
        }
    }

    pub fn export(&self, id: &ProfileId) -> Result<Vec<u8>, ProfileStoreError> {
        let (profile, _) = self.get(id)?;
        let bytes = serde_json::to_vec_pretty(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile,
        })?;
        ensure_size(bytes.len() as u64)?;
        Ok(bytes)
    }

    pub fn preview_import(&self, bytes: &[u8]) -> Result<ImportPreview, ProfileStoreError> {
        ensure_size(bytes.len() as u64)?;
        let archive: ProfileArchive = serde_json::from_slice(bytes)?;
        if archive.format_version != ARCHIVE_FORMAT_VERSION {
            return Err(ProfileStoreError::CorruptStore(
                "unsupported profile archive version".into(),
            ));
        }
        archive.profile.validate()?;
        let existing_revision = self
            .latest_revision(&archive.profile.id)?
            .filter(|latest| matches!(latest.state, ProfileRevisionState::Present(_)))
            .map(|latest| latest.revision);
        Ok(ImportPreview {
            profile: archive.profile,
            existing_revision,
        })
    }

    pub fn commit_import(
        &self,
        preview: ImportPreview,
        resolution: ImportResolution,
    ) -> Result<(ProfileId, u64), ProfileStoreError> {
        let archive_id = preview.profile.id.clone();
        let now = self.latest_revision(&archive_id)?;
        let current_revision = now
            .as_ref()
            .filter(|latest| matches!(latest.state, ProfileRevisionState::Present(_)))
            .map(|latest| latest.revision);
        if current_revision != preview.existing_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: preview.existing_revision.unwrap_or(0),
                actual: current_revision.unwrap_or(0),
            });
        }

        match resolution {
            ImportResolution::UseArchiveId => {
                if preview.existing_revision.is_some() {
                    return Err(ProfileStoreError::InvalidResolution(
                        "the profile ID already exists; choose replace or keep both",
                    ));
                }
                self.create(preview.profile)?;
                Ok((archive_id, 1))
            }
            ImportResolution::KeepBoth(new_id) => {
                if new_id == archive_id || self.latest_revision(&new_id)?.is_some() {
                    return Err(ProfileStoreError::InvalidResolution(
                        "choose a new, unused profile ID",
                    ));
                }
                let mut profile = preview.profile;
                profile.id = new_id.clone();
                profile.validate()?;
                self.create(profile)?;
                Ok((new_id, 1))
            }
            ImportResolution::ReplaceExisting { expected_revision } => {
                if preview.existing_revision != Some(expected_revision) {
                    return Err(ProfileStoreError::InvalidResolution(
                        "replacement requires the revision shown in the import preview",
                    ));
                }
                let next = expected_revision.checked_add(1).ok_or_else(|| {
                    ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
                })?;
                self.write_revision(&ProfileRevision {
                    document_version: PROFILE_DOCUMENT_VERSION,
                    profile_id: archive_id.clone(),
                    revision: next,
                    state: ProfileRevisionState::Present(preview.profile),
                })?;
                Ok((archive_id, next))
            }
        }
    }

    pub fn history(&self, id: &ProfileId) -> Result<Vec<ProfileHistoryEntry>, ProfileStoreError> {
        let directory = self.profile_directory(id)?;
        let mut revisions = Vec::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            let Some(revision) = revision_from_filename(&entry.file_name())? else {
                continue;
            };
            if revisions.len() >= MAX_REVISION_FILES {
                return Err(ProfileStoreError::CorruptStore(
                    "too many profile revisions".into(),
                ));
            }
            revisions.push(revision);
        }
        revisions.sort_unstable_by(|left, right| right.cmp(left));
        revisions.truncate(MAX_PROFILE_HISTORY_REVISIONS);
        revisions.reverse();
        let mut history = Vec::with_capacity(revisions.len());
        for revision in revisions {
            let record = self.read_revision_file(id, revision)?;
            history.push(ProfileHistoryEntry {
                revision,
                deleted: matches!(record.state, ProfileRevisionState::Deleted),
            });
        }
        Ok(history)
    }

    pub fn restore(
        &self,
        id: &ProfileId,
        source_revision: u64,
        expected_current_revision: u64,
    ) -> Result<u64, ProfileStoreError> {
        let current = self
            .latest_revision(id)?
            .ok_or_else(|| ProfileStoreError::NotFound(id.clone()))?;
        if current.revision != expected_current_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_current_revision,
                actual: current.revision,
            });
        }
        let previous = self.read_revision_file(id, source_revision)?;
        let ProfileRevisionState::Present(profile) = previous.state else {
            return Err(ProfileStoreError::InvalidResolution(
                "cannot restore a deleted revision",
            ));
        };
        let next = expected_current_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id.clone(),
            revision: next,
            state: ProfileRevisionState::Present(profile),
        })?;
        Ok(next)
    }

    fn active_profile_id(&self) -> Result<Option<ProfileId>, ProfileStoreError> {
        let mut latest: Option<ActiveSelection> = None;
        let mut count = 0;
        for entry in fs::read_dir(&self.active_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            let Some(sequence) = selection_sequence_from_filename(&entry.file_name())? else {
                continue;
            };
            count += 1;
            if count > MAX_REVISION_FILES {
                return Err(ProfileStoreError::CorruptStore(
                    "too many active-profile records".into(),
                ));
            }
            let record: ActiveSelection = read_json(&entry.path())?;
            if record.document_version != PROFILE_DOCUMENT_VERSION || record.sequence != sequence {
                return Err(ProfileStoreError::CorruptStore(
                    "invalid active-profile record".into(),
                ));
            }
            if latest
                .as_ref()
                .is_none_or(|current| current.sequence < sequence)
            {
                latest = Some(record);
            }
        }
        Ok(latest.and_then(|selection| selection.profile_id))
    }

    fn write_active_selection(
        &self,
        profile_id: Option<ProfileId>,
    ) -> Result<(), ProfileStoreError> {
        let sequence = self.next_selection_sequence()?;
        let record = ActiveSelection {
            document_version: PROFILE_DOCUMENT_VERSION,
            sequence,
            profile_id,
        };
        write_immutable_json(
            &self.active_dir,
            &format!("selection-{sequence:020}.json"),
            &record,
        )
    }

    fn next_selection_sequence(&self) -> Result<u64, ProfileStoreError> {
        let mut maximum = 0;
        let mut count = 0;
        for entry in fs::read_dir(&self.active_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            if let Some(sequence) = selection_sequence_from_filename(&entry.file_name())? {
                count += 1;
                if count > MAX_REVISION_FILES {
                    return Err(ProfileStoreError::CorruptStore(
                        "too many active-profile records".into(),
                    ));
                }
                maximum = maximum.max(sequence);
            }
        }
        maximum.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("active-profile sequence counter overflowed".into())
        })
    }

    fn latest_revision(&self, id: &ProfileId) -> Result<Option<LatestRevision>, ProfileStoreError> {
        let directory = self.profile_directory(id)?;
        if !directory.exists() {
            return Ok(None);
        }
        let mut latest_revision = None;
        let mut count = 0;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                return Err(ProfileStoreError::SymlinkRejected(entry.path()));
            }
            let Some(revision) = revision_from_filename(&entry.file_name())? else {
                continue;
            };
            count += 1;
            if count > MAX_REVISION_FILES {
                return Err(ProfileStoreError::CorruptStore(
                    "too many profile revisions".into(),
                ));
            }
            latest_revision =
                Some(latest_revision.map_or(revision, |current: u64| current.max(revision)));
        }
        latest_revision
            .map(|revision| {
                self.read_revision_file(id, revision)
                    .map(|record| LatestRevision {
                        revision,
                        state: record.state,
                    })
            })
            .transpose()
    }

    fn read_revision_file(
        &self,
        id: &ProfileId,
        revision: u64,
    ) -> Result<ProfileRevision, ProfileStoreError> {
        let path = self
            .profile_directory(id)?
            .join(revision_filename(revision));
        let record: ProfileRevision = read_json(&path)?;
        if record.document_version != PROFILE_DOCUMENT_VERSION
            || record.revision != revision
            || &record.profile_id != id
        {
            return Err(ProfileStoreError::CorruptStore(format!(
                "revision {revision} does not match its profile directory"
            )));
        }
        if let ProfileRevisionState::Present(profile) = &record.state {
            profile.validate()?;
            if &profile.id != id {
                return Err(ProfileStoreError::CorruptStore(format!(
                    "profile identity does not match revision {revision}"
                )));
            }
        }
        Ok(record)
    }

    fn profile_directory(&self, id: &ProfileId) -> Result<PathBuf, ProfileStoreError> {
        let path = self.profiles_dir.join(id.as_str());
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error.into()),
        };
        if metadata.file_type().is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(path));
        }
        if !metadata.is_dir() {
            return Err(ProfileStoreError::CorruptStore(
                "profile path is not a directory".into(),
            ));
        }
        let canonical = fs::canonicalize(&path)?;
        if !canonical.starts_with(&self.root) {
            return Err(ProfileStoreError::CorruptStore(
                "profile path escaped the profile store".into(),
            ));
        }
        Ok(canonical)
    }

    fn write_revision(&self, record: &ProfileRevision) -> Result<(), ProfileStoreError> {
        let directory = self.profile_directory(&record.profile_id)?;
        if !directory.exists() {
            match fs::create_dir(&directory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        let directory = self.profile_directory(&record.profile_id)?;
        let serialized_size = serde_json::to_vec(record)?.len() as u64;
        ensure_size(serialized_size)?;
        prune_profile_history(&directory, serialized_size)?;
        let filename = revision_filename(record.revision);
        write_immutable_json(&directory, &filename, record)
    }
}

fn prune_profile_history(
    directory: &Path,
    next_revision_bytes: u64,
) -> Result<(), ProfileStoreError> {
    let mut revisions = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = entry.file_type()?;
        if metadata.is_symlink() {
            return Err(ProfileStoreError::SymlinkRejected(entry.path()));
        }
        let Some(revision) = revision_from_filename(&entry.file_name())? else {
            continue;
        };
        revisions.push((revision, entry.metadata()?.len(), entry.path()));
        if revisions.len() > MAX_REVISION_FILES {
            return Err(ProfileStoreError::CorruptStore(
                "too many profile revisions".into(),
            ));
        }
    }
    revisions.sort_unstable_by_key(|revision| std::cmp::Reverse(revision.0));

    let mut retained_count = 0;
    let mut retained_bytes = 0_u64;
    let max_previous_count = MAX_PROFILE_HISTORY_REVISIONS.saturating_sub(1);
    let max_previous_bytes = MAX_PROFILE_HISTORY_BYTES.saturating_sub(next_revision_bytes);
    for (_, file_bytes, path) in revisions {
        let next_total = retained_bytes.checked_add(file_bytes);
        let keep = retained_count < max_previous_count
            && next_total.is_some_and(|total| total <= max_previous_bytes);
        if keep {
            retained_count += 1;
            retained_bytes = next_total.unwrap_or(retained_bytes);
        } else {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn ensure_child_directory(root: &Path, name: &str) -> Result<PathBuf, ProfileStoreError> {
    let path = root.join(name);
    match fs::create_dir(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path));
    }
    if !metadata.is_dir() {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} is not a directory",
            path.display()
        )));
    }
    let canonical = fs::canonicalize(&path)?;
    if !canonical.starts_with(root) {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} escaped the profile store",
            path.display()
        )));
    }
    Ok(canonical)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, ProfileStoreError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(ProfileStoreError::SymlinkRejected(path.to_path_buf()));
    }
    if !metadata.is_file() {
        return Err(ProfileStoreError::CorruptStore(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    ensure_size(metadata.len())?;
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
    ensure_size(bytes.len() as u64)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn write_immutable_json<T: Serialize>(
    directory: &Path,
    filename: &str,
    value: &T,
) -> Result<(), ProfileStoreError> {
    let destination = directory.join(filename);
    if destination.exists() {
        return Err(ProfileStoreError::CorruptStore(format!(
            "immutable record already exists: {}",
            destination.display()
        )));
    }
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure_size(bytes.len() as u64)?;
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!(".waypoint-{}-{sequence}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let write_result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    if let Err(error) = fs::hard_link(&temporary, &destination) {
        let _ = fs::remove_file(&temporary);
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(ProfileStoreError::CorruptStore(format!(
                "immutable record already exists: {}",
                destination.display()
            )));
        }
        return Err(error.into());
    }
    let _ = fs::remove_file(temporary);
    Ok(())
}

fn ensure_size(actual: u64) -> Result<(), ProfileStoreError> {
    if actual > MAX_PROFILE_BYTES {
        return Err(ProfileStoreError::TooLarge {
            actual,
            limit: MAX_PROFILE_BYTES,
        });
    }
    Ok(())
}

fn revision_filename(revision: u64) -> String {
    format!("revision-{revision:020}.json")
}

fn revision_from_filename(name: &std::ffi::OsStr) -> Result<Option<u64>, ProfileStoreError> {
    let Some(name) = name.to_str() else {
        return Ok(None);
    };
    let Some(number) = name
        .strip_prefix("revision-")
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return Ok(None);
    };
    number
        .parse::<u64>()
        .map(Some)
        .map_err(|_| ProfileStoreError::CorruptStore("profile revision filename is invalid".into()))
}

fn selection_sequence_from_filename(
    name: &std::ffi::OsStr,
) -> Result<Option<u64>, ProfileStoreError> {
    let Some(name) = name.to_str() else {
        return Ok(None);
    };
    let Some(number) = name
        .strip_prefix("selection-")
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return Ok(None);
    };
    number
        .parse::<u64>()
        .map(Some)
        .map_err(|_| ProfileStoreError::CorruptStore("active selection filename is invalid".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };
    use waypoint_domain::{CatalogId, ModEntry, PackageSource, Version};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "waypoint-profile-tests-{}-{timestamp}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn profile(id: &str, name: &str) -> Profile {
        Profile::new(ProfileId::new(id).expect("valid ID"), name).expect("valid profile")
    }

    fn store(directory: &TestDirectory) -> FileProfileStore {
        FileProfileStore::open(&directory.0).expect("open profile store")
    }

    #[test]
    fn profile_revisions_are_persisted_and_stale_writes_conflict() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        assert_eq!(store.create(profile("main", "Main")).expect("create"), 1);
        let (mut loaded, revision) = store.get(&id).expect("read profile");
        loaded.name = "Updated".to_owned();
        assert_eq!(store.save(loaded.clone(), revision).expect("save"), 2);
        assert!(matches!(
            store.save(loaded, revision),
            Err(ProfileStoreError::RevisionConflict { .. })
        ));
        assert_eq!(store.get(&id).expect("read latest").0.name, "Updated");
        let reopened = FileProfileStore::open(&directory.0).expect("reopen store");
        assert_eq!(reopened.get(&id).expect("read after reopen").1, 2);
    }

    #[test]
    fn imports_preview_collisions_and_require_an_explicit_choice() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Original")).expect("create");
        let archive = serde_json::to_vec(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile: profile("main", "Imported"),
        })
        .expect("serialize archive");
        let preview = store.preview_import(&archive).expect("preview");
        assert_eq!(preview.existing_revision(), Some(1));
        assert!(matches!(
            store.commit_import(preview.clone(), ImportResolution::UseArchiveId),
            Err(ProfileStoreError::InvalidResolution(_))
        ));
        let (imported_id, revision) = store
            .commit_import(
                preview,
                ImportResolution::ReplaceExisting {
                    expected_revision: 1,
                },
            )
            .expect("explicit replace");
        assert_eq!(imported_id, id);
        assert_eq!(revision, 2);
        assert_eq!(store.get(&id).expect("read").0.name, "Imported");
    }

    #[test]
    fn keep_both_creates_a_separate_profile_and_leaves_source_unchanged() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        store.create(profile("main", "Original")).expect("create");
        let archive = store
            .export(&ProfileId::new("main").expect("valid ID"))
            .expect("export");
        let preview = store.preview_import(&archive).expect("preview");
        let copy = ProfileId::new("main-copy").expect("valid ID");
        store
            .commit_import(preview, ImportResolution::KeepBoth(copy.clone()))
            .expect("keep both");
        assert_eq!(store.get(&copy).expect("copy exists").0.name, "Original");
        assert_eq!(store.list().expect("list").len(), 2);
    }

    #[test]
    fn restore_appends_a_new_revision_without_erasing_history() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Before")).expect("create");
        store.rename(&id, "After", 1).expect("rename");
        assert_eq!(store.restore(&id, 1, 2).expect("restore"), 3);
        assert_eq!(store.get(&id).expect("read").0.name, "Before");
        assert_eq!(store.history(&id).expect("history").len(), 3);
    }

    #[test]
    fn profile_history_keeps_a_bounded_recent_window() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Revision 1")).expect("create");
        for revision in 1..=MAX_PROFILE_HISTORY_REVISIONS + 4 {
            store
                .rename(&id, format!("Revision {}", revision + 1), revision as u64)
                .expect("save next revision");
        }
        let history = store.history(&id).expect("read recent history");
        assert_eq!(history.len(), MAX_PROFILE_HISTORY_REVISIONS);
        assert!(history[0].revision > 1);
        assert_eq!(
            store.get(&id).expect("read latest").1,
            (MAX_PROFILE_HISTORY_REVISIONS + 5) as u64
        );
    }

    #[test]
    fn deleting_a_profile_does_not_touch_sibling_game_data() {
        let directory = TestDirectory::new();
        let outside = directory.0.join("game-save.dat");
        fs::write(&outside, b"player save").expect("write sentinel");
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Main")).expect("create");
        store.delete(&id, 1).expect("delete profile");
        assert_eq!(fs::read(outside).expect("save remains"), b"player save");
        assert!(store.get(&id).is_err());
    }

    #[test]
    fn selecting_and_deleting_the_active_profile_clears_selection() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let id = ProfileId::new("main").expect("valid ID");
        store.create(profile("main", "Main")).expect("create");
        store.select(&id).expect("select");
        assert!(store.active_profile().expect("active query").is_some());
        store.delete(&id, 1).expect("delete");
        assert!(store.active_profile().expect("active query").is_none());
    }

    #[test]
    fn profile_mod_state_serializes_dependency_and_update_preferences() {
        let directory = TestDirectory::new();
        let store = store(&directory);
        let mut profile = profile("main", "Main");
        let package = waypoint_domain::PackageId::new("sample-mod").expect("valid package ID");
        profile.upsert_mod(
            package,
            ModEntry {
                version: Version::new("1.0.0").expect("version"),
                enabled: true,
                source: PackageSource::Catalog {
                    catalog_id: CatalogId::new("official").expect("catalog"),
                },
                dependencies: Vec::new(),
                pinned_version: Some(Version::new("1.0.0").expect("version")),
                ignored_version: None,
            },
        );
        profile.validate().expect("valid profile");
        store.create(profile).expect("create");
        assert_eq!(store.list().expect("list")[0].enabled_package_count, 1);
    }
}
