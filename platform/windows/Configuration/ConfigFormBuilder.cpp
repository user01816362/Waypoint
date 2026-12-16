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
    }

    bool MainWindow::ParseConfigFileObject(JsonObject const& obj, ConfigFileRow& out) const
    {
        out = ConfigFileRow{};
        out.relative_path = Utf8(obj.GetNamedString(L"relative_path", L""));
        out.format = Utf8(obj.GetNamedString(L"format", L"cfg"));
        out.raw_text = Utf8(obj.GetNamedString(L"raw_text", L""));
        out.config_source = Utf8(obj.GetNamedString(L"config_source", L"package"));
        out.has_override = obj.GetNamedBoolean(L"has_override", false);
        if (auto const synced = obj.GetNamedValue(L"synced_with_installation", nullptr);
            synced && synced.ValueType() == JsonValueType::Boolean)
        {
            out.synced_with_installation = synced.GetBoolean();
        }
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

    bool MainWindow::CanSyncSelectedConfigFileToInstallation() const
    {
        auto const active_profile = ActiveProfile();
        if (!ActiveGameInstallation()
            || !active_profile
            || active_profile->target_kind == "unassigned"
            || !ProfileTargetMatchesSelectedInstallation(*active_profile)
            || m_config_folders.empty()
            || m_config_files.empty()
            || m_selected_config_file_index >= m_config_files.size())
        {
            return false;
        }
        auto const& file = m_config_files[m_selected_config_file_index];
        if (file.config_source == "installation")
        {
            return true;
        }
        std::string lower = file.relative_path;
        std::transform(lower.begin(), lower.end(), lower.begin(), [](unsigned char ch)
        {
            return ch == '\\' ? '/' : static_cast<char>(std::tolower(ch));
        });
        return lower.starts_with("bepinex/config/")
            || lower.starts_with("config/")
            || lower.starts_with("userdata/");
    }

    void MainWindow::UpdateConfigFileBadges()
    {
        if (!ConfigSourceBadge() || !ConfigSourceBadgeText() || !ConfigSyncBadge() || !ConfigSyncBadgeText())
        {
            return;
        }
        if (m_config_files.empty() || m_selected_config_file_index >= m_config_files.size() || m_config_force_json_mode)
        {
            ConfigSourceBadge().Visibility(Visibility::Collapsed);
            ConfigSyncBadge().Visibility(Visibility::Collapsed);
            return;
        }
        auto const& file = m_config_files[m_selected_config_file_index];
        ConfigSourceBadge().Visibility(Visibility::Visible);
        ConfigSourceBadgeText().Text(Text(file.config_source == "installation"
            ? L"ConfigSourceGameFolderBadge" : L"ConfigSourcePackageBadge"));

        if (file.synced_with_installation.has_value())
        {
            ConfigSyncBadge().Visibility(Visibility::Visible);
            bool const synced = *file.synced_with_installation;
            ConfigSyncBadgeText().Text(Text(synced ? L"ConfigSyncSyncedBadge" : L"ConfigSyncOutOfSyncBadge"));
            if (auto const brush = LookupThemeBrush(synced ? L"SystemFillColorSuccessBrush" : L"SystemFillColorCautionBrush"))
            {
                ConfigSyncBadgeText().Foreground(brush);
            }
        }
        else
        {
            ConfigSyncBadge().Visibility(Visibility::Collapsed);
        }
    }

    void MainWindow::RebuildConfigFileEditor()
    {
        if (!ConfigurationCfgSection() || !ConfigurationJsonSection() || !ConfigFileSelectorCombo())
        {
            return;
        }
        if (m_config_files.empty() || m_config_force_json_mode)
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
                if (file.config_source == "installation")
                {
                    label = label + L" · " + Text(L"ConfigSourceGameFolderBadge");
                }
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

        if (ConfigSyncToInstallationCheckBox())
        {
            ConfigSyncToInstallationCheckBox().IsChecked(CanSyncSelectedConfigFileToInstallation() && file.config_source == "installation");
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
        auto const target_index = static_cast<std::size_t>(idx);
        if (target_index == m_selected_config_file_index)
        {
            return;
        }
        if (m_configuration_transition_running)
        {
            BoolGuard guard{ m_updating_configuration_editor };
            if (m_selected_config_file_index < m_config_files.size())
            {
                ConfigFileSelectorCombo().SelectedIndex(static_cast<std::int32_t>(m_selected_config_file_index));
            }
            return;
        }
        if (m_config_file_dirty)
        {
            {
                BoolGuard guard{ m_updating_configuration_editor };
                if (m_selected_config_file_index < m_config_files.size())
                {
                    ConfigFileSelectorCombo().SelectedIndex(static_cast<std::int32_t>(m_selected_config_file_index));
                }
            }
            SelectConfigFileAfterConfirmAsync(target_index);
            return;
        }
        m_selected_config_file_index = target_index;
        RenderSelectedConfigFile();
    }

    winrt::fire_and_forget MainWindow::SelectConfigFileAfterConfirmAsync(std::size_t target_index)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        if (!co_await ConfirmDiscardUnsavedConfigurationAsync())
        {
            if (ConfigFileSelectorCombo() && m_selected_config_file_index < m_config_files.size())
            {
                BoolGuard guard{ m_updating_configuration_editor };
                ConfigFileSelectorCombo().SelectedIndex(static_cast<std::int32_t>(m_selected_config_file_index));
            }
            co_return;
        }
        if (m_configuration_profile_id != profile_id
            || m_configuration_package_id != package_id
            || m_config_force_json_mode
            || target_index >= m_config_files.size())
        {
            co_return;
        }
        m_selected_config_file_index = target_index;
        {
            BoolGuard guard{ m_updating_configuration_editor };
            ConfigFileSelectorCombo().SelectedIndex(static_cast<std::int32_t>(m_selected_config_file_index));
        }
        RenderSelectedConfigFile();
    }

    void MainWindow::ConfigRawTextToggle_Toggled(IInspectable const&, RoutedEventArgs const&)
    {
        if (m_updating_configuration_editor || m_config_files.empty())
        {
            return;
        }
        bool const desired_raw_mode = ConfigRawTextToggle().IsOn();
        if (desired_raw_mode == m_config_file_raw_mode)
        {
            return;
        }
        if (m_configuration_transition_running)
        {
            BoolGuard guard{ m_updating_configuration_editor };
            ConfigRawTextToggle().IsOn(m_config_file_raw_mode);
            return;
        }
        if (m_config_file_dirty)
        {
            {
                BoolGuard guard{ m_updating_configuration_editor };
                ConfigRawTextToggle().IsOn(m_config_file_raw_mode);
            }
            ToggleConfigRawModeAfterConfirmAsync(desired_raw_mode);
            return;
        }
        m_config_file_raw_mode = desired_raw_mode;
        ConfigTypedEntriesPanel().Visibility(m_config_file_raw_mode ? Visibility::Collapsed : Visibility::Visible);
        ConfigRawTextEditor().Visibility(m_config_file_raw_mode ? Visibility::Visible : Visibility::Collapsed);
        UpdateConfigurationControls();
    }

    winrt::fire_and_forget MainWindow::ToggleConfigRawModeAfterConfirmAsync(bool desired_raw_mode)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        auto const file_index = m_selected_config_file_index;
        if (!co_await ConfirmDiscardUnsavedConfigurationAsync())
        {
            if (ConfigRawTextToggle())
            {
                BoolGuard guard{ m_updating_configuration_editor };
                ConfigRawTextToggle().IsOn(m_config_file_raw_mode);
            }
            co_return;
        }
        if (m_configuration_profile_id != profile_id
            || m_configuration_package_id != package_id
            || m_config_force_json_mode
            || m_config_files.empty()
            || m_selected_config_file_index != file_index
            || m_selected_config_file_index >= m_config_files.size())
        {
            co_return;
        }
        m_config_file_raw_mode = desired_raw_mode;
        RenderSelectedConfigFile();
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
}
