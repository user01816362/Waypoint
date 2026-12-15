#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::SaveConfigFile_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_config_file_dirty || m_configuration_stale || m_config_files.empty())
        {
            UpdateConfigurationControls();
            co_return;
        }
        (void)co_await PersistConfigFileAsync();
    }

    winrt::fire_and_forget MainWindow::ResetConfigFile_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_configuration_stale || m_config_files.empty() || m_selected_config_file_index >= m_config_files.size()
            || !m_config_files[m_selected_config_file_index].has_override)
        {
            co_return;
        }
        ResetSelectedConfigFileAsync();
        co_return;
    }

    winrt::fire_and_forget MainWindow::SaveProfileConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_configuration_dirty || m_configuration_stale || !ValidateConfigurationEditor())
        {
            UpdateConfigurationControls();
            co_return;
        }
        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"ConfigurationSaveConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"ConfigurationSaveConfirmDescription") + L"\n\n" + FromUtf8(m_configuration_package_id)));
        confirm.PrimaryButtonText(Text(L"ConfigurationSaveAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) == ContentDialogResult::Primary)
        {
            co_await PersistProfileConfigurationAsync(false);
        }
    }

    winrt::fire_and_forget MainWindow::ClearProfileConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_configuration_has_override || m_configuration_stale || m_configuration_package_id.empty())
        {
            co_return;
        }
        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"ConfigurationClearConfirmTitle")));
        confirm.Content(winrt::box_value(Text(m_configuration_dirty
            ? L"ConfigurationClearConfirmWithDraftDescription" : L"ConfigurationClearConfirmDescription")
            + L"\n\n" + FromUtf8(m_configuration_package_id)));
        confirm.PrimaryButtonText(Text(L"ConfigurationClearAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) == ContentDialogResult::Primary)
        {
            co_await PersistProfileConfigurationAsync(true);
        }
    }

    winrt::fire_and_forget MainWindow::ReloadProfileConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!HasUnsavedConfigurationChanges() && !m_configuration_stale)
        {
            BeginProfileModsRefresh();
            co_return;
        }
        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"ConfigurationReloadConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"ConfigurationReloadConfirmDescription")));
        confirm.PrimaryButtonText(Text(L"ConfigurationReloadAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        m_configuration_dirty = false;
        m_config_file_dirty = false;
        m_configuration_stale = false;
        BeginProfileModsRefresh();
    }

    winrt::fire_and_forget MainWindow::ResolveUnsavedConfigurationSelectionAsync(std::string target_package_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_configuration_transition_running)
        {
            co_return;
        }
        m_configuration_transition_running = true;
        UpdateConfigurationControls();
        ContentDialog dialog;
        dialog.Title(winrt::box_value(Text(L"ConfigurationUnsavedTitle")));
        dialog.Content(winrt::box_value(Text(m_configuration_stale
            ? L"ConfigurationUnsavedStaleDescription" : L"ConfigurationUnsavedDescription")));
        if (!m_configuration_stale)
        {
            dialog.PrimaryButtonText(Text(L"ConfigurationSaveAction"));
        }
        dialog.SecondaryButtonText(Text(L"ConfigurationDiscardAction"));
        dialog.CloseButtonText(Text(L"ConfigurationKeepEditingAction"));
        dialog.DefaultButton(ContentDialogButton::Close);
        auto const result = co_await ShowDialogSafelyAsync(dialog);
        bool proceed{};
        if (result == ContentDialogResult::Primary)
        {
            proceed = m_config_file_dirty
                ? co_await PersistConfigFileAsync()
                : co_await PersistProfileConfigurationAsync(false);
        }
        else if (result == ContentDialogResult::Secondary)
        {
            m_configuration_dirty = false;
            m_config_file_dirty = false;
            m_configuration_stale = false;
            SelectConfigurationPackage(target_package_id);
            proceed = true;
        }
        m_configuration_transition_running = false;
        UpdateConfigurationControls();
        if (proceed && result == ContentDialogResult::Primary)
        {
            SelectConfigurationPackage(target_package_id);
        }
    }

    winrt::fire_and_forget MainWindow::ResolveUnsavedConfigurationNavigationAsync(hstring target_page)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_configuration_transition_running)
        {
            co_return;
        }
        m_configuration_transition_running = true;
        UpdateConfigurationControls();
        ContentDialog dialog;
        dialog.Title(winrt::box_value(Text(L"ConfigurationUnsavedTitle")));
        dialog.Content(winrt::box_value(Text(m_configuration_stale
            ? L"ConfigurationUnsavedStaleDescription" : L"ConfigurationUnsavedDescription")));
        if (!m_configuration_stale)
        {
            dialog.PrimaryButtonText(Text(L"ConfigurationSaveAction"));
        }
        dialog.SecondaryButtonText(Text(L"ConfigurationDiscardAction"));
        dialog.CloseButtonText(Text(L"ConfigurationKeepEditingAction"));
        dialog.DefaultButton(ContentDialogButton::Close);
        auto const result = co_await ShowDialogSafelyAsync(dialog);
        bool proceed{};
        if (result == ContentDialogResult::Primary)
        {
            proceed = m_config_file_dirty
                ? co_await PersistConfigFileAsync()
                : co_await PersistProfileConfigurationAsync(false);
        }
        else if (result == ContentDialogResult::Secondary)
        {
            m_configuration_dirty = false;
            m_config_file_dirty = false;
            m_config_files.clear();
            m_config_file_pending_edits.clear();
            m_configuration_stale = false;
            m_configuration_profile_id.clear();
            m_configuration_package_id.clear();
            m_configuration_baseline_json.clear();
            m_configuration_revision = 0;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            proceed = true;
        }
        m_configuration_transition_running = false;
        UpdateConfigurationControls();
        if (proceed)
        {
            if (target_page == L"__close__")
            {
                m_allow_app_close = true;
                Close();
            }
            else
            {
                NavigateToPage(target_page);
            }
        }
    }
}
