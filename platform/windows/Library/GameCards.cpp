#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ModsPage_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!ModsPage() || !ModsInstalled() || !ModsBrowse() || !ModsSources()) return;
        auto const page = ModsPage().SelectedIndex();
        ModsInstalled().Visibility(page == 0 ? Visibility::Visible : Visibility::Collapsed);
        ModsBrowse().Visibility(page == 1 ? Visibility::Visible : Visibility::Collapsed);
        ModsSources().Visibility(page == 2 ? Visibility::Visible : Visibility::Collapsed);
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
        auto const items = GameInstallationsList().Items();
        auto const count = std::min<std::size_t>(items.Size(), m_game_installations.size());
        bool any{};
        for (std::size_t index = 0; index < count; ++index)
        {
            auto const& row = m_game_installations[index];
            auto const matches = query.empty() || SearchKey(FromUtf8(row.display_name)).find(query) != std::wstring::npos
                || SearchKey(FromUtf8(row.path)).find(query) != std::wstring::npos;
            auto item = items.GetAt(static_cast<std::uint32_t>(index)).as<ListViewItem>();
            item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
            if (!matches && item.IsSelected()) item.IsSelected(false);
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
        GameInstallationsList().IsEnabled(idle);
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

    winrt::fire_and_forget MainWindow::RefreshGameInstallationsAsync(hstring completion_status, bool open_mods)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running)
        {
            co_return;
        }
        auto const prior_selection = SelectedGameInstallation();
        auto const prior_id = prior_selection ? prior_selection->id : std::string{};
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
            GameInstallationsList().Items().Clear();
            GameInstallationsEmptyText().Visibility(Visibility::Visible);
            UpdateGameInstallationControls();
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

        m_updating_game_installations = true;
        m_game_installations = std::move(rows);
        GameInstallationsList().Items().Clear();
        std::int32_t preferred_index{ -1 };
        std::int32_t active_index{ -1 };
        for (std::size_t index = 0; index < m_game_installations.size(); ++index)
        {
            auto const& row = m_game_installations[index];
            StackPanel item;
            item.Spacing(3);
            TextBlock title;
            title.Text(FromUtf8(row.display_name));
            title.TextWrapping(TextWrapping::Wrap);
            item.Children().Append(title);

            TextBlock path;
            path.Text(FromUtf8(row.path));
            path.TextWrapping(TextWrapping::Wrap);
            path.IsTextSelectionEnabled(true);
            StackPanel details;
            details.Spacing(4);
            details.Children().Append(path);

            auto const source = row.source == "steam" ? Text(L"GameInstallationSourceSteam")
                : row.source == "heroic-epic" ? Text(L"GameInstallationSourceHeroicEpic")
                : row.source == "heroic-gog" ? Text(L"GameInstallationSourceHeroicGog")
                : row.source == "epic-launcher" ? Text(L"GameInstallationSourceEpicLauncher")
                : row.source == "manual" ? Text(L"GameInstallationSourceManual")
                : Text(L"GameInstallationSourceProvider");
            auto const presence = row.present ? Text(L"GameInstallationPresent") : Text(L"GameInstallationMissing");
            auto const active = row.selected ? Text(L"GameInstallationActive") : Text(L"GameInstallationInactive");
            auto const build = row.provider_build_id
                ? Text(row.source == "steam" ? L"GameInstallationBuildPrefix" : L"GameInstallationVersionPrefix") + L": " + FromUtf8(*row.provider_build_id)
                : Text(L"GameInstallationBuildUnknown");
            auto const app_id = row.provider_product_id
                ? Text(L"GameInstallationProductIdPrefix") + L": " + FromUtf8(*row.provider_product_id)
                : hstring{};
            auto const identity = row.identity_status == "provider-reported"
                ? Text(L"GameInstallationIdentityProviderReported")
                : row.identity_status == "game-validated" ? Text(L"GameInstallationIdentityGameValidated")
                : Text(L"GameInstallationIdentityUnidentified");
            TextBlock facts;
            facts.Text(source + L" · " + build + L" · " + (row.present ? active : presence));
            facts.TextWrapping(TextWrapping::Wrap);
            item.Children().Append(facts);
            TextBlock provider;
            provider.Text(identity
                + (app_id.empty() ? hstring{} : hstring(L" · ") + app_id));
            provider.TextWrapping(TextWrapping::Wrap);
            details.Children().Append(provider);

            hstring evidence_text;
            auto append_evidence = [&evidence_text](hstring const& evidence)
            {
                if (!evidence_text.empty()) evidence_text = evidence_text + L" · ";
                evidence_text = evidence_text + evidence;
            };
            for (auto const& evidence : row.identity_evidence)
            {
                if (evidence == "provider-product-id") append_evidence(Text(L"GameEvidenceProviderProductId"));
                else if (evidence == "provider-display-name") append_evidence(Text(L"GameEvidenceProviderDisplayName"));
                else if (evidence == "user-selected-folder") append_evidence(Text(L"GameEvidenceUserSelectedFolder"));
                else if (evidence == "game-adapter-match") append_evidence(Text(L"GameEvidenceGameAdapterMatch"));
                else append_evidence(FromUtf8(evidence));
            }
            TextBlock identity_evidence;
            identity_evidence.Text(Text(L"GameInstallationIdentityEvidence") + L": " + evidence_text);
            identity_evidence.TextWrapping(TextWrapping::Wrap);
            details.Children().Append(identity_evidence);

            auto const compatibility = row.compatibility_status == "unsupported"
                ? Text(L"GameInstallationModdedLaunchUnavailable")
                : Text(L"GameInstallationCompatibilityNotVerified");
            auto const standard_launch = !row.present
                ? Text(L"GameInstallationStandardLaunchUnavailable")
                : row.standard_launch_available && !row.selected
                    ? Text(L"GameInstallationStandardLaunchNeedsActive")
                    : row.standard_launch_available
                        ? Text(L"GameInstallationStandardLaunchAvailable")
                        : row.standard_launch_unavailable_reason == "multiple-steam-installations"
                            ? Text(L"GameInstallationStandardLaunchAmbiguous")
                            : row.standard_launch_unavailable_reason == "launcher-route-unavailable"
                                ? Text(L"GameInstallationStandardLaunchRouteUnavailable")
                                : Text(L"GameInstallationStandardLaunchUnavailable");
            TextBlock launch_state;
            launch_state.Text(standard_launch + L" · " + compatibility);
            launch_state.TextWrapping(TextWrapping::Wrap);
            details.Children().Append(launch_state);
            Expander disclosure;
            disclosure.Header(winrt::box_value(Text(L"GameInstallationDetails")));
            disclosure.HorizontalAlignment(HorizontalAlignment::Stretch);
            disclosure.Content(details);
            StackPanel actions;
            actions.Orientation(Orientation::Horizontal);
            actions.Spacing(8);
            auto add_action = [&](wchar_t const* key, auto handler)
            {
                Button button;
                button.Content(winrt::box_value(Text(key)));
                button.Click([weak = get_weak(), index, handler](IInspectable const& sender, RoutedEventArgs const& args)
                {
                    if (auto self = weak.get())
                    {
                        self->GameInstallationsList().SelectedIndex(static_cast<std::int32_t>(index));
                        (self.get()->*handler)(sender, args);
                    }
                });
                actions.Children().Append(button);
            };
            if (row.present)
                add_action(L"SelectGameInstallationButton.Content", &MainWindow::SelectGameInstallation_Click);
            if (row.present && row.selected && row.standard_launch_available)
                add_action(L"LaunchStandardGameButton.Content", &MainWindow::LaunchStandardGame_Click);
            add_action(L"RemoveGameInstallationButton.Content", &MainWindow::RemoveGameInstallation_Click);
            item.Children().Append(actions);
            item.Children().Append(disclosure);
            ListViewItem container;
            container.Content(item);
            container.HorizontalContentAlignment(HorizontalAlignment::Stretch);
            GameInstallationsList().Items().Append(container);

            if (row.id == prior_id)
            {
                preferred_index = static_cast<std::int32_t>(index);
            }
            if (row.selected)
            {
                active_index = static_cast<std::int32_t>(index);
            }
        }
        GameInstallationsEmptyText().Visibility(m_game_installations.empty()
            ? Visibility::Visible : Visibility::Collapsed);
        GameInstallationsList().SelectedIndex(preferred_index >= 0 ? preferred_index : active_index);
        m_updating_game_installations = false;
        ApplyGameFilter();
        UpdateGameInstallationControls();
        GameInstallationsStatusText().Text(!completion_status.empty()
            ? completion_status
            : Text(L"GameInstallationsCountPrefix") + L" " + to_hstring(m_game_installations.size()));
        RefreshProfiles();
        if (open_mods)
            RootNavigation().SelectedItem(ModsNavigationItem());
    }

    void MainWindow::GameInstallationsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_game_installations)
        {
            UpdateGameInstallationControls();
        }
    }

    void MainWindow::RefreshGameInstallations_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshGameInstallations();
    }
}
