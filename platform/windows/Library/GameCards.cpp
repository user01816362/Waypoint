#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ModsPage_SelectionChanged(
        SelectorBar const& sender,
        SelectorBarSelectionChangedEventArgs const&)
    {
        if (!ModsInstalled() || !ModsBrowse() || !ModsSources() || !CatalogOperationStatusRow()) return;
        auto const selected = sender.SelectedItem();
        auto const tag = (selected && selected.Tag())
            ? unbox_value<hstring>(selected.Tag())
            : hstring(L"installed");
        auto const is_installed = tag == L"installed";
        auto const is_browse = tag == L"browse";
        auto const is_sources = tag == L"sources";
        ModsInstalled().Visibility(is_installed ? Visibility::Visible : Visibility::Collapsed);
        ModsBrowse().Visibility(is_browse ? Visibility::Visible : Visibility::Collapsed);
        ModsSources().Visibility(is_sources ? Visibility::Visible : Visibility::Collapsed);
        CatalogOperationStatusRow().Visibility((is_browse || is_sources) ? Visibility::Visible : Visibility::Collapsed);
    }

    void MainWindow::GameSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (!m_updating_game_installations) ApplyGameFilter();
    }

    void MainWindow::GameInstallationsHost_SizeChanged(IInspectable const&, SizeChangedEventArgs const& args)
    {
        auto const width = static_cast<double>(args.NewSize().Width);
        if (width <= 0.0)
        {
            return;
        }
        auto const next_columns = std::clamp<std::size_t>(
            static_cast<std::size_t>((width + 14.0) / 334.0),
            1U,
            4U);
        if (next_columns != m_game_card_columns)
        {
            m_game_card_columns = next_columns;
            if (!m_game_installations.empty())
            {
                RebuildGameCards();
            }
        }
    }

    void MainWindow::ApplyGameFilter()
    {
        RebuildGameCards();
    }

    void MainWindow::UpdateGameInstallationControls()
    {
        auto const idle = !m_game_installation_operation_running;
        DiscoverGamesButton().IsEnabled(idle);
        ChooseGameFolderButton().IsEnabled(idle);
        RefreshGameInstallationsButton().IsEnabled(idle);
        if (GameInstallationsHost())
        {
            GameInstallationsHost().IsEnabled(idle);
        }
        if (HeaderPlayButton())
        {
            HeaderPlayButton().IsEnabled(idle && HeaderPlayButton().Visibility() == Visibility::Visible);
        }
    }

    void MainWindow::SetGameInstallationBusy(bool busy)
    {
        m_game_installation_operation_running = busy;
        GameInstallationsProgressRing().IsActive(busy);
        GameInstallationsProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateGameInstallationControls();
    }

    void MainWindow::RefreshGameInstallations()
    {
        if (!m_core || m_game_installation_operation_running)
        {
            return;
        }
        RefreshGameInstallationsAsync();
    }

    void MainWindow::RebuildGameCards()
    {
        if (!GameInstallationsList() || !GameInstallationsEmptyText() || !GameSearchBox() || !GameSearchEmpty())
        {
            return;
        }
        {
            BoolGuard guard{ m_updating_game_installations };
            auto const grid = GameInstallationsList();
            grid.Children().Clear();
            grid.ColumnDefinitions().Clear();
            grid.RowDefinitions().Clear();

            GameSearchBox().Visibility(m_game_installations.empty() ? Visibility::Collapsed : Visibility::Visible);
            auto const query = SearchKey(GameSearchBox().Text());

            std::vector<GameInstallationRow const*> visible_rows;
            visible_rows.reserve(m_game_installations.size());
            for (auto const& row : m_game_installations)
            {
                auto const matches = query.empty()
                    || SearchKey(FromUtf8(row.display_name)).find(query) != std::wstring::npos
                    || SearchKey(FromUtf8(row.path)).find(query) != std::wstring::npos;
                if (matches)
                {
                    visible_rows.push_back(&row);
                }
            }

            auto const columns = std::max<std::size_t>(1U, m_game_card_columns);
            for (std::size_t col = 0; col < columns; ++col)
            {
                ColumnDefinition col_def;
                col_def.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                grid.ColumnDefinitions().Append(col_def);
            }
            auto const row_count = visible_rows.empty()
                ? std::size_t{ 0 }
                : (visible_rows.size() + columns - 1U) / columns;
            for (std::size_t row_index = 0; row_index < row_count; ++row_index)
            {
                RowDefinition row_def;
                row_def.Height(GridLengthHelper::Auto());
                grid.RowDefinitions().Append(row_def);
            }

            auto const card_style = LookupStyle(L"WaypointCardStyle");
            auto const active_card_style = LookupStyle(L"WaypointActiveCardStyle");
            auto const accent_badge_style = LookupStyle(L"WaypointAccentBadgeStyle");
            auto const accent_badge_text_style = LookupStyle(L"WaypointAccentBadgeTextStyle");
            auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
            auto const secondary_text_style = LookupStyle(L"WaypointSecondaryTextStyle");
            auto const accent_button_style = LookupStyle(L"AccentButtonStyle");

            auto preset_summary_for = [this](GameInstallationRow const& row) -> hstring
            {
                std::size_t matching_count{};
                ProfileRow const* active_match{};
                ProfileRow const* first_match{};
                for (auto const& profile : m_profiles)
                {
                    bool const matches = (row.identity_status == "game-validated" && row.game_id)
                        ? (profile.target_kind == "game" && profile.target_id == row.game_id)
                        : (profile.target_kind == "installation" && profile.target_id == std::optional<std::string>{row.id});
                    if (matches)
                    {
                        ++matching_count;
                        if (!first_match) first_match = &profile;
                        if (profile.active || profile.is_current)
                        {
                            active_match = &profile;
                        }
                    }
                }
                auto const chosen = active_match ? active_match : (matching_count == 1U ? first_match : nullptr);
                if (chosen)
                {
                    return FromUtf8(chosen->name) + L" · "
                        + to_hstring(chosen->enabled_package_count) + L"/" + to_hstring(chosen->installed_package_count)
                        + L" " + Text(L"GameCardModsShortLabel");
                }
                if (matching_count > 1U)
                {
                    return FormatCount(Text(L"GameCardProfileCountLabel"), matching_count);
                }
                return Text(L"GameCardNoProfilesLabel");
            };

            for (std::size_t idx = 0; idx < visible_rows.size(); ++idx)
            {
                auto const& row = *visible_rows[idx];
                auto const installation_id = row.id;
                auto const installation_path = row.path;

                Border card;
                if (row.selected && active_card_style)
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
                    card.Padding(Thickness{ 16, 16, 16, 16 });
                    card.BorderThickness(row.selected ? Thickness{ 2, 2, 2, 2 } : Thickness{ 1, 1, 1, 1 });
                }
                card.HorizontalAlignment(HorizontalAlignment::Stretch);
                card.VerticalAlignment(VerticalAlignment::Stretch);

                Grid card_layout;
                card_layout.RowSpacing(8);
                RowDefinition top_row_def;
                top_row_def.Height(GridLengthHelper::Auto());
                RowDefinition meta_row_def;
                meta_row_def.Height(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                RowDefinition footer_row_def;
                footer_row_def.Height(GridLengthHelper::Auto());
                card_layout.RowDefinitions().Append(top_row_def);
                card_layout.RowDefinitions().Append(meta_row_def);
                card_layout.RowDefinitions().Append(footer_row_def);

                // Element 1: Header (icon + bold title + <=1 status pill + top-right info & more icon buttons)
                Grid header;
                header.ColumnSpacing(8);
                ColumnDefinition icon_col;
                icon_col.Width(GridLengthHelper::Auto());
                ColumnDefinition title_col;
                title_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition actions_col;
                actions_col.Width(GridLengthHelper::Auto());
                header.ColumnDefinitions().Append(icon_col);
                header.ColumnDefinitions().Append(title_col);
                header.ColumnDefinitions().Append(actions_col);

                FontIcon game_icon;
                game_icon.Glyph(L"\uE7FC");
                game_icon.FontSize(18.0);
                game_icon.VerticalAlignment(VerticalAlignment::Center);
                Grid::SetColumn(game_icon, 0);
                header.Children().Append(game_icon);

                Grid title_stack;
                title_stack.ColumnSpacing(8);
                title_stack.VerticalAlignment(VerticalAlignment::Center);
                ColumnDefinition name_col;
                name_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition badge_col;
                badge_col.Width(GridLengthHelper::Auto());
                title_stack.ColumnDefinitions().Append(name_col);
                title_stack.ColumnDefinitions().Append(badge_col);

                TextBlock title;
                title.Text(FromUtf8(row.display_name));
                title.FontSize(15.0);
                title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                title.TextTrimming(TextTrimming::CharacterEllipsis);
                title.TextWrapping(TextWrapping::Wrap);
                title.MaxLines(2);
                title.VerticalAlignment(VerticalAlignment::Center);
                Grid::SetColumn(title, 0);
                title_stack.Children().Append(title);

                if (row.selected)
                {
                    Border badge;
                    if (accent_badge_style) badge.Style(accent_badge_style);
                    TextBlock badge_text;
                    badge_text.Text(Text(L"GameCardActiveBadge"));
                    if (accent_badge_text_style) badge_text.Style(accent_badge_text_style);
                    badge.Child(badge_text);
                    Grid::SetColumn(badge, 1);
                    title_stack.Children().Append(badge);
                }
                else if (!row.present)
                {
                    Border missing_badge;
                    if (muted_badge_style) missing_badge.Style(muted_badge_style);
                    TextBlock missing_text;
                    missing_text.Text(Text(L"GameCardMissingBadge"));
                    if (secondary_text_style) missing_text.Style(secondary_text_style);
                    missing_badge.Child(missing_text);
                    Grid::SetColumn(missing_badge, 1);
                    title_stack.Children().Append(missing_badge);
                }
                Grid::SetColumn(title_stack, 1);
                header.Children().Append(title_stack);

                StackPanel header_buttons;
                header_buttons.Orientation(Orientation::Horizontal);
                header_buttons.Spacing(4);
                header_buttons.VerticalAlignment(VerticalAlignment::Top);

                Button info_button;
                FontIcon info_icon;
                info_icon.Glyph(L"\uE946");
                info_icon.FontSize(14.0);
                info_button.Content(info_icon);
                info_button.Padding(Thickness{ 6, 4, 6, 4 });
                AutomationProperties::SetName(
                    info_button,
                    Text(L"GameCardInspectRuntimeTooltip") + L" " + FromUtf8(row.display_name));
                ToolTipService::SetToolTip(info_button, winrt::box_value(Text(L"GameCardInspectRuntimeTooltip")));
                info_button.Click([weak = get_weak(), installation_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ShowGameInstallationDetailsAsync(installation_id);
                    }
                });
                header_buttons.Children().Append(info_button);

                MenuFlyout overflow_menu;
                if (row.present && !row.selected)
                {
                    MenuFlyoutItem set_active_item;
                    set_active_item.Text(Text(L"GameCardSetActiveLabel"));
                    set_active_item.Icon(SymbolIcon(Symbol::Accept));
                    set_active_item.Click([weak = get_weak(), installation_id](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            self->SelectGameInstallationByIdAsync(installation_id, false);
                        }
                    });
                    overflow_menu.Items().Append(set_active_item);
                }

                MenuFlyoutItem details_item;
                details_item.Text(Text(L"GameCardDetailsLabel"));
                details_item.Icon(SymbolIcon(Symbol::List));
                details_item.Click([weak = get_weak(), installation_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ShowGameInstallationDetailsAsync(installation_id);
                    }
                });
                overflow_menu.Items().Append(details_item);

                MenuFlyoutItem launch_options_item;
                launch_options_item.Text(Text(L"GameCardLaunchOptionsLabel"));
                launch_options_item.Icon(SymbolIcon(Symbol::Setting));
                launch_options_item.Click([weak = get_weak(), installation_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ShowGameLaunchOptionsDialogAsync(installation_id);
                    }
                });
                overflow_menu.Items().Append(launch_options_item);

                if (row.present)
                {
                    MenuFlyoutItem open_folder_item;
                    open_folder_item.Text(Text(L"GameDetailsOpenFolderAction"));
                    FontIcon folder_icon;
                    folder_icon.Glyph(L"\uE8B7");
                    open_folder_item.Icon(folder_icon);
                    open_folder_item.Click([weak = get_weak(), installation_path](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            self->OpenFolderPathAsync(installation_path);
                        }
                    });
                    overflow_menu.Items().Append(open_folder_item);
                }

                overflow_menu.Items().Append(MenuFlyoutSeparator{});

                MenuFlyoutItem remove_item;
                remove_item.Text(Text(L"GameCardRemoveLabel"));
                remove_item.Icon(SymbolIcon(Symbol::Delete));
                remove_item.Click([weak = get_weak(), installation_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->RemoveGameInstallationByIdAsync(installation_id);
                    }
                });
                overflow_menu.Items().Append(remove_item);

                Button more_button;
                more_button.Content(SymbolIcon(Symbol::More));
                more_button.Flyout(overflow_menu);
                more_button.Padding(Thickness{ 6, 4, 6, 4 });
                AutomationProperties::SetName(
                    more_button,
                    Text(L"GameCardMoreActionsAutomationName") + L" " + FromUtf8(row.display_name));
                ToolTipService::SetToolTip(more_button, winrt::box_value(Text(L"GameCardMoreActionsAutomationName")));
                header_buttons.Children().Append(more_button);

                Grid::SetColumn(header_buttons, 2);
                header.Children().Append(header_buttons);
                Grid::SetRow(header, 0);
                card_layout.Children().Append(header);

                // Elements 2 & 3: 1-line muted source/build subtitle + 1-line compact preset summary
                StackPanel meta_stack;
                meta_stack.Spacing(4);

                auto const source_label = row.source == "steam" ? Text(L"GameInstallationSourceSteam")
                    : row.source == "heroic-epic" ? Text(L"GameInstallationSourceHeroicEpic")
                    : row.source == "heroic-gog" ? Text(L"GameInstallationSourceHeroicGog")
                    : row.source == "epic-launcher" ? Text(L"GameInstallationSourceEpicLauncher")
                    : row.source == "manual" ? Text(L"GameInstallationSourceManual")
                    : Text(L"GameInstallationSourceProvider");
                auto subtitle_text = source_label;
                if (row.provider_build_id)
                {
                    subtitle_text = subtitle_text + L" · "
                        + Text(row.source == "steam" ? L"GameInstallationBuildPrefix" : L"GameInstallationVersionPrefix")
                        + L" " + FromUtf8(*row.provider_build_id);
                }

                TextBlock subtitle;
                subtitle.Text(subtitle_text);
                if (secondary_text_style) subtitle.Style(secondary_text_style);
                subtitle.MaxLines(1);
                subtitle.TextTrimming(TextTrimming::CharacterEllipsis);
                meta_stack.Children().Append(subtitle);

                TextBlock preset_summary;
                preset_summary.Text(preset_summary_for(row));
                if (secondary_text_style) preset_summary.Style(secondary_text_style);
                preset_summary.MaxLines(1);
                preset_summary.TextTrimming(TextTrimming::CharacterEllipsis);
                meta_stack.Children().Append(preset_summary);

                Grid::SetRow(meta_stack, 1);
                card_layout.Children().Append(meta_stack);

                // Element 4: Footer (Play + Manage)
                StackPanel actions;
                actions.Orientation(Orientation::Horizontal);
                actions.Spacing(8);
                actions.Margin(Thickness{ 0, 4, 0, 0 });

                auto const can_play = row.present && row.standard_launch_available;
                if (can_play)
                {
                    Button play_button;
                    if (accent_button_style) play_button.Style(accent_button_style);
                    StackPanel play_content;
                    play_content.Orientation(Orientation::Horizontal);
                    play_content.Spacing(6);
                    play_content.Children().Append(SymbolIcon(Symbol::Play));
                    TextBlock play_label;
                    play_label.Text(Text(L"GameCardPlayShortLabel"));
                    play_label.VerticalAlignment(VerticalAlignment::Center);
                    play_content.Children().Append(play_label);
                    play_button.Content(play_content);
                    AutomationProperties::SetName(
                        play_button,
                        Text(L"GameCardPlaySteamLabel") + L" " + FromUtf8(row.display_name));
                    play_button.Click([weak = get_weak(), installation_id](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            self->LaunchStandardGameByIdAsync(installation_id);
                        }
                    });
                    actions.Children().Append(play_button);
                }

                if (row.present)
                {
                    Button manage_button;
                    if (!can_play && accent_button_style)
                    {
                        manage_button.Style(accent_button_style);
                    }
                    manage_button.Content(winrt::box_value(Text(L"GameCardManageShortLabel")));
                    AutomationProperties::SetName(
                        manage_button,
                        Text(L"GameCardManageModsLabel") + L" " + FromUtf8(row.display_name));
                    manage_button.Click([weak = get_weak(), installation_id, already_selected = row.selected](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            if (already_selected)
                            {
                                self->RequestNavigationToPage(L"mods");
                            }
                            else
                            {
                                self->SelectGameInstallationByIdAsync(installation_id, true);
                            }
                        }
                    });
                    actions.Children().Append(manage_button);
                }

                Grid::SetRow(actions, 2);
                card_layout.Children().Append(actions);

                card.Child(card_layout);
                Grid::SetRow(card, static_cast<std::int32_t>(idx / columns));
                Grid::SetColumn(card, static_cast<std::int32_t>(idx % columns));
                grid.Children().Append(card);
            }

            GameInstallationsEmptyText().Visibility(m_game_installations.empty()
                ? Visibility::Visible : Visibility::Collapsed);
            GameSearchEmpty().Visibility(!m_game_installations.empty() && visible_rows.empty()
                ? Visibility::Visible : Visibility::Collapsed);
        }
        UpdateGameInstallationControls();
    }

    winrt::fire_and_forget MainWindow::RefreshGameInstallationsAsync(hstring completion_status, bool open_mods)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running)
        {
            co_return;
        }
        SetGameInstallationBusy(true);
        winrt::apartment_context ui_thread;
        std::vector<GameInstallationRow> rows;
        hstring error_message;
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(MakeCommand(L"list-game-installations")).GetObject();
            valid_response = ParseGameInstallations(response, rows);
            if (!valid_response)
            {
                error_message = L"invalid-response";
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
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            m_game_installations.clear();
            GameSearchBox().Visibility(Visibility::Collapsed);
            GameSearchEmpty().Visibility(Visibility::Collapsed);
            GameInstallationsList().Children().Clear();
            GameInstallationsEmptyText().Visibility(Visibility::Visible);
            UpdateGameInstallationControls();
            UpdateWorkspaceHeaderSummary();
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationListFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }

        m_game_installations = std::move(rows);
        RebuildGameCards();
        UpdateWorkspaceHeaderSummary();
        GameInstallationsStatusText().Text(!completion_status.empty()
            ? completion_status
            : Text(L"GameInstallationsCountPrefix") + L" " + to_hstring(m_game_installations.size()));
        RefreshProfiles();
        RefreshDeploymentStatus();
        if (open_mods)
        {
            RequestNavigationToPage(L"mods");
        }
    }

    void MainWindow::RefreshGameInstallations_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshGameInstallations();
    }
}
