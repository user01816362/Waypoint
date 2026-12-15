use super::*;

impl FileProfileStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ProfileStoreError> {
        fs::create_dir_all(root.as_ref())?;
        let root = fs::canonicalize(root.as_ref())?;
        let profiles_dir = ensure_child_directory(&root, "profiles")?;
        let active_dir = ensure_child_directory(&root, "active")?;
        let sync_state_dir = ensure_child_directory(&root, "sync-state")?;
        Ok(Self {
            root,
            profiles_dir,
            active_dir,
            sync_state_dir,
        })
    }

    pub fn list(&self) -> Result<Vec<ProfileSummary>, ProfileStoreError> {
        let active_ids = self.active_profile_ids()?;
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
                    target: profile.target.clone(),
                    revision: latest.revision,
                    installed_package_count: profile.mods.len(),
                    enabled_package_count,
                    is_active: active_ids
                        .get(&profile.target.selection_key())
                        .and_then(Option::as_ref)
                        == Some(&profile.id),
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

    /// Deleted profile IDs remain reserved because their revision history is
    /// retained and IDs identify those immutable records.
    pub fn is_identifier_reserved(&self, id: &ProfileId) -> Result<bool, ProfileStoreError> {
        Ok(self.latest_revision(id)?.is_some())
    }

    pub fn create(&self, profile: Profile) -> Result<u64, ProfileStoreError> {
        let mut profile = profile;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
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
        let mut profile = profile;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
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

    pub fn set_target(
        &self,
        id: &ProfileId,
        target: ProfileTarget,
        expected_revision: u64,
    ) -> Result<u64, ProfileStoreError> {
        target.validate()?;
        let (mut profile, actual_revision) = self.get(id)?;
        if actual_revision != expected_revision {
            return Err(ProfileStoreError::RevisionConflict {
                expected: expected_revision,
                actual: actual_revision,
            });
        }
        if profile.target == target {
            return Ok(actual_revision);
        }

        let previous_target = profile.target.clone();
        let was_active = self.active_profile_id_for(&previous_target)?.as_ref() == Some(id);
        let target_has_active = self.active_profile_for(&target)?.is_some();
        let preselected_target = was_active && !target_has_active;
        if preselected_target {
            // Publish the new selection before the profile revision. Until the
            // revision commits, readers ignore this pointer because the profile
            // still belongs to its previous target.
            self.write_active_selection(&target, Some(id.clone()))?;
        }
        profile.target = target.clone();
        let revision = match self.save(profile, expected_revision) {
            Ok(revision) => revision,
            Err(error) => {
                if preselected_target {
                    let _ = self.write_active_selection(&target, None);
                }
                return Err(error);
            }
        };
        if was_active {
            // Failure to append the old-scope tombstone cannot undo the
            // committed move. active_profile_for also scrubs pointers whose
            // profile now belongs to another target.
            let _ = self.write_active_selection(&previous_target, None);
        }
        Ok(revision)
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
        let (profile, _) = self.get(id)?;
        let next = expected_revision.checked_add(1).ok_or_else(|| {
            ProfileStoreError::CorruptStore("profile revision counter overflowed".into())
        })?;
        self.write_revision(&ProfileRevision {
            document_version: PROFILE_DOCUMENT_VERSION,
            profile_id: id.clone(),
            revision: next,
            state: ProfileRevisionState::Deleted,
        })?;
        if self.active_profile_id_for(&profile.target)?.as_ref() == Some(id) {
            self.write_active_selection(&profile.target, None)?;
        }
        Ok(next)
    }

    pub fn select(&self, id: &ProfileId) -> Result<(), ProfileStoreError> {
        let (profile, _) = self.get(id)?;
        self.write_active_selection(&profile.target, Some(id.clone()))
    }

    pub fn active_profile(&self) -> Result<Option<(Profile, u64)>, ProfileStoreError> {
        self.active_profile_for(&ProfileTarget::Unassigned)
    }

    pub fn active_profile_for(
        &self,
        target: &ProfileTarget,
    ) -> Result<Option<(Profile, u64)>, ProfileStoreError> {
        match self.active_profile_id_for(target)? {
            Some(id) => match self.get(&id) {
                Ok((profile, revision)) if &profile.target == target => {
                    Ok(Some((profile, revision)))
                }
                Ok(_) | Err(ProfileStoreError::NotFound(_)) => {
                    self.write_active_selection(target, None)?;
                    Ok(None)
                }
                Err(error) => Err(error),
            },
            None => Ok(None),
        }
    }

    pub fn export(&self, id: &ProfileId) -> Result<Vec<u8>, ProfileStoreError> {
        let (mut profile, _) = self.get(id)?;
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        let bytes = serde_json::to_vec_pretty(&ProfileArchive {
            format_version: ARCHIVE_FORMAT_VERSION,
            profile,
        })?;
        ensure_size(bytes.len() as u64)?;
        Ok(bytes)
    }

    /// Collect package versions referenced across all stored profiles and their
    /// retained revision histories.
    ///
    /// Returns `(current_refs, history_only_refs)` where `current_refs` contains
    /// every `(PackageId, Version)` present in the latest non-deleted revision
    /// of any profile and `history_only_refs` contains versions that appear only
    /// in superseded revisions or deleted profiles (disjoint from `current_refs`).
    pub fn referenced_package_versions(
        &self,
    ) -> Result<(PackageVersionSet, PackageVersionSet), ProfileStoreError> {
        let mut current_refs = BTreeSet::new();
        let mut historical_refs = BTreeSet::new();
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
            let directory = self.profile_directory(&id)?;

            let mut revisions = Vec::new();
            for rev_entry in fs::read_dir(&directory)? {
                let rev_entry = rev_entry?;
                if rev_entry.file_type()?.is_symlink() {
                    return Err(ProfileStoreError::SymlinkRejected(rev_entry.path()));
                }
                let Some(revision) = revision_from_filename(&rev_entry.file_name())? else {
                    continue;
                };
                revisions.push(revision);
                if revisions.len() > MAX_REVISION_FILES {
                    return Err(ProfileStoreError::CorruptStore(
                        "too many profile revisions".into(),
                    ));
                }
            }
            let Some(&latest_revision) = revisions.iter().max() else {
                return Err(ProfileStoreError::CorruptStore(format!(
                    "profile directory {id} has no revisions"
                )));
            };

            for revision in revisions {
                let record = self.read_revision_file(&id, revision)?;
                if let ProfileRevisionState::Present(profile) = record.state {
                    let target_set = if revision == latest_revision {
                        &mut current_refs
                    } else {
                        &mut historical_refs
                    };
                    for (package_id, mod_entry) in profile.mods {
                        target_set.insert((package_id, mod_entry.version));
                    }
                }
            }
        }

        let history_only_refs = historical_refs
            .difference(&current_refs)
            .cloned()
            .collect();
        Ok((current_refs, history_only_refs))
    }
}
