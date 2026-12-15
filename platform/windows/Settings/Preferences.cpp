#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ApplyAppearanceTheme(hstring const& appearance)
    {
        auto const theme = appearance == L"light" ? ElementTheme::Light
            : appearance == L"dark" ? ElementTheme::Dark
            : ElementTheme::Default;
        auto const titlebar_theme = appearance == L"light"
            ? Microsoft::UI::Windowing::TitleBarTheme::Light
            : appearance == L"dark"
                ? Microsoft::UI::Windowing::TitleBarTheme::Dark
                : Microsoft::UI::Windowing::TitleBarTheme::UseDefaultAppMode;
        if (ThemeRoot())
        {
            ThemeRoot().RequestedTheme(theme);
        }
        if (RootNavigation())
        {
            RootNavigation().RequestedTheme(theme);
        }
        if (MainRoot())
        {
            MainRoot().RequestedTheme(theme);
        }
        if (Microsoft::UI::Windowing::AppWindowTitleBar::IsCustomizationSupported())
        {
            if (auto const app_window = AppWindow())
            {
                if (auto const title_bar = app_window.TitleBar())
                {
                    title_bar.PreferredTheme(titlebar_theme);
                }
            }
        }
    }

    void MainWindow::UpdateSettingsSaveControls()
    {
        auto const enabled = m_core != nullptr && !m_settings_save_in_flight;
        if (SaveSettingsButton())
        {
            SaveSettingsButton().IsEnabled(enabled);
        }
        if (SaveShortcutsButton())
        {
            SaveShortcutsButton().IsEnabled(enabled);
        }
    }

    void MainWindow::AppearanceCombo_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_settings)
        {
            return;
        }
        auto const item = AppearanceCombo().SelectedItem().try_as<ComboBoxItem>();
        if (!item || !item.Tag())
        {
            return;
        }
        auto const appearance = unbox_value<hstring>(item.Tag());
        ApplyAppearanceTheme(appearance);
        if (!m_settings_json || !m_core)
        {
            return;
        }
        if (m_settings_save_in_flight)
        {
            m_pending_appearance_save = appearance;
            return;
        }
        m_pending_appearance_save.reset();
        PersistAppearanceAsync(appearance);
    }

    winrt::fire_and_forget MainWindow::PersistAppearanceAsync(hstring appearance)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_settings_save_in_flight)
        {
            co_return;
        }
        m_settings_save_in_flight = true;
        UpdateSettingsSaveControls();

        winrt::apartment_context ui_thread;
        hstring next_appearance = std::move(appearance);
        for (;;)
        {
            JsonObject updated_settings{ nullptr };
            hstring error_message;
            co_await winrt::resume_background();
            try
            {
                auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
                settings.SetNamedValue(L"appearance", JsonValue::CreateStringValue(next_appearance));
                auto command = MakeCommand(L"save-settings");
                command.Insert(L"settings", settings);
                (void)m_core->Request(command);
                updated_settings = settings;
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
            if (updated_settings)
            {
                m_settings_json = updated_settings;
            }
            if (m_pending_appearance_save)
            {
                next_appearance = std::move(*m_pending_appearance_save);
                m_pending_appearance_save.reset();
                continue;
            }
            if (!error_message.empty())
            {
                SetStatus(Text(L"OperationFailedPrefix") + L" " + error_message);
            }
            break;
        }

        m_settings_save_in_flight = false;
        UpdateSettingsSaveControls();
    }

    void MainWindow::SetSettingsControls(JsonObject const& settings)
    {
        BoolGuard guard{ m_updating_settings };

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
        auto const direction = rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight;
        if (ThemeRoot())
        {
            ThemeRoot().FlowDirection(direction);
        }
        RootNavigation().FlowDirection(direction);
        MainRoot().FlowDirection(direction);
        ApplyAppearanceTheme(appearance);
        SetNavigationShortcutControls(settings);
    }

    void MainWindow::SetNavigationShortcutControls(JsonObject const& settings)
    {
        {
            BoolGuard guard{ m_updating_navigation_shortcuts };
            auto const shortcuts = TryGetObject(settings, L"shortcuts");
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
                auto const value = shortcuts ? shortcuts.GetNamedValue(action, nullptr) : nullptr;
                if (value && value.ValueType() == JsonValueType::Object)
                {
                    auto const key = value.GetObject().GetNamedString(L"key", L"");
                    if (key.size() == 1 && key[0] >= L'1' && key[0] <= L'9')
                    {
                        selected = static_cast<std::uint32_t>(key[0] - L'0');
                    }
                }
                combo.SelectedIndex(static_cast<std::int32_t>(selected));
            }
        }
        ConfigureNavigationAccelerators(settings);
        UpdateNavigationShortcutConflict();
    }

    JsonObject MainWindow::NavigationShortcutsFromControls(JsonObject const& settings)
    {
        auto shortcuts = settings ? CloneOrEmptyObject(settings, L"shortcuts") : JsonObject{};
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
            if (selected <= 0 || selected > 9)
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
        if (!NavigationShortcutStatusText())
        {
            return;
        }
        auto const shortcuts = NavigationShortcutsFromControls(m_settings_json);
        if (FindNavigationShortcutConflict(shortcuts))
        {
            NavigationShortcutStatusText().Text(Text(L"ShortcutConflictStatus"));
        }
        else
        {
            NavigationShortcutStatusText().Text({});
        }
    }

    void MainWindow::ConfigureNavigationAccelerators(JsonObject const& settings)
    {
        auto const accelerators = RootNavigation().KeyboardAccelerators();
        accelerators.Clear();
        auto const shortcuts = TryGetObject(settings, L"shortcuts");
        if (!shortcuts)
        {
            return;
        }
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
        auto const generation = ++m_settings_generation;
        RefreshSettingsAsync(generation);
    }

    winrt::fire_and_forget MainWindow::RefreshSettingsAsync(std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        winrt::apartment_context ui_thread;
        JsonObject loaded_settings{ nullptr };
        hstring error_message;
        co_await winrt::resume_background();
        try
        {
            loaded_settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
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
        if (generation != m_settings_generation)
        {
            co_return;
        }
        if (!error_message.empty() || !loaded_settings)
        {
            if (!error_message.empty())
            {
                SetStatus(Text(L"OperationFailedPrefix") + L" " + error_message);
            }
            co_return;
        }

        m_settings_json = loaded_settings;
        SetSettingsControls(loaded_settings);
        UpdateSettingsSaveControls();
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

    winrt::Windows::Foundation::IAsyncOperation<bool> MainWindow::SaveSettingsFromControlsAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return false;
        }
        if (m_settings_save_in_flight)
        {
            co_return false;
        }

        hstring appearance = L"system";
        if (auto const appearance_item = AppearanceCombo().SelectedItem().try_as<ComboBoxItem>();
            appearance_item && appearance_item.Tag())
        {
            appearance = unbox_value<hstring>(appearance_item.Tag());
        }
        hstring channel = L"stable";
        if (auto const channel_item = UpdateChannelCombo().SelectedItem().try_as<ComboBoxItem>();
            channel_item && channel_item.Tag())
        {
            channel = unbox_value<hstring>(channel_item.Tag());
        }
        auto const check_on_start = CheckForUpdatesToggle().IsOn();
        auto const auto_download = check_on_start && DownloadUpdatesAutomaticallyToggle().IsOn();
        auto const shortcuts = NavigationShortcutsFromControls(m_settings_json);
        if (FindNavigationShortcutConflict(shortcuts))
        {
            NavigationShortcutStatusText().Text(Text(L"ShortcutConflictStatus"));
            SetStatus(Text(L"ShortcutConflictStatus"));
            co_return false;
        }

        m_settings_save_in_flight = true;
        m_pending_appearance_save.reset();
        UpdateSettingsSaveControls();

        winrt::apartment_context ui_thread;
        JsonObject saved_settings{ nullptr };
        hstring error_message;
        co_await winrt::resume_background();
        try
        {
            auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
            settings.SetNamedValue(L"appearance", JsonValue::CreateStringValue(appearance));
            settings.SetNamedValue(L"update_channel", JsonValue::CreateStringValue(channel));
            settings.SetNamedValue(L"check_for_updates_on_start", JsonValue::CreateBooleanValue(check_on_start));
            settings.SetNamedValue(L"download_updates_automatically", JsonValue::CreateBooleanValue(auto_download));
            settings.SetNamedValue(L"shortcuts", shortcuts);
            auto command = MakeCommand(L"save-settings");
            command.Insert(L"settings", settings);
            (void)m_core->Request(command);
            saved_settings = settings;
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
        bool const primary_succeeded = error_message.empty() && static_cast<bool>(saved_settings);
        if (primary_succeeded)
        {
            m_settings_json = saved_settings;
        }

        hstring pending_appearance_error;
        while (m_pending_appearance_save)
        {
            auto next_appearance = std::move(*m_pending_appearance_save);
            m_pending_appearance_save.reset();
            JsonObject updated_settings{ nullptr };
            pending_appearance_error = {};
            co_await winrt::resume_background();
            try
            {
                auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
                settings.SetNamedValue(L"appearance", JsonValue::CreateStringValue(next_appearance));
                auto command = MakeCommand(L"save-settings");
                command.Insert(L"settings", settings);
                (void)m_core->Request(command);
                updated_settings = settings;
            }
            catch (hresult_error const& error)
            {
                pending_appearance_error = error.message();
            }
            catch (std::exception const& error)
            {
                pending_appearance_error = to_hstring(error.what());
            }

            co_await ui_thread;
            if (updated_settings)
            {
                m_settings_json = updated_settings;
                saved_settings = updated_settings;
            }
        }

        m_settings_save_in_flight = false;
        UpdateSettingsSaveControls();

        if (!primary_succeeded)
        {
            if (!error_message.empty())
            {
                SetStatus(Text(L"OperationFailedPrefix") + L" " + error_message);
            }
            co_return false;
        }
        SetSettingsControls(saved_settings);
        if (!pending_appearance_error.empty())
        {
            SetStatus(Text(L"OperationFailedPrefix") + L" " + pending_appearance_error);
        }
        else
        {
            SetStatus(Text(L"SettingsSavedStatus"));
        }
        co_return true;
    }
}
