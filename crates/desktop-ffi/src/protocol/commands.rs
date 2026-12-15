use super::*;

use crate::workspace::mods::{BulkProfileModsRequest, SaveConfigFileRequest};

impl CoreState {
    pub(crate) fn dispatch(&mut self, command: Command) -> Result<Value, String> {
        match command {
            Command::GetOverview => self.overview(),
            Command::ConfigFields {
                config_json,
                values,
            } => config_fields::edit(&config_json, values),
            Command::ListGameInstallations => self.list_game_installations(),
            Command::DiscoverGames => self.discover_games(),
            Command::AddGameInstallation { path } => self.add_game_installation(path),
            Command::RemoveGameInstallation {
                installation_id,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm removing this game from the Waypoint library".to_owned());
                }
                let removed = self
                    .installations
                    .remove(&installation_id)
                    .map_err(|error| error.to_string())?;
                Ok(
                    json!({"installation_id": installation_id, "removed": removed, "game_files_modified": false}),
                )
            }
            Command::SelectGameInstallation { installation_id } => {
                self.installations
                    .select(&installation_id)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"installation_id": installation_id, "selected": true}))
            }
            Command::GetStandardLaunchUri { installation_id } => {
                self.standard_launch_uri(&installation_id)
            }
            Command::InspectGameRuntime { installation_id } => {
                self.inspect_game_runtime(&installation_id)
            }
            Command::SetInstallationLaunchOptions {
                installation_id,
                custom_args,
                proton_dll_override,
            } => self.set_installation_launch_options(
                installation_id,
                custom_args,
                proton_dll_override,
            ),
            Command::GetLaunchPlan { installation_id } => self.get_launch_plan(&installation_id),
            Command::RecordStandardLaunchHandoff {
                installation_id,
                handed_off,
            } => {
                self.installations
                    .reload()
                    .map_err(|error| error.to_string())?;
                if !self
                    .installations
                    .list()
                    .iter()
                    .any(|item| item.id == installation_id)
                {
                    return Err(
                        "game installation is no longer saved in the Waypoint library".to_owned(),
                    );
                }
                let (level, code, message) = if handed_off {
                    (
                        LogLevel::Info,
                        "standard_launch_handed_off",
                        "The operating system received the standard Steam launch request. This does not confirm game startup.",
                    )
                } else {
                    (
                        LogLevel::Warning,
                        "standard_launch_handoff_failed",
                        "The operating system did not accept the standard Steam launch request.",
                    )
                };
                self.diagnostics
                    .record(
                        level,
                        LogComponent::Manager,
                        code,
                        message,
                        Default::default(),
                    )
                    .map_err(|error| error.to_string())?;
                Ok(json!({"recorded": true}))
            }
            Command::ListProfiles => self.list_profiles(),
            Command::OpenMods => {
                let _ = self.installations.reload();
                let target = self.resolved_current_profile_target()?;
                if self
                    .profiles
                    .active_profile_for(&target)
                    .map_err(|error| error.to_string())?
                    .is_none()
                {
                    let existing = self
                        .profiles
                        .list()
                        .map_err(|error| error.to_string())?
                        .into_iter()
                        .find(|profile| profile.target == target);
                    if let Some(profile) = existing {
                        self.profiles
                            .select(&profile.id)
                            .map_err(|error| error.to_string())?;
                    } else {
                        self.create_profile("Default".to_owned(), Some(target))?;
                    }
                }
                self.list_profiles()
            }
            Command::ClearRecentActivity => {
                self.diagnostics
                    .record(
                        LogLevel::Info,
                        LogComponent::Manager,
                        "activity_cleared",
                        "Recent activity hidden.",
                        BTreeMap::new(),
                    )
                    .map_err(|error| error.to_string())?;
                Ok(json!([]))
            }
            Command::CreateProfile { name, target } => self.create_profile(name, target),
            Command::SetProfileTarget {
                profile_id,
                target,
                expected_revision,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm the profile scope change before continuing".to_owned());
                }
                self.validate_profile_target(&target)?;
                let revision = self
                    .profiles
                    .set_target(&profile_id, target.clone(), expected_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "target": target, "revision": revision}))
            }
            Command::SelectProfile { profile_id } => {
                self.profiles
                    .select(&profile_id)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id}))
            }
            Command::CloneProfile { source_id, name } => self.clone_profile(source_id, name),
            Command::RenameProfile {
                profile_id,
                name,
                expected_revision,
            } => {
                let revision = self
                    .profiles
                    .rename(&profile_id, name, expected_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision}))
            }
            Command::DeleteProfile {
                profile_id,
                expected_revision,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm profile deletion before continuing".to_owned());
                }
                let revision = self
                    .profiles
                    .delete(&profile_id, expected_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision}))
            }
            Command::ListProfileHistory { profile_id } => {
                let history = self
                    .profiles
                    .history(&profile_id)
                    .map_err(|error| error.to_string())?;
                serde_json::to_value(
                    history
                        .iter()
                        .map(|entry| {
                            json!({
                                "revision": entry.revision,
                                "deleted": entry.deleted
                            })
                        })
                        .collect::<Vec<_>>(),
                )
                .map_err(|error| error.to_string())
            }
            Command::RestoreProfile {
                profile_id,
                source_revision,
                expected_current_revision,
                confirmed,
            } => {
                if !confirmed {
                    return Err("confirm profile restoration before continuing".to_owned());
                }
                let revision = self
                    .profiles
                    .restore(&profile_id, source_revision, expected_current_revision)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision}))
            }
            Command::ExportProfile { profile_id } => {
                let bytes = self
                    .profiles
                    .export(&profile_id)
                    .map_err(|error| error.to_string())?;
                let archive_json = String::from_utf8(bytes)
                    .map_err(|_| "profile archive encoding is invalid".to_owned())?;
                Ok(json!({"profile_id": profile_id, "archive_json": archive_json}))
            }
            Command::ExportProfileCode { profile_id } => self.export_profile_code(profile_id),
            Command::PreviewProfileCode { code } => self.preview_profile_code(code),
            Command::CommitProfileCode {
                code,
                resolution,
                target,
            } => self.commit_profile_code(code, resolution, target),
            Command::PreviewProfileImport { archive_json } => {
                let source_preview = self
                    .profiles
                    .preview_import(archive_json.as_bytes())
                    .map_err(|error| error.to_string())?;
                let target = self.resolve_import_target(source_preview.source_target())?;
                let preview = self
                    .profiles
                    .preview_import_for_target(archive_json.as_bytes(), target)
                    .map_err(|error| error.to_string())?;
                let source_target_display_name =
                    self.profile_target_display_name(preview.source_target());
                let target_display_name =
                    self.profile_target_display_name(&preview.profile().target);
                Ok(json!({
                    "profile_id": preview.profile().id,
                    "name": preview.profile().name,
                    "mod_count": preview.profile().mods.len(),
                    "existing_revision": preview.existing_revision(),
                    "source_target": preview.source_target(),
                    "source_target_display_name": source_target_display_name,
                    "target": preview.profile().target,
                    "target_display_name": target_display_name,
                    "scope_changed": preview.source_target() != &preview.profile().target
                }))
            }
            Command::CommitProfileImport {
                archive_json,
                resolution,
                target,
            } => {
                let source_preview = self
                    .profiles
                    .preview_import(archive_json.as_bytes())
                    .map_err(|error| error.to_string())?;
                let target = match target {
                    Some(target) => target,
                    None => self.resolve_import_target(source_preview.source_target())?,
                };
                self.validate_import_profile_target(&target)?;
                let preview = self
                    .profiles
                    .preview_import_for_target(archive_json.as_bytes(), target.clone())
                    .map_err(|error| error.to_string())?;
                let resolution = match resolution {
                    ImportResolutionRequest::UseArchiveId => ImportResolution::UseArchiveId,
                    ImportResolutionRequest::KeepBoth { new_id } => {
                        ImportResolution::KeepBoth(new_id)
                    }
                    ImportResolutionRequest::ReplaceExisting { expected_revision } => {
                        ImportResolution::ReplaceExisting { expected_revision }
                    }
                };
                let (profile_id, revision) = self
                    .profiles
                    .commit_import(preview, resolution)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"profile_id": profile_id, "revision": revision, "target": target}))
            }
            Command::CancelLocalPackageReview { review_id } => {
                let cancelled = self.pending_package_reviews.remove(&review_id).is_some();
                Ok(json!({"review_id": review_id, "cancelled": cancelled}))
            }
            Command::ListProfileMods { profile_id } => self.list_profile_mods(&profile_id),
            Command::AnalyzeProfileHealth { profile_id } => {
                self.analyze_profile_health(&profile_id)
            }
            Command::PreviewModToggle {
                profile_id,
                package_id,
                enabled,
            } => self.preview_mod_toggle(profile_id, package_id, enabled),
            Command::SetAllProfileModsEnabled {
                profile_id,
                enabled,
                expected_revision,
            } => self.set_all_profile_mods_enabled(profile_id, enabled, expected_revision),
            Command::BulkProfileMods {
                profile_id,
                action,
                package_ids,
                expected_revision,
                cascade,
                confirmed,
            } => self.bulk_profile_mods(BulkProfileModsRequest {
                profile_id,
                action,
                package_ids,
                expected_revision,
                cascade,
                confirmed,
            }),
            Command::ReorderProfileMod {
                profile_id,
                package_id,
                target_index,
                expected_revision,
            } => self.reorder_profile_mod(profile_id, package_id, target_index, expected_revision),
            Command::ListProfileConfigFiles {
                profile_id,
                package_id,
                include_installation_configs,
            } => self.list_profile_config_files(
                profile_id,
                package_id,
                include_installation_configs,
            ),
            Command::SaveProfileConfigFile {
                profile_id,
                package_id,
                relative_path,
                edits,
                raw_text,
                expected_revision,
                sync_to_installation,
            } => self.save_profile_config_file(SaveConfigFileRequest {
                profile_id,
                package_id,
                relative_path,
                edits,
                raw_text,
                expected_revision,
                sync_to_installation,
            }),
            Command::ResetProfileConfigFile {
                profile_id,
                package_id,
                relative_path,
                expected_revision,
            } => self.reset_profile_config_file(
                profile_id,
                package_id,
                relative_path,
                expected_revision,
            ),
            Command::OpenConfigFolder { installation_id } => {
                self.open_config_folder(&installation_id)
            }
            Command::PreviewProfileModUpdates {
                profile_id,
                expected_revision,
                updates,
            } => {
                let (profile, current_revision) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed since update candidates were loaded (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                self.catalogs.preview_profile_mod_updates(
                    &profile,
                    current_revision,
                    updates,
                    now_unix_seconds(),
                )
            }
            Command::SetProfileModConfig {
                profile_id,
                package_id,
                config_json,
                expected_revision,
            } => {
                self.set_profile_mod_config(profile_id, package_id, config_json, expected_revision)
            }
            Command::ClearProfileModConfig {
                profile_id,
                package_id,
                expected_revision,
            } => self.clear_profile_mod_config(profile_id, package_id, expected_revision),
            Command::SetProfileModEnabled {
                profile_id,
                package_id,
                enabled,
                expected_revision,
                cascade,
            } => self.set_profile_mod_enabled(
                profile_id,
                package_id,
                enabled,
                expected_revision,
                cascade,
            ),
            Command::SetProfileModPin {
                profile_id,
                package_id,
                version,
                expected_revision,
            } => self.set_profile_mod_policy(
                profile_id,
                package_id,
                version,
                expected_revision,
                true,
            ),
            Command::SetProfileModIgnore {
                profile_id,
                package_id,
                version,
                expected_revision,
            } => self.set_profile_mod_policy(
                profile_id,
                package_id,
                version,
                expected_revision,
                false,
            ),
            Command::SetProfileLoadOrder {
                profile_id,
                order,
                expected_revision,
            } => self.set_profile_load_order(profile_id, order, expected_revision),
            Command::RemoveProfileMod {
                profile_id,
                package_id,
                expected_revision,
                confirmed,
            } => self.remove_profile_mod(profile_id, package_id, expected_revision, confirmed),
            Command::SyncProfileFolder {
                profile_id,
                folder_path,
            } => {
                let (profile, _) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                self.validate_import_profile_target(&profile.target)?;
                let result = self
                    .profiles
                    .sync_to_folder(&profile_id, PathBuf::from(folder_path))
                    .map_err(|error| error.to_string())?;
                folder_sync_result(profile_id, result)
            }
            Command::ResolveProfileFolderSync {
                profile_id,
                folder_path,
                resolution,
            } => {
                let (profile, _) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                self.validate_import_profile_target(&profile.target)?;
                let resolution = match resolution {
                    FolderSyncResolutionRequest::UseLocal => FolderSyncResolution::UseLocal,
                    FolderSyncResolutionRequest::UseShared => FolderSyncResolution::UseShared,
                };
                let result = self
                    .profiles
                    .resolve_folder_sync(&profile_id, PathBuf::from(folder_path), resolution)
                    .map_err(|error| error.to_string())?;
                folder_sync_result(profile_id, result)
            }
            Command::GetSettings => {
                let settings = self.settings.load().map_err(|error| error.to_string())?;
                serde_json::to_value(settings).map_err(|error| error.to_string())
            }
            Command::SaveSettings { settings } => {
                self.settings
                    .save(&settings)
                    .map_err(|error| error.to_string())?;
                serde_json::to_value(settings).map_err(|error| error.to_string())
            }
            Command::GetOnboarding => self.onboarding_json(),
            Command::BeginOrResumeOnboarding => {
                let step = self
                    .onboarding
                    .begin_or_resume()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                Ok(json!({"step": step}))
            }
            Command::AdvanceOnboarding => {
                if self.onboarding.step == waypoint_application::OnboardingStep::GameSelection {
                    let selected_installation_id = self
                        .onboarding
                        .selected_installation_id
                        .as_deref()
                        .ok_or_else(|| {
                            "choose an installation before continuing setup".to_owned()
                        })?;
                    self.installations
                        .reload()
                        .map_err(|error| error.to_string())?;
                    let selected_installation_is_present =
                        self.installations.list().iter().any(|installation| {
                            installation.id == selected_installation_id && installation.is_present()
                        });
                    if !selected_installation_is_present {
                        return Err(
                            "choose a currently present installation before continuing setup"
                                .to_owned(),
                        );
                    }
                }
                let step = self
                    .onboarding
                    .advance()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                Ok(json!({"step": step}))
            }
            Command::SkipOnboarding => {
                self.onboarding
                    .skip_for_now()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ResetOnboarding => {
                self.onboarding.reset();
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ChooseOnboardingInstallation { installation_id } => {
                if let Some(selected_installation_id) = &installation_id {
                    self.installations
                        .reload()
                        .map_err(|error| error.to_string())?;
                    let installation_is_present =
                        self.installations.list().iter().any(|installation| {
                            installation.id == *selected_installation_id
                                && installation.is_present()
                        });
                    if !installation_is_present {
                        return Err("select a present installation from the library".to_owned());
                    }
                    self.installations
                        .select(selected_installation_id)
                        .map_err(|error| error.to_string())?;
                }
                self.onboarding
                    .choose_installation(installation_id)
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ChooseOnboardingProfile { profile_id } => {
                let (profile, _) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                let expected_target = self
                    .onboarding
                    .selected_installation_id
                    .as_ref()
                    .and_then(|installation_id| {
                        self.profile_target_for_installation(installation_id)
                    })
                    .unwrap_or(ProfileTarget::Unassigned);
                if profile.target != expected_target {
                    return Err(
                        "choose a profile assigned to the installation selected in setup"
                            .to_owned(),
                    );
                }
                self.onboarding
                    .choose_profile(profile_id)
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::MarkSetupReviewed => {
                self.onboarding
                    .mark_setup_reviewed()
                    .map_err(|error| error.to_string())?;
                self.save_onboarding()?;
                self.onboarding_json()
            }
            Command::ListRecentActivity { limit } => serde_json::to_value(
                self.diagnostics
                    .recent(limit.min(MAX_ACTIVITY_EVENTS))
                    .take_while(|event| event.code != "activity_cleared")
                    .cloned()
                    .collect::<Vec<_>>(),
            )
            .map_err(|error| error.to_string()),
            Command::ListCatalogs => self.catalogs.list(now_unix_seconds()),
            Command::ListCatalogPresets => Ok(self.catalogs.list_presets()),
            Command::AddCustomCatalog {
                id,
                name,
                index_url,
                confirmed,
                catalog_format,
            } => {
                let source = CatalogSource::user_added_with_format(
                    id,
                    name,
                    index_url,
                    confirmed,
                    catalog_format,
                )
                .map_err(|error| error.to_string())?;
                self.catalogs.add_custom_source_with_format(
                    source,
                    catalog_format,
                    now_unix_seconds(),
                )
            }
            Command::SetCatalogEnabled { id, enabled } => {
                self.catalogs.set_enabled(&id, enabled, now_unix_seconds())
            }
            Command::RemoveCustomCatalog { id, confirmed } => {
                if !confirmed {
                    return Err("confirm custom catalog removal before continuing".to_owned());
                }
                self.catalogs.remove_custom_source(&id)
            }
            Command::SearchCatalogs {
                query,
                source_id,
                game_id,
                installed_filter,
            } => self.search_catalogs(query, source_id, game_id, installed_filter),
            Command::GetCatalogPackage {
                catalog_id,
                package_id,
            } => self
                .catalogs
                .package_detail_snapshot(&catalog_id, &package_id, now_unix_seconds())?
                .finish(),
            Command::PreviewCatalogPackageInstall {
                catalog_id,
                package_id,
                version,
                profile_id,
                expected_revision,
            } => {
                let (profile, current_revision) = self
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed before dependency review (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                let plan = self.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                if plan.is_empty() || plan.len() > MAX_CATALOG_INSTALL_PLAN_REVIEW_PACKAGES {
                    return Err(format!(
                        "catalog install plan exceeds the {MAX_CATALOG_INSTALL_PLAN_REVIEW_PACKAGES} package review limit"
                    ));
                }
                let plan_sha256 = catalog_install_plan_sha256(&plan, &profile)?;
                Ok(json!({
                    "catalog_id": catalog_id,
                    "package_id": package_id,
                    "version": version,
                    "profile_id": profile_id,
                    "revision": current_revision,
                    "plan_sha256": plan_sha256,
                    "plan_packages": catalog_install_plan_preview(&plan, &profile),
                    "game_files_modified": false
                }))
            }
            Command::PreviewDiagnostics => {
                let preview = self
                    .diagnostics
                    .preview_bundle()
                    .map_err(|error| error.to_string())?;
                let bundle: Value = serde_json::from_slice(preview.save_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(bundle)
            }
            Command::ExportProfileBundle { .. }
            | Command::PreviewProfileBundle { .. }
            | Command::ImportProfileBundle { .. }
            | Command::ListDownloads
            | Command::CancelDownload { .. }
            | Command::ListStagedUpdates
            | Command::RecoverStagedUpdate { .. }
            | Command::ReviewLocalPackage { .. }
            | Command::ImportLocalPackage { .. }
            | Command::ListPackageRecovery
            | Command::PreviewPackageRecovery { .. }
            | Command::DiscardPackageRecovery { .. }
            | Command::RestorePackageRecovery { .. }
            | Command::ListUnusedPackages { .. }
            | Command::PruneUnusedPackages { .. }
            | Command::GetDeploymentStatus { .. }
            | Command::PreviewProfileDeployment { .. }
            | Command::DeployProfileToInstallation { .. }
            | Command::VerifyProfileDeployment { .. }
            | Command::RestoreInstallationVanilla { .. }
            | Command::RecoverInstallationDeployment { .. }
            | Command::RefreshCatalog { .. }
            | Command::DownloadCatalogPackage { .. }
            | Command::CheckAppUpdate
            | Command::StageAppUpdate { .. } => {
                Err("operation must run outside the manager state lock".to_owned())
            }
        }
    }
}
