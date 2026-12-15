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
            m_profile_mod_update_plan_sha256.clear();
            m_displayed_profile_mod_indices.clear();
            m_selected_profile_mod_id.clear();
            m_profile_mods_profile_id.clear();
            m_profile_mods_revision = 0;
            m_profile_mod_refresh_notice = {};
            {
                BoolGuard guard{ m_updating_profile_mods };
                ProfileModsList().Items().Clear();
            }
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

    std::optional<MainWindow::ProfileModRow> MainWindow::SelectedProfileMod() const
    {
        if (!ProfileModsList())
        {
            return std::nullopt;
        }
        auto const selection_index = ProfileModsList().SelectedIndex();
        if (selection_index < 0 || static_cast<std::size_t>(selection_index) >= m_displayed_profile_mod_indices.size())
        {
            return std::nullopt;
        }
        auto const actual_index = m_displayed_profile_mod_indices[static_cast<std::size_t>(selection_index)];
        if (actual_index >= m_profile_mods.size())
        {
            return std::nullopt;
        }
        return m_profile_mods[actual_index];
    }

    std::optional<MainWindow::ProfileModRow> MainWindow::FindProfileMod(std::string const& package_id) const
    {
        auto const found = std::find_if(m_profile_mods.begin(), m_profile_mods.end(),
            [&package_id](auto const& mod) { return mod.package_id == package_id; });
        if (found == m_profile_mods.end())
        {
            return std::nullopt;
        }
        return *found;
    }

    hstring MainWindow::FormatProfileModDetails(ProfileModRow const& mod) const
    {
        auto const first_newline = mod.source.find('\n');
        auto const source_kind = mod.source.substr(0, first_newline);
        auto const source_label = source_kind == "local" ? Text(L"ProfileModSourceLocal")
            : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");
        auto const source_rest = first_newline == std::string::npos
            ? std::string{}
            : mod.source.substr(first_newline + 1);

        auto details = Text(L"ProfileModPackageIdLabel") + L": " + FromUtf8(mod.package_id) + L"\n"
            + Text(L"ProfileModVersionLabel") + L": " + FromUtf8(mod.version) + L"\n"
            + Text(L"ProfileModStateLabel") + L": "
            + Text(mod.enabled ? L"ProfileModEnabledInProfile" : L"ProfileModDisabledInProfile") + L"\n"
            + Text(L"ProfileModSourceLabel") + L": " + source_label;
        if (source_kind == "local" && !source_rest.empty())
        {
            auto const hash_sep = source_rest.find('\n');
            auto const filename = source_rest.substr(0, hash_sep);
            auto const sha256 = hash_sep == std::string::npos ? std::string{} : source_rest.substr(hash_sep + 1);
            if (!filename.empty())
            {
                details = details + L" · " + FromUtf8(filename);
            }
            if (!sha256.empty())
            {
                details = details + L"\n" + Text(L"LocalPackageSha256Label") + L": " + FromUtf8(sha256);
            }
        }
        else if (!source_rest.empty())
        {
            details = details + L" · " + FromUtf8(source_rest);
        }
        details = details + L"\n" + Text(L"ProfileModDependenciesLabel") + L": "
            + (mod.dependencies.empty() ? Text(L"ProfileModNoDependencies") : FromUtf8(mod.dependencies)) + L"\n"
            + Text(L"ProfileModPinnedVersionLabel") + L": "
            + (mod.pinned_version ? FromUtf8(*mod.pinned_version) : Text(L"ProfileModNotSet")) + L"\n"
            + Text(L"ProfileModIgnoredVersionLabel") + L": "
            + (mod.ignored_version ? FromUtf8(*mod.ignored_version) : Text(L"ProfileModNotSet")) + L"\n"
            + Text(L"ProfileModLoadOrderLabel") + L": "
            + (mod.load_order_index ? to_hstring(*mod.load_order_index + 1) : Text(L"ProfileModOrderUnavailable")) + L"\n"
            + Text(L"ProfileModUpdateLabel") + L": "
            + (mod.update_candidate
                ? FormatProfileModUpdateStatus(*mod.update_candidate)
                : Text(L"ProfileModLocalUpdateUnavailableStatus"));
        return details;
    }

    void MainWindow::UpdateProfileModControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const heavy_busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open
            || m_profile_folder_sync_running;
        auto const busy = heavy_busy || m_profile_mod_toggle_running;
        auto const selected_mod = profile_loaded ? SelectedProfileMod() : std::optional<ProfileModRow>{};
        auto const has_selection = selected_mod.has_value();
        auto const available_update_count = std::count_if(m_profile_mods.begin(), m_profile_mods.end(), [](auto const& mod)
        {
            return mod.update_candidate && mod.update_candidate->status == "available";
        });
        ImportLocalPackageButton().IsEnabled(profile_loaded && !busy);
        RefreshProfileModsButton().IsEnabled(profile.has_value() && !busy);
        UpdateAllProfileModsButton().IsEnabled(profile_loaded && available_update_count > 0 && !busy);
        ProfileModsList().IsEnabled(profile_loaded && !heavy_busy);
        for (auto const& entry : ProfileModsList().Items())
        {
            auto const item = entry.try_as<ListViewItem>();
            auto const card = item ? item.Content().try_as<Border>() : nullptr;
            auto const row_grid = card ? card.Child().try_as<Grid>() : nullptr;
            if (!row_grid)
            {
                continue;
            }
            for (auto const& child : row_grid.Children())
            {
                if (auto const actions = child.try_as<StackPanel>();
                    actions && actions.Orientation() == Orientation::Horizontal)
                {
                    for (auto const& action_child : actions.Children())
                    {
                        if (auto const button = action_child.try_as<Button>(); button && button.Tag())
                        {
                            button.IsEnabled(profile_loaded && !busy);
                        }
                    }
                }
            }
        }
        if (ProfileModsSearchBox()) ProfileModsSearchBox().IsEnabled(profile_loaded && !busy);
        if (ProfileModsFilterCombo()) ProfileModsFilterCombo().IsEnabled(profile_loaded && !busy);
        if (ProfileModsSortCombo()) ProfileModsSortCombo().IsEnabled(profile_loaded && !busy);
        ProfilesList().IsEnabled(!m_profile_mod_operation_running && !m_profile_mod_toggle_running
            && !m_profile_mod_update_confirmation_open && !m_profile_folder_sync_running);
        ProfileModVersionBox().IsEnabled(profile_loaded && has_selection && !busy);
        PinProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ClearProfileModPinButton().IsEnabled(
            profile_loaded && has_selection && selected_mod->pinned_version.has_value() && !busy);
        IgnoreProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ClearProfileModIgnoreButton().IsEnabled(
            profile_loaded && has_selection && selected_mod->ignored_version.has_value() && !busy);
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
        auto const selected = SelectedProfileMod();
        if (!selected)
        {
            m_selected_profile_mod_id.clear();
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            UpdateProfileModControls();
            return;
        }
        m_selected_profile_mod_id = selected->package_id;
        ProfileModDetailsText().Text(FormatProfileModDetails(*selected));
        ProfileModVersionBox().Text(FromUtf8(selected->version));
        UpdateProfileModControls();
    }

    void MainWindow::ProfileModsSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (!m_updating_profile_mods && !m_profile_mod_toggle_running)
        {
            ApplyProfileModsFilter();
        }
    }

    void MainWindow::ProfileModsFilter_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_profile_mods && !m_profile_mod_toggle_running)
        {
            ApplyProfileModsFilter();
        }
    }

    void MainWindow::ProfileModsSort_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_profile_mods && !m_profile_mod_toggle_running)
        {
            ApplyProfileModsFilter();
        }
    }

    void MainWindow::ApplyProfileModsFilter()
    {
        RebuildProfileModsList();
    }

    void MainWindow::RefreshProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        m_profile_mod_refresh_notice = {};
        BeginProfileModsRefresh();
    }
}
