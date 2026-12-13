#pragma once
#include "MainWindow.g.h"
#include "CoreClient.h"
#include <winrt/Microsoft.UI.Windowing.h>
#include <winrt/Microsoft.Windows.ApplicationModel.Resources.h>

namespace winrt::WaypointWindows::implementation
{
    struct MainWindow : MainWindowT<MainWindow>
    {
        MainWindow();

        void ModsPage_SelectionChanged(IInspectable const&, Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const&);
        void GameSearch_TextChanged(IInspectable const&, Microsoft::UI::Xaml::Controls::TextChangedEventArgs const&);
        void GameInstallationsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void RefreshGameInstallations_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget DiscoverGames_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ChooseGameFolder_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SelectGameInstallation_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget RemoveGameInstallation_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget LaunchStandardGame_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);

        winrt::fire_and_forget NavigationView_SelectionChanged(
            Microsoft::UI::Xaml::Controls::NavigationView const& sender,
            Microsoft::UI::Xaml::Controls::NavigationViewSelectionChangedEventArgs const& args);
        void ProfilesList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ProfilesSearch_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        void CatalogSourcesList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void CatalogResultsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void CatalogPackageVersion_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        winrt::fire_and_forget DownloadCatalogPackage_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ProfileModsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ProfileModsSearch_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        void ConfigurationModsList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ConfigurationJsonEditor_TextChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::TextChangedEventArgs const& args);
        void SyncProfileFolder_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ResolveProfileFolderSync_Click(
            IInspectable const& sender,
            Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::Windows::Foundation::IAsyncOperation<winrt::Windows::Data::Json::JsonObject> ProfileFileRequest(winrt::Windows::Data::Json::JsonObject command);
        void ProfileAction_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ManageProfiles_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ManageProfilesFromMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget AddCustomCatalog_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshCatalog_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void SetCatalogEnabled_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget RemoveCustomCatalog_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void SearchCatalogs_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ImportLocalPackage_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshProfileMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void UpdateAllProfileMods_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ProfileModAction_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget EditConfigFields_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveProfileConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ClearProfileConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ReloadProfileConfig_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void BeginSetup_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void AdvanceSetup_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ChooseSetupInstallation_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ChooseSetupProfile_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ConfirmSetupReview_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void SkipSetup_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ResetSetup_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshActivity_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void RefreshPackageRecovery_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget RefreshDiagnostics_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveDiagnostics_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void CheckForUpdates_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget StageAppUpdate_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void SaveSettings_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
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
            std::string standard_launch_unavailable_reason;
            std::vector<std::string> identity_evidence;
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
        };

        struct AvailableAppUpdate
        {
            std::string tag;
            std::string version;
            std::string published_at;
            std::string release_notes;
            std::string source;
            std::string asset_name;
            std::string size_bytes;
            std::string expected_sha256;
        };

        struct CatalogRow
        {
            std::string id;
            std::string name;
            std::string index_url;
            std::string origin;
            std::string freshness;
            std::string last_refresh_status;
            std::string last_refresh_error_code;
            std::optional<std::uint64_t> cached_package_count;
            std::optional<std::uint64_t> fetched_at_unix_seconds;
            std::optional<std::uint64_t> last_refresh_attempt_at_unix_seconds;
            bool enabled{};
        };

        struct CatalogPackageRow
        {
            std::string catalog_id;
            std::string catalog_name;
            std::string origin;
            std::string freshness;
            std::string package_id;
            std::string name;
            std::string author;
        };

        struct ProfileModUpdateArtifact
        {
            std::string filename;
            std::uint64_t size_bytes{};
            std::string sha256;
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

        struct ProfileModRow
        {
            std::string package_id;
            std::string version;
            std::string source;
            std::string dependencies;
            std::optional<std::string> pinned_version;
            std::optional<std::string> ignored_version;
            std::optional<std::uint64_t> load_order_index;
            std::string config_json;
            bool enabled{};
            bool has_config_override{};
            std::optional<ProfileModUpdateCandidate> update_candidate;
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

        winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader m_resources{ nullptr };
        std::unique_ptr<CoreClient> m_core;
        std::vector<GameInstallationRow> m_game_installations;
        std::vector<ProfileRow> m_profiles;
        std::vector<CatalogRow> m_catalogs;
        std::vector<CatalogPackageRow> m_catalog_results;
        std::vector<winrt::Windows::Data::Json::JsonObject> m_catalog_releases;
        std::vector<ProfileModRow> m_profile_mods;
        std::vector<PendingPackageOperation> m_pending_package_operations;
        std::optional<ProfileFolderSyncConflict> m_profile_folder_sync_conflict;
        std::optional<std::string> m_diagnosticPreview;
        std::optional<AvailableAppUpdate> m_availableAppUpdate;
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
        winrt::hstring m_current_page;
        winrt::Microsoft::UI::Xaml::Controls::NavigationViewItem m_current_navigation_item{ nullptr };
        std::string m_configuration_profile_id;
        std::string m_configuration_package_id;
        std::string m_configuration_baseline_json;
        std::uint64_t m_configuration_revision{};
        bool m_configuration_has_override{};
        bool m_updating_configuration_list{};
        bool m_updating_configuration_editor{};
        bool m_navigation_selection_guard{};
        bool m_updating_navigation_shortcuts{};
        bool m_configuration_dirty{};
        bool m_configuration_stale{};
        bool m_configuration_size_valid{ true };
        bool m_configuration_operation_running{};
        bool m_configuration_transition_running{};
        bool m_package_recovery_loading{};
        bool m_allow_app_close{};

        winrt::hstring Text(wchar_t const* key) const;
        void SetStatus(winrt::hstring const& value);
        void ShowPage(winrt::hstring const& page);
        void NavigateToPage(winrt::hstring const& page);
        void RequestNavigationToPage(winrt::hstring const& page);
        void RefreshLibrary();
        void RefreshGameInstallations();
        winrt::fire_and_forget RefreshGameInstallationsAsync(winrt::hstring completion_status = {});
        winrt::fire_and_forget AddGameInstallationAsync(std::string path);
        bool ParseGameInstallation(
            winrt::Windows::Data::Json::JsonObject const& value,
            GameInstallationRow& row) const;
        bool ParseGameInstallations(
            winrt::Windows::Data::Json::JsonObject const& response,
            std::vector<GameInstallationRow>& rows) const;
        void ApplyGameFilter();
        void UpdateGameInstallationControls();
        void SetGameInstallationBusy(bool busy);
        std::optional<GameInstallationRow> SelectedGameInstallation();
        void RefreshProfiles();
        void ApplyProfilesFilter();
        void BeginProfileModsRefresh();
        winrt::fire_and_forget RefreshProfileModsAsync(std::string profile_id, std::uint64_t generation);
        void ApplyProfileModsFilter();
        void UpdateProfileModControls();
        winrt::hstring FormatProfileModUpdateStatus(ProfileModUpdateCandidate const& candidate) const;
        void ProfileModUpdate_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget ReviewProfileModUpdatesAsync(std::vector<std::string> package_ids);
        winrt::fire_and_forget RunProfileModUpdatesAsync(
            std::vector<ProfileModUpdateCandidate> candidates,
            std::string profile_id,
            std::uint64_t expected_revision);
        void SetProfileModOperationBusy(bool busy);
        void RebuildConfigurationList();
        void LoadProfileConfiguration(ProfileModRow const& mod);
        void SelectConfigurationPackage(std::string const& package_id);
        void UpdateConfigurationControls();
        bool ValidateConfigurationEditor();
        winrt::Windows::Foundation::IAsyncOperation<bool> PersistProfileConfigurationAsync(bool clear_override);
        winrt::fire_and_forget ResolveUnsavedConfigurationSelectionAsync(std::string target_package_id);
        winrt::fire_and_forget ResolveUnsavedConfigurationNavigationAsync(winrt::hstring target_page);
        winrt::fire_and_forget CancelLocalPackageReviewAsync(std::string review_id);
        std::optional<ProfileRow> ActiveProfile() const;
        std::optional<ProfileRow> SelectedProfile();
        bool ProfileTargetMatchesSelectedInstallation(ProfileRow const& profile) const;
        winrt::hstring ProfileTargetLabel(ProfileRow const& profile) const;
        void BeginProfileFolderSync(
            std::string profile_id,
            std::string folder_path,
            std::optional<std::string> resolution);
        winrt::fire_and_forget ProfileFolderSyncAsync(
            std::string profile_id,
            std::string folder_path,
            std::optional<std::string> resolution,
            std::uint64_t local_revision);
        void UpdateProfileFolderSyncControls();
        void ClearProfileFolderSyncConflict();
        winrt::fire_and_forget RunProfileModMutationAsync(
            winrt::Windows::Data::Json::JsonObject command,
            winrt::hstring success_status);
        void RefreshCatalogs();
        void UpdateCatalogControls();
        void BeginCatalogRefresh(std::string catalog_id);
        winrt::fire_and_forget RefreshCatalogAsync(std::string catalog_id);
        void BeginCatalogSearch();
        winrt::fire_and_forget SearchCatalogsAsync(
            std::string query,
            std::optional<std::string> source_id,
            std::string installed_filter);
        void BeginCatalogPackageDetails(std::string catalog_id, std::string package_id);
        winrt::fire_and_forget GetCatalogPackageAsync(
            std::string catalog_id,
            std::string package_id,
            std::uint64_t generation);
        winrt::hstring FormatCatalogPackageDetails(winrt::Windows::Data::Json::JsonObject const& result) const;
        void UpdateCatalogReleaseControls();
        void SetCatalogPackageOperationBusy(bool busy);
        void SetCatalogOperationBusy(bool busy);
        void EnableProfileActions(bool enabled);
        void RefreshSettings();
        void RefreshOnboarding();
        void RunSetupCommand(winrt::hstring const& type, wchar_t const* success_resource_key);
        void RefreshActivity();
        void RefreshPackageRecovery();
        winrt::fire_and_forget RefreshPackageRecoveryAsync();
        winrt::fire_and_forget PackageRecoveryActionAsync(std::string operation_id, bool restore);
        void BeginAppUpdateCheck(bool allowAutomaticStaging = false);
        void BeginAppUpdateStage(std::string expected_tag, bool automatic);
        winrt::fire_and_forget CheckAppUpdateAsync(bool allowAutomaticStaging);
        winrt::fire_and_forget StageAppUpdateAsync(std::string expected_tag, bool automatic);
        bool SaveSettingsFromControls();
        void SetAppUpdateBusy(bool busy);
        void ShowAvailableAppUpdate(AvailableAppUpdate const& update);
        winrt::hstring ActivityTitle(winrt::hstring const& code) const;
        winrt::hstring ActivityComponent(winrt::hstring const& component) const;
        winrt::hstring ActivityLevel(winrt::hstring const& level) const;
        winrt::fire_and_forget HandleProfileAction(winrt::hstring action);
        winrt::Windows::Data::Json::JsonObject MakeCommand(winrt::hstring const& type) const;
        void SetSettingsControls(winrt::Windows::Data::Json::JsonObject const& settings);
        void SetNavigationShortcutControls(winrt::Windows::Data::Json::JsonObject const& settings);
        winrt::Windows::Data::Json::JsonObject NavigationShortcutsFromControls(
            winrt::Windows::Data::Json::JsonObject const& settings);
        void UpdateNavigationShortcutConflict();
        void ConfigureNavigationAccelerators(winrt::Windows::Data::Json::JsonObject const& settings);
        void ReportFailure(winrt::hresult_error const& error);
    };
}

namespace winrt::WaypointWindows::factory_implementation
{
    struct MainWindow : MainWindowT<MainWindow, implementation::MainWindow> {};
}
