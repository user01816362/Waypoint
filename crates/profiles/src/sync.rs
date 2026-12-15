use super::*;

impl FileProfileStore {
    /// Synchronize one profile with an explicitly selected local folder.
    /// This operation never modifies game files and refuses divergent edits.
    pub fn sync_to_folder(
        &self,
        id: &ProfileId,
        selected_folder: impl AsRef<Path>,
    ) -> Result<FolderSyncOutcome, ProfileStoreError> {
        self.get(id)?;
        let (folder, folder_key, shared_path, state_path, lock_path) =
            self.folder_sync_paths(id, selected_folder.as_ref())?;
        let lock = acquire_sync_lock(lock_path)?;
        let (local_profile, local_revision) = self.get(id)?;
        let local_profile_hash = profile_digest(&local_profile)?;
        let shared = read_shared_archive(&folder, &shared_path, id)?;
        let state = read_sync_state(&state_path, id, &folder_key)?;
        if let Some(shared) = shared.as_ref().filter(|shared| {
            shared.archive.profile.target != local_profile.target
                && !(state.is_some() && shared.archive.profile.target == ProfileTarget::Unassigned)
        }) {
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        }

        let Some(shared) = shared else {
            if let Some(state) = state {
                let pending = pending_shared_branches(
                    &folder,
                    id,
                    state.shared_revision,
                    &state.shared_profile_sha256,
                )?;
                let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
                let shared_copy =
                    write_conflict_copy(&folder, id, "shared", &state.shared_profile)?;
                for branch in pending.branches {
                    write_conflict_copy(&folder, id, "shared", &branch.profile)?;
                }
                return Ok(FolderSyncOutcome::Conflict {
                    shared_revision: Some(state.shared_revision),
                    local_copy,
                    shared_copy: Some(shared_copy),
                });
            }
            let pending = pending_shared_branches(&folder, id, 0, &local_profile_hash)?;
            if !pending.branches.is_empty() {
                let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
                let mut shared_copy = None;
                for branch in pending.branches {
                    let copy = write_conflict_copy(&folder, id, "shared", &branch.profile)?;
                    if shared_copy.is_none() {
                        shared_copy = Some(copy);
                    }
                }
                return Ok(FolderSyncOutcome::Conflict {
                    shared_revision: None,
                    local_copy,
                    shared_copy,
                });
            }
            let next_shared_revision =
                pending.highest_revision.checked_add(1).ok_or_else(|| {
                    ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                })?;
            let archive = new_sync_archive(next_shared_revision, local_profile)?;
            let archive_bytes = serialize_sync_archive(&archive)?;
            install_shared_archive(&folder, &shared_path, None, &archive_bytes)?;
            let shared_hash = bytes_digest(&archive_bytes);
            let state =
                new_folder_sync_state(id, folder_key, local_profile_hash, shared_hash, &archive)?;
            write_sync_state(&state_path, &state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Published {
                shared_revision: next_shared_revision,
            });
        };

        let shared_hash = bytes_digest(&shared.bytes);
        let mut mapped_shared_profile = shared.archive.profile.clone();
        mapped_shared_profile.target = local_profile.target.clone();
        mapped_shared_profile.schema_version = local_profile.schema_version;
        let mapped_shared_profile_hash = profile_digest(&mapped_shared_profile)?;
        let pending = pending_shared_branches(
            &folder,
            id,
            shared.archive.shared_revision,
            &shared.archive.profile_sha256,
        )?;
        if !pending.branches.is_empty() {
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            for branch in pending.branches {
                write_conflict_copy(&folder, id, "shared", &branch.profile)?;
            }
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        }
        let Some(state) = state else {
            if local_profile_hash == mapped_shared_profile_hash {
                let state = new_folder_sync_state(
                    id,
                    folder_key,
                    local_profile_hash,
                    shared_hash,
                    &shared.archive,
                )?;
                write_sync_state(&state_path, &state)?;
                drop(lock);
                return Ok(FolderSyncOutcome::Unchanged {
                    shared_revision: shared.archive.shared_revision,
                });
            }
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        };

        let local_unchanged = local_profile_hash == state.local_profile_sha256;
        let shared_unchanged = shared_hash == state.shared_file_sha256;
        if local_profile_hash == mapped_shared_profile_hash {
            let state = new_folder_sync_state(
                id,
                folder_key,
                local_profile_hash,
                shared_hash,
                &shared.archive,
            )?;
            write_sync_state(&state_path, &state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Unchanged {
                shared_revision: shared.archive.shared_revision,
            });
        }

        if !shared_unchanged && shared.archive.shared_revision <= state.shared_revision {
            let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
            let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Conflict {
                shared_revision: Some(shared.archive.shared_revision),
                local_copy,
                shared_copy: Some(shared_copy),
            });
        }

