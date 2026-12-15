use super::*;

/// Complete, deduplicated inventory of every user-visible activity event code
/// emitted by Waypoint core and discovery providers (excluding internal
/// `"activity_cleared"` markers). Checked across native shells by
/// `.github/scripts/check_activity_resources.py`.
pub const KNOWN_ACTIVITY_CODES: &[&str] = &[
    "app_update_checked",
    "app_update_operation_failed",
    "app_update_staged",
    "catalog_cache_unavailable",
    "catalog_disabled",
    "catalog_enabled",
    "catalog_package_download_failed",
    "catalog_packages_staged",
    "catalog_refresh_failed",
    "catalog_refreshed",
    "catalog_source_added",
    "catalog_source_removed",
    "diagnostic_log_lines_skipped",
    "download_cancelled",
    "epic_launcher_manifest_directory_unreadable",
    "epic_launcher_manifest_entry_limit",
    "epic_launcher_manifest_entry_unreadable",
    "epic_launcher_manifest_invalid",
    "epic_launcher_manifest_record_skipped",
    "epic_launcher_registry_update_failed",
    "game_discovery_completed",
    "game_installation_added",
    "game_installation_removed",
    "game_installation_selected",
    "game_registry_unavailable",
    "heroic_epic_metadata_invalid",
    "heroic_epic_metadata_unreadable",
    "heroic_gog_metadata_invalid",
    "heroic_gog_metadata_unreadable",
    "heroic_registry_update_failed",
    "installation_deployment_committed",
    "installation_deployment_failed",
    "installation_deployment_recovered",
    "installation_launch_options_saved",
    "installation_vanilla_restored",
    "local_package_import_failed",
    "local_package_imported",
    "local_package_profile_save_failed",
    "local_package_store_retained",
    "manager_request_failed",
    "manager_state_lock_recovered",
    "official_catalog_source_migrated",
    "package_recovery_failed",
    "package_staging_discarded",
    "package_uninstall_restored",
    "profile_bundle_exported",
    "profile_bundle_imported",
    "profile_cloned",
    "profile_code_exported",
    "profile_code_imported",
    "profile_config_file_reset",
    "profile_config_file_saved",
    "profile_created",
    "profile_deleted",
    "profile_exported",
    "profile_folder_sync_checked",
    "profile_folder_sync_resolved",
    "profile_imported",
    "profile_load_order_changed",
    "profile_mod_configuration_reset",
    "profile_mod_configuration_saved",
    "profile_mod_disabled",
    "profile_mod_enabled",
    "profile_mod_ignore_changed",
    "profile_mod_pin_changed",
    "profile_mod_removed",
    "profile_mods_all_disabled",
    "profile_mods_all_enabled",
    "profile_mods_bulk_disabled",
    "profile_mods_bulk_enabled",
    "profile_mods_bulk_removed",
    "profile_renamed",
    "profile_restored",
    "profile_selected",
    "profile_target_changed",
    "settings_saved",
    "setup_advanced",
    "setup_installation_selected",
    "setup_profile_selected",
    "setup_reset",
    "setup_resumed",
    "setup_reviewed",
    "setup_skipped",
    "staged_update_recovered",
    "standard_launch_handed_off",
    "standard_launch_handoff_failed",
    "steam_app_manifest_unreadable",
    "steam_library_list_unreadable",
    "steam_library_unreadable",
    "steam_scan_failed",
    "unused_packages_pruned",
];

