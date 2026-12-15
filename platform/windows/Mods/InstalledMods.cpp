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
        std::string sort_tag = "load-order";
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

        if (sort_tag == "load-order")
        {
            std::stable_sort(indices.begin(), indices.end(), [this, &compare_names](std::size_t lhs, std::size_t rhs)
            {
                auto const& left_order = m_profile_mods[lhs].load_order_index;
                auto const& right_order = m_profile_mods[rhs].load_order_index;
                if (left_order.has_value() != right_order.has_value())
                {
                    return left_order.has_value();
                }
                if (left_order && right_order && *left_order != *right_order)
                {
                    return *left_order < *right_order;
                }
                return compare_names(lhs, rhs);
            });
        }
        else if (sort_tag == "enabled")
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
        else if (sort_tag == "updates")
        {
            std::stable_sort(indices.begin(), indices.end(), [this, &compare_names](std::size_t lhs, std::size_t rhs)
            {
                bool const left_update = m_profile_mods[lhs].update_candidate
                    && m_profile_mods[lhs].update_candidate->status == "available";
                bool const right_update = m_profile_mods[rhs].update_candidate
                    && m_profile_mods[rhs].update_candidate->status == "available";
                if (left_update != right_update)
                {
                    return left_update;
                }
                return compare_names(lhs, rhs);
            });
        }
        else if (sort_tag == "conflicts")
        {
            std::stable_sort(indices.begin(), indices.end(), [this, &compare_names](std::size_t lhs, std::size_t rhs)
            {
                if (m_profile_mods[lhs].conflict_count != m_profile_mods[rhs].conflict_count)
                {
                    return m_profile_mods[lhs].conflict_count > m_profile_mods[rhs].conflict_count;
                }
                return compare_names(lhs, rhs);
            });
        }
        else
        {
            std::stable_sort(indices.begin(), indices.end(), compare_names);
        }

        auto const card_style = LookupStyle(L"WaypointCardStyle");
        auto const secondary_text_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const critical_text_style = LookupStyle(L"WaypointCriticalTextStyle");
        auto const caution_text_style = LookupStyle(L"WaypointCautionTextStyle");
        auto const accent_button_style = LookupStyle(L"AccentButtonStyle");
        auto const critical_brush = LookupThemeBrush(L"SystemFillColorCriticalBrush");
        auto const caution_brush = LookupThemeBrush(L"SystemFillColorCautionBrush");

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
                auto const source = source_kind == "local" ? Text(L"ProfileModSourceLocalShort")
                    : source_kind == "catalog" ? Text(L"ProfileModSourceCatalogShort")
                    : Text(L"ProfileModSourceUnknown");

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
                card.Padding(Thickness{ 10, 8, 10, 8 });

                Grid row_grid;
                row_grid.ColumnSpacing(10);
                ColumnDefinition check_col;
                check_col.Width(GridLengthHelper::Auto());
                ColumnDefinition info_col;
                info_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
                ColumnDefinition meta_col;
                meta_col.Width(GridLengthHelper::Auto());
                ColumnDefinition trailing_col;
                trailing_col.Width(GridLengthHelper::Auto());
                row_grid.ColumnDefinitions().Append(check_col);
                row_grid.ColumnDefinitions().Append(info_col);
                row_grid.ColumnDefinitions().Append(meta_col);
                row_grid.ColumnDefinitions().Append(trailing_col);

                // Col 0: Multi-select CheckBox
                CheckBox select_box;
                select_box.MinWidth(0.0);
                select_box.Padding(Thickness{ 0, 0, 0, 0 });
                select_box.VerticalAlignment(VerticalAlignment::Center);
                select_box.IsChecked(m_checked_profile_mods.contains(package_id));
                AutomationProperties::SetName(select_box, Text(L"ProfileModSelectCheckboxPrefix") + L" " + FromUtf8(package_id));
                select_box.Checked([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        if (self->m_updating_profile_mods) return;
                        self->m_checked_profile_mods.insert(package_id);
                        self->UpdateProfileModsBulkBar();
                    }
                });
                select_box.Unchecked([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        if (self->m_updating_profile_mods) return;
                        self->m_checked_profile_mods.erase(package_id);
                        self->UpdateProfileModsBulkBar();
                    }
                });
                Grid::SetColumn(select_box, 0);
                row_grid.Children().Append(select_box);

                // Col 1: 2-line center (Bold name + smart 1-line subtitle)
                StackPanel info_panel;
                info_panel.Spacing(2);
                info_panel.VerticalAlignment(VerticalAlignment::Center);

                TextBlock title;
                title.Text(FromUtf8(mod.package_id));
                title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                title.TextTrimming(TextTrimming::CharacterEllipsis);
                title.MaxLines(1);
                info_panel.Children().Append(title);

                TextBlock subtitle;
                subtitle.MaxLines(1);
                subtitle.TextTrimming(TextTrimming::CharacterEllipsis);
                if (m_mods_with_missing_deps.contains(mod.package_id))
                {
                    subtitle.Text(Text(L"ProfileModMissingDependencySubtitle"));
                    if (critical_text_style) subtitle.Style(critical_text_style);
                }
                else if (mod.conflict_count > 0)
                {
                    auto conflict_text = FormatCount(Text(L"ProfileModConflictsSubtitle"), mod.conflict_count);
                    if (!mod.conflicting_packages.empty())
                    {
                        conflict_text = conflict_text + L" · " + FromUtf8(mod.conflicting_packages.front());
                    }
                    subtitle.Text(conflict_text);
                    if (critical_text_style) subtitle.Style(critical_text_style);
                }
                else if (m_mods_with_disabled_deps.contains(mod.package_id))
                {
                    subtitle.Text(Text(L"ProfileModDisabledDependencySubtitle"));
                    if (caution_text_style) subtitle.Style(caution_text_style);
                }
                else
                {
                    auto metadata = source;
                    if (mod.load_order_index)
                    {
                        metadata = metadata + L" · #" + to_hstring(*mod.load_order_index + 1);
                    }
                    subtitle.Text(metadata);
                    if (secondary_text_style) subtitle.Style(secondary_text_style);
                }
                info_panel.Children().Append(subtitle);
                Grid::SetColumn(info_panel, 1);
                row_grid.Children().Append(info_panel);

                // Col 2: Version + compact icon glyphs + optional Update button
                StackPanel meta_panel;
                meta_panel.Orientation(Orientation::Horizontal);
                meta_panel.Spacing(6);
                meta_panel.VerticalAlignment(VerticalAlignment::Center);

                TextBlock version_text;
                version_text.Text(FromUtf8(mod.version));
                version_text.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
                if (secondary_text_style) version_text.Style(secondary_text_style);
                version_text.VerticalAlignment(VerticalAlignment::Center);
                meta_panel.Children().Append(version_text);

                if (mod.pinned_version)
                {
                    FontIcon pin_icon;
                    pin_icon.Glyph(L"\uE718");
                    pin_icon.FontSize(13.0);
                    pin_icon.VerticalAlignment(VerticalAlignment::Center);
                    ToolTipService::SetToolTip(
                        pin_icon,
                        winrt::box_value(Text(L"ProfileModPinnedBadge") + L": " + FromUtf8(*mod.pinned_version)));
                    meta_panel.Children().Append(pin_icon);
                }
                if (mod.ignored_version)
                {
                    FontIcon ignore_icon;
                    ignore_icon.Glyph(L"\uE711");
                    ignore_icon.FontSize(13.0);
                    ignore_icon.VerticalAlignment(VerticalAlignment::Center);
                    ToolTipService::SetToolTip(
                        ignore_icon,
                        winrt::box_value(Text(L"ProfileModIgnoredBadge") + L": " + FromUtf8(*mod.ignored_version)));
                    meta_panel.Children().Append(ignore_icon);
                }
                if (m_mods_with_missing_deps.contains(mod.package_id))
                {
                    FontIcon dep_error_icon;
                    dep_error_icon.Glyph(L"\uE783");
                    dep_error_icon.FontSize(13.0);
                    dep_error_icon.VerticalAlignment(VerticalAlignment::Center);
                    if (critical_brush) dep_error_icon.Foreground(critical_brush);
                    ToolTipService::SetToolTip(
                        dep_error_icon,
                        winrt::box_value(Text(L"ProfileModMissingDependencySubtitle")));
                    meta_panel.Children().Append(dep_error_icon);
                }
                else if (m_mods_with_disabled_deps.contains(mod.package_id))
                {
                    FontIcon dep_warn_icon;
                    dep_warn_icon.Glyph(L"\uE7BA");
                    dep_warn_icon.FontSize(13.0);
                    dep_warn_icon.VerticalAlignment(VerticalAlignment::Center);
                    if (caution_brush) dep_warn_icon.Foreground(caution_brush);
                    ToolTipService::SetToolTip(
                        dep_warn_icon,
                        winrt::box_value(Text(L"ProfileModDisabledDependencySubtitle")));
                    meta_panel.Children().Append(dep_warn_icon);
                }
                if (mod.conflict_count > 0)
                {
                    FontIcon conflict_icon;
                    conflict_icon.Glyph(L"\uE7BA");
                    conflict_icon.FontSize(13.0);
                    conflict_icon.VerticalAlignment(VerticalAlignment::Center);
                    if (critical_brush) conflict_icon.Foreground(critical_brush);
                    ToolTipService::SetToolTip(
                        conflict_icon,
                        winrt::box_value(FormatCount(Text(L"ProfileModConflictsSubtitle"), mod.conflict_count)));
                    meta_panel.Children().Append(conflict_icon);
                }

                if (mod.update_candidate && mod.update_candidate->status == "available"
                    && mod.update_candidate->candidate_version)
                {
                    Button update_button;
                    if (accent_button_style) update_button.Style(accent_button_style);
                    update_button.Padding(Thickness{ 8, 3, 8, 3 });
                    update_button.FontSize(12.0);
                    update_button.Content(winrt::box_value(Text(L"ProfileModUpdateShortButton")));
                    update_button.Tag(winrt::box_value(FromUtf8(mod.package_id)));
                    ToolTipService::SetToolTip(
                        update_button,
                        winrt::box_value(Text(L"ProfileModUpdateAvailableLabel") + L": " + FromUtf8(*mod.update_candidate->candidate_version)));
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
                    meta_panel.Children().Append(update_button);
                }

                Grid::SetColumn(meta_panel, 2);
                row_grid.Children().Append(meta_panel);

                // Col 3: Trailing ToggleSwitch (empty OnContent/OffContent) + "..." MenuFlyout
                StackPanel trailing_panel;
                trailing_panel.Orientation(Orientation::Horizontal);
                trailing_panel.Spacing(6);
                trailing_panel.VerticalAlignment(VerticalAlignment::Center);

                ToggleSwitch enabled_toggle;
                enabled_toggle.IsOn(mod.enabled);
                enabled_toggle.OnContent(winrt::box_value(winrt::hstring{}));
                enabled_toggle.OffContent(winrt::box_value(winrt::hstring{}));
                enabled_toggle.MinWidth(0.0);
                enabled_toggle.VerticalAlignment(VerticalAlignment::Center);
                enabled_toggle.Tag(winrt::box_value(hstring(L"mod-enabled-toggle")));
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
                        self->EnqueueProfileModToggle(package_id, toggle.IsOn());
                    }
                });
                trailing_panel.Children().Append(enabled_toggle);

                auto const order_pos = std::find(m_profile_load_order.begin(), m_profile_load_order.end(), package_id);
                bool const in_order = order_pos != m_profile_load_order.end();
                std::size_t const order_idx = in_order
                    ? static_cast<std::size_t>(std::distance(m_profile_load_order.begin(), order_pos))
                    : std::size_t{ 0 };
                bool const can_move_up = in_order && order_idx > 0;
                bool const can_move_down = in_order && (order_idx + 1U) < m_profile_load_order.size();

                MenuFlyout row_menu;
                row_menu.Opening([weak = get_weak(), can_move_up, can_move_down](IInspectable const& sender, IInspectable const&)
                {
                    if (auto self = weak.get())
                    {
                        auto const busy = self->m_profile_mods_loading || self->m_profile_mod_operation_running
                            || self->IsModToggleBusy() || self->m_profile_folder_sync_running
                            || self->m_deployment_operation_running
                            || self->m_profile_mod_update_confirmation_open || self->m_catalog_operation_running
                            || self->m_catalog_package_operation_running || self->m_catalog_package_confirmation_open;
                        if (auto const flyout = sender.try_as<MenuFlyout>())
                        {
                            for (auto const& menu_item : flyout.Items())
                            {
                                if (auto const item = menu_item.try_as<MenuFlyoutItem>(); item && item.Tag())
                                {
                                    auto const tag = unbox_value<hstring>(item.Tag());
                                    if (tag == L"move-up") item.IsEnabled(!busy && can_move_up);
                                    else if (tag == L"move-down") item.IsEnabled(!busy && can_move_down);
                                    else item.IsEnabled(!busy);
                                }
                            }
                        }
                    }
                });

                MenuFlyoutItem inspect_item;
                inspect_item.Text(Text(L"ProfileModMenuInspectLabel"));
                inspect_item.Icon(SymbolIcon(Symbol::List));
                inspect_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->OpenProfileModInspector(package_id);
                    }
                });
                row_menu.Items().Append(inspect_item);

                MenuFlyoutItem move_up_item;
                move_up_item.Text(Text(L"ProfileModMenuMoveUpLabel"));
                FontIcon up_icon;
                up_icon.Glyph(L"\uE74A");
                move_up_item.Icon(up_icon);
                move_up_item.Tag(winrt::box_value(hstring(L"move-up")));
                move_up_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ReorderProfileModAsync(package_id, -1);
                    }
                });
                row_menu.Items().Append(move_up_item);

                MenuFlyoutItem move_down_item;
                move_down_item.Text(Text(L"ProfileModMenuMoveDownLabel"));
                FontIcon down_icon;
                down_icon.Glyph(L"\uE74B");
                move_down_item.Icon(down_icon);
                move_down_item.Tag(winrt::box_value(hstring(L"move-down")));
                move_down_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->ReorderProfileModAsync(package_id, 1);
                    }
                });
                row_menu.Items().Append(move_down_item);

                row_menu.Items().Append(MenuFlyoutSeparator{});

                MenuFlyoutItem pin_item;
                pin_item.Text(Text(L"ProfileModMenuPinLabel"));
                pin_item.Icon(SymbolIcon(Symbol::Pin));
                pin_item.Tag(winrt::box_value(hstring(L"mutating")));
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
                    clear_pin_item.Tag(winrt::box_value(hstring(L"mutating")));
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
                ignore_item.Tag(winrt::box_value(hstring(L"mutating")));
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
                    clear_ignore_item.Tag(winrt::box_value(hstring(L"mutating")));
                    clear_ignore_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                    {
                        if (auto self = weak.get())
                        {
                            self->RunProfileModActionForPackageAsync(package_id, "clear-ignore");
                        }
                    });
                    row_menu.Items().Append(clear_ignore_item);
                }

                MenuFlyoutItem edit_config_item;
                edit_config_item.Text(Text(L"ProfileModMenuEditConfigLabel"));
                edit_config_item.Icon(SymbolIcon(Symbol::Edit));
                edit_config_item.Click([weak = get_weak(), package_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->OpenConfigurationForPackage(package_id);
                    }
                });
                row_menu.Items().Append(edit_config_item);

                row_menu.Items().Append(MenuFlyoutSeparator{});

                MenuFlyoutItem remove_item;
                remove_item.Text(Text(L"ProfileModMenuRemoveLabel"));
                remove_item.Icon(SymbolIcon(Symbol::Delete));
                remove_item.Tag(winrt::box_value(hstring(L"mutating")));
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
                more_button.Padding(Thickness{ 6, 4, 6, 4 });
                AutomationProperties::SetName(
                    more_button,
                    Text(L"ProfileModMoreActionsAutomationName") + L" " + FromUtf8(mod.package_id));
                ToolTipService::SetToolTip(more_button, winrt::box_value(Text(L"ProfileModMoreActionsAutomationName")));
                trailing_panel.Children().Append(more_button);

                Grid::SetColumn(trailing_panel, 3);
                row_grid.Children().Append(trailing_panel);

                card.Child(row_grid);

                ListViewItem item;
                item.Content(card);
                item.Tag(winrt::box_value(FromUtf8(mod.package_id)));
                item.HorizontalContentAlignment(HorizontalAlignment::Stretch);
                item.Padding(Thickness{ 0, 3, 0, 3 });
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

        UpdateProfileModInspector();
        UpdateProfileModsBulkBar();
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
        std::vector<std::string> load_order;
        std::vector<ProfileFileConflictRow> file_conflicts;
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
                if (auto const order_arr = TryGetArray(result, L"load_order"))
                {
                    load_order.reserve(order_arr->Size());
                    for (std::uint32_t i = 0; i < order_arr->Size(); ++i)
                    {
                        if (order_arr->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            load_order.emplace_back(Utf8(order_arr->GetStringAt(i)));
                        }
                    }
                }
                if (auto const conflicts_arr = TryGetArray(result, L"file_conflicts"))
                {
                    file_conflicts.reserve(conflicts_arr->Size());
                    for (std::uint32_t i = 0; i < conflicts_arr->Size(); ++i)
                    {
                        if (conflicts_arr->GetAt(i).ValueType() != JsonValueType::Object) continue;
                        auto const conflict_obj = conflicts_arr->GetObjectAt(i);
                        ProfileFileConflictRow conflict_row;
                        conflict_row.relative_path = Utf8(conflict_obj.GetNamedString(L"relative_path", L""));
                        conflict_row.winning_package_id = Utf8(conflict_obj.GetNamedString(L"winning_package_id", L""));
                        conflict_row.identical_content = conflict_obj.GetNamedBoolean(L"identical_content", false);
                        if (auto const pkgs = TryGetArray(conflict_obj, L"packages"))
                        {
                            for (std::uint32_t j = 0; j < pkgs->Size(); ++j)
                            {
                                if (pkgs->GetAt(j).ValueType() == JsonValueType::String)
                                {
                                    conflict_row.packages.emplace_back(Utf8(pkgs->GetStringAt(j)));
                                }
                            }
                        }
                        if (!conflict_row.relative_path.empty())
                        {
                            file_conflicts.emplace_back(std::move(conflict_row));
                        }
                    }
                }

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
                    row.conflict_count = TryGetUnsigned(mod, L"conflict_count").value_or(0);
                    if (auto const peers = TryGetArray(mod, L"conflicting_packages"))
                    {
                        row.conflicting_packages.reserve(peers->Size());
                        for (std::uint32_t p = 0; p < peers->Size(); ++p)
                        {
                            if (peers->GetAt(p).ValueType() == JsonValueType::String)
                            {
                                row.conflicting_packages.emplace_back(Utf8(peers->GetStringAt(p)));
                            }
                        }
                    }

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
                        auto const sha256_opt = TryGetString(source_value, L"sha256");
                        auto const sha256 = sha256_opt ? Utf8(*sha256_opt) : std::string{};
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
                        auto dependency_id = Utf8(dependency.GetString());
                        if (!row.dependencies.empty()) row.dependencies += ", ";
                        row.dependencies += dependency_id;
                        row.dependency_ids.emplace_back(std::move(dependency_id));
                    }
                    if (!valid_rows) break;

                    auto const read_optional_string = [&mod, &valid_rows](wchar_t const* name) -> std::optional<std::string>
                    {
                        auto const opt_val = mod.GetNamedValue(name, nullptr);
                        if (!opt_val)
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        if (opt_val.ValueType() == JsonValueType::Null)
                        {
                            return std::nullopt;
                        }
                        if (opt_val.ValueType() != JsonValueType::String || opt_val.GetString().empty())
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        return Utf8(opt_val.GetString());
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
                            auto const field_val = object.GetNamedValue(field, nullptr);
                            if (!field_val || field_val.ValueType() == JsonValueType::Null)
                            {
                                return std::nullopt;
                            }
                            if (field_val.ValueType() != JsonValueType::String || field_val.GetString().empty())
                            {
                                valid_rows = false;
                                return std::nullopt;
                            }
                            return Utf8(field_val.GetString());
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
                            auto const sha256_value = artifact_json.GetNamedValue(L"sha256", nullptr);
                            auto const checksum_status = TryGetString(artifact_json, L"checksum_status");
                            std::optional<std::string> parsed_sha256;
                            if (sha256_value && sha256_value.ValueType() == JsonValueType::String)
                            {
                                auto sha = Utf8(sha256_value.GetString());
                                if (!IsSha256Hex(sha))
                                {
                                    valid_rows = false;
                                    break;
                                }
                                parsed_sha256 = std::move(sha);
                            }
                            else if (sha256_value && sha256_value.ValueType() != JsonValueType::Null)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const checksum_status_str = checksum_status
                                ? Utf8(*checksum_status)
                                : (parsed_sha256 ? std::string("verified") : std::string("computed-on-download"));
                            if (!filename || filename->empty() || !size_bytes
                                || (!parsed_sha256 && checksum_status_str != "computed-on-download"))
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.artifact = ProfileModUpdateArtifact{
                                Utf8(*filename), *size_bytes, std::move(parsed_sha256), checksum_status_str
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
        if (!error_message.empty() || !valid_result)
        {
            m_profile_mods.clear();
            m_profile_load_order.clear();
            m_profile_file_conflicts.clear();
            m_profile_health.reset();
            m_checked_profile_mods.clear();
            m_mods_with_missing_deps.clear();
            m_mods_with_disabled_deps.clear();
            m_profile_mod_update_plan_sha256.clear();
            m_displayed_profile_mod_indices.clear();
            m_profile_mods_profile_id.clear();
            {
                BoolGuard guard{ m_updating_profile_mods };
                ProfileModsList().Items().Clear();
            }
            auto status = !error_message.empty()
                ? Text(L"ProfileModsLoadFailedStatus") + L" " + error_message
                : Text(L"ProfileModsInvalidResponseStatus");
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            if (HasUnsavedConfigurationChanges())
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            UpdateProfileHealthBadge();
            UpdateProfileModInspector();
            UpdateProfileModsBulkBar();
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }

        auto const previous_revision = m_profile_mods_revision;
        auto const previous_profile_id = m_profile_mods_profile_id;
        m_profile_mods = std::move(rows);
        m_profile_load_order = std::move(load_order);
        m_profile_file_conflicts = std::move(file_conflicts);
        m_profile_mod_update_plan_sha256 = std::move(profile_update_plan_sha256);
        m_profile_mods_profile_id = profile_id;
        m_profile_mods_revision = revision;

        // Prune checked IDs no longer in profile
        std::set<std::string> present_ids;
        for (auto const& row : m_profile_mods) present_ids.insert(row.package_id);
        for (auto it = m_checked_profile_mods.begin(); it != m_checked_profile_mods.end(); )
        {
            if (!present_ids.contains(*it)) it = m_checked_profile_mods.erase(it);
            else ++it;
        }

        if (HasUnsavedConfigurationChanges()
            && (m_configuration_profile_id != m_profile_mods_profile_id
                || m_configuration_revision != m_profile_mods_revision
                || (previous_revision != 0 && previous_revision != revision && previous_profile_id != m_profile_mods_profile_id)))
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
        }

        RebuildProfileModsList();
        UpdateModsHeroHeader();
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

        auto const health_generation = ++m_profile_health_generation;
        RefreshProfileHealthAsync(m_profile_mods_profile_id, health_generation);
        RefreshDeploymentStatus();
    }

    winrt::fire_and_forget MainWindow::RefreshProfileHealthAsync(
        std::string profile_id,
        std::uint64_t generation,
        bool refresh_on_conflict_mismatch)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || profile_id.empty())
        {
            co_return;
        }
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"analyze-profile-health");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        std::optional<ProfileHealthReport> report;
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            ProfileHealthReport parsed;
            parsed.profile_id = Utf8(result.GetNamedString(L"profile_id", L""));
            parsed.revision = TryGetUnsigned(result, L"revision").value_or(0);
            parsed.status = Utf8(result.GetNamedString(L"status", L"healthy"));
            parsed.error_count = TryGetUnsigned(result, L"error_count").value_or(0);
            parsed.warning_count = TryGetUnsigned(result, L"warning_count").value_or(0);
            parsed.file_conflict_count = TryGetUnsigned(result, L"file_conflict_count").value_or(0);
            parsed.missing_dependency_count = TryGetUnsigned(result, L"missing_dependency_count").value_or(0);
            parsed.disabled_dependency_count = TryGetUnsigned(result, L"disabled_dependency_count").value_or(0);
            parsed.update_available_count = TryGetUnsigned(result, L"update_available_count").value_or(0);
            if (auto const issues = TryGetArray(result, L"issues"))
            {
                parsed.issues.reserve(issues->Size());
                for (std::uint32_t i = 0; i < issues->Size(); ++i)
                {
                    if (issues->GetAt(i).ValueType() != JsonValueType::Object) continue;
                    auto const item = issues->GetObjectAt(i);
                    ProfileHealthIssueRow row;
                    row.severity = Utf8(item.GetNamedString(L"severity", L"info"));
                    row.code = Utf8(item.GetNamedString(L"code", L""));
                    if (auto const pkg = TryGetString(item, L"package_id"); pkg && !pkg->empty())
                    {
                        row.package_id = Utf8(*pkg);
                    }
                    if (auto const related = TryGetArray(item, L"related_packages"))
                    {
                        for (std::uint32_t j = 0; j < related->Size(); ++j)
                        {
                            if (related->GetAt(j).ValueType() == JsonValueType::String)
                            {
                                row.related_packages.emplace_back(Utf8(related->GetStringAt(j)));
                            }
                        }
                    }
                    row.detail = Utf8(item.GetNamedString(L"detail", L""));
                    if (auto const fix = TryGetString(item, L"fixable_action"); fix && !fix->empty())
                    {
                        row.fixable_action = Utf8(*fix);
                    }
                    parsed.issues.emplace_back(std::move(row));
                }
            }
            if (parsed.profile_id == profile_id)
            {
                report = std::move(parsed);
            }
        }
        catch (...)
        {
            co_return;
        }

        co_await ui_thread;
        if (generation != m_profile_health_generation || m_profile_mods_profile_id != profile_id)
        {
            co_return;
        }
        m_profile_health = std::move(report);
        std::set<std::string> new_missing;
        std::set<std::string> new_disabled;
        if (m_profile_health)
        {
            for (auto const& issue : m_profile_health->issues)
            {
                if (!issue.package_id) continue;
                if (issue.code == "missing-dependency") new_missing.insert(*issue.package_id);
                else if (issue.code == "disabled-dependency") new_disabled.insert(*issue.package_id);
            }
        }
        bool const indicators_changed = (new_missing != m_mods_with_missing_deps)
            || (new_disabled != m_mods_with_disabled_deps);
        m_mods_with_missing_deps = std::move(new_missing);
        m_mods_with_disabled_deps = std::move(new_disabled);
        UpdateProfileHealthBadge();
        if (refresh_on_conflict_mismatch && m_profile_health
            && !m_profile_mods_loading && !m_profile_mod_operation_running && !IsModToggleBusy())
        {
            auto const local_non_identical_conflicts = static_cast<std::uint64_t>(std::count_if(
                m_profile_file_conflicts.begin(),
                m_profile_file_conflicts.end(),
                [](auto const& conflict) { return !conflict.identical_content; }));
            if (m_profile_health->file_conflict_count != local_non_identical_conflicts)
            {
                BeginProfileModsRefresh();
                co_return;
            }
        }
        if (indicators_changed)
        {
            RebuildProfileModsList();
        }
    }
}
