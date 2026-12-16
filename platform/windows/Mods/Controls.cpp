#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    namespace
    {
        hstring FormatEnabledOfTotal(hstring const& format, std::uint64_t enabled, std::uint64_t total)
        {
            auto replace_all = [](std::wstring& text, std::wstring_view token, std::wstring_view replacement)
            {
                std::size_t pos{};
                while ((pos = text.find(token, pos)) != std::wstring::npos)
                {
                    text.replace(pos, token.size(), replacement);
                    pos += replacement.size();
                }
            };
            std::wstring formatted(format);
            auto const enabled_str = std::wstring(to_hstring(enabled));
            auto const total_str = std::wstring(to_hstring(total));
            replace_all(formatted, L"{enabled}", enabled_str);
            replace_all(formatted, L"{total}", total_str);
            return hstring(formatted);
        }
    }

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
            m_pending_mod_toggles.clear();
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
            if (ModsInspectorSplitView())
            {
                ModsInspectorSplitView().IsPaneOpen(false);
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
        auto const active_profile = ActiveProfile();
        if (!active_profile)
        {
            ModsHeroContextText().Text(Text(L"ModsHeroNoActivePresetLabel"));
            return;
        }
        std::uint64_t enabled_count = active_profile->enabled_package_count;
        std::uint64_t total_count = active_profile->installed_package_count;
        if (m_profile_mods_profile_id == active_profile->id)
        {
            total_count = static_cast<std::uint64_t>(m_profile_mods.size());
            enabled_count = static_cast<std::uint64_t>(std::count_if(
                m_profile_mods.begin(), m_profile_mods.end(),
                [](auto const& mod) { return mod.enabled; }));
        }
        if (total_count == 0)
        {
            ModsHeroContextText().Text(Text(L"ModsHeroNoModsInstalledLabel"));
            return;
        }
        ModsHeroContextText().Text(FormatEnabledOfTotal(
            Text(L"ModsHeroEnabledSummaryFormat"), enabled_count, total_count));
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
            if (auto const brush = LookupThemeBrush(L"TextFillColorSecondaryBrush"))
            {
                ProfileHealthIcon().Foreground(brush);
            }
            ProfileHealthText().Text(Text(L"ProfileHealthCheckingLabel"));
            return;
        }
        ProfileHealthButton().IsEnabled(true);
        auto const& health = *m_profile_health;
        if (health.status == "error")
        {
            ProfileHealthIcon().Glyph(L"\uE783");
            if (auto const brush = LookupThemeBrush(L"SystemFillColorCriticalBrush"))
            {
                ProfileHealthIcon().Foreground(brush);
            }
            ProfileHealthText().Text(FormatCount(Text(L"ProfileHealthIssuesCountLabel"), health.error_count + health.warning_count));
        }
        else if (health.status == "warning")
        {
            ProfileHealthIcon().Glyph(L"\uE7BA");
            if (auto const brush = LookupThemeBrush(L"SystemFillColorCautionBrush"))
            {
                ProfileHealthIcon().Foreground(brush);
            }
            ProfileHealthText().Text(FormatCount(Text(L"ProfileHealthWarningsCountLabel"), health.warning_count));
        }
        else
        {
            ProfileHealthIcon().Glyph(L"\uE73E");
            if (auto const brush = LookupThemeBrush(L"SystemFillColorSuccessBrush"))
            {
                ProfileHealthIcon().Foreground(brush);
            }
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
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        if (BulkEnableModsButton()) BulkEnableModsButton().IsEnabled(!busy);
        if (BulkDisableModsButton()) BulkDisableModsButton().IsEnabled(!busy);
        if (BulkRemoveModsButton()) BulkRemoveModsButton().IsEnabled(!busy);
        if (BulkClearSelectionButton()) BulkClearSelectionButton().IsEnabled(!busy);
    }

    void MainWindow::UpdateProfileModInspector()
    {
        if (!ProfileModInspectorBody() || !ModsInspectorSplitView())
        {
            return;
        }
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const selected = profile_loaded ? SelectedProfileMod() : std::optional<ProfileModRow>{};
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;

        if (!selected)
        {
            ModsInspectorSplitView().IsPaneOpen(false);
            return;
        }

        ProfileModInspectorTitle().Text(FromUtf8(selected->package_id));
        ProfileModInspectorSubtitle().Text(FromUtf8(selected->version) + L" · "
            + Text(selected->enabled ? L"ProfileModToggleOn" : L"ProfileModToggleOff"));

        bool const has_update = selected->update_candidate
            && selected->update_candidate->status == "available"
            && selected->update_candidate->candidate_version.has_value();
        if (InspectorUpdateButton())
        {
            InspectorUpdateButton().Visibility(has_update ? Visibility::Visible : Visibility::Collapsed);
            InspectorUpdateButton().IsEnabled(!busy && has_update);
            if (has_update)
            {
                ToolTipService::SetToolTip(
                    InspectorUpdateButton(),
                    winrt::box_value(Text(L"ProfileModUpdateAvailableLabel") + L": "
                        + FromUtf8(*selected->update_candidate->candidate_version)));
            }
        }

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

        // Source & hash
        auto const first_newline = selected->source.find('\n');
        auto const source_kind = selected->source.substr(0, first_newline);
        auto const source_label = source_kind == "local" ? Text(L"ProfileModSourceLocal")
            : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");
        auto const source_rest = first_newline == std::string::npos
            ? std::string{}
            : selected->source.substr(first_newline + 1);
        auto source_text = Text(L"ProfileModSourceLabel") + L": " + source_label;
        std::string local_sha256;
        if (source_kind == "local" && !source_rest.empty())
        {
            auto const hash_sep = source_rest.find('\n');
            auto const filename = source_rest.substr(0, hash_sep);
            local_sha256 = hash_sep == std::string::npos ? std::string{} : source_rest.substr(hash_sep + 1);
            if (!filename.empty())
            {
                source_text = source_text + L" · " + FromUtf8(filename);
            }
        }
        else if (!source_rest.empty())
        {
            source_text = source_text + L" · " + FromUtf8(source_rest);
        }
        ProfileModInspectorSourceText().Text(source_text);
        if (!local_sha256.empty())
        {
            ProfileModInspectorHashText().Text(Text(L"LocalPackageSha256Label") + L": " + FromUtf8(local_sha256));
            ProfileModInspectorHashText().Visibility(Visibility::Visible);
            if (InspectorTechnicalDetailsExpander())
            {
                InspectorTechnicalDetailsExpander().Visibility(Visibility::Visible);
            }
        }
        else
        {
            ProfileModInspectorHashText().Text({});
            ProfileModInspectorHashText().Visibility(Visibility::Collapsed);
            if (InspectorTechnicalDetailsExpander())
            {
                InspectorTechnicalDetailsExpander().IsExpanded(false);
                InspectorTechnicalDetailsExpander().Visibility(Visibility::Collapsed);
            }
        }

        ProfileModInspectorUpdateSummaryText().Text(Text(L"ProfileModUpdateLabel") + L": "
            + (selected->update_candidate
                ? FormatProfileModUpdateStatus(*selected->update_candidate)
                : Text(L"ProfileModLocalUpdateUnavailableStatus")));

        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const critical_style = LookupStyle(L"WaypointCriticalTextStyle");
        auto const caution_style = LookupStyle(L"WaypointCautionTextStyle");
        auto const success_brush = LookupThemeBrush(L"SystemFillColorSuccessBrush");
        auto const caution_brush = LookupThemeBrush(L"SystemFillColorCautionBrush");
        auto const critical_brush = LookupThemeBrush(L"SystemFillColorCriticalBrush");
        auto const secondary_brush = LookupThemeBrush(L"TextFillColorSecondaryBrush");
        auto const conflict_bg_brush = LookupThemeBrush(L"LayerFillColorDefaultBrush");
        auto const conflict_border_brush = LookupThemeBrush(L"CardStrokeColorDefaultBrush");

        // Structured dependencies with semantic icons
        if (ProfileModInspectorDependenciesList())
        {
            ProfileModInspectorDependenciesList().Children().Clear();
            if (selected->dependency_ids.empty())
            {
                TextBlock none_text;
                none_text.Text(Text(L"ProfileModNoDependencies"));
                if (secondary_style) none_text.Style(secondary_style);
                ProfileModInspectorDependenciesList().Children().Append(none_text);
            }
            else
            {
                for (auto const& dep_id : selected->dependency_ids)
                {
                    Grid dep_row;
                    dep_row.ColumnSpacing(8);
                    ColumnDefinition icon_col;
                    icon_col.Width(GridLengthHelper::Auto());
                    ColumnDefinition text_col;
                    text_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                    dep_row.ColumnDefinitions().Append(icon_col);
                    dep_row.ColumnDefinitions().Append(text_col);

                    FontIcon dep_icon;
                    dep_icon.FontSize(12.0);
                    dep_icon.VerticalAlignment(VerticalAlignment::Center);

                    TextBlock dep_label;
                    dep_label.TextWrapping(TextWrapping::Wrap);
                    dep_label.VerticalAlignment(VerticalAlignment::Center);

                    auto const dep_mod = FindProfileMod(dep_id);
                    if (!dep_mod)
                    {
                        dep_icon.Glyph(L"\uE783");
                        if (critical_brush) dep_icon.Foreground(critical_brush);
                        dep_label.Text(FromUtf8(dep_id) + L" · " + Text(L"ProfileModDepMissingLabel"));
                        if (critical_style) dep_label.Style(critical_style);
                    }
                    else if (!dep_mod->enabled)
                    {
                        dep_icon.Glyph(L"\uE7BA");
                        if (caution_brush) dep_icon.Foreground(caution_brush);
                        dep_label.Text(FromUtf8(dep_id) + L" · " + Text(L"ProfileModDepDisabledLabel"));
                        if (caution_style) dep_label.Style(caution_style);
                    }
                    else
                    {
                        dep_icon.Glyph(L"\uE73E");
                        if (success_brush) dep_icon.Foreground(success_brush);
                        dep_label.Text(FromUtf8(dep_id) + L" · " + FromUtf8(dep_mod->version));
                        if (secondary_style) dep_label.Style(secondary_style);
                    }

                    Grid::SetColumn(dep_icon, 0);
                    Grid::SetColumn(dep_label, 1);
                    dep_row.Children().Append(dep_icon);
                    dep_row.Children().Append(dep_label);
                    ProfileModInspectorDependenciesList().Children().Append(dep_row);
                }
            }
        }

        // Structured SHA-256 file conflict cards
        ProfileModInspectorConflictsList().Children().Clear();
        bool any_conflicts{};
        for (auto const& conflict : m_profile_file_conflicts)
        {
            auto const participates = std::find(conflict.packages.begin(), conflict.packages.end(), selected->package_id)
                != conflict.packages.end();
            if (!participates) continue;
            any_conflicts = true;

            Border card;
            card.Padding(Thickness{ 8, 6, 8, 6 });
            card.CornerRadius(CornerRadius{ 6, 6, 6, 6 });
            card.BorderThickness(Thickness{ 1, 1, 1, 1 });
            if (conflict_bg_brush) card.Background(conflict_bg_brush);
            if (conflict_border_brush) card.BorderBrush(conflict_border_brush);

            StackPanel entry_panel;
            entry_panel.Spacing(3);

            TextBlock path_text;
            path_text.Text(FromUtf8(conflict.relative_path));
            path_text.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
            path_text.FontSize(11.0);
            path_text.TextWrapping(TextWrapping::Wrap);
            path_text.IsTextSelectionEnabled(true);
            entry_panel.Children().Append(path_text);

            std::wstring peers;
            for (auto const& pkg : conflict.packages)
            {
                if (pkg == selected->package_id) continue;
                if (!peers.empty()) peers += L", ";
                peers += FromUtf8(pkg).c_str();
            }
            if (!peers.empty())
            {
                TextBlock peer_text;
                peer_text.Text(Text(L"ProfileModConflictWithPrefix") + L" " + hstring(peers));
                if (secondary_style) peer_text.Style(secondary_style);
                entry_panel.Children().Append(peer_text);
            }

            StackPanel outcome_row;
            outcome_row.Orientation(Orientation::Horizontal);
            outcome_row.Spacing(6);
            outcome_row.VerticalAlignment(VerticalAlignment::Center);

            FontIcon outcome_icon;
            outcome_icon.FontSize(11.0);
            outcome_icon.VerticalAlignment(VerticalAlignment::Center);

            TextBlock winner_text;
            winner_text.VerticalAlignment(VerticalAlignment::Center);
            if (conflict.identical_content)
            {
                outcome_icon.Glyph(L"\uE946");
                if (secondary_brush) outcome_icon.Foreground(secondary_brush);
                winner_text.Text(Text(L"ProfileModConflictIdenticalLabel"));
                if (secondary_style) winner_text.Style(secondary_style);
            }
            else if (conflict.winning_package_id == selected->package_id)
            {
                outcome_icon.Glyph(L"\uE73E");
                if (success_brush) outcome_icon.Foreground(success_brush);
                winner_text.Text(Text(L"ProfileModConflictWinsLabel"));
                if (secondary_style) winner_text.Style(secondary_style);
            }
            else
            {
                outcome_icon.Glyph(L"\uE7BA");
                if (critical_brush) outcome_icon.Foreground(critical_brush);
                winner_text.Text(Text(L"ProfileModConflictOverwrittenByPrefix") + L" " + FromUtf8(conflict.winning_package_id));
                if (critical_style) winner_text.Style(critical_style);
            }
            outcome_row.Children().Append(outcome_icon);
            outcome_row.Children().Append(winner_text);
            entry_panel.Children().Append(outcome_row);

            card.Child(entry_panel);
            ProfileModInspectorConflictsList().Children().Append(card);
        }
        ProfileModInspectorConflictsSection().Visibility(any_conflicts ? Visibility::Visible : Visibility::Collapsed);

        if (ProfileModInspectorPolicyText())
        {
            ProfileModInspectorPolicyText().Text(
                Text(L"ProfileModPinnedVersionLabel") + L": "
                + (selected->pinned_version ? FromUtf8(*selected->pinned_version) : Text(L"ProfileModNotSet"))
                + L" · " + Text(L"ProfileModIgnoredVersionLabel") + L": "
                + (selected->ignored_version ? FromUtf8(*selected->ignored_version) : Text(L"ProfileModNotSet")));
        }

        InspectorPinButton().IsEnabled(!busy);
        InspectorClearPinButton().IsEnabled(!busy && selected->pinned_version.has_value());
        InspectorIgnoreButton().IsEnabled(!busy);
        InspectorClearIgnoreButton().IsEnabled(!busy && selected->ignored_version.has_value());
        InspectorEditConfigButton().IsEnabled(!busy);
        InspectorRemoveButton().IsEnabled(!busy);
    }

    void MainWindow::OpenProfileModInspector(std::string const& package_id)
    {
        if (package_id.empty())
        {
            return;
        }
        if (package_id != m_selected_profile_mod_id && InspectorTechnicalDetailsExpander())
        {
            InspectorTechnicalDetailsExpander().IsExpanded(false);
        }
        m_selected_profile_mod_id = package_id;
        if (ProfileModsList())
        {
            BoolGuard guard{ m_updating_profile_mods };
            std::int32_t match_index{ -1 };
            for (std::size_t display_index = 0; display_index < m_displayed_profile_mod_indices.size(); ++display_index)
            {
                auto const actual = m_displayed_profile_mod_indices[display_index];
                if (actual < m_profile_mods.size() && m_profile_mods[actual].package_id == package_id)
                {
                    match_index = static_cast<std::int32_t>(display_index);
                    break;
                }
            }
            ProfileModsList().SelectedIndex(match_index);
        }
        UpdateProfileModInspector();
        if (ModsInspectorSplitView() && FindProfileMod(package_id))
        {
            ModsInspectorSplitView().IsPaneOpen(true);
        }
    }

    bool MainWindow::CanDragReorderMods()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        if (!profile_loaded || busy
            || m_displayed_profile_mod_indices.size() <= 1U
            || m_displayed_profile_mod_indices.size() != m_profile_load_order.size())
        {
            return false;
        }
        if (ProfileModsSearchBox() && !SearchKey(ProfileModsSearchBox().Text()).empty())
        {
            return false;
        }
        if (ProfileModsFilterCombo())
        {
            if (auto const item = ProfileModsFilterCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                if (Utf8(unbox_value<hstring>(item.Tag())) != "all")
                {
                    return false;
                }
            }
        }
        if (ProfileModsSortCombo())
        {
            if (auto const item = ProfileModsSortCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                if (Utf8(unbox_value<hstring>(item.Tag())) != "load-order")
                {
                    return false;
                }
            }
        }
        return true;
    }

    std::optional<MainWindow::ProfileModRow> MainWindow::SelectedProfileMod()
    {
        if (ProfileModsList())
        {
            auto const selection_index = ProfileModsList().SelectedIndex();
            if (selection_index >= 0
                && static_cast<std::size_t>(selection_index) < m_displayed_profile_mod_indices.size())
            {
                auto const actual_index = m_displayed_profile_mod_indices[static_cast<std::size_t>(selection_index)];
                if (actual_index < m_profile_mods.size())
                {
                    return m_profile_mods[actual_index];
                }
            }
        }
        if (!m_selected_profile_mod_id.empty())
        {
            return FindProfileMod(m_selected_profile_mod_id);
        }
        return std::nullopt;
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

    void MainWindow::UpdateProfileModControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const heavy_busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open
            || m_profile_folder_sync_running || m_deployment_operation_running;
        auto const busy = heavy_busy || IsModToggleBusy();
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
        auto const can_reorder = CanDragReorderMods();
        ProfileModsList().CanReorderItems(can_reorder);
        ProfileModsList().CanDragItems(can_reorder);
        ProfileModsList().AllowDrop(can_reorder);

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
        ProfilesList().IsEnabled(!m_profile_mod_operation_running && !IsModToggleBusy()
            && !m_profile_mod_update_confirmation_open && !m_profile_folder_sync_running
            && !m_deployment_operation_running);
        ProfileModsProgressRing().IsActive(busy);
        ProfileModsProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateProfileModInspector();
        UpdateProfileModsBulkBar();
        UpdateDeploymentStatusUI();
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
                + L" · " + FormatByteSize(candidate.artifact->size_bytes);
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
        if (!busy)
        {
            UpdateDownloadsPollingTimer();
        }
    }

    void MainWindow::ProfileModsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_profile_mods)
        {
            return;
        }
        auto const selection_index = ProfileModsList().SelectedIndex();
        if (selection_index < 0
            || static_cast<std::size_t>(selection_index) >= m_displayed_profile_mod_indices.size())
        {
            m_selected_profile_mod_id.clear();
            if (ModsInspectorSplitView())
            {
                ModsInspectorSplitView().IsPaneOpen(false);
            }
        }
        else
        {
            auto const actual_index = m_displayed_profile_mod_indices[static_cast<std::size_t>(selection_index)];
            if (actual_index < m_profile_mods.size())
            {
                auto const& next_id = m_profile_mods[actual_index].package_id;
                if (next_id != m_selected_profile_mod_id && InspectorTechnicalDetailsExpander())
                {
                    InspectorTechnicalDetailsExpander().IsExpanded(false);
                }
                m_selected_profile_mod_id = next_id;
                if (ModsInspectorSplitView())
                {
                    ModsInspectorSplitView().IsPaneOpen(true);
                }
            }
            else
            {
                m_selected_profile_mod_id.clear();
            }
        }
        UpdateProfileModInspector();
        UpdateProfileModControls();
    }

    void MainWindow::InspectorClose_Click(IInspectable const&, RoutedEventArgs const&)
    {
        m_selected_profile_mod_id.clear();
        if (ProfileModsList())
        {
            BoolGuard guard{ m_updating_profile_mods };
            ProfileModsList().SelectedIndex(-1);
        }
        if (InspectorTechnicalDetailsExpander())
        {
            InspectorTechnicalDetailsExpander().IsExpanded(false);
        }
        if (ModsInspectorSplitView())
        {
            ModsInspectorSplitView().IsPaneOpen(false);
        }
        UpdateProfileModInspector();
    }

    void MainWindow::InspectorUpdate_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const selected = SelectedProfileMod())
        {
            ReviewProfileModUpdatesAsync({ selected->package_id });
        }
    }

    void MainWindow::ProfileModsSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (!m_updating_profile_mods && !IsModToggleBusy())
        {
            ApplyProfileModsFilter();
        }
    }

    void MainWindow::ProfileModsFilter_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_profile_mods && !IsModToggleBusy())
        {
            ApplyProfileModsFilter();
        }
    }

    void MainWindow::ProfileModsSort_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_profile_mods && !IsModToggleBusy())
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
