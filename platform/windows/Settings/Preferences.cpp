#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::SetSettingsControls(JsonObject const& settings)
    {
        auto const appearance = settings.GetNamedString(L"appearance", L"system");
        auto const appearance_index = appearance == L"light" ? 1 : appearance == L"dark" ? 2 : 0;
        AppearanceCombo().SelectedIndex(appearance_index);
        auto const channel = settings.GetNamedString(L"update_channel", L"stable");
        UpdateChannelCombo().SelectedIndex(channel == L"nightly" ? 1 : 0);
        CheckForUpdatesToggle().IsOn(settings.GetNamedBoolean(L"check_for_updates_on_start", true));
        DownloadUpdatesAutomaticallyToggle().IsEnabled(CheckForUpdatesToggle().IsOn());
        m_download_updates_automatically = CheckForUpdatesToggle().IsOn() && settings.GetNamedBoolean(L"download_updates_automatically", false);
        DownloadUpdatesAutomaticallyToggle().IsOn(m_download_updates_automatically);
        auto const locale = settings.GetNamedString(L"locale", L"system");
        auto const rtl = locale == L"system" ? SystemLanguageIsRightToLeft() : IsRightToLeftLanguage(locale.c_str());
        RootNavigation().FlowDirection(rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight);
        MainRoot().FlowDirection(rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight);
        auto const theme = appearance == L"light" ? ElementTheme::Light : appearance == L"dark" ? ElementTheme::Dark : ElementTheme::Default;
        RootNavigation().RequestedTheme(theme);
        MainRoot().RequestedTheme(theme);
        SetNavigationShortcutControls(settings);
    }

    void MainWindow::SetNavigationShortcutControls(JsonObject const& settings)
    {
        m_updating_navigation_shortcuts = true;
        auto const shortcuts = settings.GetNamedObject(L"shortcuts", JsonObject());
        auto const controls = std::array{
            std::pair{ L"open-library", LibraryShortcutCombo() },
            std::pair{ L"open-profiles", ProfilesShortcutCombo() },
            std::pair{ L"open-mods", ModsShortcutCombo() },
            std::pair{ L"open-configuration", ConfigurationShortcutCombo() },
            std::pair{ L"open-activity", ActivityShortcutCombo() },
            std::pair{ L"open-settings", SettingsShortcutCombo() },
        };
        for (auto const& [action, combo] : controls)
        {
            std::uint32_t selected{};
            auto const value = shortcuts.GetNamedValue(action, nullptr);
            if (value && value.ValueType() == JsonValueType::Object)
            {
                auto const key = value.GetObject().GetNamedString(L"key", L"");
                if (key.size() == 1 && key[0] >= L'1' && key[0] <= L'9')
                {
                    selected = static_cast<std::uint32_t>(key[0] - L'0');
                }
            }
            combo.SelectedIndex(selected);
        }
        m_updating_navigation_shortcuts = false;
        ConfigureNavigationAccelerators(settings);
        UpdateNavigationShortcutConflict();
    }

    JsonObject MainWindow::NavigationShortcutsFromControls(JsonObject const& settings)
    {
        auto shortcuts = settings.GetNamedObject(L"shortcuts", JsonObject());
        auto const controls = std::array{
            std::pair{ L"open-library", LibraryShortcutCombo() },
            std::pair{ L"open-profiles", ProfilesShortcutCombo() },
            std::pair{ L"open-mods", ModsShortcutCombo() },
            std::pair{ L"open-configuration", ConfigurationShortcutCombo() },
            std::pair{ L"open-activity", ActivityShortcutCombo() },
            std::pair{ L"open-settings", SettingsShortcutCombo() },
        };
        for (auto const& [action, combo] : controls)
        {
            auto const selected = combo.SelectedIndex();
            if (selected == 0 || selected > 9)
            {
                shortcuts.Remove(action);
                continue;
            }
            auto const existing = shortcuts.GetNamedValue(action, nullptr);
            auto shortcut = existing && existing.ValueType() == JsonValueType::Object
                ? existing.GetObject()
                : JsonObject();
            if (!shortcut.HasKey(L"modifiers"))
            {
                JsonArray modifiers;
                modifiers.Append(JsonValue::CreateStringValue(L"control"));
                modifiers.Append(JsonValue::CreateStringValue(L"alt"));
                shortcut.Insert(L"modifiers", modifiers);
            }
            shortcut.Insert(L"key", JsonValue::CreateStringValue(to_hstring(selected)));
            shortcuts.Insert(action, shortcut);
        }
        return shortcuts;
    }

    void MainWindow::UpdateNavigationShortcutConflict()
    {
        if (!m_core)
        {
            NavigationShortcutStatusText().Text({});
            return;
        }
        try
        {
            auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
            auto shortcuts = NavigationShortcutsFromControls(settings);
            if (auto const conflict = FindNavigationShortcutConflict(shortcuts))
            {
                NavigationShortcutStatusText().Text(Text(L"ShortcutConflictStatus"));
            }
            else
            {
                NavigationShortcutStatusText().Text({});
            }
        }
        catch (hresult_error const& error)
        {
            NavigationShortcutStatusText().Text(Text(L"OperationFailedPrefix") + L" " + error.message());
        }
    }

    void MainWindow::ConfigureNavigationAccelerators(JsonObject const& settings)
    {
        auto const accelerators = RootNavigation().KeyboardAccelerators();
        accelerators.Clear();
        auto const shortcuts = settings.GetNamedObject(L"shortcuts", JsonObject());
        for (auto const& [action, page] : NavigationShortcutActions)
        {
            auto const value = shortcuts.GetNamedValue(action, nullptr);
            if (!value || value.ValueType() != JsonValueType::Object)
            {
                continue;
            }
            auto const shortcut = value.GetObject();
            auto const key = shortcut.GetNamedString(L"key", L"");
            if (key.size() != 1 || key[0] < L'1' || key[0] > L'9')
            {
                continue;
            }

            auto modifiers = Windows::System::VirtualKeyModifiers::None;
            bool has_modifier{};
            auto const modifier_value = shortcut.GetNamedValue(L"modifiers", nullptr);
            if (modifier_value && modifier_value.ValueType() == JsonValueType::Array)
            {
                auto const values = modifier_value.GetArray();
                for (std::uint32_t index = 0; index < values.Size(); ++index)
                {
                    if (values.GetAt(index).ValueType() != JsonValueType::String)
                    {
                        continue;
                    }
                    auto const name = values.GetStringAt(index);
                    if (name == L"control")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Control;
                        has_modifier = true;
                    }
                    else if (name == L"alt")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Menu;
                        has_modifier = true;
                    }
                    else if (name == L"shift")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Shift;
                        has_modifier = true;
                    }
                    else if (name == L"super")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Windows;
                        has_modifier = true;
                    }
                }
            }
            if (!has_modifier)
            {
                continue;
            }

            Microsoft::UI::Xaml::Input::KeyboardAccelerator accelerator;
            auto const digit = static_cast<int>(key[0] - L'0');
            accelerator.Key(static_cast<Windows::System::VirtualKey>(
                static_cast<int>(Windows::System::VirtualKey::Number0) + digit));
            accelerator.Modifiers(modifiers);
            auto const weak = get_weak();
            auto const target_page = hstring(page);
            accelerator.Invoked([weak, target_page](
                Microsoft::UI::Xaml::Input::KeyboardAccelerator const&,
                Microsoft::UI::Xaml::Input::KeyboardAcceleratorInvokedEventArgs const& args)
            {
                if (auto self = weak.get())
                {
                    self->RequestNavigationToPage(target_page);
                    args.Handled(true);
                }
            });
            accelerators.Append(accelerator);
        }
    }

    void MainWindow::NavigationShortcut_SelectionChanged(
        IInspectable const&,
        SelectionChangedEventArgs const&)
    {
        if (!m_updating_navigation_shortcuts)
        {
            UpdateNavigationShortcutConflict();
        }
    }

    void MainWindow::RefreshSettings()
    {
        if (!m_core)
        {
            return;
        }
        try
        {
            SetSettingsControls(m_core->Request(MakeCommand(L"get-settings")).GetObject());
            if (CheckForUpdatesToggle().IsOn())
            {
                if (!m_startup_update_check_started)
                {
                    m_startup_update_check_started = true;
                    BeginAppUpdateCheck(true);
                }
            }
            else
            {
                AppUpdateStatusText().Text(Text(L"AppUpdateNoStartupCheckStatus"));
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    bool MainWindow::SaveSettingsFromControls()
    {
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            return false;
        }
        try
        {
            auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
            auto const appearance_item = AppearanceCombo().SelectedItem().as<ComboBoxItem>();
            settings.SetNamedValue(L"appearance", JsonValue::CreateStringValue(unbox_value<hstring>(appearance_item.Tag())));
            auto const channel_item = UpdateChannelCombo().SelectedItem().as<ComboBoxItem>();
            settings.SetNamedValue(L"update_channel", JsonValue::CreateStringValue(unbox_value<hstring>(channel_item.Tag())));
            settings.SetNamedValue(L"check_for_updates_on_start", JsonValue::CreateBooleanValue(CheckForUpdatesToggle().IsOn()));
            settings.SetNamedValue(L"download_updates_automatically", JsonValue::CreateBooleanValue(DownloadUpdatesAutomaticallyToggle().IsOn()));
            auto const shortcuts = NavigationShortcutsFromControls(settings);
            if (FindNavigationShortcutConflict(shortcuts))
            {
                NavigationShortcutStatusText().Text(Text(L"ShortcutConflictStatus"));
                SetStatus(Text(L"ShortcutConflictStatus"));
                return false;
            }
            settings.SetNamedValue(L"shortcuts", shortcuts);
            auto command = MakeCommand(L"save-settings");
            command.Insert(L"settings", settings);
            m_core->Request(command);
            SetSettingsControls(settings);
            SetStatus(Text(L"SettingsSavedStatus"));
            return true;
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
            return false;
        }
    }
}
