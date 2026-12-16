#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    bool MainWindow::HasUnsavedConfigurationChanges() const noexcept
    {
        return m_configuration_dirty || m_config_file_dirty;
    }

    void MainWindow::OpenConfigurationForPackage(std::string package_id)
    {
        if (package_id.empty())
        {
            return;
        }
        m_pending_config_package_id = std::move(package_id);
        RequestNavigationToPage(L"configuration");
    }

    void MainWindow::RebuildConfigurationList()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const target_package = !m_pending_config_package_id.empty()
            ? m_pending_config_package_id
            : m_configuration_package_id;
        m_pending_config_package_id.clear();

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
                if (!target_package.empty() && mod.package_id == target_package)
                {
                    selected_index = static_cast<int>(index);
                }
            }
            if (selected_index < 0 && !HasUnsavedConfigurationChanges() && !m_configuration_stale && !m_profile_mods.empty())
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
            if (!HasUnsavedConfigurationChanges() && !m_configuration_stale)
            {
                ++m_config_files_generation;
                m_config_files.clear();
                m_config_folders.clear();
                m_config_file_pending_edits.clear();
                m_config_file_dirty = false;
                m_config_file_raw_mode = false;
                m_config_force_json_mode = false;
                m_config_files_loading = false;
                m_configuration_package_id.clear();
                m_configuration_profile_id.clear();
                m_configuration_baseline_json.clear();
                m_configuration_revision = 0;
                m_configuration_has_override = false;
                m_configuration_size_valid = true;
                m_updating_configuration_editor = true;
                ConfigurationJsonEditor().Text(hstring{});
                m_updating_configuration_editor = false;
                ConfigurationCfgSection().Visibility(Visibility::Collapsed);
                ConfigurationJsonSection().Visibility(Visibility::Visible);
                ConfigurationSelectionStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
            }
            UpdateConfigurationControls();
            return;
        }

        if (HasUnsavedConfigurationChanges() || m_configuration_stale)
        {
            if (m_configuration_profile_id != profile->id
                || (HasUnsavedConfigurationChanges() && m_configuration_revision != m_profile_mods_revision))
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
            ++m_config_files_generation;
            m_config_files.clear();
            m_config_folders.clear();
            m_config_file_pending_edits.clear();
            m_config_file_dirty = false;
            m_config_file_raw_mode = false;
            m_config_force_json_mode = false;
            m_config_files_loading = false;
            m_configuration_package_id.clear();
            m_configuration_profile_id = profile->id;
            m_configuration_baseline_json.clear();
            m_configuration_revision = m_profile_mods_revision;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            ConfigurationCfgSection().Visibility(Visibility::Collapsed);
            ConfigurationJsonSection().Visibility(Visibility::Visible);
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
        m_config_file_dirty = false;
        m_config_file_raw_mode = false;
        m_config_force_json_mode = false;
        m_config_files.clear();
        m_config_folders.clear();
        m_config_file_pending_edits.clear();
        m_selected_config_file_index = 0;
        m_configuration_stale = false;
        m_updating_configuration_editor = true;
        ConfigurationJsonEditor().Text(FromUtf8(mod.config_json));
        m_updating_configuration_editor = false;
        ConfigurationCfgSection().Visibility(Visibility::Collapsed);
        ConfigurationJsonSection().Visibility(Visibility::Visible);
        ConfigurationSelectionStatusText().Text(Text(L"ConfigurationSelectedPackagePrefix") + L" "
            + FromUtf8(mod.package_id) + L" · "
            + Text(mod.has_config_override ? L"ConfigurationOverrideSavedLabel" : L"ConfigurationDefaultLabel"));
        ConfigurationEditorStatusText().Text(Text(mod.has_config_override
            ? L"ConfigurationOverrideStatus" : L"ConfigurationDefaultStatus"));

        if (m_core)
        {
            m_config_files_loading = true;
            auto const generation = ++m_config_files_generation;
            UpdateConfigurationControls();
            LoadProfileConfigFilesAsync(profile->id, mod.package_id, generation);
        }
        else
        {
            UpdateConfigurationControls();
        }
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
            m_config_file_dirty = false;
            m_config_force_json_mode = false;
            m_config_files.clear();
            m_config_folders.clear();
            m_configuration_stale = false;
            m_updating_configuration_list = true;
            ConfigurationModsList().SelectedIndex(-1);
            m_updating_configuration_list = false;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            ConfigurationCfgSection().Visibility(Visibility::Collapsed);
            ConfigurationJsonSection().Visibility(Visibility::Visible);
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

    winrt::fire_and_forget MainWindow::SwitchToJsonConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_config_files.empty() || m_configuration_operation_running || m_configuration_transition_running)
        {
            co_return;
        }
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        if (m_config_file_dirty)
        {
            if (!co_await ConfirmDiscardUnsavedConfigurationAsync())
            {
                co_return;
            }
            if (m_configuration_profile_id != profile_id
                || m_configuration_package_id != package_id
                || m_config_files.empty())
            {
                co_return;
            }
        }
        m_config_force_json_mode = true;
        ConfigurationCfgSection().Visibility(Visibility::Collapsed);
        ConfigurationJsonSection().Visibility(Visibility::Visible);
        ConfigurationEditorStatusText().Text(Text(m_configuration_has_override
            ? L"ConfigurationOverrideStatus" : L"ConfigurationDefaultStatus"));
        UpdateConfigurationControls();
    }

    winrt::fire_and_forget MainWindow::SwitchToCfgConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_config_files.empty() || m_configuration_operation_running || m_configuration_transition_running)
        {
            co_return;
        }
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        if (m_configuration_dirty)
        {
            if (!co_await ConfirmDiscardUnsavedConfigurationAsync())
            {
                co_return;
            }
            if (m_configuration_profile_id != profile_id
                || m_configuration_package_id != package_id
                || m_config_files.empty())
            {
                co_return;
            }
        }
        m_config_force_json_mode = false;
        RebuildConfigFileEditor();
    }

    void MainWindow::RevertConfigChanges_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (m_config_file_dirty && !m_config_files.empty() && m_selected_config_file_index < m_config_files.size())
        {
            m_config_file_pending_edits.clear();
            m_config_file_dirty = false;
            RenderSelectedConfigFile();
            ConfigurationEditorStatusText().Text(Text(L"ConfigRevertedStatus"));
            UpdateConfigurationControls();
            return;
        }
        if (m_configuration_dirty)
        {
            {
                BoolGuard guard{ m_updating_configuration_editor };
                ConfigurationJsonEditor().Text(FromUtf8(m_configuration_baseline_json));
            }
            m_configuration_dirty = false;
            m_configuration_size_valid = m_configuration_baseline_json.size() <= MaxProfileConfigBytes;
            ConfigurationEditorStatusText().Text(Text(L"ConfigRevertedStatus"));
            UpdateConfigurationControls();
        }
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
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_configuration_operation_running || m_configuration_transition_running
            || m_config_files_loading;
        auto const stale = m_configuration_stale || (has_selection && m_configuration_revision != m_profile_mods_revision);
        auto const active_game = ActiveGameInstallation();

        if (OpenConfigFolderButton())
        {
            OpenConfigFolderButton().IsEnabled(active_game.has_value() && !busy);
        }

        ConfigurationModsList().IsEnabled(profile_loaded && !busy);
        ConfigurationJsonEditor().IsEnabled(has_selection && !m_configuration_operation_running
            && !m_profile_mod_operation_running && !IsModToggleBusy());
        EditConfigFields().IsEnabled(has_selection && !stale && !busy);
        SaveProfileConfigButton().IsEnabled(has_selection && m_configuration_dirty && m_configuration_size_valid && !stale && !busy);
        if (RevertProfileConfigButton()) RevertProfileConfigButton().IsEnabled(has_selection && m_configuration_dirty && !busy);
        ClearProfileConfigButton().IsEnabled(has_selection && m_configuration_has_override && !stale && !busy);
        ReloadProfileConfigButton().IsEnabled(profile.has_value()
            && (has_selection || HasUnsavedConfigurationChanges() || m_configuration_stale) && !busy);

        bool const has_cfg_file = !m_config_files.empty() && m_selected_config_file_index < m_config_files.size();
        bool const cfg_has_override = has_cfg_file && m_config_files[m_selected_config_file_index].has_override;
        bool const can_sync = has_selection && has_cfg_file && CanSyncSelectedConfigFileToInstallation();
        if (ConfigFileSelectorCombo()) ConfigFileSelectorCombo().IsEnabled(has_cfg_file && !busy);
        if (ConfigRawTextToggle()) ConfigRawTextToggle().IsEnabled(has_cfg_file && !busy);
        if (SwitchToJsonConfigButton()) SwitchToJsonConfigButton().IsEnabled(has_selection && has_cfg_file && !busy);
        if (SwitchToCfgConfigButton())
        {
            SwitchToCfgConfigButton().Visibility((has_cfg_file && m_config_force_json_mode) ? Visibility::Visible : Visibility::Collapsed);
            SwitchToCfgConfigButton().IsEnabled(has_selection && has_cfg_file && !busy);
        }
        if (ConfigSyncToInstallationCheckBox())
        {
            ConfigSyncToInstallationCheckBox().IsEnabled(can_sync && !busy);
            if (!can_sync)
            {
                ConfigSyncToInstallationCheckBox().IsChecked(false);
            }
        }
        if (SaveConfigFileButton()) SaveConfigFileButton().IsEnabled(has_selection && has_cfg_file && m_config_file_dirty && !stale && !busy);
        if (RevertConfigFileButton()) RevertConfigFileButton().IsEnabled(has_selection && has_cfg_file && m_config_file_dirty && !busy);
        if (ResetConfigFileButton()) ResetConfigFileButton().IsEnabled(has_selection && cfg_has_override && !stale && !busy);
        if (ReloadConfigFileButton()) ReloadConfigFileButton().IsEnabled(profile.has_value() && has_selection && !busy);

        UpdateConfigFileBadges();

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
        if (HasUnsavedConfigurationChanges() && target != m_configuration_package_id)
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
}
