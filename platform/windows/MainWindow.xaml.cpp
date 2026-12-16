#include "pch.h"
#include "WindowSupport.h"
#include <cstdio>
#if __has_include("MainWindow.g.cpp")
#include "MainWindow.g.cpp"
#endif

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    MainWindow::MainWindow()
    {
        m_resources = ResourceLoader();
        {
            BoolGuard settings_guard{ m_updating_settings };
            BoolGuard shortcut_guard{ m_updating_navigation_shortcuts };
            BoolGuard navigation_guard{ m_navigation_selection_guard };
            BoolGuard profile_mods_guard{ m_updating_profile_mods };

            InitializeComponent();
            CheckForUpdatesToggle().Toggled([weak = get_weak()](auto const&, auto const&) {
                if (auto self = weak.get())
                {
                    auto const enabled = self->CheckForUpdatesToggle().IsOn();
                    self->DownloadUpdatesAutomaticallyToggle().IsEnabled(enabled);
                    if (!enabled) self->DownloadUpdatesAutomaticallyToggle().IsOn(false);
                }
            });
            if (IncludeHistoryRetainedCheckBox())
            {
                auto on_history_changed = [weak = get_weak()](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ClearStorageCleanupScanResults();
                    }
                };
                IncludeHistoryRetainedCheckBox().Checked(on_history_changed);
                IncludeHistoryRetainedCheckBox().Unchecked(on_history_changed);
            }
            auto const shortcut_combos = std::array{
                LibraryShortcutCombo(), ProfilesShortcutCombo(), ModsShortcutCombo(),
                ConfigurationShortcutCombo(), ActivityShortcutCombo(), SettingsShortcutCombo()
            };
            for (auto const& combo : shortcut_combos)
            {
                ComboBoxItem off;
                off.Content(winrt::box_value(Text(L"ShortcutOff")));
                combo.Items().Append(off);
                for (std::uint32_t digit = 1; digit <= 9; ++digit)
                {
                    ComboBoxItem number;
                    number.Content(winrt::box_value(to_hstring(digit)));
                    combo.Items().Append(number);
                }
                combo.SelectedIndex(0);
            }
            if (auto const queue = DispatcherQueue())
            {
                m_downloads_timer = queue.CreateTimer();
                m_downloads_timer.Interval(std::chrono::milliseconds(1000));
                m_downloads_timer.IsRepeating(true);
                m_downloads_timer.Tick([weak = get_weak()](
                    Microsoft::UI::Dispatching::DispatcherQueueTimer const&,
                    IInspectable const&)
                {
                    if (auto self = weak.get())
                    {
                        self->RefreshDownloads();
                    }
                });
            }
            Closed([weak = get_weak()](IInspectable const&, Microsoft::UI::Xaml::WindowEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    if (self->m_downloads_timer)
                    {
                        self->m_downloads_timer.Stop();
                    }
                }
            });
            if (auto const app_window = AppWindow())
            {
                app_window.Closing([weak = get_weak()](
                    Microsoft::UI::Windowing::AppWindow const& sender,
                    Microsoft::UI::Windowing::AppWindowClosingEventArgs const& args)
                {
                    if (auto self = weak.get())
                    {
                        self->AppWindow_Closing(sender, args);
                    }
                });
            }
            Title(Text(L"AppDisplayName"));
            ApplyAppearanceTheme(L"system");
            if (ThemeRoot())
            {
                ThemeRoot().ActualThemeChanged([weak = get_weak()](FrameworkElement const&, IInspectable const&)
                {
                    if (auto self = weak.get())
                    {
                        self->RefreshThemedViews();
                    }
                });
            }
            RootNavigation().SelectedItem(LibraryNavigationItem());
            m_current_navigation_item = LibraryNavigationItem();
            ShowPage(L"library");
        }

        try
        {
            m_core = std::make_unique<CoreClient>();
            UpdateSettingsSaveControls();
            RefreshLibrary();
            RefreshProfiles();
            RefreshSettings();
            RefreshPackageRecovery();
            RefreshDownloads();
            RefreshStagedUpdates();
        }
        catch (hresult_error const& error)
        {
            UpdateSettingsSaveControls();
            ReportFailure(error);
        }
    }

    bool MainWindow::IsDeploymentInterrupted() const noexcept
    {
        if (!m_deployment_status || !m_deployment_status->phase)
        {
            return false;
        }
        auto const& phase = *m_deployment_status->phase;
        return phase == "staging" || phase == "backed-up" || phase == "deploying";
    }

    std::optional<MainWindow::GameInstallationRow> MainWindow::ActiveGameInstallation() const
    {
        auto const found = std::find_if(m_game_installations.begin(), m_game_installations.end(),
            [](auto const& row) { return row.selected; });
        if (found == m_game_installations.end())
        {
            return std::nullopt;
        }
        return *found;
    }

    void MainWindow::AppWindow_Closing(
        Microsoft::UI::Windowing::AppWindow const&,
        Microsoft::UI::Windowing::AppWindowClosingEventArgs const& args)
    {
        if (m_allow_app_close)
        {
            if (m_downloads_timer)
            {
                m_downloads_timer.Stop();
            }
            return;
        }
        if (m_configuration_operation_running)
        {
            args.Cancel(true);
            SetStatus(Text(L"ConfigurationWaitBeforeCloseStatus"));
            return;
        }
        if (!HasUnsavedConfigurationChanges())
        {
            if (m_downloads_timer)
            {
                m_downloads_timer.Stop();
            }
            return;
        }
        args.Cancel(true);
        if (!m_configuration_transition_running)
        {
            ResolveUnsavedConfigurationNavigationAsync(L"__close__");
        }
    }

    hstring MainWindow::Text(wchar_t const* key) const
    {
        return m_resources.GetString(key);
    }

    void MainWindow::SetStatus(hstring const& value)
    {
        StatusText().Text(value);
    }

    void MainWindow::PrepareDialog(ContentDialog const& dialog)
    {
        if (auto const root = ThemeRoot())
        {
            dialog.XamlRoot(root.XamlRoot());
            dialog.RequestedTheme(ActiveElementTheme());
        }
        else if (auto const main = MainRoot())
        {
            dialog.XamlRoot(main.XamlRoot());
            dialog.RequestedTheme(main.ActualTheme());
        }
    }

    winrt::Windows::Foundation::IAsyncOperation<ContentDialogResult> MainWindow::ShowDialogSafelyAsync(ContentDialog dialog)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_dialog_open)
        {
            co_return ContentDialogResult::None;
        }
        PrepareDialog(dialog);
        if (!dialog.XamlRoot())
        {
            co_return ContentDialogResult::None;
        }
        struct DialogGuard
        {
            bool& flag;
            ~DialogGuard() { flag = false; }
        };
        m_dialog_open = true;
        DialogGuard guard{ m_dialog_open };
        try
        {
            co_return co_await dialog.ShowAsync();
        }
        catch (hresult_error const&)
        {
            co_return ContentDialogResult::None;
        }
        catch (std::exception const&)
        {
            co_return ContentDialogResult::None;
        }
    }

    winrt::Windows::Foundation::IAsyncOperation<IJsonValue> MainWindow::CoreRequestAsync(JsonObject command)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            throw hresult_error(E_FAIL, Text(L"ErrorTheWaypointRustCoreIsNotAvailable"));
        }
        co_await winrt::resume_background();
        try
        {
            co_return m_core->Request(command);
        }
        catch (std::exception const& error)
        {
            throw hresult_error(E_FAIL, to_hstring(error.what()));
        }
    }

    void MainWindow::UpdateWorkspaceHeaderSummary()
    {
        auto const active_game = ActiveGameInstallation();
        auto const active_profile = ActiveProfile();

        if (ActiveGameNavHeader())
        {
            ActiveGameNavHeader().Content(winrt::box_value(active_game
                ? FromUtf8(active_game->display_name)
                : Text(L"ActiveGameHeaderFallback")));
        }

        if (WorkspaceContextText())
        {
            auto const game_label = active_game
                ? FromUtf8(active_game->display_name)
                : Text(L"NoActiveGameStatus");
            auto const profile_label = active_profile
                ? FromUtf8(active_profile->name)
                : Text(L"NoActiveProfileStatus");
            WorkspaceContextText().Text(game_label + L" · " + profile_label);
        }

        if (BackToLibraryButton())
        {
            auto const show_back = m_current_page == L"mods"
                || m_current_page == L"profiles"
                || m_current_page == L"configuration";
            BackToLibraryButton().Visibility(show_back ? Visibility::Visible : Visibility::Collapsed);
        }

        if (HeaderPlayButton())
        {
            auto const can_play = m_current_page != L"library"
                && active_game
                && active_game->present
                && active_game->standard_launch_available;
            HeaderPlayButton().Visibility(can_play ? Visibility::Visible : Visibility::Collapsed);
            HeaderPlayButton().IsEnabled(can_play && !m_game_installation_operation_running);
        }

        UpdateModsHeroHeader();
        UpdateDeploymentStatusUI();
    }

    void MainWindow::UpdateGlobalRecoveryBanner()
    {
        auto const package_count = m_pending_package_operations.size();
        bool const deployment_interrupted = IsDeploymentInterrupted();
        auto const total_count = package_count + (deployment_interrupted ? std::size_t{ 1 } : std::size_t{ 0 });

        if (SettingsDiagnosticsRecoveryBadge())
        {
            SettingsDiagnosticsRecoveryBadge().Value(static_cast<int>(total_count));
            SettingsDiagnosticsRecoveryBadge().Visibility(total_count > 0 ? Visibility::Visible : Visibility::Collapsed);
        }

        if (DeploymentRecoveryCard())
        {
            DeploymentRecoveryCard().Visibility(deployment_interrupted ? Visibility::Visible : Visibility::Collapsed);
            if (deployment_interrupted && DeploymentRecoveryStatusText())
            {
                auto const phase_label = m_deployment_status && m_deployment_status->phase
                    ? FromUtf8(*m_deployment_status->phase)
                    : Text(L"DeploymentPhaseInterrupted");
                DeploymentRecoveryStatusText().Text(
                    Text(L"DeploymentRecoveryBannerMessage") + L" (" + phase_label + L")");
            }
            if (RecoverDeploymentFromDiagnosticsButton())
            {
                RecoverDeploymentFromDiagnosticsButton().IsEnabled(!m_deployment_operation_running);
            }
        }

        if (!GlobalRecoveryInfoBar())
        {
            return;
        }
        if (total_count == 0)
        {
            GlobalRecoveryInfoBar().IsOpen(false);
            return;
        }
        if (deployment_interrupted && package_count == 0)
        {
            GlobalRecoveryInfoBar().Message(Text(L"DeploymentRecoveryBannerMessage"));
        }
        else if (deployment_interrupted)
        {
            GlobalRecoveryInfoBar().Message(
                FormatCount(Text(L"GlobalRecoveryBannerMessage"), package_count)
                + L" " + Text(L"DeploymentRecoveryBannerMessage"));
        }
        else
        {
            GlobalRecoveryInfoBar().Message(FormatCount(
                Text(L"GlobalRecoveryBannerMessage"),
                package_count));
        }
        GlobalRecoveryInfoBar().IsOpen(true);
    }

    void MainWindow::UpdateDownloadsPollingTimer()
    {
        if (!m_downloads_timer)
        {
            return;
        }
        bool const should_poll = !m_active_downloads.empty()
            || m_downloads_flyout_open
            || m_catalog_package_operation_running
            || m_profile_mod_operation_running
            || m_app_update_operation_running;
        if (should_poll)
        {
            if (!m_downloads_timer.IsRunning())
            {
                m_downloads_timer.Start();
            }
        }
        else if (m_downloads_timer.IsRunning())
        {
            m_downloads_timer.Stop();
        }
    }

    void MainWindow::UpdateDownloadsHeaderUI()
    {
        if (!HeaderDownloadsButton() || !HeaderDownloadsBadge() || !HeaderDownloadsList() || !HeaderDownloadsEmptyText())
        {
            return;
        }
        auto const count = m_active_downloads.size();
        HeaderDownloadsButton().Visibility(count > 0 ? Visibility::Visible : Visibility::Collapsed);
        HeaderDownloadsBadge().Value(static_cast<int>(count));
        HeaderDownloadsEmptyText().Visibility(count == 0 ? Visibility::Visible : Visibility::Collapsed);
        HeaderDownloadsList().Children().Clear();

        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        for (auto const& row : m_active_downloads)
        {
            Border item_card;
            item_card.CornerRadius(CornerRadius{ 6, 6, 6, 6 });
            item_card.Padding(Thickness{ 10, 8, 10, 8 });
            item_card.BorderThickness(Thickness{ 1, 1, 1, 1 });
            if (auto const card_style = LookupStyle(L"WaypointCardStyle"))
            {
                item_card.Style(card_style);
                item_card.Padding(Thickness{ 10, 8, 10, 8 });
            }

            Grid grid;
            grid.ColumnSpacing(8);
            ColumnDefinition info_col;
            info_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
            ColumnDefinition action_col;
            action_col.Width(GridLengthHelper::Auto());
            grid.ColumnDefinitions().Append(info_col);
            grid.ColumnDefinitions().Append(action_col);

            StackPanel info;
            info.Spacing(4);
            TextBlock label;
            label.Text(row.kind == "manager" ? Text(L"AppDisplayName") : Text(L"DownloadMods"));
            label.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            TextBlock progress;
            progress.Text(row.total_bytes > 0
                ? FormatByteSize(row.completed_bytes) + L" / " + FormatByteSize(row.total_bytes)
                : FormatByteSize(row.completed_bytes));
            if (secondary_style) progress.Style(secondary_style);
            info.Children().Append(label);
            info.Children().Append(progress);
            if (row.total_bytes > 0)
            {
                ProgressBar bar;
                bar.Minimum(0.0);
                bar.Maximum(static_cast<double>(row.total_bytes));
                bar.Value(static_cast<double>(std::min(row.completed_bytes, row.total_bytes)));
                info.Children().Append(bar);
            }
            Grid::SetColumn(info, 0);
            grid.Children().Append(info);

            Button cancel;
            cancel.Content(winrt::box_value(Text(L"CancelButton")));
            cancel.IsEnabled(!row.cancel_requested);
            cancel.VerticalAlignment(VerticalAlignment::Center);
            cancel.Click([weak = get_weak(), download_id = row.id](IInspectable const&, RoutedEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    self->CancelDownloadAsync(download_id);
                }
            });
            Grid::SetColumn(cancel, 1);
            grid.Children().Append(cancel);

            item_card.Child(grid);
            HeaderDownloadsList().Children().Append(item_card);
        }
    }

    void MainWindow::RefreshDownloads()
    {
        if (!m_core)
        {
            return;
        }
        auto const generation = ++m_downloads_generation;
        RefreshDownloadsAsync(generation);
    }

    winrt::fire_and_forget MainWindow::RefreshDownloadsAsync(std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        winrt::apartment_context ui_thread;
        std::vector<ActiveDownloadRow> rows;
        auto command = MakeCommand(L"list-downloads");
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            if (auto const downloads = TryGetArray(response, L"downloads"))
            {
                for (std::uint32_t index = 0; index < downloads->Size(); ++index)
                {
                    auto const value = downloads->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object) continue;
                    auto const entry = value.GetObject();
                    auto const id = TryGetUnsigned(entry, L"id");
                    if (!id) continue;
                    rows.push_back(ActiveDownloadRow{
                        *id,
                        Utf8(entry.GetNamedString(L"kind", L"")),
                        TryGetUnsigned(entry, L"completed_bytes").value_or(0),
                        TryGetUnsigned(entry, L"total_bytes").value_or(0),
                        entry.GetNamedBoolean(L"cancel_requested", false)
                    });
                }
            }
        }
        catch (...)
        {
            co_return;
        }
        co_await ui_thread;
        if (generation != m_downloads_generation)
        {
            co_return;
        }
        m_active_downloads = std::move(rows);
        UpdateDownloadsHeaderUI();
        UpdateDownloadsPollingTimer();
    }

    void MainWindow::OpenRecovery_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RequestNavigationToPage(L"activity");
    }

    void MainWindow::BackToLibrary_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RequestNavigationToPage(L"library");
    }

    void MainWindow::HeaderPlay_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (auto const active_game = ActiveGameInstallation())
        {
            LaunchStandardGameByIdAsync(active_game->id);
        }
    }

    void MainWindow::HeaderDownloadsFlyout_Opening(IInspectable const&, IInspectable const&)
    {
        m_downloads_flyout_open = true;
        UpdateDownloadsPollingTimer();
        RefreshDownloads();
    }

    void MainWindow::HeaderDownloadsFlyout_Closed(IInspectable const&, IInspectable const&)
    {
        m_downloads_flyout_open = false;
        UpdateDownloadsPollingTimer();
    }

    void MainWindow::RefreshHeaderDownloads_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshDownloads();
    }

    void MainWindow::WorkspaceContextFlyout_Opening(IInspectable const&, IInspectable const&)
    {
        if (!WorkspaceContextFlyout())
        {
            return;
        }
        WorkspaceContextFlyout().Items().Clear();

        auto const busy = m_profile_mod_operation_running || IsModToggleBusy()
            || m_profile_folder_sync_running || m_profile_mod_update_confirmation_open
            || m_deployment_operation_running || m_configuration_operation_running
            || m_configuration_transition_running;
        bool any_matching{};
        for (auto const& profile : m_profiles)
        {
            if (!ProfileTargetMatchesSelectedInstallation(profile))
            {
                continue;
            }
            any_matching = true;
            MenuFlyoutItem item;
            item.Text(FromUtf8(profile.name) + L" (" + to_hstring(profile.enabled_package_count)
                + L"/" + to_hstring(profile.installed_package_count) + L")");
            if (profile.is_current || profile.active)
            {
                item.Icon(SymbolIcon(Symbol::Accept));
            }
            item.IsEnabled(!busy && !profile.is_current);
            auto const profile_id = profile.id;
            auto const profile_name = profile.name;
            item.Click([weak = get_weak(), profile_id, profile_name](IInspectable const&, RoutedEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    self->SwitchWorkspaceProfileAsync(profile_id, profile_name);
                }
            });
            WorkspaceContextFlyout().Items().Append(item);
        }

        if (any_matching)
        {
            WorkspaceContextFlyout().Items().Append(MenuFlyoutSeparator{});
        }

        MenuFlyoutItem switch_game;
        switch_game.Text(Text(L"WorkspaceSwitchGameAction"));
        switch_game.Icon(SymbolIcon(Symbol::Home));
        switch_game.Click([weak = get_weak()](IInspectable const&, RoutedEventArgs const&)
        {
            if (auto self = weak.get())
            {
                self->RequestNavigationToPage(L"library");
            }
        });
        WorkspaceContextFlyout().Items().Append(switch_game);

        MenuFlyoutItem manage_presets;
        manage_presets.Text(Text(L"WorkspaceManagePresetsAction"));
        manage_presets.Icon(SymbolIcon(Symbol::People));
        manage_presets.Click([weak = get_weak()](IInspectable const&, RoutedEventArgs const&)
        {
            if (auto self = weak.get())
            {
                self->RequestNavigationToPage(L"profiles");
            }
        });
        WorkspaceContextFlyout().Items().Append(manage_presets);
    }

    winrt::fire_and_forget MainWindow::SwitchWorkspaceProfileAsync(std::string profile_id, std::string profile_name)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_configuration_operation_running || m_configuration_transition_running)
        {
            co_return;
        }
        if (HasUnsavedConfigurationChanges() && !co_await ConfirmDiscardUnsavedConfigurationAsync())
        {
            co_return;
        }
        SelectProfileAsync(std::move(profile_id), std::move(profile_name));
    }

    void MainWindow::ShowSettingsSection(hstring const& section)
    {
        auto const target = (section == L"shortcuts" || section == L"diagnostics")
            ? section
            : hstring(L"general");
        m_settings_section = target;
        if (SettingsGeneralSection())
        {
            SettingsGeneralSection().Visibility(target == L"general" ? Visibility::Visible : Visibility::Collapsed);
        }
        if (SettingsShortcutsSection())
        {
            SettingsShortcutsSection().Visibility(target == L"shortcuts" ? Visibility::Visible : Visibility::Collapsed);
        }
        if (SettingsDiagnosticsSection())
        {
            SettingsDiagnosticsSection().Visibility(target == L"diagnostics" ? Visibility::Visible : Visibility::Collapsed);
        }
        if (SettingsSectionBar())
        {
            auto const desired_item = target == L"shortcuts" ? SettingsShortcutsItem()
                : target == L"diagnostics" ? SettingsDiagnosticsItem()
                : SettingsGeneralItem();
            if (desired_item && SettingsSectionBar().SelectedItem() != desired_item)
            {
                SettingsSectionBar().SelectedItem(desired_item);
            }
        }
        if (target == L"general")
        {
            RefreshStagedUpdates();
        }
        else if (target == L"diagnostics")
        {
            RefreshActivity();
            RefreshPackageRecovery();
            RefreshDeploymentStatus();
        }
    }

    void MainWindow::SettingsSectionBar_SelectionChanged(
        SelectorBar const& sender,
        SelectorBarSelectionChangedEventArgs const&)
    {
        auto const selected = sender.SelectedItem();
        auto const tag = (selected && selected.Tag())
            ? unbox_value<hstring>(selected.Tag())
            : hstring(L"general");
        if (tag != m_settings_section)
        {
            ShowSettingsSection(tag);
        }
    }

    void MainWindow::ReportFailure(hresult_error const& error)
    {
        SetStatus(Text(L"OperationFailedPrefix") + L" " + error.message());
    }

    JsonObject MainWindow::MakeCommand(hstring const& type) const
    {
        JsonObject command;
        command.Insert(L"type", JsonValue::CreateStringValue(type));
        return command;
    }

    void MainWindow::ShowPage(hstring const& page)
    {
        auto const open_diagnostics = page == L"activity";
        auto const effective_page = open_diagnostics ? hstring(L"settings") : page;
        m_current_page = effective_page;
        if (ModsDropOverlay())
        {
            ModsDropOverlay().Visibility(Visibility::Collapsed);
        }
        LibraryPanel().Visibility(Visibility::Collapsed);
        ProfilesPanel().Visibility(Visibility::Collapsed);
        ModsPanel().Visibility(Visibility::Collapsed);
        ConfigurationPanel().Visibility(Visibility::Collapsed);
        SettingsPanel().Visibility(Visibility::Collapsed);

        if (effective_page == L"library")
        {
            LibraryPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"LibraryHeading"));
            PageSummary().Text(Text(L"LibrarySummary"));
            RefreshLibrary();
        }
        else if (effective_page == L"profiles")
        {
            ProfilesPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ProfilesHeading"));
            PageSummary().Text(Text(L"ProfilesSummary"));
            RefreshProfiles();
        }
        else if (effective_page == L"mods")
        {
            ModsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ModsHeading"));
            PageSummary().Text(Text(L"ModsSummary"));
            RefreshProfiles(true, {}, true);
            RefreshCatalogs();
            RefreshDeploymentStatus();
        }
        else if (effective_page == L"configuration")
        {
            ConfigurationPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ConfigurationHeading"));
            PageSummary().Text(Text(L"ConfigurationSummary"));
            auto const profile = ActiveProfile();
            ConfigurationProfileContextText().Text(profile
                ? Text(L"ConfigurationActiveProfilePrefix") + L" " + FromUtf8(profile->name)
                : Text(L"ConfigurationNoActiveProfileStatus"));
            BeginProfileModsRefresh();
        }
        else if (effective_page == L"settings")
        {
            SettingsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"SettingsHeading"));
            PageSummary().Text(Text(L"SettingsSummary"));
            RefreshSettings();
            ShowSettingsSection(open_diagnostics ? L"diagnostics" : m_settings_section);
        }
        UpdateWorkspaceHeaderSummary();
    }

    void MainWindow::NavigateToPage(hstring const& page)
    {
        auto const open_diagnostics = page == L"activity";
        auto const nav_tag = open_diagnostics ? hstring(L"settings") : page;
        NavigationViewItem target{ nullptr };
        auto const find_item = [&nav_tag, &target](auto const& items)
        {
            for (auto const& value : items)
            {
                auto const item = value.try_as<NavigationViewItem>();
                if (item && item.Tag() && unbox_value<hstring>(item.Tag()) == nav_tag)
                {
                    target = item;
                    return;
                }
            }
        };
        find_item(RootNavigation().MenuItems());
        if (!target)
        {
            find_item(RootNavigation().FooterMenuItems());
        }
        if (!target)
        {
            return;
        }
        {
            BoolGuard guard{ m_navigation_selection_guard };
            RootNavigation().SelectedItem(target);
        }
        m_current_navigation_item = target;
        ShowPage(page);
    }

    void MainWindow::RequestNavigationToPage(hstring const& page)
    {
        if (m_current_page == L"configuration" && (m_configuration_operation_running || m_configuration_transition_running))
        {
            return;
        }
        if (page == L"activity")
        {
            if (m_current_page == L"configuration" && HasUnsavedConfigurationChanges())
            {
                ResolveUnsavedConfigurationNavigationAsync(L"activity");
                return;
            }
            if (m_current_page == L"settings")
            {
                ShowSettingsSection(L"diagnostics");
                return;
            }
            m_settings_section = L"diagnostics";
            RequestNavigationToPage(L"settings");
            return;
        }
        NavigationViewItem target{ nullptr };
        auto const find_item = [&page, &target](auto const& items)
        {
            for (auto const& value : items)
            {
                auto const item = value.try_as<NavigationViewItem>();
                if (item && item.Tag() && unbox_value<hstring>(item.Tag()) == page)
                {
                    target = item;
                    return;
                }
            }
        };
        find_item(RootNavigation().MenuItems());
        if (!target)
        {
            find_item(RootNavigation().FooterMenuItems());
        }
        if (target)
        {
            if (RootNavigation().SelectedItem() == target)
            {
                ShowPage(page);
            }
            else
            {
                RootNavigation().SelectedItem(target);
            }
        }
    }

    winrt::fire_and_forget MainWindow::NavigationView_SelectionChanged(
        NavigationView const&,
        NavigationViewSelectionChangedEventArgs const& args)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_navigation_selection_guard)
        {
            co_return;
        }
        auto const item = args.SelectedItem().try_as<NavigationViewItem>();
        if (!item || !item.Tag())
        {
            co_return;
        }
        auto const page = unbox_value<hstring>(item.Tag());
        if (m_current_page == L"configuration" && page != m_current_page
            && (m_configuration_operation_running || m_configuration_transition_running))
        {
            BoolGuard guard{ m_navigation_selection_guard };
            RootNavigation().SelectedItem(m_current_navigation_item);
            co_return;
        }
        if (m_current_page == L"configuration" && page != m_current_page && HasUnsavedConfigurationChanges())
        {
            {
                BoolGuard guard{ m_navigation_selection_guard };
                RootNavigation().SelectedItem(m_current_navigation_item);
            }
            ResolveUnsavedConfigurationNavigationAsync(page);
            co_return;
        }
        try
        {
            ShowPage(page);
            m_current_navigation_item = item;
        }
        catch (hresult_error const& error)
        {
            std::fwprintf(stderr, L"Navigation to %ls failed (0x%08X) %ls\n", page.c_str(),
                static_cast<unsigned int>(error.code().value), error.message().c_str());
            std::fflush(stderr);
            ReportFailure(error);
        }
    }
}