impl Command {
    pub(crate) fn activity_metadata(&self) -> Option<(LogComponent, &'static str, &'static str)> {
        let (component, code, message) = match self {
            Self::CreateProfile { .. } => {
                (LogComponent::Profile, "profile_created", "Profile created.")
            }
            Self::SetProfileTarget { .. } => (
                LogComponent::Profile,
                "profile_target_changed",
                "Profile installation scope changed.",
            ),
            Self::DiscoverGames => (
                LogComponent::Manager,
                "game_discovery_completed",
                "Game installation discovery completed.",
            ),
            Self::AddGameInstallation { .. } => (
                LogComponent::Manager,
                "game_installation_added",
                "A manually selected game installation was added.",
            ),
            Self::RemoveGameInstallation { .. } => (
                LogComponent::Manager,
                "game_installation_removed",
                "A game installation was removed from Waypoint's library.",
            ),
            Self::SelectGameInstallation { .. } => (
                LogComponent::Manager,
                "game_installation_selected",
                "The active game installation changed.",
            ),
            Self::SetInstallationLaunchOptions { .. } => (
                LogComponent::Manager,
                "installation_launch_options_saved",
                "Installation launch options saved.",
            ),
            Self::SelectProfile { .. } => (
                LogComponent::Profile,
                "profile_selected",
                "Active profile changed.",
            ),
            Self::CloneProfile { .. } => (
                LogComponent::Profile,
                "profile_cloned",
                "Profile duplicated.",
            ),
            Self::RenameProfile { .. } => {
                (LogComponent::Profile, "profile_renamed", "Profile renamed.")
            }
            Self::DeleteProfile { .. } => {
                (LogComponent::Profile, "profile_deleted", "Profile deleted.")
            }
            Self::RestoreProfile { .. } => (
                LogComponent::Profile,
                "profile_restored",
                "Profile restored.",
            ),
            Self::ExportProfile { .. } => (
                LogComponent::Profile,
                "profile_exported",
                "Profile exported.",
            ),
            Self::ExportProfileCode { .. } => (
                LogComponent::Profile,
                "profile_code_exported",
                "Profile share code exported.",
            ),
            Self::CommitProfileImport { .. } => (
                LogComponent::Profile,
                "profile_imported",
                "Profile imported.",
            ),
            Self::CommitProfileCode { .. } => (
                LogComponent::Profile,
                "profile_code_imported",
                "Profile share code imported.",
            ),
            Self::SetProfileModEnabled { enabled: true, .. } => (
                LogComponent::Profile,
                "profile_mod_enabled",
                "Package enabled in profile.",
            ),
            Self::SetProfileModEnabled { enabled: false, .. } => (
                LogComponent::Profile,
                "profile_mod_disabled",
                "Package disabled in profile.",
            ),
            Self::SetAllProfileModsEnabled { enabled: true, .. } => (
                LogComponent::Profile,
                "profile_mods_all_enabled",
                "All eligible packages enabled in profile.",
            ),
            Self::SetAllProfileModsEnabled { enabled: false, .. } => (
                LogComponent::Profile,
                "profile_mods_all_disabled",
                "All packages disabled in profile.",
            ),
            Self::BulkProfileMods {
                action: BulkModAction::Enable,
                ..
            } => (
                LogComponent::Profile,
                "profile_mods_bulk_enabled",
                "Selected packages enabled in profile.",
            ),
            Self::BulkProfileMods {
                action: BulkModAction::Disable,
                ..
            } => (
                LogComponent::Profile,
                "profile_mods_bulk_disabled",
                "Selected packages disabled in profile.",
            ),
            Self::BulkProfileMods {
                action: BulkModAction::Remove,
                ..
            } => (
                LogComponent::Profile,
                "profile_mods_bulk_removed",
                "Selected packages removed from profile.",
            ),
            Self::ReorderProfileMod { .. } => (
                LogComponent::Profile,
                "profile_load_order_changed",
                "Profile load order changed.",
            ),
            Self::SaveProfileConfigFile { .. } => (
                LogComponent::Profile,
                "profile_config_file_saved",
                "Package configuration file saved to profile.",
            ),
            Self::ResetProfileConfigFile { .. } => (
                LogComponent::Profile,
                "profile_config_file_reset",
                "Package configuration file reset to package defaults.",
            ),
            Self::SetProfileModPin { .. } => (
                LogComponent::Profile,
                "profile_mod_pin_changed",
                "Package version pin changed.",
            ),
            Self::SetProfileModIgnore { .. } => (
                LogComponent::Profile,
                "profile_mod_ignore_changed",
                "Package ignored version changed.",
            ),
            Self::SetProfileLoadOrder { .. } => (
                LogComponent::Profile,
                "profile_load_order_changed",
                "Profile load order changed.",
            ),
            Self::RemoveProfileMod { .. } => (
                LogComponent::Profile,
                "profile_mod_removed",
                "Package removed from profile.",
            ),
            Self::SetProfileModConfig { .. } => (
                LogComponent::Profile,
                "profile_mod_configuration_saved",
                "Package configuration saved to profile.",
            ),
            Self::ClearProfileModConfig { .. } => (
                LogComponent::Profile,
                "profile_mod_configuration_reset",
                "Package configuration override cleared.",
            ),
            Self::SyncProfileFolder { .. } => (
                LogComponent::Profile,
                "profile_folder_sync_checked",
                "Profile folder sync checked.",
            ),
            Self::ResolveProfileFolderSync { .. } => (
                LogComponent::Profile,
                "profile_folder_sync_resolved",
                "Profile folder sync conflict resolved.",
            ),
            Self::SaveSettings { .. } => {
                (LogComponent::Manager, "settings_saved", "Settings saved.")
            }
            Self::BeginOrResumeOnboarding => (
                LogComponent::Manager,
                "setup_resumed",
                "Setup opened or resumed.",
            ),
            Self::AdvanceOnboarding => (
                LogComponent::Manager,
                "setup_advanced",
                "Setup step completed.",
            ),
            Self::SkipOnboarding => (
                LogComponent::Manager,
                "setup_skipped",
                "Setup skipped for now.",
            ),
            Self::ResetOnboarding => (LogComponent::Manager, "setup_reset", "Setup reset."),
            Self::ChooseOnboardingInstallation { .. } => (
                LogComponent::Manager,
                "setup_installation_selected",
                "Setup installation selection changed.",
            ),
            Self::ChooseOnboardingProfile { .. } => (
                LogComponent::Manager,
                "setup_profile_selected",
                "Setup profile selected.",
            ),
            Self::MarkSetupReviewed => (
                LogComponent::Manager,
                "setup_reviewed",
                "Setup changes reviewed.",
            ),
            Self::AddCustomCatalog { .. } => (
                LogComponent::Catalog,
                "catalog_source_added",
                "Custom catalog source added.",
            ),
            Self::SetCatalogEnabled { enabled: true, .. } => (
                LogComponent::Catalog,
                "catalog_enabled",
                "Catalog source enabled.",
            ),
            Self::SetCatalogEnabled { enabled: false, .. } => (
                LogComponent::Catalog,
                "catalog_disabled",
                "Catalog source disabled.",
            ),
            Self::RemoveCustomCatalog { .. } => (
                LogComponent::Catalog,
                "catalog_source_removed",
                "Custom catalog source removed.",
            ),
            Self::GetOverview
            | Self::ConfigFields { .. }
            | Self::ListGameInstallations
            | Self::GetStandardLaunchUri { .. }
            | Self::InspectGameRuntime { .. }
            | Self::GetLaunchPlan { .. }
            | Self::RecordStandardLaunchHandoff { .. }
            | Self::OpenMods
            | Self::ClearRecentActivity
            | Self::ListProfiles
            | Self::ListProfileHistory { .. }
            | Self::ExportProfileBundle { .. }
            | Self::PreviewProfileBundle { .. }
            | Self::ImportProfileBundle { .. }
            | Self::ListDownloads
            | Self::CancelDownload { .. }
            | Self::ListStagedUpdates
            | Self::RecoverStagedUpdate { .. }
            | Self::PreviewProfileImport { .. }
            | Self::PreviewProfileCode { .. }
            | Self::ReviewLocalPackage { .. }
            | Self::CancelLocalPackageReview { .. }
            | Self::ImportLocalPackage { .. }
            | Self::ListProfileMods { .. }
            | Self::AnalyzeProfileHealth { .. }
            | Self::PreviewModToggle { .. }
            | Self::ListProfileConfigFiles { .. }
            | Self::OpenConfigFolder { .. }
            | Self::GetDeploymentStatus { .. }
            | Self::PreviewProfileDeployment { .. }
            | Self::DeployProfileToInstallation { .. }
            | Self::VerifyProfileDeployment { .. }
            | Self::RestoreInstallationVanilla { .. }
            | Self::RecoverInstallationDeployment { .. }
            | Self::PreviewProfileModUpdates { .. }
            | Self::GetSettings
            | Self::GetOnboarding
            | Self::ListRecentActivity { .. }
            | Self::ListPackageRecovery
            | Self::PreviewPackageRecovery { .. }
            | Self::DiscardPackageRecovery { .. }
            | Self::RestorePackageRecovery { .. }
            | Self::ListUnusedPackages { .. }
            | Self::PruneUnusedPackages { .. }
            | Self::ListCatalogs
            | Self::ListCatalogPresets
            | Self::RefreshCatalog { .. }
            | Self::SearchCatalogs { .. }
            | Self::GetCatalogPackage { .. }
            | Self::PreviewCatalogPackageInstall { .. }
            | Self::DownloadCatalogPackage { .. }
            | Self::CheckAppUpdate
            | Self::StageAppUpdate { .. }
            | Self::PreviewDiagnostics => return None,
        };
        Some((component, code, message))
    }
}
