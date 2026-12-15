use super::*;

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
            Self::ImportLocalPackage { .. } => (
                LogComponent::Package,
                "local_package_imported",
                "Local package was imported into a profile.",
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
            Self::RefreshCatalog { .. } => (
                LogComponent::Catalog,
                "catalog_refreshed",
                "Catalog index refreshed.",
            ),
            Self::CheckAppUpdate => (
                LogComponent::Update,
                "app_update_checked",
                "Waypoint app update check completed.",
            ),
            Self::StageAppUpdate { .. } => (
                LogComponent::Update,
                "app_update_staged",
                "Waypoint app update package was staged and verified.",
            ),
            Self::GetOverview
            | Self::ConfigFields { .. }
            | Self::ListGameInstallations
            | Self::GetStandardLaunchUri { .. }
            | Self::InspectGameRuntime { .. }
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
            | Self::ListProfileMods { .. }
            | Self::AnalyzeProfileHealth { .. }
            | Self::PreviewModToggle { .. }
            | Self::ListProfileConfigFiles { .. }
            | Self::PreviewProfileModUpdates { .. }
            | Self::GetSettings
            | Self::GetOnboarding
            | Self::ListRecentActivity { .. }
            | Self::ListPackageRecovery
            | Self::PreviewPackageRecovery { .. }
            | Self::DiscardPackageRecovery { .. }
            | Self::RestorePackageRecovery { .. }
            | Self::ListCatalogs
            | Self::SearchCatalogs { .. }
            | Self::GetCatalogPackage { .. }
            | Self::PreviewCatalogPackageInstall { .. }
            | Self::DownloadCatalogPackage { .. }
            | Self::PreviewDiagnostics => return None,
        };
        Some((component, code, message))
    }
}
