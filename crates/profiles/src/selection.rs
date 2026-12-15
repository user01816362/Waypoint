use super::*;

const MAX_RETAINED_SELECTION_FILES: usize = 32;

impl FileProfileStore {
    pub(super) fn active_profile_id_for(
        &self,
        target: &ProfileTarget,
    ) -> Result<Option<ProfileId>, ProfileStoreError> {
        Ok(self
            .active_profile_ids()?
            .get(&target.selection_key())
            .cloned()
            .flatten())
    }

    pub(super) fn active_profile_ids(
        &self,
    ) -> Result<BTreeMap<String, Option<ProfileId>>, ProfileStoreError> {
        let mut latest = BTreeMap::<String, ActiveSelection>::new();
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
            if record.document_version != PROFILE_DOCUMENT_VERSION
                || record.sequence != sequence
                || (!record.scope_key.is_empty() && !is_valid_profile_scope_key(&record.scope_key))
            {
                return Err(ProfileStoreError::CorruptStore(
                    "invalid active-profile record".into(),
                ));
            }
            // Older records omitted the scope and represented one global
            // selection. Migrate that selection to Unassigned only.
            let scope_key = if record.scope_key.is_empty() {
                ProfileTarget::Unassigned.selection_key()
            } else {
                record.scope_key.clone()
            };
            if latest
                .get(&scope_key)
                .is_none_or(|current| current.sequence < sequence)
            {
                latest.insert(scope_key, record);
            }
        }
        Ok(latest
            .into_iter()
            .map(|(scope, selection)| (scope, selection.profile_id))
            .collect())
    }

    pub(super) fn write_active_selection(
        &self,
        target: &ProfileTarget,
        profile_id: Option<ProfileId>,
    ) -> Result<(), ProfileStoreError> {
        target.validate()?;
        let sequence = self.next_selection_sequence()?;
        let record = ActiveSelection {
            document_version: PROFILE_DOCUMENT_VERSION,
            sequence,
            scope_key: target.selection_key(),
            profile_id,
        };
        write_immutable_json(
            &self.active_dir,
            &format!("selection-{sequence:020}.json"),
            &record,
        )?;
        self.prune_old_selections();
        Ok(())
    }

    fn prune_old_selections(&self) {
        let Ok(entries) = fs::read_dir(&self.active_dir) else {
            return;
        };
        let mut records = Vec::new();
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                continue;
            }
            let Ok(Some(sequence)) = selection_sequence_from_filename(&entry.file_name()) else {
                continue;
            };
            let path = entry.path();
            let Ok(record) = read_json::<ActiveSelection>(&path) else {
                continue;
            };
            if record.document_version != PROFILE_DOCUMENT_VERSION || record.sequence != sequence {
                continue;
            }
            let scope_key = if record.scope_key.is_empty() {
                ProfileTarget::Unassigned.selection_key()
            } else {
                record.scope_key
            };
            records.push((sequence, scope_key, path));
        }
        if records.len() <= MAX_RETAINED_SELECTION_FILES {
            return;
        }
        records.sort_unstable_by_key(|(sequence, _, _)| std::cmp::Reverse(*sequence));
        let mut latest_by_scope = BTreeMap::<String, u64>::new();
        for (sequence, scope_key, _) in &records {
            latest_by_scope
                .entry(scope_key.clone())
                .or_insert(*sequence);
        }
        let mut pruned = false;
        for (index, (sequence, scope_key, path)) in records.into_iter().enumerate() {
            let is_scope_latest = latest_by_scope.get(&scope_key) == Some(&sequence);
            if !is_scope_latest
                && index >= MAX_RETAINED_SELECTION_FILES
                && fs::remove_file(path).is_ok()
            {
                pruned = true;
            }
        }
        if pruned {
            fs_atomic::sync_directory(&self.active_dir);
        }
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
}
