#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::BeginProfileModsRefresh()
    {
        if (!m_core)
        {
            ProfileModsStatusText().Text(Text(L"CoreUnavailableStatus"));
            UpdateProfileModControls();
            return;
        }
        auto const profile = ActiveProfile();
        if (!profile)
        {
            ++m_profile_mod_generation;
            m_profile_mods.clear();
            m_profile_mods_profile_id.clear();
            m_profile_mods_revision = 0;
            m_profile_mod_refresh_notice = {};
            m_updating_profile_mods = true;
            ProfileModsList().Items().Clear();
            m_updating_profile_mods = false;
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            ProfileModsStatusText().Text(Text(L"ProfileModsNoActiveProfileStatus"));
            ConfigurationProfileContextText().Text(Text(L"ConfigurationNoActiveProfileStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationProfileChangedStatus"));
            }
            RebuildConfigurationList();
            m_profile_mods_loading = false;
            UpdateProfileModControls();
            return;
        }


        auto const generation = ++m_profile_mod_generation;
        m_profile_mods_loading = true;
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"ProfileModsLoadingStatus"));
        RefreshProfileModsAsync(profile->id, generation);
    }

    void MainWindow::UpdateProfileModControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        auto const selection_index = ProfileModsList().SelectedIndex();
        auto const has_selection = profile_loaded && selection_index >= 0
            && static_cast<std::size_t>(selection_index) < m_profile_mods.size();
        auto const available_update_count = std::count_if(m_profile_mods.begin(), m_profile_mods.end(), [](auto const& mod)
        {
            return mod.update_candidate && mod.update_candidate->status == "available";
        });
        ImportLocalPackageButton().IsEnabled(profile_loaded && !busy);
        RefreshProfileModsButton().IsEnabled(profile.has_value() && !busy);
        UpdateAllProfileModsButton().IsEnabled(profile_loaded && available_update_count > 0 && !busy);
        ProfileModsList().IsEnabled(profile_loaded && !busy);
        ProfilesList().IsEnabled(!m_profile_mod_operation_running
            && !m_profile_mod_update_confirmation_open && !m_profile_folder_sync_running);
        ProfileModVersionBox().IsEnabled(profile_loaded && has_selection && !busy);
        PinProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ClearProfileModPinButton().IsEnabled(profile_loaded && has_selection && !busy);
        IgnoreProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ClearProfileModIgnoreButton().IsEnabled(profile_loaded && has_selection && !busy);
        RemoveProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ProfileModsProgressRing().IsActive(busy);
        ProfileModsProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateConfigurationControls();
        UpdateCatalogReleaseControls();
        UpdateCatalogControls();
        UpdateProfileFolderSyncControls();
    }

    hstring MainWindow::FormatProfileModUpdateStatus(ProfileModUpdateCandidate const& candidate) const
    {
        auto const status = candidate.status == "available" ? Text(L"ProfileModUpdateAvailableLabel")
            : candidate.status == "up-to-date" ? Text(L"ProfileModUpdateUpToDateLabel")
            : candidate.status == "ignored" ? Text(L"ProfileModUpdateIgnoredLabel")
            : candidate.status == "pinned" ? Text(L"ProfileModUpdatePinnedLabel")
            : candidate.status == "blocked" ? Text(L"ProfileModUpdateBlockedLabel")
            : candidate.status == "metadata-unavailable" ? Text(L"ProfileModUpdateMetadataUnavailableLabel")
            : Text(L"ProfileModUpdateUnknownLabel");
        auto const freshness = candidate.cache_freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
            : candidate.cache_freshness == "stale" ? Text(L"CatalogFreshnessStale")
            : candidate.cache_freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
            : candidate.cache_freshness == "missing" ? Text(L"CatalogFreshnessMissing")
            : Text(L"CatalogFreshnessUnknown");
        auto details = status + L" · " + Text(L"ProfileModUpdateCacheLabel") + L": " + freshness;
        if (candidate.candidate_version)
        {
            details = details + L" · " + Text(L"ProfileModUpdateCandidateVersionLabel") + L" "
                + FromUtf8(*candidate.candidate_version);
        }
        if (candidate.dependency_count)
        {
            details = details + L" · " + Text(L"ProfileModUpdateDependenciesLabel") + L" "
                + to_hstring(*candidate.dependency_count);
        }
        if (candidate.artifact)
        {
            details = details + L" · " + FromUtf8(candidate.artifact->filename)
                + L" · " + Text(L"CatalogArtifactSizeLabel") + L" "
                + to_hstring(candidate.artifact->size_bytes);
        }
        if (!candidate.reason_code.empty())
        {
            auto const reason = candidate.reason_code == "source-not-configured"
                ? Text(L"ProfileModUpdateReasonSourceNotConfigured")
                : candidate.reason_code == "source-disabled" ? Text(L"ProfileModUpdateReasonSourceDisabled")
                : candidate.reason_code == "catalog-refresh-required" ? Text(L"ProfileModUpdateReasonRefreshRequired")
                : candidate.reason_code == "invalid-installed-version" ? Text(L"ProfileModUpdateReasonInvalidInstalledVersion")
                : candidate.reason_code == "invalid-pinned-version" ? Text(L"ProfileModUpdateReasonInvalidPinnedVersion")
                : candidate.reason_code == "pinned-version-unavailable" ? Text(L"ProfileModUpdateReasonPinnedUnavailable")
                : candidate.reason_code == "platform-target-unavailable" ? Text(L"ProfileModUpdateReasonPlatformUnavailable")
                : candidate.reason_code == "artifact-unavailable" ? Text(L"ProfileModUpdateReasonArtifactUnavailable")
                : Text(L"ProfileModUpdateReasonDependencyBlocked");
            details = details + L"\n" + reason;
        }
        return details;
    }

    void MainWindow::SetProfileModOperationBusy(bool busy)
    {
        m_profile_mod_operation_running = busy;
        UpdateProfileModControls();
    }

    void MainWindow::ProfileModsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_profile_mods)
        {
            return;
        }
        auto const index = ProfileModsList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profile_mods.size())
        {
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            UpdateProfileModControls();
            return;
        }
        auto const& mod = m_profile_mods[static_cast<std::size_t>(index)];
        auto const source_kind = mod.source.substr(0, mod.source.find('\n'));
        auto const source_label = source_kind == "local" ? Text(L"ProfileModSourceLocal")
            : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");
        auto source_detail = mod.source.substr(mod.source.find('\n') == std::string::npos ? mod.source.size() : mod.source.find('\n') + 1);
        auto details = Text(L"ProfileModPackageIdLabel") + L": " + FromUtf8(mod.package_id) + L"\n"
            + Text(L"ProfileModVersionLabel") + L": " + FromUtf8(mod.version) + L"\n"
            + Text(L"ProfileModStateLabel") + L": " + Text(mod.enabled ? L"ProfileModEnabledInProfile" : L"ProfileModDisabledInProfile") + L"\n"
            + Text(L"ProfileModSourceLabel") + L": " + source_label;
        if (!source_detail.empty()) details = details + L" · " + FromUtf8(source_detail);
        details = details + L"\n" + Text(L"ProfileModDependenciesLabel") + L": "
            + (mod.dependencies.empty() ? Text(L"ProfileModNoDependencies") : FromUtf8(mod.dependencies)) + L"\n"
            + Text(L"ProfileModPinnedVersionLabel") + L": "
            + (mod.pinned_version ? FromUtf8(*mod.pinned_version) : Text(L"ProfileModNotSet")) + L"\n"
            + Text(L"ProfileModIgnoredVersionLabel") + L": "
            + (mod.ignored_version ? FromUtf8(*mod.ignored_version) : Text(L"ProfileModNotSet")) + L"\n"
            + Text(L"ProfileModLoadOrderLabel") + L": "
            + (mod.load_order_index ? to_hstring(*mod.load_order_index + 1) : Text(L"ProfileModOrderUnavailable"));
        details = details + L"\n" + Text(L"ProfileModUpdateLabel") + L": "
            + (mod.update_candidate
                ? FormatProfileModUpdateStatus(*mod.update_candidate)
                : Text(L"ProfileModLocalUpdateUnavailableStatus"));
        ProfileModDetailsText().Text(details);
        ProfileModVersionBox().Text(FromUtf8(mod.version));
        UpdateProfileModControls();
    }

    void MainWindow::ProfileModsSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        ApplyProfileModsFilter();
    }

    void MainWindow::ApplyProfileModsFilter()
    {
        if (!ProfileModsSearchBox() || !ProfileModsList() || !ProfileModsNoSearchResultsText())
        {
            return;
        }

        auto const query = SearchKey(ProfileModsSearchBox().Text());
        std::size_t visible_count{};
        auto const item_count = std::min<std::size_t>(m_profile_mods.size(), ProfileModsList().Items().Size());
        for (std::size_t index = 0; index < item_count; ++index)
        {
            auto const& mod = m_profile_mods[index];
            std::wstring searchable = std::wstring(FromUtf8(mod.package_id)) + L"\n"
                + std::wstring(FromUtf8(mod.version)) + L"\n" + std::wstring(FromUtf8(mod.source));
            std::transform(searchable.begin(), searchable.end(), searchable.begin(), [](wchar_t value)
            {
                return static_cast<wchar_t>(std::towlower(value));
            });
            auto const matches = query.empty() || searchable.find(query) != std::wstring::npos;
            auto const item = ProfileModsList().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ListViewItem>();
            if (item)
            {
                item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
                visible_count += matches ? 1u : 0u;
            }
        }

        auto const no_matches = !query.empty() && !m_profile_mods.empty() && visible_count == 0;
        ProfileModsNoSearchResultsText().Visibility(no_matches ? Visibility::Visible : Visibility::Collapsed);
        auto const selected_index = ProfileModsList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < item_count)
        {
            auto const selected = ProfileModsList().Items().GetAt(static_cast<std::uint32_t>(selected_index)).try_as<ListViewItem>();
            if (selected && selected.Visibility() == Visibility::Collapsed)
            {
                m_updating_profile_mods = true;
                ProfileModsList().SelectedIndex(-1);
                m_updating_profile_mods = false;
                ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            }
        }
        UpdateProfileModControls();
    }

    void MainWindow::RefreshProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        m_profile_mod_refresh_notice = {};
        BeginProfileModsRefresh();
    }
}
