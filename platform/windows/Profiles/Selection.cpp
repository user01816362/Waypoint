#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshProfiles(bool open_mods, hstring completion_status, bool refresh_mods_after)
    {
        if (!m_core)
        {
            ProfilesList().Visibility(Visibility::Collapsed);
            ProfilesSearchBox().Visibility(Visibility::Collapsed);
            if (ProfilesScopeFilterCombo()) ProfilesScopeFilterCombo().Visibility(Visibility::Collapsed);
            ProfilesNoSearchResultsText().Visibility(Visibility::Collapsed);
            ProfilesEmptyText().Text(Text(L"CoreUnavailableStatus"));
            ProfilesEmptyText().Visibility(Visibility::Visible);
            UpdateProfileFolderSyncControls();
            UpdateWorkspaceHeaderSummary();
            if (refresh_mods_after)
            {
                BeginProfileModsRefresh();
            }
            return;
        }
        auto const generation = ++m_profiles_generation;
        RefreshProfilesAsync(open_mods, generation, std::move(completion_status), refresh_mods_after);
    }

    winrt::fire_and_forget MainWindow::RefreshProfilesAsync(
        bool open_mods,
        std::uint64_t generation,
        hstring completion_status,
        bool refresh_mods_after)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        auto const previous_selection = SelectedProfile();
        auto const previous_profile_id = previous_selection ? previous_selection->id : std::string{};
        auto command = MakeCommand(open_mods ? L"open-mods" : L"list-profiles");

        winrt::apartment_context ui_thread;
        std::vector<ProfileRow> rows;
        bool valid_response{ true };
        hstring error_message;

        co_await winrt::resume_background();
        try
        {
            auto const profiles = m_core->Request(command).GetArray();
            rows.reserve(profiles.Size());
            for (auto const& value : profiles)
            {
                if (value.ValueType() != JsonValueType::Object)
                {
                    valid_response = false;
                    break;
                }
                auto const profile = value.GetObject();
                auto const id = TryGetString(profile, L"id");
                auto const name = TryGetString(profile, L"name");
                auto const target_value = TryGetObject(profile, L"target");
                auto const target_kind = target_value ? TryGetString(target_value, L"kind") : std::optional<hstring>{};
                std::optional<hstring> target_id;
                if (target_value && target_kind)
                {
                    if (*target_kind == L"installation")
                    {
                        target_id = TryGetString(target_value, L"installation_id");
                    }
                    else if (*target_kind == L"game")
                    {
                        target_id = TryGetString(target_value, L"game_id");
                    }
                }
                auto const target_display_name = TryGetString(profile, L"target_display_name");
                auto const revision = TryGetPositiveInteger(profile, L"revision");
                auto const installed_count = TryGetNonnegativeInteger(profile, L"installed_package_count");
                auto const enabled_count = TryGetNonnegativeInteger(profile, L"enabled_package_count");
                auto const active = profile.GetNamedValue(L"is_active", nullptr);
                auto const current = profile.GetNamedValue(L"is_current", nullptr);
                if (!id || id->empty() || !name || name->empty() || !revision || !installed_count
                    || !enabled_count || *enabled_count > *installed_count
                    || !target_kind
                    || (*target_kind != L"unassigned" && *target_kind != L"installation" && *target_kind != L"game")
                    || ((*target_kind == L"installation" || *target_kind == L"game")
                        && (!target_id || target_id->empty()))
                    || !active || active.ValueType() != JsonValueType::Boolean
                    || (current && current.ValueType() != JsonValueType::Boolean))
                {
                    valid_response = false;
                    break;
                }
                bool const is_current = current
                    ? current.GetBoolean()
                    : false;
                rows.push_back(ProfileRow{
                    Utf8(*id),
                    Utf8(*name),
                    Utf8(*target_kind),
                    target_id ? std::optional<std::string>{Utf8(*target_id)} : std::nullopt,
                    target_display_name ? std::optional<std::string>{Utf8(*target_display_name)} : std::nullopt,
                    *revision,
                    *installed_count,
                    *enabled_count,
                    active.GetBoolean(),
                    is_current
                });
            }
        }
        catch (hresult_error const& error)
        {
            error_message = error.message();
        }
        catch (std::exception const& error)
        {
            error_message = to_hstring(error.what());
        }

        co_await ui_thread;
        if (generation != m_profiles_generation)
        {
            co_return;
        }
        if (!error_message.empty())
        {
            UpdateProfileFolderSyncControls();
            UpdateWorkspaceHeaderSummary();
            SetStatus(Text(L"OperationFailedPrefix") + L" " + error_message);
            if (refresh_mods_after)
            {
                BeginProfileModsRefresh();
            }
            co_return;
        }
        if (!valid_response)
        {
            if (m_profiles.empty())
            {
                ProfilesList().Visibility(Visibility::Collapsed);
                ProfilesSearchBox().Visibility(Visibility::Collapsed);
                if (ProfilesScopeFilterCombo()) ProfilesScopeFilterCombo().Visibility(Visibility::Collapsed);
                ProfilesNoSearchResultsText().Visibility(Visibility::Collapsed);
                ProfilesEmptyText().Text(Text(L"ProfileListInvalidResponseStatus"));
                ProfilesEmptyText().Visibility(Visibility::Visible);
            }
            UpdateProfileFolderSyncControls();
            UpdateWorkspaceHeaderSummary();
            SetStatus(Text(L"ProfileListInvalidResponseStatus"));
            if (refresh_mods_after)
            {
                BeginProfileModsRefresh();
            }
            co_return;
        }

        m_updating_profiles = true;
        m_profiles = std::move(rows);
        ProfilesList().Items().Clear();
        auto const card_style = LookupStyle(L"WaypointCardStyle");
        auto const active_card_style = LookupStyle(L"WaypointActiveCardStyle");
        auto const accent_badge_style = LookupStyle(L"WaypointAccentBadgeStyle");
        auto const accent_badge_text_style = LookupStyle(L"WaypointAccentBadgeTextStyle");
        auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
        auto const secondary_text_style = LookupStyle(L"WaypointSecondaryTextStyle");

        auto const active_installation = ActiveGameInstallation();
        bool const has_present_installation = active_installation && active_installation->present;

        for (auto const& row : m_profiles)
        {
            auto const profile_id = row.id;
            auto const profile_name = row.name;

            Border card;
            if (row.is_current && active_card_style)
            {
                card.Style(active_card_style);
            }
            else if (card_style)
            {
                card.Style(card_style);
            }
            else
            {
                card.CornerRadius(CornerRadius{ 8, 8, 8, 8 });
                card.BorderThickness(Thickness{ 1, 1, 1, 1 });
            }
            card.Padding(Thickness{ 14, 10, 14, 10 });

            Grid row_grid;
            row_grid.ColumnSpacing(12);
            ColumnDefinition info_col;
            info_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
            ColumnDefinition actions_col;
            actions_col.Width(GridLengthHelper::Auto());
            row_grid.ColumnDefinitions().Append(info_col);
            row_grid.ColumnDefinitions().Append(actions_col);

            StackPanel info_panel;
            info_panel.Spacing(4);
            info_panel.VerticalAlignment(VerticalAlignment::Center);

            StackPanel title_row;
            title_row.Orientation(Orientation::Horizontal);
            title_row.Spacing(8);

            TextBlock title;
            title.Text(FromUtf8(row.name));
            title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            title.TextTrimming(TextTrimming::CharacterEllipsis);
            title.VerticalAlignment(VerticalAlignment::Center);
            title_row.Children().Append(title);

            Border scope_pill;
            if (muted_badge_style) scope_pill.Style(muted_badge_style);
            TextBlock scope_text;
            scope_text.Text(ProfileTargetLabel(row));
            if (secondary_text_style) scope_text.Style(secondary_text_style);
            scope_pill.Child(scope_text);
            title_row.Children().Append(scope_pill);

            info_panel.Children().Append(title_row);

            TextBlock details;
            details.Text(FormatProfileListDetails(row));
            if (secondary_text_style)
            {
                details.Style(secondary_text_style);
            }
            else
            {
                details.TextWrapping(TextWrapping::Wrap);
            }
            info_panel.Children().Append(details);

            Grid::SetColumn(info_panel, 0);
            row_grid.Children().Append(info_panel);

            StackPanel trailing_panel;
            trailing_panel.Orientation(Orientation::Horizontal);
            trailing_panel.Spacing(8);
            trailing_panel.VerticalAlignment(VerticalAlignment::Center);

            if (row.is_current)
            {
                Border badge;
                if (accent_badge_style) badge.Style(accent_badge_style);
                TextBlock badge_text;
                badge_text.Text(Text(L"ActiveProfileLabel"));
                if (accent_badge_text_style) badge_text.Style(accent_badge_text_style);
                badge.Child(badge_text);
                trailing_panel.Children().Append(badge);
            }
            else
            {
                Button use_button;
                use_button.Content(winrt::box_value(Text(L"PresetUseButton")));
                use_button.Padding(Thickness{ 12, 4, 12, 4 });
                AutomationProperties::SetName(
                    use_button,
                    Text(L"PresetUseButton") + L" " + FromUtf8(row.name));
                use_button.Click([weak = get_weak(), profile_id, profile_name](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->SelectProfileAsync(profile_id, profile_name);
                    }
                });
                trailing_panel.Children().Append(use_button);
            }

            MenuFlyout overflow_menu;
            auto append_action = [this, &overflow_menu, profile_id](
                wchar_t const* label_key,
                hstring action_tag,
                std::optional<Symbol> symbol,
                bool enabled = true)
            {
                MenuFlyoutItem item;
                item.Text(Text(label_key));
                if (symbol)
                {
                    item.Icon(SymbolIcon(*symbol));
                }
                item.IsEnabled(enabled);
                item.Click([weak = get_weak(), action_tag, profile_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->HandleProfileActionForId(action_tag, profile_id);
                    }
                });
                overflow_menu.Items().Append(item);
            };

            append_action(L"PresetMenuCopyShareCode", L"export-code", Symbol::Copy);
            append_action(L"CloneProfileButton", L"clone", Symbol::Add);
            append_action(L"RenameProfileButton", L"rename", Symbol::Rename);

            bool target_changes{};
            if (has_present_installation)
            {
                auto const game_target = active_installation->identity_status == "game-validated"
                    && active_installation->game_id.has_value();
                auto const target_kind = game_target ? std::string{ "game" } : std::string{ "installation" };
                auto const target_id = game_target ? *active_installation->game_id : active_installation->id;
                target_changes = row.target_kind != target_kind
                    || row.target_id != std::optional<std::string>{ target_id };
            }
            append_action(L"PresetMenuChangeScope", L"change-scope", Symbol::Switch, has_present_installation && target_changes);
            if (row.target_kind != "unassigned")
            {
                append_action(L"PresetMenuUnassignScope", L"unassign-scope", std::nullopt, true);
            }

            overflow_menu.Items().Append(MenuFlyoutSeparator{});

            append_action(L"PresetMenuExportZip", L"export-bundle", Symbol::Save);
            append_action(L"PresetMenuExportJson", L"export", Symbol::SaveLocal);
            append_action(L"PresetMenuRestoreRevision", L"restore", Symbol::Undo);

            MenuFlyoutItem folder_sync_item;
            folder_sync_item.Text(Text(L"PresetMenuFolderSync"));
            folder_sync_item.Icon(SymbolIcon(Symbol::SyncFolder));
            folder_sync_item.Click([weak = get_weak(), profile_id](IInspectable const&, RoutedEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    self->ShowProfileFolderSyncDialogAsync(profile_id);
                }
            });
            overflow_menu.Items().Append(folder_sync_item);

            overflow_menu.Items().Append(MenuFlyoutSeparator{});

            bool const can_delete = !m_profile_folder_sync_conflict
                || m_profile_folder_sync_conflict->profile_id != row.id;
            append_action(L"DeleteProfileButton", L"delete", Symbol::Delete, can_delete);

            Button more_button;
            more_button.Content(SymbolIcon(Symbol::More));
            more_button.Flyout(overflow_menu);
            more_button.Padding(Thickness{ 6, 4, 6, 4 });
            AutomationProperties::SetName(
                more_button,
                Text(L"GameCardMoreActionsAutomationName") + L" " + FromUtf8(row.name));
            ToolTipService::SetToolTip(more_button, winrt::box_value(Text(L"GameCardMoreActionsAutomationName")));
            trailing_panel.Children().Append(more_button);

            Grid::SetColumn(trailing_panel, 1);
            row_grid.Children().Append(trailing_panel);

            card.Child(row_grid);

            ListViewItem item;
            item.Content(card);
            item.HorizontalContentAlignment(HorizontalAlignment::Stretch);
            item.Padding(Thickness{ 0, 3, 0, 3 });
            ProfilesList().Items().Append(item);
        }

        auto const has_profiles = !m_profiles.empty();
        ProfilesList().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
        ProfilesSearchBox().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
        if (ProfilesScopeFilterCombo())
        {
            ProfilesScopeFilterCombo().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
        }
        ProfilesEmptyText().Text(Text(L"NoProfilesStatus"));
        ProfilesEmptyText().Visibility(has_profiles ? Visibility::Collapsed : Visibility::Visible);

        if (m_profiles.empty())
        {
            SetStatus(!completion_status.empty() ? completion_status : Text(L"NoProfilesStatus"));
        }
        else
        {
            auto const active_profile = ActiveProfile();
            auto const active = active_profile
                ? std::find_if(m_profiles.begin(), m_profiles.end(), [&active_profile](auto const& profile)
                {
                    return profile.id == active_profile->id;
                })
                : m_profiles.end();
            auto const previous = previous_profile_id.empty()
                ? m_profiles.end()
                : std::find_if(m_profiles.begin(), m_profiles.end(), [&previous_profile_id](auto const& profile)
                {
                    return profile.id == previous_profile_id;
                });
            if (previous != m_profiles.end())
            {
                ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), previous)));
            }
            else if (active != m_profiles.end())
            {
                ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), active)));
            }
            SetStatus(!completion_status.empty()
                ? completion_status
                : Text(L"ProfileCountPrefix") + L" " + to_hstring(m_profiles.size()));
        }
        m_updating_profiles = false;
        UpdateWorkspaceHeaderSummary();
        if (!m_game_installations.empty())
        {
            RebuildGameCards();
        }
        ApplyProfilesFilter();
        UpdateProfileFolderSyncControls();
        if (refresh_mods_after)
        {
            BeginProfileModsRefresh();
        }
    }

    void MainWindow::ProfilesSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        ApplyProfilesFilter();
    }

    void MainWindow::ProfilesScopeFilter_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_profiles)
        {
            ApplyProfilesFilter();
        }
    }

    void MainWindow::ApplyProfilesFilter()
    {
        if (!ProfilesSearchBox() || !ProfilesList() || !ProfilesNoSearchResultsText())
        {
            return;
        }

        auto const query = SearchKey(ProfilesSearchBox().Text());
        bool active_game_only{};
        if (ProfilesScopeFilterCombo())
        {
            if (auto const selected_scope = ProfilesScopeFilterCombo().SelectedItem().try_as<ComboBoxItem>();
                selected_scope && selected_scope.Tag())
            {
                active_game_only = unbox_value<hstring>(selected_scope.Tag()) == L"active-game";
            }
        }

        std::size_t visible_count{};
        auto const item_count = std::min<std::size_t>(m_profiles.size(), ProfilesList().Items().Size());
        for (std::size_t index = 0; index < item_count; ++index)
        {
            auto const& row = m_profiles[index];
            auto const matches_scope = !active_game_only || ProfileTargetMatchesSelectedInstallation(row);
            auto const matches_query = query.empty()
                || SearchKey(FromUtf8(row.name)).find(query) != std::wstring::npos
                || SearchKey(ProfileTargetLabel(row)).find(query) != std::wstring::npos;
            auto const matches = matches_scope && matches_query;
            auto const item = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ListViewItem>();
            if (item)
            {
                item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
                visible_count += matches ? 1u : 0u;
            }
        }

        auto const filtered = !query.empty() || active_game_only;
        auto const no_matches = filtered && !m_profiles.empty() && visible_count == 0;
        ProfilesNoSearchResultsText().Visibility(no_matches ? Visibility::Visible : Visibility::Collapsed);
        auto const selected_index = ProfilesList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < item_count)
        {
            auto const selected = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(selected_index)).try_as<ListViewItem>();
            if (selected && selected.Visibility() == Visibility::Collapsed)
            {
                m_updating_profiles = true;
                ProfilesList().SelectedIndex(-1);
                m_updating_profiles = false;
            }
        }
        UpdateProfileFolderSyncControls();
    }

    std::optional<MainWindow::ProfileRow> MainWindow::ActiveProfile() const
    {
        auto const current = std::find_if(m_profiles.begin(), m_profiles.end(), [](auto const& profile)
        {
            return profile.is_current;
        });
        if (current != m_profiles.end())
        {
            return *current;
        }
        auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
        {
            return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
        });
        if (active == m_profiles.end())
        {
            return std::nullopt;
        }
        return *active;
    }

    std::optional<MainWindow::ProfileRow> MainWindow::FindProfileById(std::string const& profile_id) const
    {
        auto const found = std::find_if(m_profiles.begin(), m_profiles.end(), [&profile_id](auto const& profile)
        {
            return profile.id == profile_id;
        });
        if (found == m_profiles.end())
        {
            return std::nullopt;
        }
        return *found;
    }

    std::optional<MainWindow::ProfileRow> MainWindow::SelectedProfile()
    {
        auto const index = ProfilesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profiles.size())
        {
            return std::nullopt;
        }
        return m_profiles[static_cast<std::size_t>(index)];
    }

    bool MainWindow::ProfileTargetMatchesSelectedInstallation(ProfileRow const& profile) const
    {
        auto const selected = std::find_if(m_game_installations.begin(), m_game_installations.end(), [](auto const& row)
        {
            return row.selected;
        });
        if (selected == m_game_installations.end())
        {
            return profile.target_kind == "unassigned";
        }
        if (selected->identity_status == "game-validated" && selected->game_id)
        {
            return profile.target_kind == "game" && profile.target_id == selected->game_id;
        }
        return profile.target_kind == "installation"
            && profile.target_id == std::optional<std::string>{ selected->id };
    }

    hstring MainWindow::ProfileTargetLabel(ProfileRow const& profile) const
    {
        if (profile.target_kind == "unassigned")
        {
            return Text(L"ProfileTargetUnassigned");
        }
        if (profile.target_kind == "installation")
        {
            auto const label = profile.target_display_name
                ? FromUtf8(*profile.target_display_name)
                : FromUtf8(profile.target_id.value_or(std::string{}));
            return Text(L"ProfileTargetInstallationPrefix") + L": " + label;
        }
        auto const label = profile.target_display_name
            ? FromUtf8(*profile.target_display_name)
            : FromUtf8(profile.target_id.value_or(std::string{}));
        return Text(L"ProfileTargetGamePrefix") + L": " + label;
    }

    hstring MainWindow::FormatProfileListDetails(ProfileRow const& row) const
    {
        return to_hstring(row.enabled_package_count) + L" / " + to_hstring(row.installed_package_count)
            + L" " + Text(L"EnabledModsSuffix")
            + L" · " + Text(L"ProfileRevisionLabel") + L" " + to_hstring(row.revision);
    }

    void MainWindow::UpdateProfileListItemDetails(std::size_t index)
    {
        if (!ProfilesList() || index >= m_profiles.size() || index >= ProfilesList().Items().Size())
        {
            return;
        }
        auto const list_item = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ListViewItem>();
        auto const card = list_item ? list_item.Content().try_as<Border>() : nullptr;
        auto const row_grid = card ? card.Child().try_as<Grid>() : nullptr;
        if (!row_grid || row_grid.Children().Size() == 0U)
        {
            return;
        }
        auto const info_panel = row_grid.Children().GetAt(0).try_as<StackPanel>();
        if (info_panel && info_panel.Children().Size() >= 2U)
        {
            if (auto const details = info_panel.Children().GetAt(1).try_as<TextBlock>())
            {
                details.Text(FormatProfileListDetails(m_profiles[index]));
            }
        }
    }
}
