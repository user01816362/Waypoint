#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    namespace
    {
        hstring FormatConfigNumber(double value)
        {
            std::wostringstream stream;
            if (std::floor(value) == value && std::abs(value) < 1e15)
            {
                stream << static_cast<std::int64_t>(value);
            }
            else
            {
                stream << value;
            }
            return hstring(stream.str());
        }

        hstring NormalizeLineEndingsToLf(std::wstring_view text)
        {
            std::wstring normalized;
            normalized.reserve(text.size());
            for (std::size_t index = 0; index < text.size(); ++index)
            {
                if (text[index] == L'\r')
                {
                    normalized.push_back(L'\n');
                    if (index + 1U < text.size() && text[index + 1U] == L'\n')
                    {
                        ++index;
                    }
                }
                else
                {
                    normalized.push_back(text[index]);
                }
            }
            return hstring(normalized);
        }
    }

    bool MainWindow::ParseConfigFileObject(JsonObject const& obj, ConfigFileRow& out) const
    {
        out = ConfigFileRow{};
        out.relative_path = Utf8(obj.GetNamedString(L"relative_path", L""));
        out.format = Utf8(obj.GetNamedString(L"format", L"cfg"));
        out.raw_text = Utf8(obj.GetNamedString(L"raw_text", L""));
        out.has_override = obj.GetNamedBoolean(L"has_override", false);
        if (out.relative_path.empty())
        {
            return false;
        }
        if (auto const arr = TryGetArray(obj, L"entries"))
        {
            out.entries.reserve(arr->Size());
            for (std::uint32_t i = 0; i < arr->Size(); ++i)
            {
                if (arr->GetAt(i).ValueType() != JsonValueType::Object) continue;
                auto const item = arr->GetObjectAt(i);
                ConfigFileEntryRow entry;
                entry.section = Utf8(item.GetNamedString(L"section", L""));
                entry.key = Utf8(item.GetNamedString(L"key", L""));
                entry.value = Utf8(item.GetNamedString(L"value", L""));
                entry.description = Utf8(item.GetNamedString(L"description", L""));
                entry.value_kind = Utf8(item.GetNamedString(L"value_kind", L"string"));
                if (auto const def = TryGetString(item, L"default_value"))
                {
                    entry.default_value = Utf8(*def);
                }
                if (auto const vals = TryGetArray(item, L"acceptable_values"))
                {
                    for (std::uint32_t j = 0; j < vals->Size(); ++j)
                    {
                        if (vals->GetAt(j).ValueType() == JsonValueType::String)
                        {
                            entry.acceptable_values.emplace_back(Utf8(vals->GetStringAt(j)));
                        }
                    }
                }
                if (auto const min_v = item.GetNamedValue(L"min_value", nullptr);
                    min_v && min_v.ValueType() == JsonValueType::Number && std::isfinite(min_v.GetNumber()))
                {
                    entry.min_value = min_v.GetNumber();
                }
                if (auto const max_v = item.GetNamedValue(L"max_value", nullptr);
                    max_v && max_v.ValueType() == JsonValueType::Number && std::isfinite(max_v.GetNumber()))
                {
                    entry.max_value = max_v.GetNumber();
                }
                if (!entry.key.empty())
                {
                    out.entries.emplace_back(std::move(entry));
                }
            }
        }
        return true;
    }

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
                m_config_file_pending_edits.clear();
                m_config_file_dirty = false;
                m_config_file_raw_mode = false;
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
            m_config_file_pending_edits.clear();
            m_config_file_dirty = false;
            m_config_file_raw_mode = false;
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
        m_config_files.clear();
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

        std::vector<ConfigFileRow> files;
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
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
        m_config_files = std::move(files);
        m_selected_config_file_index = 0;
        RebuildConfigFileEditor();
    }

    void MainWindow::RebuildConfigFileEditor()
    {
        if (!ConfigurationCfgSection() || !ConfigurationJsonSection() || !ConfigFileSelectorCombo())
        {
            return;
        }
        if (m_config_files.empty())
        {
            ConfigurationCfgSection().Visibility(Visibility::Collapsed);
            ConfigurationJsonSection().Visibility(Visibility::Visible);
            UpdateConfigurationControls();
            return;
        }

        ConfigurationCfgSection().Visibility(Visibility::Visible);
        ConfigurationJsonSection().Visibility(Visibility::Collapsed);

        if (m_selected_config_file_index >= m_config_files.size())
        {
            m_selected_config_file_index = 0;
        }
        {
            BoolGuard guard{ m_updating_configuration_editor };
            ConfigFileSelectorCombo().Items().Clear();
            for (auto const& file : m_config_files)
            {
                auto label = FromUtf8(file.relative_path);
                if (file.has_override)
                {
                    label = label + L" · " + Text(L"ConfigurationFileOverrideTag");
                }
                ComboBoxItem item;
                item.Content(winrt::box_value(label));
                item.Tag(winrt::box_value(FromUtf8(file.relative_path)));
                ConfigFileSelectorCombo().Items().Append(item);
            }
            ConfigFileSelectorCombo().SelectedIndex(static_cast<std::int32_t>(m_selected_config_file_index));
        }
        RenderSelectedConfigFile();
    }

    void MainWindow::RenderSelectedConfigFile()
    {
        if (m_config_files.empty() || m_selected_config_file_index >= m_config_files.size())
        {
            return;
        }
        auto const& file = m_config_files[m_selected_config_file_index];
        m_config_file_pending_edits.clear();
        m_config_file_dirty = false;

        {
            BoolGuard guard{ m_updating_configuration_editor };
            ConfigRawTextToggle().IsOn(m_config_file_raw_mode);
            ConfigRawTextEditor().Text(FromUtf8(file.raw_text));
            ConfigTypedEntriesPanel().Children().Clear();

            auto const section_style = LookupStyle(L"WaypointSectionHeaderStyle");
            auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");

            if (file.entries.empty())
            {
                TextBlock empty_notice;
                empty_notice.Text(Text(L"ConfigFileNoEntriesStatus"));
                if (secondary_style) empty_notice.Style(secondary_style);
                ConfigTypedEntriesPanel().Children().Append(empty_notice);
            }
            else
            {
                std::string last_section;
                bool has_section{};
                for (auto const& entry : file.entries)
                {
                    if (!entry.section.empty() && (!has_section || entry.section != last_section))
                    {
                        has_section = true;
                        last_section = entry.section;
                        TextBlock section_header;
                        section_header.Text(L"[" + FromUtf8(entry.section) + L"]");
                        if (section_style) section_header.Style(section_style);
                        ConfigTypedEntriesPanel().Children().Append(section_header);
                    }

                    auto const composite_key = entry.section.empty()
                        ? entry.key
                        : entry.section + "::" + entry.key;

                    StackPanel entry_stack;
                    entry_stack.Spacing(4);

                    TextBlock key_label;
                    key_label.Text(FromUtf8(entry.key));
                    key_label.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                    entry_stack.Children().Append(key_label);

                    if (!entry.description.empty())
                    {
                        TextBlock desc;
                        desc.Text(FromUtf8(entry.description));
                        if (secondary_style) desc.Style(secondary_style);
                        entry_stack.Children().Append(desc);
                    }

                    hstring hint_text;
                    if (entry.default_value && !entry.default_value->empty())
                    {
                        hint_text = Text(L"ConfigFieldDefaultPrefix") + L": " + FromUtf8(*entry.default_value);
                    }
                    if (entry.min_value || entry.max_value)
                    {
                        auto range_part = Text(L"ConfigFieldRangePrefix") + L": "
                            + (entry.min_value ? FormatConfigNumber(*entry.min_value) : hstring(L"-∞"))
                            + L" – "
                            + (entry.max_value ? FormatConfigNumber(*entry.max_value) : hstring(L"∞"));
                        hint_text = hint_text.empty() ? range_part : (hint_text + L" · " + range_part);
                    }
                    if (!hint_text.empty())
                    {
                        TextBlock hint;
                        hint.Text(hint_text);
                        if (secondary_style) hint.Style(secondary_style);
                        entry_stack.Children().Append(hint);
                    }

                    if (entry.value_kind == "boolean")
                    {
                        std::string lower_val = entry.value;
                        std::transform(lower_val.begin(), lower_val.end(), lower_val.begin(),
                            [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
                        ToggleSwitch toggle;
                        toggle.IsOn(lower_val == "true");
                        toggle.OnContent(winrt::box_value(Text(L"ConfigBooleanTrueLabel")));
                        toggle.OffContent(winrt::box_value(Text(L"ConfigBooleanFalseLabel")));
                        AutomationProperties::SetName(toggle, FromUtf8(entry.key));
                        toggle.Toggled([weak = get_weak(), composite_key](IInspectable const& sender, RoutedEventArgs const&)
                        {
                            if (auto self = weak.get())
                            {
                                if (self->m_updating_configuration_editor) return;
                                auto const sw = sender.as<ToggleSwitch>();
                                self->m_config_file_pending_edits[composite_key] = sw.IsOn() ? "true" : "false";
                                self->m_config_file_dirty = true;
                                self->ConfigurationEditorStatusText().Text(self->Text(L"ConfigFileUnsavedStatus"));
                                self->UpdateConfigurationControls();
                            }
                        });
                        entry_stack.Children().Append(toggle);
                    }
                    else if (entry.value_kind == "enum" && !entry.acceptable_values.empty())
                    {
                        ComboBox combo;
                        combo.MinWidth(220.0);
                        AutomationProperties::SetName(combo, FromUtf8(entry.key));
                        int matched_index = -1;
                        for (std::size_t idx = 0; idx < entry.acceptable_values.size(); ++idx)
                        {
                            combo.Items().Append(winrt::box_value(FromUtf8(entry.acceptable_values[idx])));
                            if (entry.acceptable_values[idx] == entry.value)
                            {
                                matched_index = static_cast<int>(idx);
                            }
                        }
                        if (matched_index < 0 && !entry.value.empty())
                        {
                            combo.Items().Append(winrt::box_value(FromUtf8(entry.value)));
                            matched_index = static_cast<int>(entry.acceptable_values.size());
                        }
                        if (matched_index >= 0)
                        {
                            combo.SelectedIndex(matched_index);
                        }
                        combo.SelectionChanged([weak = get_weak(), composite_key](IInspectable const& sender, SelectionChangedEventArgs const&)
                        {
                            if (auto self = weak.get())
                            {
                                if (self->m_updating_configuration_editor) return;
                                auto const box = sender.as<ComboBox>();
                                if (auto const sel = box.SelectedItem())
                                {
                                    self->m_config_file_pending_edits[composite_key] = Utf8(unbox_value<hstring>(sel));
                                    self->m_config_file_dirty = true;
                                    self->ConfigurationEditorStatusText().Text(self->Text(L"ConfigFileUnsavedStatus"));
                                    self->UpdateConfigurationControls();
                                }
                            }
                        });
                        entry_stack.Children().Append(combo);
                    }
                    else
                    {
                        TextBox input;
                        input.Text(FromUtf8(entry.value));
                        if (!hint_text.empty())
                        {
                            input.PlaceholderText(hint_text);
                        }
                        AutomationProperties::SetName(input, FromUtf8(entry.key));
                        input.TextChanged([weak = get_weak(), composite_key](IInspectable const& sender, TextChangedEventArgs const&)
                        {
                            if (auto self = weak.get())
                            {
                                if (self->m_updating_configuration_editor) return;
                                auto const box = sender.as<TextBox>();
                                self->m_config_file_pending_edits[composite_key] = Utf8(box.Text());
                                self->m_config_file_dirty = true;
                                self->ConfigurationEditorStatusText().Text(self->Text(L"ConfigFileUnsavedStatus"));
                                self->UpdateConfigurationControls();
                            }
                        });
                        entry_stack.Children().Append(input);
                    }

                    ConfigTypedEntriesPanel().Children().Append(entry_stack);
                }
            }
        }

        ConfigTypedEntriesPanel().Visibility(m_config_file_raw_mode ? Visibility::Collapsed : Visibility::Visible);
        ConfigRawTextEditor().Visibility(m_config_file_raw_mode ? Visibility::Visible : Visibility::Collapsed);
        ConfigurationEditorStatusText().Text(Text(file.has_override
            ? L"ConfigFileOverrideStatus" : L"ConfigFileDefaultStatus"));
        UpdateConfigurationControls();
    }

    void MainWindow::ConfigFileSelector_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_configuration_editor || m_config_files.empty())
        {
            return;
        }
        auto const idx = ConfigFileSelectorCombo().SelectedIndex();
        if (idx < 0 || static_cast<std::size_t>(idx) >= m_config_files.size())
        {
            return;
        }
        m_selected_config_file_index = static_cast<std::size_t>(idx);
        RenderSelectedConfigFile();
    }

    void MainWindow::ConfigRawTextToggle_Toggled(IInspectable const&, RoutedEventArgs const&)
    {
        if (m_updating_configuration_editor || m_config_files.empty())
        {
            return;
        }
        if (m_config_file_dirty)
        {
            BoolGuard guard{ m_updating_configuration_editor };
            ConfigRawTextToggle().IsOn(m_config_file_raw_mode);
            return;
        }
        m_config_file_raw_mode = ConfigRawTextToggle().IsOn();
        ConfigTypedEntriesPanel().Visibility(m_config_file_raw_mode ? Visibility::Collapsed : Visibility::Visible);
        ConfigRawTextEditor().Visibility(m_config_file_raw_mode ? Visibility::Visible : Visibility::Collapsed);
        UpdateConfigurationControls();
    }

    void MainWindow::ConfigRawTextEditor_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (m_updating_configuration_editor || m_config_files.empty() || m_selected_config_file_index >= m_config_files.size())
        {
            return;
        }
        auto const& file = m_config_files[m_selected_config_file_index];
        auto const editor_text = ConfigRawTextEditor().Text();
        auto const baseline_text = FromUtf8(file.raw_text);
        auto const current = NormalizeLineEndingsToLf(std::wstring_view(editor_text.c_str(), editor_text.size()));
        auto const baseline = NormalizeLineEndingsToLf(std::wstring_view(baseline_text.c_str(), baseline_text.size()));
        m_config_file_dirty = current != baseline;
        ConfigurationEditorStatusText().Text(Text(m_config_file_dirty
            ? L"ConfigFileUnsavedStatus"
            : (file.has_override ? L"ConfigFileOverrideStatus" : L"ConfigFileDefaultStatus")));
        UpdateConfigurationControls();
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

        auto command = MakeCommand(L"save-profile-config-file");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"relative_path", JsonValue::CreateStringValue(FromUtf8(relative_path)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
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
        std::optional<ConfigFileRow> updated_file;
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
            if (m_configuration_profile_id == profile_id && m_configuration_package_id == package_id)
            {
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationSaveFailedStatus")
                    + (error_message.empty() ? hstring{} : (L" " + error_message)));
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
            for (auto& mod_row : m_profile_mods)
            {
                if (mod_row.package_id == package_id)
                {
                    mod_row.has_config_override = true;
                    break;
                }
            }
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
        m_configuration_has_override = true;
        m_config_file_dirty = false;
        m_config_file_pending_edits.clear();
        m_config_files[file_index] = std::move(*updated_file);
        RebuildConfigFileEditor();
        ConfigurationEditorStatusText().Text(Text(L"ConfigFileSavedStatus"));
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
            if (m_configuration_profile_id == profile_id && m_configuration_package_id == package_id)
            {
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationSaveFailedStatus")
                    + (error_message.empty() ? hstring{} : (L" " + error_message)));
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
        m_config_file_dirty = false;
        m_config_file_pending_edits.clear();
        m_config_files[file_index] = std::move(*reset_file);
        RebuildConfigFileEditor();
        ConfigurationEditorStatusText().Text(Text(L"ConfigFileResetStatus"));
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
            m_config_file_dirty = false;
            m_config_files.clear();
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
            || m_configuration_operation_running || m_configuration_transition_running
            || m_config_files_loading;
        auto const stale = m_configuration_stale || (has_selection && m_configuration_revision != m_profile_mods_revision);
        ConfigurationModsList().IsEnabled(profile_loaded && !busy);
        ConfigurationJsonEditor().IsEnabled(has_selection && !m_configuration_operation_running
            && !m_profile_mod_operation_running && !m_profile_mod_toggle_running);
        EditConfigFields().IsEnabled(has_selection && !stale && !busy);
        SaveProfileConfigButton().IsEnabled(has_selection && m_configuration_dirty && m_configuration_size_valid && !stale && !busy);
        ClearProfileConfigButton().IsEnabled(has_selection && m_configuration_has_override && !stale && !busy);
        ReloadProfileConfigButton().IsEnabled(profile.has_value()
            && (has_selection || HasUnsavedConfigurationChanges() || m_configuration_stale) && !busy);

        bool const has_cfg_file = !m_config_files.empty() && m_selected_config_file_index < m_config_files.size();
        bool const cfg_has_override = has_cfg_file && m_config_files[m_selected_config_file_index].has_override;
        if (ConfigFileSelectorCombo()) ConfigFileSelectorCombo().IsEnabled(has_cfg_file && !busy && !m_config_file_dirty);
        if (ConfigRawTextToggle()) ConfigRawTextToggle().IsEnabled(has_cfg_file && !busy && !m_config_file_dirty);
        if (SaveConfigFileButton()) SaveConfigFileButton().IsEnabled(has_selection && has_cfg_file && m_config_file_dirty && !stale && !busy);
        if (ResetConfigFileButton()) ResetConfigFileButton().IsEnabled(has_selection && cfg_has_override && !stale && !busy);
        if (ReloadConfigFileButton()) ReloadConfigFileButton().IsEnabled(profile.has_value() && has_selection && !busy);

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