        if local_unchanged && !shared_unchanged {
            let mut pulled_profile = shared.archive.profile.clone();
            pulled_profile.target = local_profile.target.clone();
            pulled_profile.schema_version = PROFILE_SCHEMA_VERSION;
            pulled_profile.validate()?;
            let pulled_profile_hash = profile_digest(&pulled_profile)?;
            let next_state = new_folder_sync_state(
                id,
                folder_key,
                pulled_profile_hash,
                shared_hash,
                &shared.archive,
            )?;
            let revision = self.save(pulled_profile, local_revision)?;
            write_sync_state(&state_path, &next_state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Pulled {
                shared_revision: shared.archive.shared_revision,
                local_revision: revision,
            });
        }

        if !local_unchanged && shared_unchanged {
            let next_shared_revision = shared
                .archive
                .shared_revision
                .max(pending.highest_revision)
                .checked_add(1)
                .ok_or_else(|| {
                    ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                })?;
            let mut published_profile = local_profile.clone();
            published_profile.schema_version = PROFILE_SCHEMA_VERSION;
            if shared.archive.profile.target == ProfileTarget::Unassigned
                && local_profile.target != ProfileTarget::Unassigned
            {
                published_profile.target = ProfileTarget::Unassigned;
            }
            let archive = new_sync_archive(next_shared_revision, published_profile)?;
            let archive_bytes = serialize_sync_archive(&archive)?;
            install_shared_archive(&folder, &shared_path, Some(&shared_hash), &archive_bytes)?;
            let next_shared_hash = bytes_digest(&archive_bytes);
            let next_state = new_folder_sync_state(
                id,
                folder_key,
                local_profile_hash,
                next_shared_hash,
                &archive,
            )?;
            write_sync_state(&state_path, &next_state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Published {
                shared_revision: next_shared_revision,
            });
        }

