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
            RootNavigation().SelectedItem(RootNavigation().MenuItems().GetAt(0));
            m_current_navigation_item = RootNavigation().SelectedItem().try_as<NavigationViewItem>();
            ShowPage(L"library");
        }

        try
        {
            m_core = std::make_unique<CoreClient>();
            UpdateSettingsSaveControls();
            RefreshLibrary();
            RefreshProfiles();
            RefreshSettings();
        }
        catch (hresult_error const& error)
        {
            UpdateSettingsSaveControls();
            ReportFailure(error);
        }
    }

    void MainWindow::AppWindow_Closing(
        Microsoft::UI::Windowing::AppWindow const&,
        Microsoft::UI::Windowing::AppWindowClosingEventArgs const& args)
    {
        if (m_allow_app_close)
        {
            return;
        }
        if (m_configuration_operation_running)
        {
            args.Cancel(true);
            SetStatus(Text(L"ConfigurationWaitBeforeCloseStatus"));
            return;
        }
        if (!m_configuration_dirty)
        {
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

    void MainWindow::PrepareDialog(ContentDialog const& dialog) const
    {
        if (auto const root = ThemeRoot())
        {
            dialog.XamlRoot(root.XamlRoot());
            dialog.RequestedTheme(root.ActualTheme());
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
        if (!ActiveProfileSummary())
        {
            return;
        }
        auto const active_game = std::find_if(m_game_installations.begin(), m_game_installations.end(),
            [](auto const& row) { return row.selected; });
        auto const active_profile = ActiveProfile();
        auto const game_summary = active_game != m_game_installations.end()
            ? Text(L"ActiveGamePrefix") + L" " + FromUtf8(active_game->display_name)
            : Text(L"NoActiveGameStatus");
        auto const profile_summary = active_profile
            ? Text(L"ActiveWorkspaceSummaryProfilePrefix") + L" " + FromUtf8(active_profile->name)
            : Text(L"NoActiveProfileStatus");
        ActiveProfileSummary().Text(game_summary + L" · " + profile_summary);
    }

    void MainWindow::EnableProfileActions(bool enabled)
    {
        CloneProfileButton().IsEnabled(enabled);
        RenameProfileButton().IsEnabled(enabled);
        DeleteProfileButton().IsEnabled(enabled);
        ExportProfileButton().IsEnabled(enabled);
        ExportBundleButton().IsEnabled(enabled);
        RestoreProfileButton().IsEnabled(enabled);
        if (!enabled)
        {
            ChangeProfileTargetButton().IsEnabled(false);
            MoveProfileToUnassignedButton().IsEnabled(false);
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
        m_current_page = page;
        LibraryPanel().Visibility(Visibility::Collapsed);
        ProfilesPanel().Visibility(Visibility::Collapsed);
        ModsPanel().Visibility(Visibility::Collapsed);
        ConfigurationPanel().Visibility(Visibility::Collapsed);
        ActivityPanel().Visibility(Visibility::Collapsed);
        SettingsPanel().Visibility(Visibility::Collapsed);

        if (page == L"library")
        {
            LibraryPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"LibraryHeading"));
            PageSummary().Text(Text(L"LibrarySummary"));
            RefreshLibrary();
        }
        else if (page == L"profiles")
        {
            ProfilesPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ProfilesHeading"));
            PageSummary().Text(Text(L"ProfilesSummary"));
            RefreshProfiles();
        }
        else if (page == L"mods")
        {
            ModsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ModsHeading"));
            PageSummary().Text(Text(L"ModsSummary"));
            RefreshProfiles(true, {}, true);
            RefreshCatalogs();
        }
        else if (page == L"configuration")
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
        else if (page == L"activity")
        {
            ActivityPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ActivityHeading"));
            PageSummary().Text(Text(L"ActivitySummary"));
            RefreshActivity();
            RefreshPackageRecovery();
        }
        else if (page == L"settings")
        {
            SettingsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"SettingsHeading"));
            PageSummary().Text(Text(L"SettingsSummary"));
            RefreshSettings();
        }
    }

    void MainWindow::NavigateToPage(hstring const& page)
    {
        NavigationViewItem target{ nullptr };
        auto const find_item = [&page, &target](auto const& items)
        {
            for (auto const& value : items)
            {
                auto const item = value.try_as<NavigationViewItem>();
                if (item && unbox_value<hstring>(item.Tag()) == page)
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
        NavigationViewItem target{ nullptr };
        auto const find_item = [&page, &target](auto const& items)
        {
            for (auto const& value : items)
            {
                auto const item = value.try_as<NavigationViewItem>();
                if (item && unbox_value<hstring>(item.Tag()) == page)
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
            RootNavigation().SelectedItem(target);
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
        if (!item)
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
        if (m_current_page == L"configuration" && page != m_current_page && m_configuration_dirty)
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
