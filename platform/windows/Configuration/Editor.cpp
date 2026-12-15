#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RebuildConfigurationList()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        m_updating_configuration_list = true;
        ConfigurationModsList().Items().Clear();
        int selected_index = -1;
        if (profile_loaded)
        {
            for (std::size_t index = 0; index < m_profile_mods.size(); ++index)
            {
                auto const& mod = m_profile_mods[index];
                auto display = FromUtf8(mod.package_id) + L" · " + FromUtf8(mod.version) + L" · "
                    + Text(mod.has_config_override ? L"ConfigurationOverrideSavedLabel" : L"ConfigurationDefaultLabel");
                ConfigurationModsList().Items().Append(box_value(display));
                if (!m_configuration_package_id.empty() && mod.package_id == m_configuration_package_id)
                {
                    selected_index = static_cast<int>(index);
                }
            }
            if (selected_index < 0 && !m_configuration_dirty && !m_configuration_stale && !m_profile_mods.empty())
            {
                selected_index = 0;
            }
        }
        if (selected_index >= 0)
        {
            ConfigurationModsList().SelectedIndex(selected_index);
        }
        else
        {
            ConfigurationModsList().SelectedIndex(-1);
        }
        m_updating_configuration_list = false;

        if (!profile_loaded)
        {
            if (!m_configuration_dirty && !m_configuration_stale)
            {
                m_configuration_package_id.clear();
                m_configuration_profile_id.clear();
                m_configuration_baseline_json.clear();
                m_configuration_revision = 0;
                m_configuration_has_override = false;
                m_configuration_size_valid = true;
                m_updating_configuration_editor = true;
                ConfigurationJsonEditor().Text(hstring{});
                m_updating_configuration_editor = false;
                ConfigurationSelectionStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
            }
            UpdateConfigurationControls();
            return;
        }

        if (m_configuration_dirty || m_configuration_stale)
        {
            if (m_configuration_profile_id != profile->id
                || (m_configuration_dirty && m_configuration_revision != m_profile_mods_revision))
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
            }
        }
        else if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < m_profile_mods.size())
        {
            LoadProfileConfiguration(m_profile_mods[static_cast<std::size_t>(selected_index)]);
        }
        else
        {
            m_configuration_package_id.clear();
            m_configuration_profile_id = profile->id;
            m_configuration_baseline_json.clear();
            m_configuration_revision = m_profile_mods_revision;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            ConfigurationSelectionStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
        }
        UpdateConfigurationControls();
    }

    void MainWindow::LoadProfileConfiguration(ProfileModRow const& mod)
    {
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id)
        {
            return;
        }
        m_configuration_package_id = mod.package_id;
        m_configuration_profile_id = profile->id;
        m_configuration_revision = m_profile_mods_revision;
        m_configuration_baseline_json = mod.config_json;
        m_configuration_has_override = mod.has_config_override;
        m_configuration_size_valid = mod.config_json.size() <= MaxProfileConfigBytes;
        m_configuration_dirty = false;
        m_configuration_stale = false;
        m_updating_configuration_editor = true;
        ConfigurationJsonEditor().Text(FromUtf8(mod.config_json));
        m_updating_configuration_editor = false;
        ConfigurationSelectionStatusText().Text(Text(L"ConfigurationSelectedPackagePrefix") + L" "
            + FromUtf8(mod.package_id) + L" · "
            + Text(mod.has_config_override ? L"ConfigurationOverrideSavedLabel" : L"ConfigurationDefaultLabel"));
        ConfigurationEditorStatusText().Text(Text(mod.has_config_override
            ? L"ConfigurationOverrideStatus" : L"ConfigurationDefaultStatus"));
        UpdateConfigurationControls();
    }

    void MainWindow::SelectConfigurationPackage(std::string const& package_id)
    {
        auto const found = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&package_id](auto const& mod)
        {
            return mod.package_id == package_id;
        });
        if (found == m_profile_mods.end())
        {
            m_configuration_package_id.clear();
            m_configuration_profile_id.clear();
            m_configuration_baseline_json.clear();
            m_configuration_revision = 0;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_configuration_dirty = false;
            m_configuration_stale = false;
            m_updating_configuration_list = true;
            ConfigurationModsList().SelectedIndex(-1);
            m_updating_configuration_list = false;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            ConfigurationSelectionStatusText().Text(Text(L"ConfigurationPackageNotInProfileStatus"));
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationPackageNotInProfileStatus"));
            UpdateConfigurationControls();
            return;
        }
        auto const index = static_cast<int>(std::distance(m_profile_mods.begin(), found));
        m_updating_configuration_list = true;
        ConfigurationModsList().SelectedIndex(index);
        m_updating_configuration_list = false;
        LoadProfileConfiguration(*found);
    }

    winrt::fire_and_forget MainWindow::EditConfigFields_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || !EditConfigFields().IsEnabled() || !ValidateConfigurationEditor()) co_return;
        auto const draft = ConfigurationJsonEditor().Text();
        auto const package = m_configuration_package_id;
        auto const profile = m_configuration_profile_id;
        try
        {
            auto command = MakeCommand(L"config-fields");
            command.Insert(L"config_json", JsonValue::CreateStringValue(draft));
            auto const fields_response = (co_await CoreRequestAsync(command)).GetObject();
            auto const fields = fields_response.GetNamedArray(L"fields");
            if (draft != ConfigurationJsonEditor().Text() || package != m_configuration_package_id
                || profile != m_configuration_profile_id || !EditConfigFields().IsEnabled()) co_return;
            StackPanel rows;
            rows.Spacing(8);
            for (std::uint32_t i = 0; i < fields.Size(); ++i)
            {
                auto const field = fields.GetObjectAt(i);
                auto const name = field.GetNamedString(L"name");
                auto const value = field.GetNamedString(L"value");
                if (field.GetNamedString(L"kind") == L"boolean")
                {
                    ToggleSwitch toggle;
                    toggle.Header(box_value(name));
                    toggle.IsOn(value == L"true");
                    rows.Children().Append(toggle);
                }
                else
                {
                    TextBox input;
                    input.Header(box_value(name));
                    input.Text(value);
                    rows.Children().Append(input);
                }
            }
            ScrollViewer scroll;
            scroll.Content(rows);
            scroll.MaxHeight(420);
            ContentDialog dialog;
            dialog.Title(EditConfigFields().Content());
            dialog.Content(scroll);
            dialog.PrimaryButtonText(Text(L"ConfigApplyFields"));
            dialog.CloseButtonText(Text(L"CancelButton"));
            while ((co_await ShowDialogSafelyAsync(dialog)) == ContentDialogResult::Primary)
            {
                if (draft != ConfigurationJsonEditor().Text() || package != m_configuration_package_id
                    || profile != m_configuration_profile_id || !EditConfigFields().IsEnabled()) co_return;
                JsonArray values;
                for (auto const& row : rows.Children())
                {
                    if (auto toggle = row.try_as<ToggleSwitch>())
                        values.Append(JsonValue::CreateStringValue(toggle.IsOn() ? L"true" : L"false"));
                    else
                        values.Append(JsonValue::CreateStringValue(row.as<TextBox>().Text()));
                }
                command.Insert(L"values", values);
                try
                {
                    auto const result = (co_await CoreRequestAsync(command)).GetObject();
                    if (draft != ConfigurationJsonEditor().Text() || package != m_configuration_package_id
                        || profile != m_configuration_profile_id || !EditConfigFields().IsEnabled()) co_return;
                    ConfigurationJsonEditor().Text(result.GetNamedString(L"config_json"));
                    co_return;
                }
                catch (...)
                {
                    dialog.Title(winrt::box_value(Text(L"ConfigFieldsError")));
                }
            }
        }
        catch (...)
        {
            ConfigurationEditorStatusText().Text(Text(L"ConfigFieldsError"));
        }
    }

    bool MainWindow::ValidateConfigurationEditor()
    {
        if (m_configuration_package_id.empty())
        {
            return false;
        }
        try
        {
            auto const text = ConfigurationJsonEditor().Text();
            auto const json = Utf8(text);
            if (json.size() > MaxProfileConfigBytes)
            {
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationTooLargeStatus"));
                return false;
            }
            JsonValue parsed{ nullptr };
            if (!JsonValue::TryParse(text, parsed))
            {
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidJsonStatus"));
                return false;
            }
            return true;
        }
        catch (hresult_error const& error)
        {
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidJsonStatus") + L" " + error.message());
            return false;
        }
    }

    void MainWindow::UpdateConfigurationControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const index = ConfigurationModsList().SelectedIndex();
        auto const has_selection = profile_loaded && index >= 0
            && static_cast<std::size_t>(index) < m_profile_mods.size()
            && m_profile_mods[static_cast<std::size_t>(index)].package_id == m_configuration_package_id
            && m_configuration_profile_id == profile->id;
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
            || m_configuration_operation_running || m_configuration_transition_running;
        auto const stale = m_configuration_stale || (has_selection && m_configuration_revision != m_profile_mods_revision);
        ConfigurationModsList().IsEnabled(profile_loaded && !busy);
        ConfigurationJsonEditor().IsEnabled(has_selection && !m_configuration_operation_running
            && !m_profile_mod_operation_running && !m_profile_mod_toggle_running);
        EditConfigFields().IsEnabled(has_selection && !stale && !busy);
        SaveProfileConfigButton().IsEnabled(has_selection && m_configuration_dirty && m_configuration_size_valid && !stale && !busy);
        ClearProfileConfigButton().IsEnabled(has_selection && m_configuration_has_override && !stale && !busy);
        ReloadProfileConfigButton().IsEnabled(profile.has_value()
            && (has_selection || m_configuration_dirty || m_configuration_stale) && !busy);
        ConfigurationProgressRing().IsActive(busy);
        ConfigurationProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
    }

    void MainWindow::ConfigurationModsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_configuration_list || m_configuration_transition_running)
        {
            return;
        }
        auto const index = ConfigurationModsList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profile_mods.size())
        {
            UpdateConfigurationControls();
            return;
        }
        auto const target = m_profile_mods[static_cast<std::size_t>(index)].package_id;
        if (m_configuration_dirty && target != m_configuration_package_id)
        {
            auto const old = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [this](auto const& mod)
            {
                return mod.package_id == m_configuration_package_id;
            });
            m_updating_configuration_list = true;
            ConfigurationModsList().SelectedIndex(old == m_profile_mods.end()
                ? -1 : static_cast<int>(std::distance(m_profile_mods.begin(), old)));
            m_updating_configuration_list = false;
            ResolveUnsavedConfigurationSelectionAsync(target);
            return;
        }
        LoadProfileConfiguration(m_profile_mods[static_cast<std::size_t>(index)]);
    }

    void MainWindow::ConfigurationJsonEditor_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (m_updating_configuration_editor || m_configuration_package_id.empty())
        {
            return;
        }
        try
        {
            auto const current_json = Utf8(ConfigurationJsonEditor().Text());
            m_configuration_dirty = current_json != m_configuration_baseline_json;
            m_configuration_size_valid = current_json.size() <= MaxProfileConfigBytes;
        }
        catch (hresult_error const&)
        {
            m_configuration_dirty = true;
            m_configuration_size_valid = false;
        }
        if (m_configuration_stale)
        {
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
        }
        else if (m_configuration_dirty)
        {
            ConfigurationEditorStatusText().Text(Text(m_configuration_size_valid
                ? L"ConfigurationUnsavedStatus" : L"ConfigurationTooLargeStatus"));
        }
        else
        {
            ConfigurationEditorStatusText().Text(Text(m_configuration_has_override
                ? L"ConfigurationOverrideStatus" : L"ConfigurationDefaultStatus"));
        }
        UpdateConfigurationControls();
    }

    winrt::Windows::Foundation::IAsyncOperation<bool> MainWindow::PersistProfileConfigurationAsync(bool clear_override)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_configuration_package_id.empty() || m_configuration_profile_id.empty())
        {
            co_return false;
        }
        auto const active_profile = ActiveProfile();
        if (!active_profile || active_profile->id != m_configuration_profile_id
            || m_configuration_revision != m_profile_mods_revision)
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
            UpdateConfigurationControls();
            co_return false;
        }
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        auto const expected_revision = m_configuration_revision;
        auto config_json = std::string{};
        if (!clear_override)
        {
            if (!ValidateConfigurationEditor())
            {
                UpdateConfigurationControls();
                co_return false;
            }
            config_json = Utf8(ConfigurationJsonEditor().Text());
        }

        auto command = MakeCommand(clear_override ? L"clear-profile-mod-config" : L"set-profile-mod-config");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        if (!clear_override)
        {
            command.Insert(L"config_json", JsonValue::CreateStringValue(FromUtf8(config_json)));
        }

        m_configuration_operation_running = true;
        SetProfileModOperationBusy(true);
        ConfigurationEditorStatusText().Text(Text(L"ConfigurationSavingStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        bool valid_result{};
        std::uint64_t new_revision{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (clear_override) config_json = Utf8(result.GetNamedString(L"config_json"));
            auto const returned_profile = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const returned_package = Utf8(result.GetNamedString(L"package_id", L""));
            auto const raw_revision = result.GetNamedNumber(L"revision", -1.0);
            auto const has_override = result.GetNamedValue(L"has_config_override", nullptr);
            auto const next_revision = expected_revision == std::numeric_limits<std::uint64_t>::max()
                ? expected_revision : expected_revision + 1;
            valid_result = returned_profile == profile_id && returned_package == package_id
                && has_override && has_override.ValueType() == JsonValueType::Boolean
                && has_override.GetBoolean() == !clear_override
                && std::isfinite(raw_revision) && raw_revision >= 0.0
                && std::floor(raw_revision) == raw_revision
                && raw_revision < static_cast<double>(std::numeric_limits<std::int64_t>::max())
                && (raw_revision == static_cast<double>(expected_revision)
                    || (expected_revision != std::numeric_limits<std::uint64_t>::max()
                        && raw_revision == static_cast<double>(next_revision)));
            if (valid_result)
            {
                new_revision = static_cast<std::uint64_t>(raw_revision);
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
        m_configuration_operation_running = false;
        SetProfileModOperationBusy(false);
        if (!error_message.empty())
        {
            std::wstring lower(error_message.c_str());
            std::transform(lower.begin(), lower.end(), lower.begin(), [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
            auto const stale = error_message == Text(L"ManagerError_review_changed")
                || lower.find(L"revision") != std::wstring::npos
                || lower.find(L"stale") != std::wstring::npos;
            m_configuration_stale = stale;
            ConfigurationEditorStatusText().Text((stale ? Text(L"ConfigurationStaleDraftStatus") : Text(L"ConfigurationSaveFailedStatus"))
                + L" " + error_message);
            if (stale)
            {
                m_profile_mod_refresh_notice = Text(L"ConfigurationStaleDraftStatus");
                RefreshProfiles();
                BeginProfileModsRefresh();
            }
            UpdateConfigurationControls();
            co_return false;
        }
        if (!valid_result)
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidResponseStatus"));
            m_profile_mod_refresh_notice = Text(L"ConfigurationInvalidResponseStatus");
            BeginProfileModsRefresh();
            UpdateConfigurationControls();
            co_return false;
        }

        m_profile_mods_revision = new_revision;
        m_configuration_revision = new_revision;
        m_configuration_has_override = !clear_override;
        m_configuration_baseline_json = config_json;
        m_configuration_size_valid = true;
        m_configuration_stale = false;
        m_configuration_dirty = false;
        for (std::size_t profile_index = 0; profile_index < m_profiles.size(); ++profile_index)
        {
            if (m_profiles[profile_index].id == profile_id)
            {
                m_profiles[profile_index].revision = new_revision;
                UpdateProfileListItemDetails(profile_index);
                break;
            }
        }
        auto const mod = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&package_id](auto const& row)
        {
            return row.package_id == package_id;
        });
        if (mod != m_profile_mods.end())
        {
            mod->has_config_override = !clear_override;
            mod->config_json = m_configuration_baseline_json;
        }
        if (clear_override)
        {
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(FromUtf8(m_configuration_baseline_json));
            m_updating_configuration_editor = false;
        }
        m_updating_configuration_list = true;
        auto const selected_index = ConfigurationModsList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < ConfigurationModsList().Items().Size())
        {
            auto display = FromUtf8(package_id) + L" · " + FromUtf8(mod == m_profile_mods.end() ? std::string{} : mod->version)
                + L" · " + Text(clear_override ? L"ConfigurationDefaultLabel" : L"ConfigurationOverrideSavedLabel");
            ConfigurationModsList().Items().SetAt(static_cast<std::uint32_t>(selected_index), box_value(display));
        }
        m_updating_configuration_list = false;
        ConfigurationSelectionStatusText().Text(Text(L"ConfigurationSelectedPackagePrefix") + L" " + FromUtf8(package_id)
            + L" · " + Text(clear_override ? L"ConfigurationDefaultLabel" : L"ConfigurationOverrideSavedLabel"));
        ConfigurationEditorStatusText().Text(Text(clear_override ? L"ConfigurationClearedStatus" : L"ConfigurationSavedStatus"));
        UpdateConfigurationControls();
        co_return true;
    }
}