        let local_copy = write_conflict_copy(&folder, id, "local", &local_profile)?;
        let shared_copy = write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
        drop(lock);
        Ok(FolderSyncOutcome::Conflict {
            shared_revision: Some(shared.archive.shared_revision),
            local_copy,
            shared_copy: Some(shared_copy),
        })
    }

    /// Resolve a previously detected divergence only after the caller has
    /// explicitly selected which copy should become authoritative.
    pub fn resolve_folder_sync(
        &self,
        id: &ProfileId,
        selected_folder: impl AsRef<Path>,
        resolution: FolderSyncResolution,
    ) -> Result<FolderSyncOutcome, ProfileStoreError> {
        self.get(id)?;
        let (folder, folder_key, shared_path, state_path, lock_path) =
            self.folder_sync_paths(id, selected_folder.as_ref())?;
        let lock = acquire_sync_lock(lock_path)?;
        let (local_profile, local_revision) = self.get(id)?;
        let local_profile_hash = profile_digest(&local_profile)?;
        let shared = read_shared_archive(&folder, &shared_path, id)?;
        let Some(shared) = shared else {
            let state = read_sync_state(&state_path, id, &folder_key)?;
            let pending = if let Some(state) = state.as_ref() {
                pending_shared_branches(
                    &folder,
                    id,
                    state.shared_revision,
                    &state.shared_profile_sha256,
                )?
            } else {
                pending_shared_branches(&folder, id, 0, &local_profile_hash)?
            };
            write_conflict_copy(&folder, id, "local", &local_profile)?;
            if let Some(state) = state.as_ref() {
                write_conflict_copy(&folder, id, "shared", &state.shared_profile)?;
            }
            for branch in pending.branches {
                write_conflict_copy(&folder, id, "shared", &branch.profile)?;
            }
            match resolution {
                FolderSyncResolution::UseLocal => {
                    if state.is_none() && pending.highest_revision == 0 {
                        return Err(ProfileStoreError::InvalidResolution(
                            "there is no prior sync or saved branch to resolve; run profile sync first",
                        ));
                    }
                    let next_shared_revision =
                        pending.highest_revision.checked_add(1).ok_or_else(|| {
                            ProfileStoreError::CorruptStore(
                                "shared profile revision overflowed".into(),
                            )
                        })?;
                    let archive = new_sync_archive(next_shared_revision, local_profile)?;
                    let archive_bytes = serialize_sync_archive(&archive)?;
                    install_shared_archive(&folder, &shared_path, None, &archive_bytes)?;
                    let next_state = new_folder_sync_state(
                        id,
                        folder_key,
                        local_profile_hash,
                        bytes_digest(&archive_bytes),
                        &archive,
                    )?;
                    write_sync_state(&state_path, &next_state)?;
                    drop(lock);
                    return Ok(FolderSyncOutcome::Published {
                        shared_revision: next_shared_revision,
                    });
                }
                FolderSyncResolution::UseShared => {
                    return Err(ProfileStoreError::InvalidResolution(
                        "the shared profile is missing; choose the local copy or restore a saved profile archive",
                    ));
                }
            }
        };
        let shared_profile_hash = profile_digest(&shared.archive.profile)?;
        let pending = pending_shared_branches(
            &folder,
            id,
            shared.archive.shared_revision,
            &shared.archive.profile_sha256,
        )?;
        if local_profile_hash == shared_profile_hash && pending.branches.is_empty() {
            let next_state = new_folder_sync_state(
                id,
                folder_key,
                local_profile_hash,
                bytes_digest(&shared.bytes),
                &shared.archive,
            )?;
            write_sync_state(&state_path, &next_state)?;
            drop(lock);
            return Ok(FolderSyncOutcome::Unchanged {
                shared_revision: shared.archive.shared_revision,
            });
        }

        // Preserve both choices before applying the user's explicit resolution.
        write_conflict_copy(&folder, id, "local", &local_profile)?;
        write_conflict_copy(&folder, id, "shared", &shared.archive.profile)?;
        let latest_branch_revision = pending.highest_revision;
        for branch in pending.branches {
            write_conflict_copy(&folder, id, "shared", &branch.profile)?;
        }
        match resolution {
            FolderSyncResolution::UseLocal => {
                let next_shared_revision = shared
                    .archive
                    .shared_revision
                    .max(latest_branch_revision)
                    .checked_add(1)
                    .ok_or_else(|| {
                        ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                    })?;
                let mut shared_published = local_profile.clone();
                shared_published.schema_version = PROFILE_SCHEMA_VERSION;
                if shared.archive.profile.target != local_profile.target {
                    shared_published.target = ProfileTarget::Unassigned;
                }
                let archive = new_sync_archive(next_shared_revision, shared_published)?;
                let archive_bytes = serialize_sync_archive(&archive)?;
                install_shared_archive(
                    &folder,
                    &shared_path,
                    Some(&bytes_digest(&shared.bytes)),
                    &archive_bytes,
                )?;
                let next_state = new_folder_sync_state(
                    id,
                    folder_key,
                    local_profile_hash,
                    bytes_digest(&archive_bytes),
                    &archive,
                )?;
                write_sync_state(&state_path, &next_state)?;
                drop(lock);
                Ok(FolderSyncOutcome::Published {
                    shared_revision: next_shared_revision,
                })
            }
            FolderSyncResolution::UseShared => {
                let mut local_adopted = shared.archive.profile.clone();
                // Installation IDs are local to each device. Sync profile
                // content while retaining the scope already reviewed locally.
                local_adopted.target = local_profile.target.clone();
                local_adopted.schema_version = PROFILE_SCHEMA_VERSION;
                local_adopted.validate()?;
                let mapped_profile_hash = profile_digest(&local_adopted)?;
                let mut shared_adopted = local_adopted.clone();
                if shared.archive.profile.target != local_profile.target {
                    // Publish a portable target so the originating device does
                    // not bounce back into a target-mismatch conflict.
                    shared_adopted.target = ProfileTarget::Unassigned;
                }
                let next_shared_revision = shared
                    .archive
                    .shared_revision
                    .max(latest_branch_revision)
                    .checked_add(1)
                    .ok_or_else(|| {
                        ProfileStoreError::CorruptStore("shared profile revision overflowed".into())
                    })?;
                let archive = new_sync_archive(next_shared_revision, shared_adopted)?;
                let archive_bytes = serialize_sync_archive(&archive)?;
                if local_profile_hash != mapped_profile_hash {
                    self.save(local_adopted, local_revision)?;
                }
                install_shared_archive(
                    &folder,
                    &shared_path,
                    Some(&bytes_digest(&shared.bytes)),
                    &archive_bytes,
                )?;
                let next_state = new_folder_sync_state(
                    id,
                    folder_key,
                    mapped_profile_hash,
                    bytes_digest(&archive_bytes),
                    &archive,
                )?;
                write_sync_state(&state_path, &next_state)?;
                drop(lock);
                Ok(FolderSyncOutcome::Published {
                    shared_revision: next_shared_revision,
                })
            }
        }
    }

    fn folder_sync_paths(
        &self,
        id: &ProfileId,
        selected_folder: &Path,
    ) -> Result<(PathBuf, String, PathBuf, PathBuf, PathBuf), ProfileStoreError> {
        let metadata = fs::symlink_metadata(selected_folder)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(ProfileStoreError::UnsafeSyncPath(
                selected_folder.to_path_buf(),
            ));
        }
        let folder = fs::canonicalize(selected_folder)?;
        let sync_directory = ensure_child_directory(&folder, "waypoint-sync")?;
        validate_managed_directory(&sync_directory)?;
        let folder_key = hex_digest(folder.to_string_lossy().as_bytes());
        let shared_path = sync_directory.join(format!("waypoint-profile-{}.json", id.as_str()));
        let state_path = self
            .sync_state_dir
            .join(format!("{}-{folder_key}.json", id.as_str()));
        validate_managed_directory(&self.sync_state_dir)?;
        let lock_path = sync_directory.join(format!(".waypoint-profile-{}.lock", id.as_str()));
        Ok((
            sync_directory,
            folder_key,
            shared_path,
            state_path,
            lock_path,
        ))
    }
}
