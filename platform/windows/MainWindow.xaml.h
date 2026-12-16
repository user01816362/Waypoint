#pragma once
#include "MainWindow.g.h"
#include "CoreClient.h"
#include <deque>
#include <map>
#include <set>
#include <winrt/Microsoft.UI.Dispatching.h>
#include <winrt/Microsoft.UI.Windowing.h>
#include <winrt/Microsoft.Windows.ApplicationModel.Resources.h>

namespace winrt::WaypointWindows::implementation
{
    struct MainWindow : MainWindowT<MainWindow>
    {
        MainWindow();

        void ModsPage_SelectionChanged(
            Microsoft::UI::Xaml::Controls::SelectorBar const& sender,
            Microsoft::UI::Xaml::Controls::SelectorBarSelectionChangedEventArgs const& args);
        void SettingsSectionBar_SelectionChanged(
            Microsoft::UI::Xaml::Controls::SelectorBar const& sender,
            Microsoft::UI::Xaml::Controls::SelectorBarSelectionChangedEventArgs const& args);
        void OpenRecovery_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void BackToLibrary_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void WorkspaceContextFlyout_Opening(IInspectable const& sender, IInspectable const& args);
        void HeaderPlay_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void HeaderDownloadsFlyout_Opening(IInspectable const& sender, IInspectable const& args);
        void HeaderDownloadsFlyout_Closed(IInspectable const& sender, IInspectable const& args);
        void RefreshHeaderDownloads_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void GameSearch_TextChanged(IInspectable const&, Microsoft::UI::Xaml::Controls::TextChangedEventArgs const&);
        void GameInstallationsHost_SizeChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::SizeChangedEventArgs const& args);
        void RefreshGameInstallations_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget DiscoverGames_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ChooseGameFolder_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);

        winrt::fire_and_forget NavigationView_SelectionChanged(
            Microsoft::UI::Xaml::Controls::NavigationView const& sender,
            Microsoft::UI::Xaml::Controls::NavigationViewSelectionChangedEventArgs const& args);
        void ProfilesList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ProfilesSearch_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        void ProfilesScopeFilter_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void CatalogSearchBox_KeyDown(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Input::KeyRoutedEventArgs const& args);
        void CatalogGameScope_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void CatalogResultsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void CatalogDetailClose_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void CatalogPackageVersion_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        winrt::fire_and_forget DownloadCatalogPackage_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void CommunityCatalogPresetsFlyout_Opening(IInspectable const& sender, IInspectable const& args);
        void ProfileHealth_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void DeploymentMenuFlyout_Opening(IInspectable const& sender, IInspectable const& args);
        void DeployProfile_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void VerifyDeployment_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RestoreVanilla_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RecoverDeployment_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void EnableAllProfileMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void DisableAllProfileMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void BulkModsAction_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorClose_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorUpdate_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorMoveUp_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorMoveDown_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorPin_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorClearPin_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorIgnore_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorClearIgnore_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorEditConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void InspectorRemove_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ProfileModsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ProfileModsList_DragItemsStarting(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::DragItemsStartingEventArgs const& args);
        void ProfileModsList_DragItemsCompleted(
            Microsoft::UI::Xaml::Controls::ListViewBase const& sender,
            Microsoft::UI::Xaml::Controls::DragItemsCompletedEventArgs const& args);
        void ProfileModsSearch_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        void ProfileModsFilter_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ProfileModsSort_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ConfigurationModsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ConfigurationJsonEditor_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        void ConfigFileSelector_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ConfigRawTextToggle_Toggled(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ConfigRawTextEditor_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        winrt::fire_and_forget SwitchToJsonConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SwitchToCfgConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RevertConfigChanges_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void OpenConfigFolder_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveConfigFile_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ResetConfigFile_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::Windows::Foundation::IAsyncOperation<winrt::Windows::Data::Json::JsonObject> ProfileFileRequest(winrt::Windows::Data::Json::JsonObject command);
        void ProfileAction_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ClearActivity_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget AddCustomCatalog_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void SearchCatalogs_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void Mods_DragEnter(IInspectable const&, Microsoft::UI::Xaml::DragEventArgs const& args);
        void Mods_DragOver(IInspectable const&, Microsoft::UI::Xaml::DragEventArgs const& args);
        void Mods_DragLeave(IInspectable const&, Microsoft::UI::Xaml::DragEventArgs const& args);
        winrt::fire_and_forget Mods_Drop(IInspectable const&, Microsoft::UI::Xaml::DragEventArgs args);
        winrt::fire_and_forget ReviewModFile(winrt::hstring dropped);
        void ImportLocalPackage_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshProfileMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void UpdateAllProfileMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget EditConfigFields_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveProfileConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ClearProfileConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ReloadProfileConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshActivity_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshPackageRecovery_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget RefreshDiagnostics_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveDiagnostics_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget CheckForUpdates_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget StageAppUpdate_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshStagedUpdates_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ScanStorageCleanup_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget PruneStorageCleanup_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveSettings_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void AppearanceCombo_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void NavigationShortcut_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void AppWindow_Closing(
            Microsoft::UI::Windowing::AppWindow const& sender,
            Microsoft::UI::Windowing::AppWindowClosingEventArgs const& args);

    private:
        struct GameInstallationRow
        {
            std::string id;
            std::optional<std::string> game_id;
            std::string display_name;
            std::string path;
            std::string source;
            std::optional<std::string> provider_product_id;
            std::optional<std::string> provider_build_id;
            std::string identity_status;
            std::string compatibility_status;
            bool selected{};
            bool present{};
            bool standard_launch_available{};
            bool modded_launch_available{};
            std::string standard_launch_unavailable_reason;
            std::vector<std::string> identity_evidence;
            std::string launch_custom_args;
            std::optional<std::string> launch_proton_dll_override;
        };

        struct ProfileRow
        {
            std::string id;
            std::string name;
            std::string target_kind;
            std::optional<std::string> target_id;
            std::optional<std::string> target_display_name;
            std::uint64_t revision{};
            std::uint64_t installed_package_count{};
            std::uint64_t enabled_package_count{};
            bool active{};
            bool is_current{};
        };

        struct AvailableAppUpdate
        {
            std::string tag;
            std::string version;
            std::string published_at;
            std::string release_notes;
            std::string source;
            std::string asset_name;
            std::uint64_t size_bytes{};
            std::string expected_sha256;
        };

        struct CatalogRow
        {
            std::string id;
            std::string name;
            std::string index_url;
            std::string origin;
            std::string format;
            std::string freshness;
            std::string last_refresh_status;
            std::string last_refresh_error_code;
            std::optional<std::uint64_t> cached_package_count;
            std::optional<std::uint64_t> fetched_at_unix_seconds;
            std::optional<std::uint64_t> last_refresh_attempt_at_unix_seconds;
            bool enabled{};
        };

        struct CatalogPresetRow
        {
            std::string id;
            std::string name;
            std::string community_slug;
            std::string game_id;
            std::string index_url;
            std::string catalog_format;
            bool already_added{};
        };

        struct CatalogPackageRow
        {
            std::string catalog_id;
            std::string catalog_name;
            std::string origin;
            std::string format;
            std::string freshness;
            std::string package_id;
            std::string name;
            std::string author;
            std::string description;
            std::vector<std::string> categories;
            bool is_deprecated{};
            std::optional<std::uint64_t> downloads;
            std::optional<std::uint64_t> rating_score;
            std::optional<std::string> latest_version;
        };

        struct ProfileModUpdateArtifact
        {
            std::string filename;
            std::uint64_t size_bytes{};
            std::optional<std::string> sha256;
            std::string checksum_status;
        };

        struct ProfileModUpdateCandidate
        {
            std::string catalog_id;
            std::string package_id;
            std::string current_version;
            std::string status;
            std::string cache_freshness;
            std::string reason_code;
            std::optional<std::string> candidate_version;
            std::optional<std::uint64_t> dependency_count;
            std::optional<ProfileModUpdateArtifact> artifact;
            std::string release_notes;
        };

        struct ProfileFileConflictRow
        {
            std::string relative_path;
            std::vector<std::string> packages;
            std::string winning_package_id;
            bool identical_content{};
        };

        struct ProfileModRow
        {
            std::string package_id;
            std::string version;
            std::string source;
            std::string dependencies;
            std::vector<std::string> dependency_ids;
            std::optional<std::string> pinned_version;
            std::optional<std::string> ignored_version;
            std::optional<std::uint64_t> load_order_index;
            std::string config_json;
            bool enabled{};
            bool has_config_override{};
            std::uint64_t conflict_count{};
            std::vector<std::string> conflicting_packages;
            std::optional<ProfileModUpdateCandidate> update_candidate;
        };

        struct PendingModToggle
        {
            std::string package_id;
            bool desired_enabled{};
        };

        struct ProfileHealthIssueRow
        {
            std::string severity;
            std::string code;
            std::optional<std::string> package_id;
            std::vector<std::string> related_packages;
            std::string detail;
            std::optional<std::string> fixable_action;
        };

        struct ProfileHealthReport
        {
            std::string profile_id;
            std::uint64_t revision{};
            std::string status;
            std::uint64_t error_count{};
            std::uint64_t warning_count{};
            std::uint64_t file_conflict_count{};
            std::uint64_t missing_dependency_count{};
            std::uint64_t disabled_dependency_count{};
            std::uint64_t update_available_count{};
            std::vector<ProfileHealthIssueRow> issues;
        };

        struct DeploymentStatusInfo
        {
            std::string installation_id;
            bool has_deployment{};
            std::optional<std::string> operation_id;
            std::optional<std::string> profile_id;
            std::optional<std::string> phase;
            std::uint64_t deployed_file_count{};
            std::uint64_t backup_count{};
            bool game_files_modified{};
            bool modded_launch_available{};
        };

        struct ConfigFileEntryRow
        {
            std::string section;
            std::string key;
            std::string value;
            std::optional<std::string> default_value;
            std::string description;
            std::string value_kind;
            std::vector<std::string> acceptable_values;
            std::optional<double> min_value;
            std::optional<double> max_value;
        };

        struct ConfigFileRow
        {
            std::string relative_path;
            std::string format;
            std::string raw_text;
            std::string config_source;
            bool has_override{};
            std::optional<bool> synced_with_installation;
            std::vector<ConfigFileEntryRow> entries;
        };

        struct ConfigFolderRow
        {
            std::string relative_path;
            std::string path;
            bool exists{};
        };

        struct ActiveDownloadRow
        {
            std::uint64_t id{};
            std::string kind;
            std::uint64_t completed_bytes{};
            std::uint64_t total_bytes{};
            bool cancel_requested{};
        };

        struct ProfileFolderSyncConflict
        {
            std::string profile_id;
            std::string folder_path;
            std::uint64_t local_revision{};
            std::optional<std::uint64_t> shared_revision;
            std::string local_copy;
            std::optional<std::string> shared_copy;
        };

        struct PendingPackageOperation
        {
            std::string operation_id;
            std::string kind;
            std::optional<std::string> package_id;
            std::optional<std::string> version;
            std::string reason_code;
            std::vector<std::string> affected_files;
            std::uint64_t total_file_count{};
            std::uint64_t total_file_bytes{};
            bool can_restore{};
        };

        struct UnusedPackageRow
        {
            std::string package_id;
            std::string version;
            std::uint64_t file_count{};
            std::uint64_t total_bytes{};
            bool retained_for_history{};
            bool operator==(UnusedPackageRow const&) const = default;
        };

        winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader m_resources{ nullptr };
        std::unique_ptr<CoreClient> m_core;
        winrt::Windows::Data::Json::JsonObject m_settings_json{ nullptr };
        winrt::Microsoft::UI::Dispatching::DispatcherQueueTimer m_downloads_timer{ nullptr };
        bool m_downloads_flyout_open{};
        std::vector<GameInstallationRow> m_game_installations;
        std::vector<ProfileRow> m_profiles;
        std::vector<CatalogRow> m_catalogs;
        std::vector<CatalogPresetRow> m_catalog_presets;
        std::vector<CatalogPackageRow> m_catalog_results;
        std::vector<winrt::Windows::Data::Json::JsonObject> m_catalog_releases;
        winrt::Windows::Data::Json::JsonObject m_catalog_detail_json{ nullptr };
        std::vector<ProfileModRow> m_profile_mods;
        std::vector<std::string> m_profile_load_order;
        std::vector<ProfileFileConflictRow> m_profile_file_conflicts;
        std::optional<ProfileHealthReport> m_profile_health;
        std::optional<DeploymentStatusInfo> m_deployment_status;
        std::set<std::string> m_checked_profile_mods;
        std::set<std::string> m_mods_with_missing_deps;
        std::set<std::string> m_mods_with_disabled_deps;
        std::map<std::string, std::string> m_profile_mod_update_plan_sha256;
        std::vector<std::size_t> m_displayed_profile_mod_indices;
        std::string m_selected_profile_mod_id;
        std::string m_dragged_mod_package_id;
        std::deque<PendingModToggle> m_pending_mod_toggles;
        bool m_mod_toggle_queue_draining{};
        std::vector<PendingPackageOperation> m_pending_package_operations;
        std::vector<ActiveDownloadRow> m_active_downloads;
        std::optional<ProfileFolderSyncConflict> m_profile_folder_sync_conflict;
        std::optional<std::string> m_diagnosticPreview;
        std::optional<AvailableAppUpdate> m_availableAppUpdate;
        std::vector<std::string> m_staged_update_tags;
        bool m_staged_updates_loading{};
        std::vector<UnusedPackageRow> m_unused_packages;
        std::uint64_t m_unused_total_reclaimable_bytes{};
        std::uint64_t m_unused_total_stored_bytes{};
        std::uint64_t m_unused_total_stored_count{};
        bool m_last_scan_include_history{};
        bool m_storage_cleanup_running{};
        std::vector<ConfigFileRow> m_config_files;
        std::vector<ConfigFolderRow> m_config_folders;
        std::size_t m_selected_config_file_index{};
        std::map<std::string, std::string> m_config_file_pending_edits;
        std::string m_pending_config_package_id;
        bool m_config_force_json_mode{};
        std::size_t m_game_card_columns{ 2 };
        std::uint64_t m_profiles_generation{};
        std::uint64_t m_catalogs_generation{};
        std::uint64_t m_activity_generation{};
        std::uint64_t m_downloads_generation{};
        std::uint64_t m_settings_generation{};
        std::uint64_t m_profile_health_generation{};
        std::uint64_t m_deployment_generation{};
        std::uint64_t m_config_files_generation{};
        bool m_settings_save_in_flight{};
        std::optional<winrt::hstring> m_pending_appearance_save;
        bool m_updating_game_installations{};
        bool m_game_installation_operation_running{};
        bool m_updating_profiles{};
        bool m_app_update_operation_running{};
        bool m_startup_update_check_started{};
        bool m_download_updates_automatically{};
        bool m_updating_catalogs{};
        bool m_updating_catalog_results{};
        bool m_catalog_operation_running{};
        bool m_catalog_package_operation_running{};
        bool m_catalog_package_confirmation_open{};
        bool m_updating_catalog_release_selection{};
        bool m_catalog_search_has_run{};
        std::uint64_t m_catalog_detail_generation{};
        std::string m_catalog_detail_id;
        std::string m_catalog_detail_package_id;
        std::string m_catalog_detail_package_name;
        std::uint64_t m_profile_mod_generation{};
        std::uint64_t m_profile_mods_revision{};
        std::string m_profile_mods_profile_id;
        winrt::hstring m_profile_mod_refresh_notice;
        bool m_updating_profile_mods{};
        bool m_profile_mods_loading{};
        bool m_profile_mod_operation_running{};
        bool m_profile_mod_update_confirmation_open{};
        bool m_profile_folder_sync_running{};
        bool m_deployment_operation_running{};
        winrt::hstring m_current_page;
        winrt::hstring m_settings_section{ L"general" };
        winrt::Microsoft::UI::Xaml::Controls::NavigationViewItem m_current_navigation_item{ nullptr };
        std::string m_configuration_profile_id;
        std::string m_configuration_package_id;
        std::string m_configuration_baseline_json;
        std::uint64_t m_configuration_revision{};
        bool m_configuration_has_override{};
        bool m_updating_configuration_list{};
        bool m_updating_configuration_editor{};
        bool m_navigation_selection_guard{};
        bool m_updating_settings{};
        bool m_updating_navigation_shortcuts{};
        bool m_dialog_open{};
        bool m_configuration_dirty{};
        bool m_config_file_raw_mode{};
        bool m_config_file_dirty{};
        bool m_config_files_loading{};
        bool m_configuration_stale{};
        bool m_configuration_size_valid{ true };
        bool m_configuration_operation_running{};
        bool m_configuration_transition_running{};
        bool m_package_recovery_loading{};
        bool m_allow_app_close{};

        bool IsModToggleBusy() const noexcept { return m_mod_toggle_queue_draining || !m_pending_mod_toggles.empty(); }
        bool IsDeploymentInterrupted() const noexcept;
        std::optional<GameInstallationRow> ActiveGameInstallation() const;

        winrt::hstring Text(wchar_t const* key) const;
        void SetStatus(winrt::hstring const& value);
        Microsoft::UI::Xaml::ElementTheme ActiveElementTheme();
        Microsoft::UI::Xaml::Media::Brush LookupThemeBrush(wchar_t const* key);
        void RefreshThemedViews();
        void ApplyAppearanceTheme(winrt::hstring const& appearance);
        void UpdateSettingsSaveControls();
        winrt::fire_and_forget PersistAppearanceAsync(winrt::hstring appearance);
        void PrepareDialog(Microsoft::UI::Xaml::Controls::ContentDialog const& dialog);
        winrt::Windows::Foundation::IAsyncOperation<Microsoft::UI::Xaml::Controls::ContentDialogResult> ShowDialogSafelyAsync(
            Microsoft::UI::Xaml::Controls::ContentDialog dialog);
        winrt::Windows::Foundation::IAsyncOperation<winrt::Windows::Data::Json::IJsonValue> CoreRequestAsync(
            winrt::Windows::Data::Json::JsonObject command);
        void UpdateWorkspaceHeaderSummary();
        void UpdateGlobalRecoveryBanner();
        void UpdateDownloadsHeaderUI();
        void UpdateDownloadsPollingTimer();
        void RefreshDownloads();
        winrt::fire_and_forget RefreshDownloadsAsync(std::uint64_t generation);
        void ShowSettingsSection(winrt::hstring const& section);
        void ShowPage(winrt::hstring const& page);
        void NavigateToPage(winrt::hstring const& page);
        void RequestNavigationToPage(winrt::hstring const& page);
        void RefreshLibrary();
        winrt::fire_and_forget RefreshLibraryAsync();
        void RefreshGameInstallations();
        winrt::fire_and_forget RefreshGameInstallationsAsync(winrt::hstring completion_status = {}, bool open_mods = false);
        winrt::fire_and_forget AddGameInstallationAsync(std::string path);
        winrt::fire_and_forget SelectGameInstallationByIdAsync(std::string installation_id, bool open_mods);
        winrt::fire_and_forget RemoveGameInstallationByIdAsync(std::string installation_id);
        winrt::fire_and_forget LaunchStandardGameByIdAsync(std::string installation_id);
        winrt::fire_and_forget OpenFolderPathAsync(std::string path);
        winrt::fire_and_forget ShowGameInstallationDetailsAsync(std::string installation_id);
        winrt::fire_and_forget PopulateGameRuntimeInspectionAsync(
            std::string installation_id,
            Microsoft::UI::Xaml::Controls::StackPanel runtime_container,
            std::shared_ptr<bool> dialog_open_flag);
        winrt::fire_and_forget ShowGameLaunchOptionsDialogAsync(std::string installation_id);
        bool ParseGameInstallation(
            winrt::Windows::Data::Json::JsonObject const& value,
            GameInstallationRow& row) const;
        bool ParseGameInstallations(
            winrt::Windows::Data::Json::JsonObject const& response,
            std::vector<GameInstallationRow>& rows) const;
        void RebuildGameCards();
        void ApplyGameFilter();
        void UpdateGameInstallationControls();
        void SetGameInstallationBusy(bool busy);
        std::optional<GameInstallationRow> FindGameInstallation(std::string const& installation_id) const;
        void RefreshProfiles(bool open_mods = false, winrt::hstring completion_status = {}, bool refresh_mods_after = false);
        winrt::fire_and_forget RefreshProfilesAsync(
            bool open_mods,
            std::uint64_t generation,
            winrt::hstring completion_status,
            bool refresh_mods_after);
        winrt::fire_and_forget SelectProfileAsync(std::string profile_id, std::string profile_name);
        winrt::fire_and_forget SwitchWorkspaceProfileAsync(std::string profile_id, std::string profile_name);
        void ApplyProfilesFilter();
        void BeginProfileModsRefresh();
        winrt::fire_and_forget RefreshProfileModsAsync(std::string profile_id, std::uint64_t generation);
        winrt::fire_and_forget RefreshProfileHealthAsync(
            std::string profile_id,
            std::uint64_t generation,
            bool refresh_on_conflict_mismatch = false);
        void UpdateProfileHealthBadge();
        winrt::fire_and_forget ShowProfileHealthDialogAsync();
        winrt::fire_and_forget EnableDisabledDependenciesAsync(std::vector<std::string> package_ids);
        void RefreshDeploymentStatus();
        winrt::fire_and_forget RefreshDeploymentStatusAsync(std::string installation_id, std::uint64_t generation);
        void UpdateDeploymentStatusUI();
        winrt::fire_and_forget PreviewAndDeployProfileAsync();
        winrt::fire_and_forget VerifyProfileDeploymentAsync();
        winrt::fire_and_forget RestoreInstallationVanillaAsync();
        winrt::fire_and_forget RecoverInstallationDeploymentAsync();
        void RebuildProfileModsList();
        void ApplyProfileModsFilter();
        void UpdateProfileModControls();
        void UpdateProfileModsBulkBar();
        void UpdateProfileModInspector();
        void OpenProfileModInspector(std::string const& package_id);
        void UpdateModsHeroHeader();
        bool CanDragReorderMods();
        bool CanAcceptModDrop(Microsoft::UI::Xaml::DragEventArgs const& args);
        std::optional<ProfileModRow> SelectedProfileMod();
        std::optional<ProfileModRow> FindProfileMod(std::string const& package_id) const;
        winrt::hstring FormatProfileModUpdateStatus(ProfileModUpdateCandidate const& candidate) const;
        void ProfileModUpdate_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void EnqueueProfileModToggle(std::string package_id, bool desired_enabled);
        void SyncToggleSwitchVisual(std::string const& package_id, bool is_on);
        winrt::fire_and_forget DrainModToggleQueueAsync();
        winrt::fire_and_forget SetAllProfileModsEnabledAsync(bool desired_enabled);
        winrt::fire_and_forget ReorderProfileModAsync(std::string package_id, int delta);
        winrt::fire_and_forget ReorderProfileModToIndexAsync(std::string package_id, std::size_t target_index);
        winrt::fire_and_forget RunBulkModsActionAsync(std::string action_name);
        winrt::fire_and_forget PromptProfileModVersionActionAsync(std::string package_id, bool pin);
        winrt::fire_and_forget RunProfileModActionForPackageAsync(
            std::string package_id,
            std::string action_name,
            winrt::hstring version_override = {});
        winrt::fire_and_forget ReviewProfileModUpdatesAsync(std::vector<std::string> package_ids);
        winrt::fire_and_forget RunProfileModUpdatesAsync(
            std::vector<ProfileModUpdateCandidate> candidates,
            std::string profile_id,
            std::uint64_t expected_revision);
        void SetProfileModOperationBusy(bool busy);
        void OpenConfigurationForPackage(std::string package_id);
        void RebuildConfigurationList();
        void LoadProfileConfiguration(ProfileModRow const& mod);
        bool ParseConfigFileObject(
            winrt::Windows::Data::Json::JsonObject const& obj,
            ConfigFileRow& out) const;
        winrt::fire_and_forget LoadProfileConfigFilesAsync(
            std::string profile_id,
            std::string package_id,
            std::uint64_t generation);
        void RebuildConfigFileEditor();
        void RenderSelectedConfigFile();
        void UpdateConfigFileBadges();
        bool CanSyncSelectedConfigFileToInstallation() const;
        bool HasUnsavedConfigurationChanges() const noexcept;
        void SelectConfigurationPackage(std::string const& package_id);
        void UpdateConfigurationControls();
        bool ValidateConfigurationEditor();
        winrt::Windows::Foundation::IAsyncOperation<bool> PersistProfileConfigurationAsync(bool clear_override);
        winrt::Windows::Foundation::IAsyncOperation<bool> PersistConfigFileAsync();
        winrt::fire_and_forget ResetSelectedConfigFileAsync();
        winrt::fire_and_forget OpenConfigFolderAsync();
        winrt::Windows::Foundation::IAsyncOperation<bool> ConfirmDiscardUnsavedConfigurationAsync();
        winrt::fire_and_forget SelectConfigFileAfterConfirmAsync(std::size_t target_index);
        winrt::fire_and_forget ToggleConfigRawModeAfterConfirmAsync(bool desired_raw_mode);
        winrt::fire_and_forget ResolveUnsavedConfigurationSelectionAsync(std::string target_package_id);
        winrt::fire_and_forget ResolveUnsavedConfigurationNavigationAsync(winrt::hstring target_page);
        winrt::fire_and_forget CancelLocalPackageReviewAsync(std::string review_id);
        std::optional<ProfileRow> ActiveProfile() const;
        std::optional<ProfileRow> FindProfileById(std::string const& profile_id) const;
        std::optional<ProfileRow> SelectedProfile();
        bool ProfileTargetMatchesSelectedInstallation(ProfileRow const& profile) const;
        winrt::hstring ProfileTargetLabel(ProfileRow const& profile) const;
        winrt::hstring FormatProfileListDetails(ProfileRow const& row) const;
        void UpdateProfileListItemDetails(std::size_t index);
        winrt::fire_and_forget ShowProfileFolderSyncDialogAsync(std::string profile_id);
        void UpdateProfileFolderSyncControls();
        winrt::fire_and_forget RunProfileModMutationAsync(
            winrt::Windows::Data::Json::JsonObject command,
            winrt::hstring success_status);
        void RefreshCatalogs(winrt::hstring completion_status = {}, bool rerun_search = false);
        winrt::fire_and_forget RefreshCatalogsAsync(
            std::uint64_t generation,
            winrt::hstring completion_status,
            bool rerun_search);
        void RebuildCatalogSourcesList();
        winrt::fire_and_forget LoadCatalogPresetsAsync();
        winrt::fire_and_forget PromptAddCatalogDialogAsync(std::optional<CatalogPresetRow> preset);
        winrt::fire_and_forget SetCatalogEnabledByIdAsync(std::string catalog_id, bool enabled);
        winrt::fire_and_forget RemoveCustomCatalogByIdAsync(std::string catalog_id);
        void UpdateCatalogControls();
        void BeginCatalogRefresh(std::string catalog_id);
        winrt::fire_and_forget RefreshCatalogAsync(std::string catalog_id);
        void BeginCatalogSearch();
        winrt::fire_and_forget SearchCatalogsAsync(
            std::string query,
            std::optional<std::string> source_id,
            std::optional<std::string> game_id,
            std::string installed_filter);
        void BeginCatalogPackageDetails(std::string catalog_id, std::string package_id);
        winrt::fire_and_forget GetCatalogPackageAsync(
            std::string catalog_id,
            std::string package_id,
            std::uint64_t generation);
        void PopulateCatalogDetailPane(winrt::Windows::Data::Json::JsonObject const& result);
        winrt::hstring FormatCatalogTechnicalDetails(winrt::Windows::Data::Json::JsonObject const& result) const;
        void UpdateCatalogReleaseControls();
        void SetCatalogPackageOperationBusy(bool busy);
        void SetCatalogOperationBusy(bool busy);
        void RefreshSettings();
        winrt::fire_and_forget RefreshSettingsAsync(std::uint64_t generation);
        void RefreshActivity();
        winrt::fire_and_forget RefreshActivityAsync(std::uint64_t generation);
        winrt::fire_and_forget CancelDownloadAsync(std::uint64_t download_id);
        void RefreshPackageRecovery();
        winrt::fire_and_forget RefreshPackageRecoveryAsync();
        winrt::fire_and_forget PackageRecoveryActionAsync(std::string operation_id, bool restore);
        void BeginAppUpdateCheck(bool allowAutomaticStaging = false);
        void BeginAppUpdateStage(std::string expected_tag, bool automatic);
        winrt::fire_and_forget CheckAppUpdateAsync(bool allowAutomaticStaging);
        winrt::fire_and_forget StageAppUpdateAsync(std::string expected_tag, bool automatic);
        void RefreshStagedUpdates();
        winrt::fire_and_forget RefreshStagedUpdatesAsync();
        winrt::fire_and_forget RecoverStagedUpdateAsync(std::string tag);
        void ClearStorageCleanupScanResults();
        void ScanStorageCleanup();
        winrt::fire_and_forget ScanStorageCleanupAsync(bool include_history_retained);
        winrt::Windows::Foundation::IAsyncOperation<bool> SaveSettingsFromControlsAsync();
        void SetAppUpdateBusy(bool busy);
        void ShowAvailableAppUpdate(AvailableAppUpdate const& update);
        winrt::hstring ActivityTitle(winrt::hstring const& code) const;
        winrt::hstring ActivityComponent(winrt::hstring const& component) const;
        winrt::hstring ActivityLevel(winrt::hstring const& level) const;
        winrt::fire_and_forget HandleProfileActionForId(winrt::hstring action, std::optional<std::string> profile_id);
        winrt::Windows::Data::Json::JsonObject MakeCommand(winrt::hstring const& type) const;
        void SetSettingsControls(winrt::Windows::Data::Json::JsonObject const& settings);
        void SetNavigationShortcutControls(winrt::Windows::Data::Json::JsonObject const& settings);
        winrt::Windows::Data::Json::JsonObject NavigationShortcutsFromControls(
            winrt::Windows::Data::Json::JsonObject const& settings);
        void UpdateNavigationShortcutConflict();
        void UpdateNavigationShortcutHints();
        void ConfigureNavigationAccelerators(winrt::Windows::Data::Json::JsonObject const& settings);
        void ReportFailure(winrt::hresult_error const& error);
    };
}

namespace winrt::WaypointWindows::factory_implementation
{
    struct MainWindow : MainWindowT<MainWindow, implementation::MainWindow> {};
}
