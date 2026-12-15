use super::*;

impl CoreState {
    pub(crate) fn list_profiles(&mut self) -> Result<Value, String> {
        let _ = self.installations.reload();
        let current_target = self.current_profile_target();
        let profiles = self.profiles.list().map_err(|error| error.to_string())?;
        let installation_names = self
            .installations
            .list()
            .into_iter()
            .map(|installation| (installation.id, installation.display_name))
            .collect::<BTreeMap<_, _>>();
        serde_json::to_value(
            profiles
                .iter()
                .map(|profile| {
                    let target_display_name = match &profile.target {
                        ProfileTarget::Unassigned => None,
                        ProfileTarget::Installation { installation_id } => installation_names
                            .get(installation_id)
                            .cloned()
                            .or_else(|| Some(installation_id.clone())),
                        ProfileTarget::Game { game_id } => Some(game_id.to_string()),
                    };
                    json!({
                        "id": profile.id,
                        "name": profile.name,
                        "target": profile.target,
                        "target_display_name": target_display_name,
                        "revision": profile.revision,
                        "installed_package_count": profile.installed_package_count,
                        "enabled_package_count": profile.enabled_package_count,
                        "is_current": profile.is_active && profile.target == current_target,
                        "is_active": profile.is_active
                    })
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|error| error.to_string())
    }

    pub(crate) fn create_profile(
        &mut self,
        name: String,
        target: Option<ProfileTarget>,
    ) -> Result<Value, String> {
        let _ = self.installations.reload();
        let target = match target {
            Some(target) => target,
            None => self.resolved_current_profile_target()?,
        };
        self.validate_profile_target(&target)?;
        let id = profile_id_from_name(&name, &target, &self.profiles)?;
        let mut profile =
            Profile::new(id.clone(), name.trim().to_owned()).map_err(|error| error.to_string())?;
        profile.target = target.clone();
        profile.validate().map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .create(profile)
            .map_err(|error| error.to_string())?;
        if self
            .profiles
            .active_profile_for(&target)
            .map_err(|error| error.to_string())?
            .is_none()
        {
            self.profiles
                .select(&id)
                .map_err(|error| error.to_string())?;
        }
        Ok(json!({"profile_id": id, "target": target, "revision": revision}))
    }

    pub(crate) fn clone_profile(
        &self,
        source_id: ProfileId,
        name: String,
    ) -> Result<Value, String> {
        let (source, _) = self
            .profiles
            .get(&source_id)
            .map_err(|error| error.to_string())?;
        let new_id = profile_id_from_name(&name, &source.target, &self.profiles)?;
        let profile = self
            .profiles
            .clone_profile(&source_id, new_id.clone(), name.trim().to_owned())
            .map_err(|error| error.to_string())?;
        Ok(json!({"profile_id": profile.id, "revision": 1}))
    }

    pub(crate) fn export_profile_code(&self, profile_id: ProfileId) -> Result<Value, String> {
        let code = self
            .profiles
            .export_share_code(&profile_id)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "code": code
        }))
    }

    pub(crate) fn preview_profile_code(&mut self, code: String) -> Result<Value, String> {
        let source_preview = self
            .profiles
            .preview_share_code(&code)
            .map_err(|error| error.to_string())?;
        let target = self.resolve_import_target(source_preview.source_target())?;
        let preview = source_preview
            .with_target(target)
            .map_err(|error| error.to_string())?;
        let source_target_display_name = self.profile_target_display_name(preview.source_target());
        let target_display_name = self.profile_target_display_name(&preview.profile().target);
        let enabled_count = preview
            .profile()
            .mods
            .values()
            .filter(|entry| entry.enabled)
            .count();
        Ok(json!({
            "profile_id": preview.profile().id,
            "name": preview.profile().name,
            "profile_name": preview.profile().name,
            "mod_count": preview.profile().mods.len(),
            "enabled_count": enabled_count,
            "existing_revision": preview.existing_revision(),
            "collision": preview.existing_revision().is_some(),
            "source_target": preview.source_target(),
            "source_target_display_name": source_target_display_name,
            "target": preview.profile().target,
            "target_display_name": target_display_name,
            "scope_changed": preview.source_target() != &preview.profile().target
        }))
    }

    pub(crate) fn commit_profile_code(
        &mut self,
        code: String,
        resolution: ImportResolutionRequest,
        target: Option<ProfileTarget>,
    ) -> Result<Value, String> {
        let source_preview = self
            .profiles
            .preview_share_code(&code)
            .map_err(|error| error.to_string())?;
        let target = match target {
            Some(target) => target,
            None => self.resolve_import_target(source_preview.source_target())?,
        };
        self.validate_import_profile_target(&target)?;
        let preview = source_preview
            .with_target(target.clone())
            .map_err(|error| error.to_string())?;
        let resolution = match resolution {
            ImportResolutionRequest::UseArchiveId => ImportResolution::UseArchiveId,
            ImportResolutionRequest::KeepBoth { new_id } => ImportResolution::KeepBoth(new_id),
            ImportResolutionRequest::ReplaceExisting { expected_revision } => {
                ImportResolution::ReplaceExisting { expected_revision }
            }
        };
        let (profile_id, revision) = self
            .profiles
            .commit_import(preview, resolution)
            .map_err(|error| error.to_string())?;
        let (profile, _) = self
            .profiles
            .get(&profile_id)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "name": profile.name,
            "target": target
        }))
    }

    pub(crate) fn resolved_current_profile_target(&self) -> Result<ProfileTarget, String> {
        let target = self.current_profile_target();
        if target == ProfileTarget::Unassigned && self.installations.selected_id().is_some() {
            return Err("selected installation is unavailable".to_owned());
        }
        Ok(target)
    }

    pub(crate) fn current_profile_target(&self) -> ProfileTarget {
        let Some(installation_id) = self.installations.selected_id() else {
            return ProfileTarget::Unassigned;
        };
        let Some(installation) =
            self.installations.list().into_iter().find(|installation| {
                installation.id == installation_id && installation.is_present()
            })
        else {
            return ProfileTarget::Unassigned;
        };
        if installation.identity_status == waypoint_discovery::IdentityStatus::GameValidated
            && installation.identity_adapter.is_some()
        {
            if let Some(game_id) = installation
                .game_id
                .and_then(|value| GameId::new(value).ok())
            {
                return ProfileTarget::Game { game_id };
            }
        }
        ProfileTarget::Installation {
            installation_id: installation.id,
        }
    }

    pub(crate) fn profile_target_for_installation(
        &self,
        installation_id: &str,
    ) -> Option<ProfileTarget> {
        let installation =
            self.installations.list().into_iter().find(|installation| {
                installation.id == installation_id && installation.is_present()
            })?;
        if installation.identity_status == waypoint_discovery::IdentityStatus::GameValidated
            && installation.identity_adapter.is_some()
        {
            if let Some(game_id) = installation
                .game_id
                .and_then(|value| GameId::new(value).ok())
            {
                return Some(ProfileTarget::Game { game_id });
            }
        }
        Some(ProfileTarget::Installation {
            installation_id: installation.id,
        })
    }

    pub(crate) fn resolve_import_target(
        &mut self,
        source: &ProfileTarget,
    ) -> Result<ProfileTarget, String> {
        match source {
            ProfileTarget::Unassigned => Ok(ProfileTarget::Unassigned),
            ProfileTarget::Installation { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let found = self.installations.list().iter().any(|installation| {
                    installation.id == *installation_id && installation.is_present()
                });
                Ok(if found {
                    source.clone()
                } else {
                    self.current_profile_target()
                })
            }
            ProfileTarget::Game { game_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let found = self.installations.list().iter().any(|installation| {
                    installation.is_present()
                        && installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.identity_status
                            == waypoint_discovery::IdentityStatus::GameValidated
                        && installation.identity_adapter.is_some()
                });
                Ok(if found {
                    source.clone()
                } else {
                    self.current_profile_target()
                })
            }
        }
    }

    pub(crate) fn validate_import_profile_target(
        &mut self,
        target: &ProfileTarget,
    ) -> Result<(), String> {
        target.validate().map_err(|error| error.to_string())?;
        match target {
            ProfileTarget::Unassigned => Ok(()),
            ProfileTarget::Installation { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if self.installations.list().iter().any(|installation| {
                    installation.id == *installation_id && installation.is_present()
                }) {
                    Ok(())
                } else {
                    Err(
                        "profile archive targets an installation not registered on this device"
                            .to_owned(),
                    )
                }
            }
            ProfileTarget::Game { game_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if self.installations.list().iter().any(|installation| {
                    installation.is_present()
                        && installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.identity_status
                            == waypoint_discovery::IdentityStatus::GameValidated
                        && installation.identity_adapter.is_some()
                }) {
                    Ok(())
                } else {
                    Err(
                        "game-scoped profile import requires a locally verified game identity"
                            .to_owned(),
                    )
                }
            }
        }
    }

    pub(crate) fn profile_target_display_name(&self, target: &ProfileTarget) -> Option<String> {
        match target {
            ProfileTarget::Unassigned => None,
            ProfileTarget::Game { game_id } => self
                .installations
                .list()
                .into_iter()
                .find(|installation| {
                    installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.is_present()
                })
                .map(|installation| installation.display_name)
                .or_else(|| Some(game_id.to_string())),
            ProfileTarget::Installation { installation_id } => self
                .installations
                .list()
                .into_iter()
                .find(|installation| installation.id == *installation_id)
                .map(|installation| installation.display_name)
                .or_else(|| Some(installation_id.clone())),
        }
    }

    pub(crate) fn validate_profile_target(&mut self, target: &ProfileTarget) -> Result<(), String> {
        match target {
            ProfileTarget::Unassigned => Ok(()),
            ProfileTarget::Installation { installation_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let exists = self.installations.list().iter().any(|installation| {
                    installation.id == *installation_id && installation.is_present()
                });
                if !exists {
                    Err(
                        "profile target must be a present installation in the Waypoint library"
                            .to_owned(),
                    )
                } else if self.installations.selected_id() != Some(installation_id.as_str()) {
                    Err(
                        "select the target installation in the Library before assigning a profile"
                            .to_owned(),
                    )
                } else {
                    Ok(())
                }
            }
            ProfileTarget::Game { game_id } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                let identity_verified = self.installations.list().iter().any(|installation| {
                    self.installations.selected_id() == Some(installation.id.as_str())
                        && installation.is_present()
                        && installation.game_id.as_deref() == Some(game_id.as_str())
                        && installation.identity_status
                            == waypoint_discovery::IdentityStatus::GameValidated
                        && installation.identity_adapter.is_some()
                });
                if identity_verified {
                    Ok(())
                } else {
                    Err("game-scoped profiles require a verified game identity".to_owned())
                }
            }
        }
    }

    pub(crate) fn onboarding_json(&self) -> Result<Value, String> {
        serde_json::to_value(&self.onboarding).map_err(|error| error.to_string())
    }

    pub(crate) fn save_onboarding(&self) -> Result<(), String> {
        self.onboarding
            .validate()
            .map_err(|error| error.to_string())?;
        let bytes =
            serde_json::to_vec_pretty(&self.onboarding).map_err(|error| error.to_string())?;
        write_atomic(&self.root, &self.onboarding_path, &bytes)
    }
}

