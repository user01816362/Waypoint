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
            ++m_profile_health_generation;
            m_profile_mods.clear();
            m_profile_load_order.clear();
            m_profile_file_conflicts.clear();
            m_profile_health.reset();
            m_checked_profile_mods.clear();
            m_mods_with_missing_deps.clear();
            m_mods_with_disabled_deps.clear();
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
            ProfileModsStatusText().Text(Text(L"ProfileModsNoActiveProfileStatus"));
            ConfigurationProfileContextText().Text(Text(L"ConfigurationNoActiveProfileStatus"));
            if (HasUnsavedConfigurationChanges())
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationProfileChangedStatus"));
            }
            UpdateModsHeroHeader();
            UpdateProfileHealthBadge();
            UpdateProfileModInspector();
            UpdateProfileModsBulkBar();
            RebuildConfigurationList();
            m_profile_mods_loading = false;
            UpdateProfileModControls();
            return;
        }

        auto const generation = ++m_profile_mod_generation;
        m_profile_mods_loading = true;
        UpdateModsHeroHeader();
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"ProfileModsLoadingStatus"));
        RefreshProfileModsAsync(profile->id, generation);
    }

    void MainWindow::UpdateModsHeroHeader()
    {
        if (!ModsHeroContextText())
        {
            return;
        }
        auto const active_game = std::find_if(m_game_installations.begin(), m_game_installations.end(),
            [](auto const& row) { return row.selected; });
        auto const active_profile = ActiveProfile();
        if (!active_profile)
        {
            ModsHeroContextText().Text(active_game != m_game_installations.end()
                ? FromUtf8(active_game->display_name) + L" · " + Text(L"NoActiveProfileStatus")
                : Text(L"NoActiveProfileStatus"));
            return;
        }
        auto const game_name = active_game != m_game_installations.end()
            ? FromUtf8(active_game->display_name) + L" · "
            : hstring{};
        std::uint64_t enabled_count = active_profile->enabled_package_count;
        std::uint64_t total_count = active_profile->installed_package_count;
        if (m_profile_mods_profile_id == active_profile->id)
        {
            total_count = m_profile_mods.size();
            enabled_count = static_cast<std::uint64_t>(std::count_if(
                m_profile_mods.begin(), m_profile_mods.end(),
                [](auto const& mod) { return mod.enabled; }));
        }
        ModsHeroContextText().Text(game_name + FromUtf8(active_profile->name)
            + L" · " + to_hstring(enabled_count) + L"/" + to_hstring(total_count)
            + L" " + Text(L"GameCardModsShortLabel"));
    }

    void MainWindow::UpdateProfileHealthBadge()
    {
        if (!ProfileHealthButton() || !ProfileHealthIcon() || !ProfileHealthText())
        {
            return;
        }
        if (!m_profile_health)
        {
            ProfileHealthButton().IsEnabled(false);
            ProfileHealthIcon().Glyph(L"\uE73E");
            ProfileHealthText().Text(Text(L"ProfileHealthCheckingLabel"));
            return;
        }
        ProfileHealthButton().IsEnabled(true);
        auto const& health = *m_profile_health;
        if (health.status == "error")
        {
            ProfileHealthIcon().Glyph(L"\uE783");
            ProfileHealthText().Text(FormatCount(Text(L"ProfileHealthIssuesCountLabel"), health.error_count + health.warning_count));
        }
        else if (health.status == "warning")
        {
            ProfileHealthIcon().Glyph(L"\uE7BA");
            ProfileHealthText().Text(FormatCount(Text(L"ProfileHealthWarningsCountLabel"), health.warning_count));
        }
        else
        {
            ProfileHealthIcon().Glyph(L"\uE73E");
            ProfileHealthText().Text(Text(L"ProfileHealthHealthyLabel"));
        }
    }

    void MainWindow::UpdateProfileModsBulkBar()
    {
        if (!ProfileModsBulkBar() || !ProfileModsBulkCountText())
        {
            return;
        }
        auto const count = m_checked_profile_mods.size();
        ProfileModsBulkBar().Visibility(count > 0 ? Visibility::Visible : Visibility::Collapsed);
        if (count == 0)
        {
            return;
        }
        ProfileModsBulkCountText().Text(FormatCount(Text(L"ProfileModsBulkSelectedCount"), count));
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        if (BulkEnableModsButton()) BulkEnableModsButton().IsEnabled(!busy);
        if (BulkDisableModsButton()) BulkDisableModsButton().IsEnabled(!busy);
        if (BulkRemoveModsButton()) BulkRemoveModsButton().IsEnabled(!busy);
        if (BulkClearSelectionButton()) BulkClearSelectionButton().IsEnabled(!busy);
    }

    void MainWindow::UpdateProfileModInspector()
    {
        if (!ProfileModInspectorEmptyText() || !ProfileModInspectorBody())
        {
            return;
        }
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const selected = profile_loaded ? SelectedProfileMod() : std::optional<ProfileModRow>{};
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;

        if (!selected)
        {
            ProfileModInspectorEmptyText().Visibility(Visibility::Visible);
            ProfileModInspectorBody().Visibility(Visibility::Collapsed);
            return;
        }

        ProfileModInspectorEmptyText().Visibility(Visibility::Collapsed);
        ProfileModInspectorBody().Visibility(Visibility::Visible);

        ProfileModInspectorTitle().Text(FromUtf8(selected->package_id));
        ProfileModInspectorSubtitle().Text(FromUtf8(selected->version) + L" · "
            + Text(selected->enabled ? L"ProfileModToggleOn" : L"ProfileModToggleOff"));

        auto const order_pos = std::find(m_profile_load_order.begin(), m_profile_load_order.end(), selected->package_id);
        bool const in_order = order_pos != m_profile_load_order.end();
        std::size_t const order_idx = in_order
            ? static_cast<std::size_t>(std::distance(m_profile_load_order.begin(), order_pos))
            : std::size_t{ 0 };
        if (in_order)
        {
            ProfileModInspectorOrderText().Text(Text(L"ProfileModLoadOrderShortLabel") + L" #"
                + to_hstring(order_idx + 1) + L" / " + to_hstring(m_profile_load_order.size()));
        }
        else
        {
            ProfileModInspectorOrderText().Text(Text(L"ProfileModLoadOrderShortLabel") + L": "
                + Text(L"ProfileModOrderUnavailable"));
        }
        InspectorMoveUpButton().IsEnabled(!busy && in_order && order_idx > 0);
        InspectorMoveDownButton().IsEnabled(!busy && in_order && (order_idx + 1U) < m_profile_load_order.size());

        ProfileModInspectorDetailsText().Text(FormatProfileModDetails(*selected));

        ProfileModInspectorConflictsList().Children().Clear();
        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const critical_style = LookupStyle(L"WaypointCriticalTextStyle");
        bool any_conflicts{};
        for (auto const& conflict : m_profile_file_conflicts)
        {
            auto const participates = std::find(conflict.packages.begin(), conflict.packages.end(), selected->package_id)
                != conflict.packages.end();
            if (!participates) continue;
            any_conflicts = true;

            StackPanel entry_panel;
            entry_panel.Spacing(1);
            TextBlock path_text;
            path_text.Text(FromUtf8(conflict.relative_path));
            path_text.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
            path_text.FontSize(11.0);
            path_text.TextWrapping(TextWrapping::Wrap);
            entry_panel.Children().Append(path_text);

            TextBlock winner_text;
            if (conflict.identical_content)
            {
                winner_text.Text(Text(L"ProfileModConflictIdenticalLabel"));
                if (secondary_style) winner_text.Style(secondary_style);
            }
            else if (conflict.winning_package_id == selected->package_id)
            {
                winner_text.Text(Text(L"ProfileModConflictWinsLabel"));
                if (secondary_style) winner_text.Style(secondary_style);
            }
            else
            {
                winner_text.Text(Text(L"ProfileModConflictOverwrittenByPrefix") + L" " + FromUtf8(conflict.winning_package_id));
                if (critical_style) winner_text.Style(critical_style);
            }
            entry_panel.Children().Append(winner_text);
            ProfileModInspectorConflictsList().Children().Append(entry_panel);
        }
        ProfileModInspectorConflictsSection().Visibility(any_conflicts ? Visibility::Visible : Visibility::Collapsed);

        InspectorPinButton().IsEnabled(!busy);
        InspectorClearPinButton().IsEnabled(!busy && selected->pinned_version.has_value());
        InspectorIgnoreButton().IsEnabled(!busy);
        InspectorClearIgnoreButton().IsEnabled(!busy && selected->ignored_version.has_value());
        InspectorEditConfigButton().IsEnabled(!busy);
        InspectorRemoveButton().IsEnabled(!busy);
    }

    void MainWindow::ModsMasterDetailGrid_SizeChanged(IInspectable const&, SizeChangedEventArgs const& args)
    {
        if (!ModsInspectorColumn() || !ProfileModInspectorCard())
        {
            return;
        }
        auto const width = static_cast<double>(args.NewSize().Width);
        if (width <= 0.0)
        {
            return;
        }
        if (width < 760.0)
        {
            ModsInspectorColumn().Width(GridLengthHelper::FromPixels(0.0));
            Grid::SetRow(ProfileModInspectorCard(), 1);
            Grid::SetColumn(ProfileModInspectorCard(), 0);
        }
        else
        {
            ModsInspectorColumn().Width(GridLengthHelper::FromPixels(340.0));
            Grid::SetRow(ProfileModInspectorCard(), 0);
            Grid::SetColumn(ProfileModInspectorCard(), 1);
        }
    }

    std::optional<MainWindow::ProfileModRow> MainWindow::SelectedProfileMod()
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

        auto details = Text(L"ProfileModSourceLabel") + L": " + source_label;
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
        auto const available_update_count = std::count_if(m_profile_mods.begin(), m_profile_mods.end(), [](auto const& mod)
        {
            return mod.update_candidate && mod.update_candidate->status == "available";
        });
        auto const has_mods = !m_profile_mods.empty();
        auto const any_disabled = std::any_of(m_profile_mods.begin(), m_profile_mods.end(), [](auto const& mod) { return !mod.enabled; });
        auto const any_enabled = std::any_of(m_profile_mods.begin(), m_profile_mods.end(), [](auto const& mod) { return mod.enabled; });

        ImportLocalPackageButton().IsEnabled(profile_loaded && !busy);
        RefreshProfileModsButton().IsEnabled(profile.has_value() && !busy);
        UpdateAllProfileModsButton().IsEnabled(profile_loaded && available_update_count > 0 && !busy);
        if (EnableAllProfileModsButton()) EnableAllProfileModsButton().IsEnabled(profile_loaded && has_mods && any_disabled && !busy);
        if (DisableAllProfileModsButton()) DisableAllProfileModsButton().IsEnabled(profile_loaded && has_mods && any_enabled && !busy);
        ProfileModsList().IsEnabled(profile_loaded && !heavy_busy);
        for (auto const& entry : ProfileModsList().Items())
        {
            auto const item = entry.try_as<ListViewItem>();
            auto const card = item ? item.Content().try_as<Border>() : nullptr;
            auto const row_grid = card ? card.Child().try_as<Grid>() : nullptr;
            if (!row_grid) continue;
            for (auto const& child : row_grid.Children())
            {
                if (auto const panel = child.try_as<StackPanel>();
                    panel && panel.Orientation() == Orientation::Horizontal)
                {
                    for (auto const& action_child : panel.Children())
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
        ProfileModsProgressRing().IsActive(busy);
        ProfileModsProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateProfileModInspector();
        UpdateProfileModsBulkBar();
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
        }
        else
        {
            m_selected_profile_mod_id = selected->package_id;
        }
        UpdateProfileModInspector();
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

    void MainWindow::ProfileHealth_Click(IInspectable const&, RoutedEventArgs const&)
    {
        ShowProfileHealthDialogAsync();
    }

    void MainWindow::EnableAllProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        SetAllProfileModsEnabledAsync(true);
    }

    void MainWindow::DisableAllProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        SetAllProfileModsEnabledAsync(false);
    }

    void MainWindow::BulkModsAction_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        auto const element = sender.try_as<FrameworkElement>();
        if (!element || !element.Tag()) return;
        RunBulkModsActionAsync(Utf8(unbox_value<hstring>(element.Tag())));
    }

    void MainWindow::InspectorMoveUp_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            ReorderProfileModAsync(selected->package_id, -1);
        }
    }

    void MainWindow::InspectorMoveDown_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            ReorderProfileModAsync(selected->package_id, 1);
        }
    }

    void MainWindow::InspectorPin_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            PromptProfileModVersionActionAsync(selected->package_id, true);
        }
    }

    void MainWindow::InspectorClearPin_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            RunProfileModActionForPackageAsync(selected->package_id, "clear-pin");
        }
    }

    void MainWindow::InspectorIgnore_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            PromptProfileModVersionActionAsync(selected->package_id, false);
        }
    }

    void MainWindow::InspectorClearIgnore_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            RunProfileModActionForPackageAsync(selected->package_id, "clear-ignore");
        }
    }

    void MainWindow::InspectorEditConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            OpenConfigurationForPackage(selected->package_id);
        }
    }

    void MainWindow::InspectorRemove_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            RunProfileModActionForPackageAsync(selected->package_id, "remove");
        }
    }
}
