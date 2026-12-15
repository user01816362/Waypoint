#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshCatalogs(hstring completion_status, bool rerun_search)
    {
        if (!m_core)
        {
            CatalogOperationStatusText().Text(Text(L"CoreUnavailableStatus"));
            return;
        }
        auto const generation = ++m_catalogs_generation;
        RefreshCatalogsAsync(generation, std::move(completion_status), rerun_search);
        LoadCatalogPresetsAsync();
    }

    winrt::fire_and_forget MainWindow::LoadCatalogPresetsAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        winrt::apartment_context ui_thread;
        std::vector<CatalogPresetRow> presets;
        auto command = MakeCommand(L"list-catalog-presets");
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            if (auto const list = TryGetArray(response, L"presets"))
            {
                presets.reserve(list->Size());
                for (std::uint32_t i = 0; i < list->Size(); ++i)
                {
                    if (list->GetAt(i).ValueType() != JsonValueType::Object) continue;
                    auto const item = list->GetObjectAt(i);
                    CatalogPresetRow row;
                    row.id = Utf8(TryGetString(item, L"id").value_or(hstring{}));
                    row.name = Utf8(TryGetString(item, L"name").value_or(hstring{}));
                    row.community_slug = Utf8(TryGetString(item, L"community_slug").value_or(hstring{}));
                    row.game_id = Utf8(TryGetString(item, L"game_id").value_or(hstring{}));
                    row.index_url = Utf8(TryGetString(item, L"index_url").value_or(hstring{}));
                    row.catalog_format = Utf8(TryGetString(item, L"catalog_format").value_or(hstring{ L"thunderstore-v1" }));
                    row.already_added = item.GetNamedBoolean(L"already_added", false);
                    if (!row.id.empty() && !row.name.empty() && !row.index_url.empty())
                    {
                        presets.emplace_back(std::move(row));
                    }
                }
            }
        }
        catch (...)
        {
            co_return;
        }

        co_await ui_thread;
        m_catalog_presets = std::move(presets);
    }

    void MainWindow::CommunityCatalogPresetsFlyout_Opening(IInspectable const&, IInspectable const&)
    {
        if (!CommunityCatalogPresetsFlyout())
        {
            return;
        }
        CommunityCatalogPresetsFlyout().Items().Clear();
        if (m_catalog_presets.empty())
        {
            MenuFlyoutItem loading_item;
            loading_item.Text(Text(L"CatalogPresetsLoadingLabel"));
            loading_item.IsEnabled(false);
            CommunityCatalogPresetsFlyout().Items().Append(loading_item);
            LoadCatalogPresetsAsync();
            return;
        }

        auto const busy = m_catalog_operation_running || m_catalog_package_operation_running
            || m_catalog_package_confirmation_open || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open;

        for (auto const& preset : m_catalog_presets)
        {
            MenuFlyoutItem item;
            item.Text(FromUtf8(preset.name));
            if (preset.already_added)
            {
                item.Icon(SymbolIcon(Symbol::Accept));
                item.IsEnabled(false);
            }
            else
            {
                item.Icon(SymbolIcon(Symbol::Add));
                item.IsEnabled(!busy);
                auto const preset_copy = preset;
                item.Click([weak = get_weak(), preset_copy](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->PromptAddCatalogDialogAsync(preset_copy);
                    }
                });
            }
            CommunityCatalogPresetsFlyout().Items().Append(item);
        }
    }

    winrt::fire_and_forget MainWindow::RefreshCatalogsAsync(
        std::uint64_t generation,
        hstring completion_status,
        bool rerun_search)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            CatalogOperationStatusText().Text(Text(L"CoreUnavailableStatus"));
            co_return;
        }

        auto selected_source_id = std::string{};
        if (CatalogSearchSourceCombo().SelectedIndex() > 0)
        {
            auto const selected = CatalogSearchSourceCombo().SelectedItem().try_as<ComboBoxItem>();
            if (selected && selected.Tag())
            {
                selected_source_id = Utf8(unbox_value<hstring>(selected.Tag()));
            }
        }

        winrt::apartment_context ui_thread;
        std::vector<CatalogRow> rows;
        bool valid_response{};
        hstring error_message;

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(MakeCommand(L"list-catalogs")).GetObject();
            auto const catalog_values = TryGetArray(response, L"catalogs");
            if (catalog_values)
            {
                valid_response = true;
                rows.reserve(catalog_values->Size());
                for (std::uint32_t index = 0; index < catalog_values->Size(); ++index)
                {
                    auto const value = catalog_values->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const source = value.GetObject();
                    CatalogRow row;
                    row.id = Utf8(TryGetString(source, L"id").value_or(hstring{}));
                    row.name = Utf8(TryGetString(source, L"name").value_or(hstring{}));
                    row.index_url = Utf8(TryGetString(source, L"index_url").value_or(hstring{}));
                    row.origin = Utf8(TryGetString(source, L"origin").value_or(hstring{}));
                    row.format = Utf8(TryGetString(source, L"format").value_or(hstring{ L"waypoint-v1" }));
                    row.freshness = Utf8(TryGetString(source, L"freshness").value_or(hstring{}));
                    row.last_refresh_status = Utf8(TryGetString(source, L"last_refresh_status").value_or(hstring{}));
                    auto const last_refresh_attempt = source.GetNamedValue(L"last_refresh_attempt_at_unix_seconds", nullptr);
                    auto const last_refresh_error = source.GetNamedValue(L"last_refresh_error_code", nullptr);
                    if (!last_refresh_attempt || !last_refresh_error)
                    {
                        continue;
                    }
                    if (last_refresh_attempt.ValueType() == JsonValueType::Number)
                    {
                        row.last_refresh_attempt_at_unix_seconds = TryGetUnsigned(source, L"last_refresh_attempt_at_unix_seconds");
                        if (!row.last_refresh_attempt_at_unix_seconds)
                        {
                            continue;
                        }
                    }
                    else if (last_refresh_attempt.ValueType() != JsonValueType::Null)
                    {
                        continue;
                    }
                    if (last_refresh_error.ValueType() == JsonValueType::String)
                    {
                        row.last_refresh_error_code = Utf8(last_refresh_error.GetString());
                    }
                    else if (last_refresh_error.ValueType() != JsonValueType::Null)
                    {
                        continue;
                    }
                    auto const enabled = source.GetNamedValue(L"enabled", nullptr);
                    if (!enabled || enabled.ValueType() != JsonValueType::Boolean
                        || !TryGetNullableUnsigned(source, L"cached_package_count", row.cached_package_count)
                        || !TryGetNullableUnsigned(source, L"fetched_at_unix_seconds", row.fetched_at_unix_seconds))
                    {
                        continue;
                    }
                    row.enabled = enabled.GetBoolean();
                    auto const has_refresh_attempt = row.last_refresh_attempt_at_unix_seconds.has_value();
                    auto const has_refresh_error = !row.last_refresh_error_code.empty();
                    if (row.id.empty() || row.name.empty() || !row.index_url.starts_with("https://")
                        || (row.origin != "included" && row.origin != "user-added")
                        || (row.format != "waypoint-v1" && row.format != "thunderstore-v1")
                        || (row.freshness != "missing" && row.freshness != "fresh"
                            && row.freshness != "stale" && row.freshness != "clock-skew")
                        || (row.last_refresh_status != "not-checked" && row.last_refresh_status != "running"
                            && row.last_refresh_status != "succeeded" && row.last_refresh_status != "failed")
                        || (row.cached_package_count.has_value() != row.fetched_at_unix_seconds.has_value())
                        || ((row.freshness == "missing") != !row.cached_package_count.has_value())
                        || ((row.last_refresh_status == "not-checked") == has_refresh_attempt)
                        || ((row.last_refresh_status == "failed") != has_refresh_error))
                    {
                        continue;
                    }
                    rows.emplace_back(std::move(row));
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
        if (generation != m_catalogs_generation)
        {
            co_return;
        }
        if (!error_message.empty())
        {
            UpdateCatalogControls();
            CatalogOperationStatusText().Text(Text(L"CatalogLoadFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            UpdateCatalogControls();
            CatalogOperationStatusText().Text(Text(L"CatalogListInvalidStatus"));
            co_return;
        }

        m_updating_catalogs = true;
        m_catalogs = std::move(rows);
        CatalogSearchSourceCombo().Items().Clear();
        ComboBoxItem all_catalogs;
        all_catalogs.Content(winrt::box_value(Text(L"AllCatalogsOptionLabel")));
        CatalogSearchSourceCombo().Items().Append(all_catalogs);

        for (auto const& row : m_catalogs)
        {
            if (row.enabled)
            {
                ComboBoxItem source_item;
                source_item.Content(winrt::box_value(FromUtf8(row.name)));
                source_item.Tag(box_value(FromUtf8(row.id)));
                CatalogSearchSourceCombo().Items().Append(source_item);
            }
        }

        CatalogSearchSourceCombo().SelectedIndex(0);
        for (std::size_t index = 1; index < CatalogSearchSourceCombo().Items().Size(); ++index)
        {
            auto const item = CatalogSearchSourceCombo().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ComboBoxItem>();
            if (item && item.Tag() && Utf8(unbox_value<hstring>(item.Tag())) == selected_source_id)
            {
                CatalogSearchSourceCombo().SelectedIndex(static_cast<int>(index));
                break;
            }
        }
        RebuildCatalogSourcesList();
        m_updating_catalogs = false;
        UpdateCatalogControls();
        if (!completion_status.empty())
        {
            CatalogOperationStatusText().Text(completion_status);
        }
        else if (m_catalogs.empty())
        {
            CatalogOperationStatusText().Text(Text(L"CatalogsEmptyStatus"));
        }
        else
        {
            CatalogOperationStatusText().Text(FormatCount(Text(L"CatalogsLoadedStatus"), m_catalogs.size()));
        }
        if (rerun_search && m_catalog_search_has_run)
        {
            BeginCatalogSearch();
        }
    }

    void MainWindow::RebuildCatalogSourcesList()
    {
        if (!CatalogSourcesList())
        {
            return;
        }
        CatalogSourcesList().Items().Clear();
        auto const card_style = LookupStyle(L"WaypointCardStyle");
        auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
        auto const secondary_text_style = LookupStyle(L"WaypointSecondaryTextStyle");

        auto const busy = m_catalog_operation_running || m_catalog_package_operation_running
            || m_profile_mod_operation_running || IsModToggleBusy()
            || m_profile_folder_sync_running || m_profile_mod_update_confirmation_open;

        for (auto const& row : m_catalogs)
        {
            auto const catalog_id = row.id;

            Border card;
            if (card_style) card.Style(card_style);
            card.Padding(Thickness{ 14, 10, 14, 10 });

            Grid row_grid;
            row_grid.ColumnSpacing(12);
            ColumnDefinition info_col;
            info_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
            ColumnDefinition actions_col;
            actions_col.Width(GridLengthHelper::Auto());
            row_grid.ColumnDefinitions().Append(info_col);
            row_grid.ColumnDefinitions().Append(actions_col);

            StackPanel info_stack;
            info_stack.Spacing(4);
            info_stack.VerticalAlignment(VerticalAlignment::Center);

            StackPanel header_row;
            header_row.Orientation(Orientation::Horizontal);
            header_row.Spacing(8);

            TextBlock name_text;
            name_text.Text(FromUtf8(row.name));
            name_text.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            name_text.VerticalAlignment(VerticalAlignment::Center);
            header_row.Children().Append(name_text);

            Border format_pill;
            if (muted_badge_style) format_pill.Style(muted_badge_style);
            TextBlock format_text;
            format_text.Text(row.format == "thunderstore-v1"
                ? Text(L"CatalogFormatThunderstoreBadge")
                : Text(L"CatalogFormatWaypointBadge"));
            if (secondary_text_style) format_text.Style(secondary_text_style);
            format_pill.Child(format_text);
            header_row.Children().Append(format_pill);

            if (row.origin == "included")
            {
                Border origin_pill;
                if (muted_badge_style) origin_pill.Style(muted_badge_style);
                TextBlock origin_text;
                origin_text.Text(Text(L"CatalogOriginIncluded"));
                if (secondary_text_style) origin_text.Style(secondary_text_style);
                origin_pill.Child(origin_text);
                header_row.Children().Append(origin_pill);
            }
            info_stack.Children().Append(header_row);

            auto const freshness = row.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
                : row.freshness == "stale" ? Text(L"CatalogFreshnessStale")
                : row.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
                : row.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
            auto const package_count = row.cached_package_count
                ? FormatCount(Text(L"CatalogCachedPackageCount"), *row.cached_package_count)
                : Text(L"CatalogNoCachedPackages");
            auto meta = freshness + L" · " + package_count;
            if (row.fetched_at_unix_seconds)
            {
                auto const ts = FormatUtcTimestamp(*row.fetched_at_unix_seconds);
                if (!ts.empty()) meta = meta + L" · " + hstring(ts);
            }
            if (row.last_refresh_status == "failed" && !row.last_refresh_error_code.empty())
            {
                meta = meta + L" · " + Text(L"CatalogRefreshSessionFailed") + L" (" + FromUtf8(row.last_refresh_error_code) + L")";
            }

            TextBlock meta_text;
            meta_text.Text(meta);
            if (secondary_text_style) meta_text.Style(secondary_text_style);
            info_stack.Children().Append(meta_text);

            TextBlock url_text;
            url_text.Text(FromUtf8(row.index_url));
            url_text.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
            url_text.FontSize(11.0);
            if (secondary_text_style) url_text.Style(secondary_text_style);
            url_text.TextTrimming(TextTrimming::CharacterEllipsis);
            url_text.MaxLines(1);
            info_stack.Children().Append(url_text);

            Grid::SetColumn(info_stack, 0);
            row_grid.Children().Append(info_stack);

            StackPanel actions_panel;
            actions_panel.Orientation(Orientation::Horizontal);
            actions_panel.Spacing(8);
            actions_panel.VerticalAlignment(VerticalAlignment::Center);

            ToggleSwitch enabled_toggle;
            enabled_toggle.IsOn(row.enabled);
            enabled_toggle.OnContent(winrt::box_value(hstring{}));
            enabled_toggle.OffContent(winrt::box_value(hstring{}));
            enabled_toggle.MinWidth(0.0);
            enabled_toggle.IsEnabled(!busy);
            enabled_toggle.VerticalAlignment(VerticalAlignment::Center);
            AutomationProperties::SetName(
                enabled_toggle,
                Text(L"CatalogEnabledLabel") + L" " + FromUtf8(row.name));
            enabled_toggle.Toggled([weak = get_weak(), catalog_id](IInspectable const& sender, RoutedEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    if (self->m_updating_catalogs) return;
                    auto const sw = sender.as<ToggleSwitch>();
                    self->SetCatalogEnabledByIdAsync(catalog_id, sw.IsOn());
                }
            });
            actions_panel.Children().Append(enabled_toggle);

            Button refresh_button;
            refresh_button.Content(winrt::box_value(Text(L"RefreshButtonShort")));
            refresh_button.IsEnabled(!busy && row.enabled);
            refresh_button.Click([weak = get_weak(), catalog_id](IInspectable const&, RoutedEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    self->BeginCatalogRefresh(catalog_id);
                }
            });
            actions_panel.Children().Append(refresh_button);

            if (row.origin == "user-added")
            {
                Button remove_button;
                remove_button.Content(winrt::box_value(Text(L"RemoveButtonShort")));
                remove_button.IsEnabled(!busy);
                remove_button.Click([weak = get_weak(), catalog_id](IInspectable const&, RoutedEventArgs const&)
                {
                    if (auto self = weak.get())
                    {
                        self->RemoveCustomCatalogByIdAsync(catalog_id);
                    }
                });
                actions_panel.Children().Append(remove_button);
            }

            Grid::SetColumn(actions_panel, 1);
            row_grid.Children().Append(actions_panel);

            card.Child(row_grid);

            ListViewItem item;
            item.Content(card);
            item.HorizontalContentAlignment(HorizontalAlignment::Stretch);
            item.Padding(Thickness{ 0, 3, 0, 3 });
            CatalogSourcesList().Items().Append(item);
        }
    }

    void MainWindow::UpdateCatalogControls()
    {
        auto const busy = m_catalog_operation_running || m_catalog_package_operation_running
            || m_profile_mod_operation_running || IsModToggleBusy()
            || m_profile_folder_sync_running || m_profile_mod_update_confirmation_open;
        if (CatalogSourcesList()) CatalogSourcesList().IsEnabled(!busy);
        if (AddCustomCatalogButton()) AddCustomCatalogButton().IsEnabled(!busy);
        if (AddCommunityCatalogButton()) AddCommunityCatalogButton().IsEnabled(!busy);
    }

    void MainWindow::SetCatalogOperationBusy(bool busy)
    {
        m_catalog_operation_running = busy;
        SearchCatalogsButton().IsEnabled(!busy);
        CatalogSearchBox().IsEnabled(!busy);
        CatalogSearchSourceCombo().IsEnabled(!busy);
        CatalogProfileFilterCombo().IsEnabled(!busy);
        if (CatalogGameScopeCombo()) CatalogGameScopeCombo().IsEnabled(!busy);
        CatalogSourcesList().IsEnabled(!busy);
        CatalogProgressRing().IsActive(busy);
        CatalogProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateCatalogControls();
        UpdateCatalogReleaseControls();
    }

    winrt::fire_and_forget MainWindow::AddCustomCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        PromptAddCatalogDialogAsync(std::nullopt);
        co_return;
    }

    winrt::fire_and_forget MainWindow::PromptAddCatalogDialogAsync(std::optional<CatalogPresetRow> preset)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running || m_catalog_package_operation_running
            || m_catalog_package_confirmation_open || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open)
        {
            co_return;
        }
        try
        {
            std::string id;
            std::string name;
            std::string index_url;
            std::optional<std::string> catalog_format;

            if (preset)
            {
                id = preset->id;
                name = preset->name;
                index_url = preset->index_url;
                catalog_format = preset->catalog_format.empty() ? std::string{ "thunderstore-v1" } : preset->catalog_format;
            }
            else
            {
                TextBox id_box;
                id_box.Header(winrt::box_value(Text(L"CatalogIdLabel")));
                id_box.PlaceholderText(Text(L"CatalogIdPlaceholder"));
                AutomationProperties::SetName(id_box, Text(L"CatalogIdLabel"));
                TextBox name_box;
                name_box.Header(winrt::box_value(Text(L"CatalogNameLabel")));
                name_box.PlaceholderText(Text(L"CatalogNamePlaceholder"));
                AutomationProperties::SetName(name_box, Text(L"CatalogNameLabel"));
                TextBox url_box;
                url_box.Header(winrt::box_value(Text(L"CatalogIndexUrlLabel")));
                url_box.PlaceholderText(Text(L"CatalogUrlPlaceholder"));
                AutomationProperties::SetName(url_box, Text(L"CatalogIndexUrlLabel"));

                ComboBox format_combo;
                format_combo.Header(winrt::box_value(Text(L"CatalogFormatLabel")));
                format_combo.HorizontalAlignment(HorizontalAlignment::Stretch);
                ComboBoxItem auto_item;
                auto_item.Content(winrt::box_value(Text(L"CatalogFormatAutoOption")));
                auto_item.Tag(winrt::box_value(hstring(L"auto")));
                ComboBoxItem waypoint_item;
                waypoint_item.Content(winrt::box_value(Text(L"CatalogFormatWaypointBadge")));
                waypoint_item.Tag(winrt::box_value(hstring(L"waypoint-v1")));
                ComboBoxItem thunderstore_item;
                thunderstore_item.Content(winrt::box_value(Text(L"CatalogFormatThunderstoreBadge")));
                thunderstore_item.Tag(winrt::box_value(hstring(L"thunderstore-v1")));
                format_combo.Items().Append(auto_item);
                format_combo.Items().Append(waypoint_item);
                format_combo.Items().Append(thunderstore_item);
                format_combo.SelectedIndex(0);

                TextBlock trust_notice;
                trust_notice.Text(Text(L"CatalogAddTrustNotice"));
                trust_notice.TextWrapping(TextWrapping::Wrap);
                StackPanel fields;
                fields.Spacing(10);
                fields.Children().Append(id_box);
                fields.Children().Append(name_box);
                fields.Children().Append(url_box);
                fields.Children().Append(format_combo);
                fields.Children().Append(trust_notice);

                ContentDialog form;
                form.Title(winrt::box_value(Text(L"AddCustomCatalogTitle")));
                form.Content(fields);
                form.PrimaryButtonText(Text(L"ReviewCatalogSourceButton"));
                form.CloseButtonText(Text(L"CancelButton"));
                form.DefaultButton(ContentDialogButton::Primary);
                if (co_await ShowDialogSafelyAsync(form) != ContentDialogResult::Primary)
                {
                    co_return;
                }

                id = Utf8(id_box.Text());
                name = Utf8(name_box.Text());
                index_url = Utf8(url_box.Text());
                if (auto const sel = format_combo.SelectedItem().try_as<ComboBoxItem>(); sel && sel.Tag())
                {
                    auto const tag = Utf8(unbox_value<hstring>(sel.Tag()));
                    if (tag == "waypoint-v1" || tag == "thunderstore-v1")
                    {
                        catalog_format = tag;
                    }
                }
                if (id.empty() || name.empty() || index_url.empty())
                {
                    CatalogOperationStatusText().Text(Text(L"CatalogRequiredFieldsStatus"));
                    co_return;
                }
            }

            auto const format_display = catalog_format
                ? (*catalog_format == "thunderstore-v1" ? Text(L"CatalogFormatThunderstoreBadge") : Text(L"CatalogFormatWaypointBadge"))
                : Text(L"CatalogFormatAutoOption");

            ContentDialog review;
            review.Title(winrt::box_value(Text(L"ConfirmAddCatalogTitle")));
            review.Content(winrt::box_value(Text(L"ConfirmAddCatalogDescription") + L"\n\n"
                + Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(id) + L"\n"
                + Text(L"CatalogSourceNameLabel") + L": " + FromUtf8(name) + L"\n"
                + Text(L"CatalogFormatLabel") + L": " + format_display + L"\n"
                + Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(index_url)));
            review.PrimaryButtonText(Text(L"AddCatalogConfirmAction"));
            review.CloseButtonText(Text(L"CancelButton"));
            review.DefaultButton(ContentDialogButton::Close);
            if (co_await ShowDialogSafelyAsync(review) != ContentDialogResult::Primary)
            {
                co_return;
            }
            if (!m_core || m_catalog_operation_running || m_catalog_package_operation_running
                || m_catalog_package_confirmation_open || m_profile_mod_operation_running
                || IsModToggleBusy() || m_profile_folder_sync_running
                || m_profile_mod_update_confirmation_open)
            {
                co_return;
            }

            auto command = MakeCommand(L"add-custom-catalog");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(id)));
            command.Insert(L"name", JsonValue::CreateStringValue(FromUtf8(name)));
            command.Insert(L"index_url", JsonValue::CreateStringValue(FromUtf8(index_url)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            if (catalog_format)
            {
                command.Insert(L"catalog_format", JsonValue::CreateStringValue(FromUtf8(*catalog_format)));
            }

            SetCatalogOperationBusy(true);
            winrt::apartment_context ui_thread;
            hstring error_message;
            co_await winrt::resume_background();
            try
            {
                (void)m_core->Request(command);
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
            SetCatalogOperationBusy(false);
            if (!error_message.empty())
            {
                CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error_message);
                co_return;
            }
            RefreshCatalogs(Text(L"CatalogAddedStatus"), true);
        }
        catch (hresult_error const& error)
        {
            SetCatalogOperationBusy(false);
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            SetCatalogOperationBusy(false);
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    winrt::fire_and_forget MainWindow::SetCatalogEnabledByIdAsync(std::string catalog_id, bool enabled)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running || m_catalog_package_operation_running
            || m_catalog_package_confirmation_open || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open)
        {
            RebuildCatalogSourcesList();
            co_return;
        }
        auto command = MakeCommand(L"set-catalog-enabled");
        command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(catalog_id)));
        command.Insert(L"enabled", JsonValue::CreateBooleanValue(enabled));

        SetCatalogOperationBusy(true);
        winrt::apartment_context ui_thread;
        hstring error_message;
        co_await winrt::resume_background();
        try
        {
            (void)m_core->Request(command);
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
        SetCatalogOperationBusy(false);
        if (!error_message.empty())
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error_message);
            RefreshCatalogs({}, false);
            co_return;
        }
        RefreshCatalogs(Text(enabled ? L"CatalogEnabledStatus" : L"CatalogDisabledStatus"), true);
    }

    winrt::fire_and_forget MainWindow::RemoveCustomCatalogByIdAsync(std::string catalog_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running || m_catalog_package_operation_running
            || m_catalog_package_confirmation_open || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open)
        {
            co_return;
        }
        auto const found = std::find_if(m_catalogs.begin(), m_catalogs.end(), [&catalog_id](auto const& row)
        {
            return row.id == catalog_id && row.origin == "user-added";
        });
        if (found == m_catalogs.end())
        {
            co_return;
        }
        auto const selected = *found;

        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"RemoveCustomCatalogTitle")));
        confirm.Content(winrt::box_value(Text(L"RemoveCustomCatalogDescription") + L"\n\n" + FromUtf8(selected.name)
            + L"\n" + FromUtf8(selected.index_url)));
        confirm.PrimaryButtonText(Text(L"RemoveCatalogConfirmAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        if (!m_core || m_catalog_operation_running || m_catalog_package_operation_running
            || m_catalog_package_confirmation_open || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open)
        {
            co_return;
        }

        auto command = MakeCommand(L"remove-custom-catalog");
        command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(selected.id)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

        SetCatalogOperationBusy(true);
        winrt::apartment_context ui_thread;
        hstring error_message;
        co_await winrt::resume_background();
        try
        {
            (void)m_core->Request(command);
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
        SetCatalogOperationBusy(false);
        if (!error_message.empty())
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error_message);
            co_return;
        }
        RefreshCatalogs(Text(L"CatalogRemovedStatus"), true);
    }
}
