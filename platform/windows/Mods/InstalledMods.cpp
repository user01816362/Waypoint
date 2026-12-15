#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RebuildProfileModsList()
    {
        if (!ProfileModsList() || !ProfileModsSearchBox() || !ProfileModsNoSearchResultsText())
        {
            return;
        }

        auto const query = SearchKey(ProfileModsSearchBox().Text());
        std::string filter_tag = "all";
        if (ProfileModsFilterCombo())
        {
            if (auto const item = ProfileModsFilterCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                filter_tag = Utf8(unbox_value<hstring>(item.Tag()));
            }
        }
        std::string sort_tag = "name";
        if (ProfileModsSortCombo())
        {
            if (auto const item = ProfileModsSortCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                sort_tag = Utf8(unbox_value<hstring>(item.Tag()));
            }
        }

        std::vector<std::size_t> indices;
        indices.reserve(m_profile_mods.size());
        for (std::size_t index = 0; index < m_profile_mods.size(); ++index)
        {
            auto const& mod = m_profile_mods[index];
            if (filter_tag == "enabled" && !mod.enabled) continue;
            if (filter_tag == "disabled" && mod.enabled) continue;
            if (!query.empty())
            {
                auto const searchable = SearchKey(FromUtf8(mod.package_id + "\n" + mod.version + "\n" + mod.source));
                if (searchable.find(query) == std::wstring::npos)
                {
                    continue;
                }
            }
            indices.push_back(index);
        }

        auto compare_names = [this](std::size_t lhs, std::size_t rhs)
        {
            auto const left = SearchKey(FromUtf8(m_profile_mods[lhs].package_id));
            auto const right = SearchKey(FromUtf8(m_profile_mods[rhs].package_id));
            if (left != right) return left < right;
            return m_profile_mods[lhs].package_id < m_profile_mods[rhs].package_id;
        };

        if (sort_tag == "enabled")
        {
            std::stable_sort(indices.begin(), indices.end(), [this, &compare_names](std::size_t lhs, std::size_t rhs)
            {
                if (m_profile_mods[lhs].enabled != m_profile_mods[rhs].enabled)
                {
                    return m_profile_mods[lhs].enabled && !m_profile_mods[rhs].enabled;
                }
                return compare_names(lhs, rhs);
            });
        }
        else if (sort_tag == "version")
        {
            std::stable_sort(indices.begin(), indices.end(), [this, &compare_names](std::size_t lhs, std::size_t rhs)
            {
                auto const left = SearchKey(FromUtf8(m_profile_mods[lhs].version));
                auto const right = SearchKey(FromUtf8(m_profile_mods[rhs].version));
                if (left != right) return left < right;
                return compare_names(lhs, rhs);
            });
        }
        else
        {
            std::stable_sort(indices.begin(), indices.end(), compare_names);
        }

        auto const card_style = LookupStyle(L"WaypointCardStyle");
        auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
        auto const secondary_text_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const accent_button_style = LookupStyle(L"AccentButtonStyle");

        {
            BoolGuard guard{ m_updating_profile_mods };
            m_displayed_profile_mod_indices = std::move(indices);
            ProfileModsList().Items().Clear();

            std::int32_t restored_selection{ -1 };
            for (std::size_t display_index = 0; display_index < m_displayed_profile_mod_indices.size(); ++display_index)
            {
                auto const& mod = m_profile_mods[m_displayed_profile_mod_indices[display_index]];
                auto const package_id = mod.package_id;

                if (!m_selected_profile_mod_id.empty() && mod.package_id == m_selected_profile_mod_id)
                {
                    restored_selection = static_cast<std::int32_t>(display_index);
                }

                auto const source_kind = mod.source.substr(0, mod.source.find('\n'));
                auto const source = source_kind == "local" ? Text(L"ProfileModSourceLocal")
                    : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");

                Border card;
                if (card_style)
                {
                    card.Style(card_style);
                }
                else
                {
                    card.CornerRadius(CornerRadius{ 8, 8, 8, 8 });
                    card.BorderThickness(Thickness{ 1, 1, 1, 1 });
                }
                card.Padding(Thickness{ 14, 10, 14, 10 });

                Grid row_grid;
                row_grid.ColumnSpacing(12);
                ColumnDefinition info_col;
                info_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition toggle_col;
                toggle_col.Width(GridLengthHelper::Auto());
                ColumnDefinition actions_col;
                actions_col.Width(GridLengthHelper::Auto());
                row_grid.ColumnDefinitions().Append(info_col);
                row_grid.ColumnDefinitions().Append(toggle_col);
                row_grid.ColumnDefinitions().Append(actions_col);

                StackPanel info_panel;
                info_panel.Spacing(3);
                info_panel.VerticalAlignment(VerticalAlignment::Center);

                Grid title_line;
                title_line.ColumnSpacing(8);
                ColumnDefinition title_col;
                title_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition badges_col;
                badges_col.Width(GridLengthHelper::Auto());
                title_line.ColumnDefinitions().Append(title_col);
                title_line.ColumnDefinitions().Append(badges_col);

                TextBlock title;
                title.Text(FromUtf8(mod.package_id));
                title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                title.TextWrapping(TextWrapping::Wrap);
                title.VerticalAlignment(VerticalAlignment::Center);
                Grid::SetColumn(title, 0);
                title_line.Children().Append(title);

                StackPanel badges_panel;
                badges_panel.Orientation(Orientation::Horizontal);
                badges_panel.Spacing(8);
                badges_panel.VerticalAlignment(VerticalAlignment::Center);

                TextBlock version_text;
                version_text.Text(FromUtf8(mod.version));
                if (secondary_text_style) version_text.Style(secondary_text_style);
                version_text.VerticalAlignment(VerticalAlignment::Center);
                badges_panel.Children().Append(version_text);

                if (mod.pinned_version)
                {
                    Border pin_badge;
                    if (muted_badge_style) pin_badge.Style(muted_badge_style);
                    TextBlock pin_text;
                    pin_text.Text(Text(L"ProfileModPinnedBadge") + L": " + FromUtf8(*mod.pinned_version));
                    if (secondary_text_style) pin_text.Style(secondary_text_style);
                    pin_badge.Child(pin_text);
                    badges_panel.Children().Append(pin_badge);
                }
                if (mod.ignored_version)
                {
                    Border ignore_badge;
                    if (muted_badge_style) ignore_badge.Style(muted_badge_style);
                    TextBlock ignore_text;
                    ignore_text.Text(Text(L"ProfileModIgnoredBadge") + L": " + FromUtf8(*mod.ignored_version));
                    if (secondary_text_style) ignore_text.Style(secondary_text_style);
                    ignore_badge.Child(ignore_text);
                    badges_panel.Children().Append(ignore_badge);
                }

                Grid::SetColumn(badges_panel, 1);
                title_line.Children().Append(badges_panel);

                info_panel.Children().Append(title_line);

                auto metadata = source;
                if (mod.load_order_index)
                {
                    metadata = metadata + L" · " + Text(L"ProfileModLoadOrderLabel") + L" "
                        + to_hstring(*mod.load_order_index + 1);
                }
                if (mod.update_candidate)
                {
                    metadata = metadata + L" · " + FormatProfileModUpdateStatus(*mod.update_candidate);
                }
                TextBlock subtitle;
                subtitle.Text(metadata);
                if (secondary_text_style)
                {
                    subtitle.Style(secondary_text_style);
                }
                else
                {
                    subtitle.TextWrapping(TextWrapping::Wrap);
                }
                info_panel.Children().Append(subtitle);
                row_grid.Children().Append(info_panel);

                ToggleSwitch enabled_toggle;
                enabled_toggle.IsOn(mod.enabled);
                enabled_toggle.OnContent(box_value(Text(L"ProfileModToggleOn")));
                enabled_toggle.OffContent(box_value(Text(L"ProfileModToggleOff")));
                enabled_toggle.MinWidth(0);
                enabled_toggle.VerticalAlignment(VerticalAlignment::Center);
                AutomationProperties::SetName(
                    enabled_toggle,
                    Text(L"ModEnabledLabel") + L" " + FromUtf8(mod.package_id));
                enabled_toggle.Toggled([weak = get_weak(), package_id](IInspectable const& sender, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        if (self->m_updating_profile_mods)
                        {
                            return;
                        }
                        auto const toggle = sender.as<ToggleSwitch>();
                        self->ToggleProfileModOptimisticallyAsync(package_id, toggle.IsOn(), toggle);
                    }
                });
                Grid::SetColumn(enabled_toggle, 1);
                row_grid.Children().Append(enabled_toggle);

                StackPanel action_buttons;
                action_buttons.Orientation(Orientation::Horizontal);
                action_buttons.Spacing(6);
                action_buttons.VerticalAlignment(VerticalAlignment::Center);

                if (mod.update_candidate && mod.update_candidate->status == "available"
                    && mod.update_candidate->candidate_version)
                {
                    Button update_button;
                    if (accent_button_style) update_button.Style(accent_button_style);
                    update_button.Content(winrt::box_value(Text(L"ProfileModUpdateButton")));
                    update_button.Tag(box_value(FromUtf8(mod.package_id)));
                    AutomationProperties::SetName(update_button,
                        Text(L"ProfileModUpdateButtonAutomationName") + L" " + FromUtf8(mod.package_id)
                        + L" " + FromUtf8(*mod.update_candidate->candidate_version));
                    update_button.Click([weak = get_weak()](IInspectable const& sender, RoutedEventArgs const& args)
                    {
                        if (auto self = weak.get())
                        {
                            self->ProfileModUpdate_Click(sender, args);
                        }
                    });
                    action_buttons.Children().Append(update_button);
                }

                MenuFlyout row_menu;
                row_menu.Opening([weak = get_weak()](IInspectable const& sender, IInspectable const&)
                {
                    if (auto self = weak.get())
                    {
                        auto const busy = self->m_profile_mods_loading || self->m_profile_mod_operation_running
                            || self->m_profile_mod_toggle_running || self->m_profile_folder_sync_running
                            || self->m_profile_mod_update_confirmation_open || self->m_catalog_operation_running
                            || self->m_catalog_package_operation_running || self->m_catalog_package_confirmation_open;
                        if (auto const flyout = sender.try_as<MenuFlyout>())
                        {
                            for (auto const& menu_item : flyout.Items())
                            {
                                if (auto const item = menu_item.try_as<MenuFlyoutItem>(); item && item.Tag())
                                {
                                    item.IsEnabled(!busy);
                                }
                            }
                        }
                    }
                });

                MenuFlyoutItem pin_item;
                pin_item.Text(Text(L"ProfileModMenuPinLabel"));
                pin_item.Icon(SymbolIcon(Symbol::Pin));
                pin_item.Tag(box_value(hstring(L"mutating")));
                pin_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->PromptProfileModVersionActionAsync(package_id, true);
                    }
                });
                row_menu.Items().Append(pin_item);

                if (mod.pinned_version)
                {
                    MenuFlyoutItem clear_pin_item;
                    clear_pin_item.Text(Text(L"ProfileModMenuClearPinLabel"));
                    clear_pin_item.Tag(box_value(hstring(L"mutating")));
                    clear_pin_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            self->RunProfileModActionForPackageAsync(package_id, "clear-pin");
                        }
                    });
                    row_menu.Items().Append(clear_pin_item);
                }

                MenuFlyoutItem ignore_item;
                ignore_item.Text(Text(L"ProfileModMenuIgnoreLabel"));
                ignore_item.Tag(box_value(hstring(L"mutating")));
                ignore_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->PromptProfileModVersionActionAsync(package_id, false);
                    }
                });
                row_menu.Items().Append(ignore_item);

                if (mod.ignored_version)
                {
                    MenuFlyoutItem clear_ignore_item;
                    clear_ignore_item.Text(Text(L"ProfileModMenuClearIgnoreLabel"));
                    clear_ignore_item.Tag(box_value(hstring(L"mutating")));
                    clear_ignore_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            self->RunProfileModActionForPackageAsync(package_id, "clear-ignore");
                        }
                    });
                    row_menu.Items().Append(clear_ignore_item);
                }

                row_menu.Items().Append(MenuFlyoutSeparator{});

                MenuFlyoutItem details_item;
                details_item.Text(Text(L"ProfileModMenuDetailsLabel"));
                details_item.Icon(SymbolIcon(Symbol::List));
                details_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ShowProfileModDetailsDialogAsync(package_id);
                    }
                });
                row_menu.Items().Append(details_item);

                row_menu.Items().Append(MenuFlyoutSeparator{});

                MenuFlyoutItem remove_item;
                remove_item.Text(Text(L"ProfileModMenuRemoveLabel"));
                remove_item.Icon(SymbolIcon(Symbol::Delete));
                remove_item.Tag(box_value(hstring(L"mutating")));
                remove_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->RunProfileModActionForPackageAsync(package_id, "remove");
                    }
                });
                row_menu.Items().Append(remove_item);

                Button more_button;
                more_button.Content(SymbolIcon(Symbol::More));
                more_button.Flyout(row_menu);
                AutomationProperties::SetName(
                    more_button,
                    Text(L"ProfileModMoreActionsAutomationName") + L" " + FromUtf8(mod.package_id));
                ToolTipService::SetToolTip(more_button, box_value(Text(L"ProfileModMoreActionsAutomationName")));
                action_buttons.Children().Append(more_button);

                Grid::SetColumn(action_buttons, 2);
                row_grid.Children().Append(action_buttons);

                card.Child(row_grid);

                ListViewItem item;
                item.Content(card);
                item.HorizontalContentAlignment(HorizontalAlignment::Stretch);
                item.Padding(Thickness{ 0, 4, 0, 4 });
                ProfileModsList().Items().Append(item);
            }

            if (restored_selection >= 0)
            {
                ProfileModsList().SelectedIndex(restored_selection);
            }
            else
            {
                ProfileModsList().SelectedIndex(-1);
            }
        }

        auto const has_filter = !query.empty() || filter_tag != "all";
        auto const no_matches = has_filter && !m_profile_mods.empty() && m_displayed_profile_mod_indices.empty();
        ProfileModsNoSearchResultsText().Visibility(no_matches ? Visibility::Visible : Visibility::Collapsed);

        if (auto const selected = SelectedProfileMod())
        {
            ProfileModDetailsText().Text(FormatProfileModDetails(*selected));
            ProfileModVersionBox().Text(FromUtf8(selected->version));
        }
        else
        {
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
        }
        UpdateProfileModControls();
    }

    winrt::fire_and_forget MainWindow::RefreshProfileModsAsync(std::string profile_id, std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"list-profile-mods");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        hstring error_message;
        std::vector<ProfileModRow> rows;
        std::map<std::string, std::string> profile_update_plan_sha256;
        std::uint64_t revision{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile_id = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const raw_revision = result.GetNamedNumber(L"revision", -1.0);
            auto const mods = TryGetArray(result, L"mods");
            if (returned_profile_id == profile_id && std::isfinite(raw_revision) && raw_revision >= 0.0
                && std::floor(raw_revision) == raw_revision
                && raw_revision < static_cast<double>(std::numeric_limits<std::int64_t>::max()) && mods)
            {
                revision = static_cast<std::uint64_t>(raw_revision);
                rows.reserve(mods->Size());
                bool valid_rows = true;
                for (std::uint32_t index = 0; index < mods->Size(); ++index)
                {
                    auto const value = mods->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        valid_rows = false;
                        break;
                    }
                    auto const mod = value.GetObject();
                    ProfileModRow row;
                    row.package_id = Utf8(mod.GetNamedString(L"package_id", L""));
                    row.version = Utf8(mod.GetNamedString(L"version", L""));
                    auto const enabled_value = mod.GetNamedValue(L"enabled", nullptr);
                    auto const source_value = TryGetObject(mod, L"source");
                    auto const dependencies = TryGetArray(mod, L"dependencies");
                    auto const config_override_value = mod.GetNamedValue(L"has_config_override", nullptr);
                    auto const config_json_value = mod.GetNamedValue(L"config_json", nullptr);
                    if (row.package_id.empty() || row.version.empty() || !enabled_value
                        || enabled_value.ValueType() != JsonValueType::Boolean || !source_value || !dependencies
                        || !config_override_value || config_override_value.ValueType() != JsonValueType::Boolean
                        || !config_json_value || config_json_value.ValueType() != JsonValueType::String)
                    {
                        valid_rows = false;
                        break;
                    }
                    row.enabled = enabled_value.GetBoolean();
                    row.has_config_override = config_override_value.GetBoolean();
                    row.config_json = Utf8(config_json_value.GetString());
                    JsonValue parsed_config{ nullptr };
                    if (row.config_json.size() > MaxProfileConfigBytes
                        || !JsonValue::TryParse(config_json_value.GetString(), parsed_config))
                    {
                        valid_rows = false;
                        break;
                    }

                    auto const kind = Utf8(source_value.GetNamedString(L"kind", L""));
                    std::optional<std::string> source_catalog_id;
                    if (kind == "local")
                    {
                        auto const filename = Utf8(source_value.GetNamedString(L"original_filename", L""));
                        auto const sha256 = Utf8(source_value.GetNamedString(L"sha256", L""));
                        if (filename.empty() || !IsSha256Hex(sha256))
                        {
                            valid_rows = false;
                            break;
                        }
                        row.source = "local\n" + filename + "\n" + sha256;
                    }
                    else if (kind == "catalog")
                    {
                        auto const catalog_id = Utf8(source_value.GetNamedString(L"catalog_id", L""));
                        if (catalog_id.empty())
                        {
                            valid_rows = false;
                            break;
                        }
                        source_catalog_id = catalog_id;
                        row.source = "catalog\n" + catalog_id;
                    }
                    else
                    {
                        valid_rows = false;
                        break;
                    }

                    for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                    {
                        auto const dependency = dependencies->GetAt(dependency_index);
                        if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                        {
                            valid_rows = false;
                            break;
                        }
                        if (!row.dependencies.empty()) row.dependencies += ", ";
                        row.dependencies += Utf8(dependency.GetString());
                    }
                    if (!valid_rows) break;

                    auto const read_optional_string = [&mod, &valid_rows](wchar_t const* name) -> std::optional<std::string>
                    {
                        auto const value = mod.GetNamedValue(name, nullptr);
                        if (!value)
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        if (value.ValueType() == JsonValueType::Null)
                        {
                            return std::nullopt;
                        }
                        if (value.ValueType() != JsonValueType::String || value.GetString().empty())
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        return Utf8(value.GetString());
                    };
                    row.pinned_version = read_optional_string(L"pinned_version");
                    row.ignored_version = read_optional_string(L"ignored_version");
                    if (!valid_rows) break;

                    auto const raw_candidate = mod.GetNamedValue(L"update_candidate", nullptr);
                    if (!raw_candidate)
                    {
                        valid_rows = false;
                        break;
                    }
                    if (!source_catalog_id)
                    {
                        if (raw_candidate.ValueType() != JsonValueType::Null)
                        {
                            valid_rows = false;
                            break;
                        }
                    }
                    else
                    {
                        if (raw_candidate.ValueType() != JsonValueType::Object)
                        {
                            valid_rows = false;
                            break;
                        }
                        auto const candidate_json = raw_candidate.GetObject();
                        ProfileModUpdateCandidate candidate;
                        auto const candidate_catalog_id = TryGetString(candidate_json, L"catalog_id");
                        auto const candidate_package_id = TryGetString(candidate_json, L"package_id");
                        auto const current_version = TryGetString(candidate_json, L"current_version");
                        auto const candidate_status = TryGetString(candidate_json, L"status");
                        auto const cache_freshness = TryGetString(candidate_json, L"cache_freshness");
                        auto const dependency_count_value = candidate_json.GetNamedValue(L"dependency_count", nullptr);
                        auto const artifact_value = candidate_json.GetNamedValue(L"artifact", nullptr);
                        auto const release_notes_value = candidate_json.GetNamedValue(L"release_notes", nullptr);
                        auto const freshness_is_valid = cache_freshness
                            && (*cache_freshness == L"fresh" || *cache_freshness == L"stale"
                                || *cache_freshness == L"clock-skew" || *cache_freshness == L"missing");
                        auto const status_is_valid = candidate_status
                            && (*candidate_status == L"available" || *candidate_status == L"up-to-date"
                                || *candidate_status == L"ignored" || *candidate_status == L"pinned"
                                || *candidate_status == L"blocked" || *candidate_status == L"metadata-unavailable");
                        if (!candidate_catalog_id || Utf8(*candidate_catalog_id) != *source_catalog_id
                            || !candidate_package_id || Utf8(*candidate_package_id) != row.package_id
                            || !current_version || Utf8(*current_version) != row.version
                            || !status_is_valid || !freshness_is_valid)
                        {
                            valid_rows = false;
                            break;
                        }
                        candidate.catalog_id = Utf8(*candidate_catalog_id);
                        candidate.package_id = Utf8(*candidate_package_id);
                        candidate.current_version = Utf8(*current_version);
                        candidate.status = Utf8(*candidate_status);
                        candidate.cache_freshness = Utf8(*cache_freshness);

                        auto const read_candidate_string = [&valid_rows](JsonObject const& object, wchar_t const* field)
                            -> std::optional<std::string>
                        {
                            auto const value = object.GetNamedValue(field, nullptr);
                            if (!value || value.ValueType() == JsonValueType::Null)
                            {
                                return std::nullopt;
                            }
                            if (value.ValueType() != JsonValueType::String || value.GetString().empty())
                            {
                                valid_rows = false;
                                return std::nullopt;
                            }
                            return Utf8(value.GetString());
                        };
                        auto const candidate_version = read_candidate_string(candidate_json, L"candidate_version");
                        (void)read_candidate_string(candidate_json, L"ignored_version");
                        auto const plan_sha256 = read_candidate_string(candidate_json, L"plan_sha256");
                        if (!valid_rows) break;
                        candidate.candidate_version = candidate_version;
                        candidate.reason_code = read_candidate_string(candidate_json, L"reason_code").value_or("");
                        if (!valid_rows) break;
                        static std::set<std::string> const valid_reason_codes{
                            "source-not-configured", "source-disabled", "catalog-refresh-required",
                            "invalid-installed-version", "invalid-pinned-version", "pinned-version-unavailable",
                            "platform-target-unavailable", "artifact-unavailable", "dependency-plan-blocked"
                        };
                        if (!candidate.reason_code.empty() && !valid_reason_codes.contains(candidate.reason_code))
                        {
                            valid_rows = false;
                            break;
                        }
                        if (release_notes_value && release_notes_value.ValueType() == JsonValueType::String)
                        {
                            candidate.release_notes = Utf8(release_notes_value.GetString());
                        }

                        if (dependency_count_value)
                        {
                            if (dependency_count_value.ValueType() != JsonValueType::Number)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const count = TryGetNonnegativeInteger(candidate_json, L"dependency_count");
                            if (!count)
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.dependency_count = *count;
                        }
                        if (artifact_value && artifact_value.ValueType() != JsonValueType::Null)
                        {
                            if (artifact_value.ValueType() != JsonValueType::Object)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const artifact_json = artifact_value.GetObject();
                            auto const filename = TryGetString(artifact_json, L"filename");
                            auto const size_bytes = TryGetPositiveInteger(artifact_json, L"size_bytes");
                            auto const sha256 = TryGetString(artifact_json, L"sha256");
                            if (!filename || filename->empty() || !size_bytes || !sha256 || !IsSha256Hex(Utf8(*sha256)))
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.artifact = ProfileModUpdateArtifact{
                                Utf8(*filename), *size_bytes, Utf8(*sha256)
                            };
                        }
                        if (release_notes_value && release_notes_value.ValueType() != JsonValueType::Null
                            && release_notes_value.ValueType() != JsonValueType::String)
                        {
                            valid_rows = false;
                            break;
                        }
                        if (candidate.status == "available"
                            && (!candidate.candidate_version || !candidate.dependency_count
                                || !candidate.artifact || !plan_sha256 || !IsSha256Hex(*plan_sha256)))
                        {
                            valid_rows = false;
                            break;
                        }
                        if (candidate.status == "available")
                        {
                            profile_update_plan_sha256.emplace(row.package_id, *plan_sha256);
                        }
                        if (candidate.status == "ignored" && !candidate.candidate_version)
                        {
                            valid_rows = false;
                            break;
                        }
                        row.update_candidate = std::move(candidate);
                    }

                    auto const raw_order_value = mod.GetNamedValue(L"load_order_index", nullptr);
                    if (!raw_order_value)
                    {
                        valid_rows = false;
                        break;
                    }
                    if (raw_order_value.ValueType() == JsonValueType::Number)
                    {
                        auto const raw_order = raw_order_value.GetNumber();
                        if (std::isfinite(raw_order) && raw_order >= 0.0
                            && std::floor(raw_order) == raw_order
                            && raw_order < static_cast<double>(std::numeric_limits<std::int64_t>::max()))
                        {
                            row.load_order_index = static_cast<std::uint64_t>(raw_order);
                        }
                        else
                        {
                            valid_rows = false;
                            break;
                        }
                    }
                    else if (raw_order_value.ValueType() != JsonValueType::Null)
                    {
                        valid_rows = false;
                        break;
                    }
                    rows.emplace_back(std::move(row));
                }
                valid_result = valid_rows;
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
        if (generation != m_profile_mod_generation)
        {
            co_return;
        }
        m_profile_mods_loading = false;
        if (!error_message.empty())
        {
            m_profile_mods.clear();
            m_profile_mod_update_plan_sha256.clear();
            m_displayed_profile_mod_indices.clear();
            m_profile_mods_profile_id.clear();
            {
                BoolGuard guard{ m_updating_profile_mods };
                ProfileModsList().Items().Clear();
            }
            auto status = Text(L"ProfileModsLoadFailedStatus") + L" " + error_message;
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }
        if (!valid_result)
        {
            m_profile_mods.clear();
            m_profile_mod_update_plan_sha256.clear();
            m_displayed_profile_mod_indices.clear();
            m_profile_mods_profile_id.clear();
            {
                BoolGuard guard{ m_updating_profile_mods };
                ProfileModsList().Items().Clear();
            }
            auto status = Text(L"ProfileModsInvalidResponseStatus");
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }

        auto const previous_revision = m_profile_mods_revision;
        auto const previous_profile_id = m_profile_mods_profile_id;
        m_profile_mods = std::move(rows);
        m_profile_mod_update_plan_sha256 = std::move(profile_update_plan_sha256);
        m_profile_mods_profile_id = std::move(profile_id);
        m_profile_mods_revision = revision;
        if (m_configuration_dirty
            && (m_configuration_profile_id != m_profile_mods_profile_id
                || m_configuration_revision != m_profile_mods_revision
                || (previous_revision != 0 && previous_revision != revision && previous_profile_id != m_profile_mods_profile_id)))
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
        }

        RebuildProfileModsList();
        auto status = m_profile_mods.empty()
            ? Text(L"ProfileModsEmptyStatus")
            : Text(L"ProfileModsLoadedStatus") + L" " + to_hstring(m_profile_mods.size());
        if (!m_profile_mod_refresh_notice.empty())
        {
            status = m_profile_mod_refresh_notice + L"\n" + status;
            m_profile_mod_refresh_notice = {};
        }
        ProfileModsStatusText().Text(status);
        auto const active_profile = ActiveProfile();
        ConfigurationProfileContextText().Text(active_profile
            ? Text(L"ConfigurationActiveProfilePrefix") + L" " + FromUtf8(active_profile->name)
            : Text(L"ConfigurationNoActiveProfileStatus"));
        RebuildConfigurationList();
        UpdateProfileModControls();
    }
}
