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

    void MainWindow::ApplyGameFilter()
    {
        if (!GameSearchBox() || !GameInstallationsList() || !GameSearchEmpty()) return;
        GameSearchBox().Visibility(m_game_installations.empty() ? Visibility::Collapsed : Visibility::Visible);
        auto const query = SearchKey(GameSearchBox().Text());
        auto const children = GameInstallationsList().Children();
        auto const count = std::min<std::size_t>(children.Size(), m_game_installations.size());
        bool any{};
        for (std::size_t index = 0; index < count; ++index)
        {
            auto const& row = m_game_installations[index];
            auto const matches = query.empty()
                || SearchKey(FromUtf8(row.display_name)).find(query) != std::wstring::npos
                || SearchKey(FromUtf8(row.path)).find(query) != std::wstring::npos;
            children.GetAt(static_cast<std::uint32_t>(index)).Visibility(
                matches ? Visibility::Visible : Visibility::Collapsed);
            any = any || matches;
        }
        GameSearchEmpty().Visibility(count && !any ? Visibility::Visible : Visibility::Collapsed);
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
        if (!GameInstallationsList() || !GameInstallationsEmptyText())
        {
            return;
        }
        {
            BoolGuard guard{ m_updating_game_installations };
            GameInstallationsList().Children().Clear();

            auto const card_style = LookupStyle(L"WaypointCardStyle");
            auto const active_card_style = LookupStyle(L"WaypointActiveCardStyle");
            auto const accent_badge_style = LookupStyle(L"WaypointAccentBadgeStyle");
            auto const accent_badge_text_style = LookupStyle(L"WaypointAccentBadgeTextStyle");
            auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
            auto const secondary_text_style = LookupStyle(L"WaypointSecondaryTextStyle");
            auto const subtitle_style = LookupStyle(L"SubtitleTextBlockStyle");
            auto const accent_button_style = LookupStyle(L"AccentButtonStyle");

            auto profile_summary_for = [this](GameInstallationRow const& row) -> hstring
            {
                std::size_t matching_count{};
                std::optional<std::string> active_name;
                for (auto const& profile : m_profiles)
                {
                    bool const matches = (row.identity_status == "game-validated" && row.game_id)
                        ? (profile.target_kind == "game" && profile.target_id == row.game_id)
                        : (profile.target_kind == "installation" && profile.target_id == std::optional<std::string>{row.id});
                    if (matches)
                    {
                        ++matching_count;
                        if (profile.active)
                        {
                            active_name = profile.name;
                        }
                    }
                }
                if (active_name)
                {
                    return Text(L"ActiveWorkspaceSummaryProfilePrefix") + L" " + FromUtf8(*active_name);
                }
                if (matching_count == 1U)
                {
                    return Text(L"GameCardProfileCountOneLabel");
                }
                if (matching_count > 1U)
                {
                    return FormatCount(Text(L"GameCardProfileCountLabel"), matching_count);
                }
                return Text(L"GameCardNoProfilesLabel");
            };

            for (auto const& row : m_game_installations)
            {
                auto const installation_id = row.id;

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

                StackPanel body;
                body.Spacing(10);

                Grid header;
                header.ColumnSpacing(12);
                ColumnDefinition title_col;
                title_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition menu_col;
                menu_col.Width(GridLengthHelper::Auto());
                header.ColumnDefinitions().Append(title_col);
                header.ColumnDefinitions().Append(menu_col);

                Grid title_row;
                title_row.ColumnSpacing(8);
                title_row.VerticalAlignment(VerticalAlignment::Center);
                ColumnDefinition name_col;
                name_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition badge_col;
                badge_col.Width(GridLengthHelper::Auto());
                title_row.ColumnDefinitions().Append(name_col);
                title_row.ColumnDefinitions().Append(badge_col);

                TextBlock title;
                title.Text(FromUtf8(row.display_name));
                if (subtitle_style)
                {
                    title.Style(subtitle_style);
                }
                else
                {
                    title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                }
                title.TextWrapping(TextWrapping::Wrap);
                title.VerticalAlignment(VerticalAlignment::Center);
                Grid::SetColumn(title, 0);
                title_row.Children().Append(title);

                if (row.selected)
                {
                    Border badge;
                    if (accent_badge_style) badge.Style(accent_badge_style);
                    TextBlock badge_text;
                    badge_text.Text(Text(L"GameCardActiveBadge"));
                    if (accent_badge_text_style) badge_text.Style(accent_badge_text_style);
                    badge.Child(badge_text);
                    Grid::SetColumn(badge, 1);
                    title_row.Children().Append(badge);
                }
                else if (!row.present)
                {
                    Border missing_badge;
                    if (muted_badge_style) missing_badge.Style(muted_badge_style);
                    TextBlock missing_text;
                    missing_text.Text(Text(L"GameInstallationMissing"));
                    if (secondary_text_style) missing_text.Style(secondary_text_style);
                    missing_badge.Child(missing_text);
                    Grid::SetColumn(missing_badge, 1);
                    title_row.Children().Append(missing_badge);
                }

                Grid::SetColumn(title_row, 0);
                header.Children().Append(title_row);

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
                more_button.VerticalAlignment(VerticalAlignment::Top);
                AutomationProperties::SetName(
                    more_button,
                    Text(L"GameCardMoreActionsAutomationName") + L" " + FromUtf8(row.display_name));
                ToolTipService::SetToolTip(more_button, box_value(Text(L"GameCardMoreActionsAutomationName")));
                Grid::SetColumn(more_button, 1);
                header.Children().Append(more_button);

                body.Children().Append(header);

                auto const source = row.source == "steam" ? Text(L"GameInstallationSourceSteam")
                    : row.source == "heroic-epic" ? Text(L"GameInstallationSourceHeroicEpic")
                    : row.source == "heroic-gog" ? Text(L"GameInstallationSourceHeroicGog")
                    : row.source == "epic-launcher" ? Text(L"GameInstallationSourceEpicLauncher")
                    : row.source == "manual" ? Text(L"GameInstallationSourceManual")
                    : Text(L"GameInstallationSourceProvider");
                auto const build = row.provider_build_id
                    ? Text(row.source == "steam" ? L"GameInstallationBuildPrefix" : L"GameInstallationVersionPrefix") + L": " + FromUtf8(*row.provider_build_id)
                    : Text(L"GameInstallationBuildUnknown");

                TextBlock facts;
                facts.Text(source + L" · " + build + L" · " + profile_summary_for(row));
                if (secondary_text_style)
                {
                    facts.Style(secondary_text_style);
                }
                else
                {
                    facts.TextWrapping(TextWrapping::Wrap);
                }
                body.Children().Append(facts);

                StackPanel actions;
                actions.Orientation(Orientation::Horizontal);
                actions.Spacing(8);

                auto const can_play = row.present && row.standard_launch_available;
                if (can_play)
                {
                    Button play_button;
                    if (accent_button_style)
                    {
                        play_button.Style(accent_button_style);
                    }
                    StackPanel play_content;
                    play_content.Orientation(Orientation::Horizontal);
                    play_content.Spacing(6);
                    SymbolIcon play_icon(Symbol::Play);
                    TextBlock play_label;
                    play_label.Text(Text(L"GameCardPlaySteamLabel"));
                    play_content.Children().Append(play_icon);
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
                    manage_button.Content(box_value(Text(L"GameCardManageModsLabel")));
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

                if (actions.Children().Size() > 0)
                {
                    body.Children().Append(actions);
                }

                card.Child(body);
                GameInstallationsList().Children().Append(card);
            }

            GameInstallationsEmptyText().Visibility(m_game_installations.empty()
                ? Visibility::Visible : Visibility::Collapsed);
        }
        ApplyGameFilter();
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
