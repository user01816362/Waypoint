use super::*;

impl FileProfileStore {
    pub fn preview_import(&self, bytes: &[u8]) -> Result<ImportPreview, ProfileStoreError> {
        ensure_size(bytes.len() as u64)?;
        let archive: ProfileArchive = serde_json::from_slice(bytes)?;
        if !matches!(archive.format_version, 1 | ARCHIVE_FORMAT_VERSION) {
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
            source_target: archive.profile.target.clone(),
            profile: archive.profile,
            existing_revision,
        })
    }

    /// Preview an archive after the user-facing import flow has chosen a local
    /// destination scope. The original scope remains available for the review
    /// screen, while the committed profile receives only the explicit target.
    pub fn preview_import_for_target(
        &self,
        bytes: &[u8],
        target: ProfileTarget,
    ) -> Result<ImportPreview, ProfileStoreError> {
        target.validate()?;
        let mut preview = self.preview_import(bytes)?;
        preview.profile.target = target;
        preview.profile.schema_version = PROFILE_SCHEMA_VERSION;
        preview.profile.validate()?;
        Ok(preview)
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
                if let Some(deleted) = now {
                    let next = deleted.revision.checked_add(1).ok_or_else(|| {
                        ProfileStoreError::CorruptStore(
                            "profile revision counter overflowed".into(),
                        )
                    })?;
                    let mut profile = preview.profile;
                    profile.schema_version = PROFILE_SCHEMA_VERSION;
                    profile.validate()?;
                    self.write_revision(&ProfileRevision {
                        document_version: PROFILE_DOCUMENT_VERSION,
                        profile_id: archive_id.clone(),
                        revision: next,
                        state: ProfileRevisionState::Present(profile),
                    })?;
                    return Ok((archive_id, next));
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
                let base_revision = match (preview.existing_revision, now) {
                    (Some(existing), _) if existing == expected_revision => expected_revision,
                    (None, Some(deleted))
                        if expected_revision == 0 || expected_revision == deleted.revision =>
                    {
                        deleted.revision
                    }
                    _ => {
                        return Err(ProfileStoreError::InvalidResolution(
                            "replacement requires the revision shown in the import preview",
                        ));
                    }
                };
                let next = base_revision.checked_add(1).ok_or_else(|| {
                    ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
                })?;
                let mut profile = preview.profile;
                profile.schema_version = PROFILE_SCHEMA_VERSION;
                profile.validate()?;
                self.write_revision(&ProfileRevision {
                    document_version: PROFILE_DOCUMENT_VERSION,
                    profile_id: archive_id.clone(),
                    revision: next,
                    state: ProfileRevisionState::Present(profile),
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
        let ProfileRevisionState::Present(mut profile) = previous.state else {
            return Err(ProfileStoreError::InvalidResolution(
                "cannot restore a deleted revision",
            ));
        };
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        profile.validate()?;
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
}