pub(crate) fn folder_sync_result(
    profile_id: ProfileId,
    result: FolderSyncOutcome,
) -> Result<Value, String> {
    let result = match result {
        FolderSyncOutcome::Published { shared_revision } => json!({
            "status": "published",
            "shared_revision": shared_revision
        }),
        FolderSyncOutcome::Pulled {
            shared_revision,
            local_revision,
        } => json!({
            "status": "pulled",
            "shared_revision": shared_revision,
            "local_revision": local_revision
        }),
        FolderSyncOutcome::Unchanged { shared_revision } => json!({
            "status": "unchanged",
            "shared_revision": shared_revision
        }),
        FolderSyncOutcome::Conflict {
            shared_revision,
            local_copy,
            shared_copy,
        } => json!({
            "status": "conflict",
            "shared_revision": shared_revision,
            "local_copy": local_copy.to_string_lossy().into_owned(),
            "shared_copy": shared_copy.map(|path| path.to_string_lossy().into_owned())
        }),
    };
    Ok(json!({"profile_id": profile_id, "sync": result}))
}

pub(crate) fn profile_id_from_name(
    name: &str,
    target: &ProfileTarget,
    store: &FileProfileStore,
) -> Result<ProfileId, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err("profile name must contain 1 to 80 characters".to_owned());
    }
    let normalized = name
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_lowercase() || character.is_ascii_digit() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    let normalized = normalized
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if normalized.is_empty() {
        return Err("profile name must include an ASCII letter or digit".to_owned());
    }
    let scope_suffix = if matches!(target, ProfileTarget::Unassigned) {
        String::new()
    } else {
        let digest = waypoint_packages::sha256_hex(target.selection_key().as_bytes());
        format!("-{}", &digest[..16])
    };
    let mut duplicate_index = 1_u64;
    loop {
        let duplicate_suffix = if duplicate_index == 1 {
            String::new()
        } else {
            format!("-{duplicate_index}")
        };
        let suffix = format!("{scope_suffix}{duplicate_suffix}");
        let base_length = 80_usize.saturating_sub(suffix.len());
        let base = normalized.chars().take(base_length).collect::<String>();
        let candidate = ProfileId::new(format!("{base}{suffix}"))
            .map_err(|_| "profile name must include an ASCII letter or digit".to_owned())?;
        if !store
            .is_identifier_reserved(&candidate)
            .map_err(|error| error.to_string())?
        {
            return Ok(candidate);
        }
        duplicate_index = duplicate_index
            .checked_add(1)
            .ok_or_else(|| "no unused profile ID is available".to_owned())?;
    }
}
