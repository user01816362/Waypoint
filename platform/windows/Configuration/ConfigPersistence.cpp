#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::LoadProfileConfigFilesAsync(
        std::string profile_id,
        std::string package_id,
        std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"list-profile-config-files");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"include_installation_configs", JsonValue::CreateBooleanValue(true));

        std::vector<ConfigFileRow> files;
        std::vector<ConfigFolderRow> folders;
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const folder_arr = TryGetArray(result, L"config_folders"))
            {
                folders.reserve(folder_arr->Size());
                for (std::uint32_t idx = 0; idx < folder_arr->Size(); ++idx)
                {
                    if (folder_arr->GetAt(idx).ValueType() != JsonValueType::Object) continue;
                    auto const folder_obj = folder_arr->GetObjectAt(idx);
                    ConfigFolderRow folder;
                    folder.relative_path = Utf8(folder_obj.GetNamedString(L"relative_path", L""));
                    folder.path = Utf8(folder_obj.GetNamedString(L"path", L""));
                    folder.exists = folder_obj.GetNamedBoolean(L"exists", false);
                    if (!folder.path.empty())
                    {
                        folders.emplace_back(std::move(folder));
                    }
                }
            }
            if (auto const file_arr = TryGetArray(result, L"files"))
            {
                files.reserve(file_arr->Size());
                for (std::uint32_t idx = 0; idx < file_arr->Size(); ++idx)
                {
                    if (file_arr->GetAt(idx).ValueType() != JsonValueType::Object) continue;
                    ConfigFileRow parsed;
                    if (ParseConfigFileObject(file_arr->GetObjectAt(idx), parsed))
                    {
                        files.emplace_back(std::move(parsed));
                    }
                }
            }
        }
        catch (...)
        {
            // Fall back cleanly to JSON editor if config files cannot be listed
        }

        co_await ui_thread;
        if (generation != m_config_files_generation
            || m_configuration_profile_id != profile_id
            || m_configuration_package_id != package_id)
        {
            co_return;
        }
        m_config_files_loading = false;
        m_config_folders = std::move(folders);
        m_config_files = std::move(files);
        m_selected_config_file_index = 0;
        RebuildConfigFileEditor();
    }

    winrt::Windows::Foundation::IAsyncOperation<bool> MainWindow::PersistConfigFileAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_configuration_operation_running || m_configuration_package_id.empty() || m_configuration_profile_id.empty()
            || m_config_files.empty() || m_selected_config_file_index >= m_config_files.size())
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
        auto const file_index = m_selected_config_file_index;
        auto const relative_path = m_config_files[file_index].relative_path;
        bool const sync_to_installation = ConfigSyncToInstallationCheckBox()
            && ConfigSyncToInstallationCheckBox().IsEnabled()
            && ConfigSyncToInstallationCheckBox().IsChecked()
            && ConfigSyncToInstallationCheckBox().IsChecked().Value();

        auto command = MakeCommand(L"save-profile-config-file");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"relative_path", JsonValue::CreateStringValue(FromUtf8(relative_path)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        command.Insert(L"sync_to_installation", JsonValue::CreateBooleanValue(sync_to_installation));
        JsonObject edits_obj;
        if (m_config_file_raw_mode)
        {
            auto const raw_text = ConfigRawTextEditor().Text();
            command.Insert(L"edits", edits_obj);
            command.Insert(L"raw_text", JsonValue::CreateStringValue(NormalizeLineEndingsToLf(std::wstring_view(raw_text.c_str(), raw_text.size()))));
        }
        else
        {
            for (auto const& [edit_key, edit_val] : m_config_file_pending_edits)
            {
                edits_obj.Insert(FromUtf8(edit_key), JsonValue::CreateStringValue(FromUtf8(edit_val)));
            }
            command.Insert(L"edits", edits_obj);
            command.Insert(L"raw_text", JsonValue::CreateNullValue());
        }

        m_configuration_operation_running = true;
        SetProfileModOperationBusy(true);
        ConfigurationEditorStatusText().Text(Text(L"ConfigurationSavingStatus"));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t new_revision{ expected_revision };
        bool synced_to_installation{};
        std::optional<ConfigFileRow> updated_file;
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const rev = TryGetNonnegativeInteger(result, L"revision"))
            {
                new_revision = *rev;
            }
            synced_to_installation = result.GetNamedBoolean(L"synced_to_installation", false);
            if (auto const file_obj = TryGetObject(result, L"file"))
            {
                ConfigFileRow parsed;
                if (ParseConfigFileObject(file_obj, parsed))
                {
                    updated_file = std::move(parsed);
                }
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
        if (!error_message.empty() || !updated_file)
        {
            if (!error_message.empty())
            {
                std::wstring lower(error_message.c_str());
                std::transform(lower.begin(), lower.end(), lower.begin(), [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
                auto const stale = error_message == Text(L"ManagerError_review_changed")
                    || lower.find(L"revision") != std::wstring::npos
                    || lower.find(L"stale") != std::wstring::npos;
                if (m_configuration_profile_id == profile_id && m_configuration_package_id == package_id)
                {
                    m_configuration_stale = stale;
                    ConfigurationEditorStatusText().Text((stale ? Text(L"ConfigurationStaleDraftStatus") : Text(L"ConfigurationSaveFailedStatus"))
                        + L" " + error_message);
                }
                if (stale)
                {
                    m_profile_mod_refresh_notice = Text(L"ConfigurationStaleDraftStatus");
                    RefreshProfiles();
                    BeginProfileModsRefresh();
                }
            }
            else if (m_configuration_profile_id == profile_id && m_configuration_package_id == package_id)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidResponseStatus"));
                m_profile_mod_refresh_notice = Text(L"ConfigurationInvalidResponseStatus");
                RefreshProfiles();
                BeginProfileModsRefresh();
            }
            UpdateConfigurationControls();
            co_return false;
        }

        for (std::size_t p_idx = 0; p_idx < m_profiles.size(); ++p_idx)
        {
            if (m_profiles[p_idx].id == profile_id)
            {
                m_profiles[p_idx].revision = new_revision;
                UpdateProfileListItemDetails(p_idx);
                break;
            }
        }
        if (m_profile_mods_profile_id == profile_id)
        {
            m_profile_mods_revision = new_revision;
        }
        auto const same_context = m_configuration_profile_id == profile_id
            && m_configuration_package_id == package_id
            && file_index < m_config_files.size()
            && m_config_files[file_index].relative_path == relative_path;
        if (!same_context)
        {
            UpdateConfigurationControls();
            co_return true;
        }

        m_configuration_revision = new_revision;
        m_configuration_stale = false;
        m_config_file_dirty = false;
        m_config_file_pending_edits.clear();
        m_config_files[file_index] = std::move(*updated_file);
        RebuildConfigFileEditor();
        ConfigurationEditorStatusText().Text(Text(synced_to_installation
            ? L"ConfigFileSavedAndSyncedStatus" : L"ConfigFileSavedStatus"));
        UpdateConfigurationControls();
        co_return true;
    }

    winrt::fire_and_forget MainWindow::ResetSelectedConfigFileAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_configuration_operation_running || m_configuration_stale
            || m_configuration_package_id.empty() || m_configuration_profile_id.empty()
            || m_config_files.empty() || m_selected_config_file_index >= m_config_files.size())
        {
            co_return;
        }
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        auto const file_index = m_selected_config_file_index;
        auto const relative_path = m_config_files[file_index].relative_path;

        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"ConfigFileResetConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"ConfigFileResetConfirmDescription") + L"\n\n" + FromUtf8(relative_path)));
        confirm.PrimaryButtonText(Text(L"ConfigFileResetAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }

        if (!m_core || m_configuration_operation_running || m_configuration_stale
            || m_configuration_profile_id != profile_id
            || m_configuration_package_id != package_id
            || file_index >= m_config_files.size()
            || m_config_files[file_index].relative_path != relative_path)
        {
            UpdateConfigurationControls();
            co_return;
        }
        auto const active_profile = ActiveProfile();
        if (!active_profile || active_profile->id != profile_id
            || m_configuration_revision != m_profile_mods_revision)
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
            UpdateConfigurationControls();
            co_return;
        }

        auto const expected_revision = m_configuration_revision;

        auto command = MakeCommand(L"reset-profile-config-file");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"relative_path", JsonValue::CreateStringValue(FromUtf8(relative_path)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));

        m_configuration_operation_running = true;
        SetProfileModOperationBusy(true);
        ConfigurationEditorStatusText().Text(Text(L"ConfigurationSavingStatus"));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t new_revision{ expected_revision };
        std::optional<ConfigFileRow> reset_file;
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const rev = TryGetNonnegativeInteger(result, L"revision"))
            {
                new_revision = *rev;
            }
            if (auto const file_obj = TryGetObject(result, L"file"))
            {
                ConfigFileRow parsed;
                if (ParseConfigFileObject(file_obj, parsed))
                {
                    reset_file = std::move(parsed);
                }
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
        if (!error_message.empty() || !reset_file)
        {
            if (!error_message.empty())
            {
                std::wstring lower(error_message.c_str());
                std::transform(lower.begin(), lower.end(), lower.begin(), [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
                auto const stale = error_message == Text(L"ManagerError_review_changed")
                    || lower.find(L"revision") != std::wstring::npos
                    || lower.find(L"stale") != std::wstring::npos;
                if (m_configuration_profile_id == profile_id && m_configuration_package_id == package_id)
                {
                    m_configuration_stale = stale;
                    ConfigurationEditorStatusText().Text((stale ? Text(L"ConfigurationStaleDraftStatus") : Text(L"ConfigurationSaveFailedStatus"))
                        + L" " + error_message);
                }
                if (stale)
                {
                    m_profile_mod_refresh_notice = Text(L"ConfigurationStaleDraftStatus");
                    RefreshProfiles();
                    BeginProfileModsRefresh();
                }
            }
            else if (m_configuration_profile_id == profile_id && m_configuration_package_id == package_id)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidResponseStatus"));
                m_profile_mod_refresh_notice = Text(L"ConfigurationInvalidResponseStatus");
                RefreshProfiles();
                BeginProfileModsRefresh();
            }
            UpdateConfigurationControls();
            co_return;
        }

        for (std::size_t p_idx = 0; p_idx < m_profiles.size(); ++p_idx)
        {
            if (m_profiles[p_idx].id == profile_id)
            {
                m_profiles[p_idx].revision = new_revision;
                UpdateProfileListItemDetails(p_idx);
                break;
            }
        }
        if (m_profile_mods_profile_id == profile_id)
        {
            m_profile_mods_revision = new_revision;
        }
        auto const same_context = m_configuration_profile_id == profile_id
            && m_configuration_package_id == package_id
            && file_index < m_config_files.size()
            && m_config_files[file_index].relative_path == relative_path;
        if (!same_context)
        {
            UpdateConfigurationControls();
            co_return;
        }

        m_configuration_revision = new_revision;
        m_configuration_stale = false;
        m_config_file_dirty = false;
        m_config_file_pending_edits.clear();
        m_config_files[file_index] = std::move(*reset_file);
        RebuildConfigFileEditor();
        ConfigurationEditorStatusText().Text(Text(L"ConfigFileResetStatus"));
        UpdateConfigurationControls();
    }

    void MainWindow::OpenConfigFolder_Click(IInspectable const&, RoutedEventArgs const&)
    {
        OpenConfigFolderAsync();
    }

    winrt::fire_and_forget MainWindow::OpenConfigFolderAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const active_game = ActiveGameInstallation();
        if (!m_core || !active_game)
        {
            co_return;
        }
        auto command = MakeCommand(L"open-config-folder");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(active_game->id)));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::string folder_path;
        bool exists{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            folder_path = Utf8(result.GetNamedString(L"path", L""));
            exists = result.GetNamedBoolean(L"exists", false);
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
        if (!error_message.empty())
        {
            SetStatus(Text(L"ConfigFolderOpenFailedStatus") + L" " + error_message);
            co_return;
        }
        if (folder_path.empty() || !exists)
        {
            SetStatus(Text(L"ConfigFolderMissingStatus")
                + (folder_path.empty() ? hstring{} : (L" " + FromUtf8(folder_path))));
            co_return;
        }
        OpenFolderPathAsync(std::move(folder_path));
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
