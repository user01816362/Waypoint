#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshCatalogs()
    {
        if (!m_core)
        {
            CatalogOperationStatusText().Text(Text(L"CoreUnavailableStatus"));
            return;
        }

        // Index zero is the unfiltered choice and carries no catalog ID.
        auto selected_source_id = std::string{};
        auto selected_catalog_id = std::string{};
        auto const selected_catalog_index = CatalogSourcesList().SelectedIndex();
        if (selected_catalog_index >= 0 && static_cast<std::size_t>(selected_catalog_index) < m_catalogs.size())
        {
            selected_catalog_id = m_catalogs[static_cast<std::size_t>(selected_catalog_index)].id;
        }

        try
        {
            if (CatalogSearchSourceCombo().SelectedIndex() > 0)
            {
                auto const selected = CatalogSearchSourceCombo().SelectedItem().try_as<ComboBoxItem>();
                if (selected && selected.Tag()) selected_source_id = Utf8(unbox_value<hstring>(selected.Tag()));
            }
            m_updating_catalogs = true;
            m_catalogs.clear();
            CatalogSourcesList().Items().Clear();
            CatalogSearchSourceCombo().Items().Clear();
            ComboBoxItem all_catalogs;
            all_catalogs.Content(winrt::box_value(Text(L"AllCatalogsOption.Content")));
            CatalogSearchSourceCombo().Items().Append(all_catalogs);

            auto const response = m_core->Request(MakeCommand(L"list-catalogs")).GetObject();
            auto const catalog_values = TryGetArray(response, L"catalogs");
            if (!catalog_values)
            {
                m_updating_catalogs = false;
                UpdateCatalogControls();
                CatalogOperationStatusText().Text(Text(L"CatalogListInvalidStatus"));
                return;
            }
            for (std::uint32_t index = 0; index < catalog_values->Size(); ++index)
            {
                auto const value = catalog_values->GetAt(index);
                if (value.ValueType() != JsonValueType::Object)
                {
                    continue;
                }
                auto const source = value.GetObject();
                CatalogRow row;
                row.id = Utf8(source.GetNamedString(L"id", L""));
                row.name = Utf8(source.GetNamedString(L"name", L""));
                row.index_url = Utf8(source.GetNamedString(L"index_url", L""));
                row.origin = Utf8(source.GetNamedString(L"origin", L""));
                row.freshness = Utf8(source.GetNamedString(L"freshness", L""));
                row.last_refresh_status = Utf8(source.GetNamedString(L"last_refresh_status", L""));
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

                auto const origin = row.origin == "included"
                    ? Text(L"CatalogOriginIncluded")
                    : row.origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
                auto const freshness = row.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
                    : row.freshness == "stale" ? Text(L"CatalogFreshnessStale")
                    : row.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
                    : row.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
                auto const package_count = row.cached_package_count
                    ? FormatCount(Text(L"CatalogCachedPackageCount"), *row.cached_package_count)
                    : Text(L"CatalogNoCachedPackages");
                auto const refresh_status = row.last_refresh_status == "succeeded" ? Text(L"CatalogRefreshSessionSucceeded")
                    : row.last_refresh_status == "failed" ? Text(L"CatalogRefreshSessionFailed")
                    : row.last_refresh_status == "running" ? Text(L"CatalogRefreshSessionRunning")
                    : Text(L"CatalogRefreshSessionNotChecked");
                auto display = FromUtf8(row.name) + L" · " + origin + L" · " + freshness + L" · " + package_count + L" · " + refresh_status;
                if (!row.enabled)
                {
                    display = display + L" · " + Text(L"CatalogDisabledLabel");
                }
                CatalogSourcesList().Items().Append(box_value(display));

                if (row.enabled)
                {
                    ComboBoxItem source_item;
                    source_item.Content(winrt::box_value(FromUtf8(row.name)));
                    source_item.Tag(box_value(FromUtf8(row.id)));
                    CatalogSearchSourceCombo().Items().Append(source_item);
                }
                m_catalogs.emplace_back(std::move(row));
            }

            CatalogSearchSourceCombo().SelectedIndex(0);
            for (std::size_t index = 1; index < CatalogSearchSourceCombo().Items().Size(); ++index)
            {
                auto const item = CatalogSearchSourceCombo().Items().GetAt(static_cast<std::uint32_t>(index)).as<ComboBoxItem>();
                if (Utf8(unbox_value<hstring>(item.Tag())) == selected_source_id)
                {
                    CatalogSearchSourceCombo().SelectedIndex(static_cast<int>(index));
                    break;
                }
            }
            for (std::size_t index = 0; index < m_catalogs.size(); ++index)
            {
                if (m_catalogs[index].id == selected_catalog_id)
                {
                    CatalogSourcesList().SelectedIndex(static_cast<int>(index));
                    break;
                }
            }
            m_updating_catalogs = false;
            UpdateCatalogControls();
            if (m_catalogs.empty())
            {
                CatalogOperationStatusText().Text(Text(L"CatalogsEmptyStatus"));
            }
            else
            {
                CatalogOperationStatusText().Text(FormatCount(Text(L"CatalogsLoadedStatus"), m_catalogs.size()));
            }
        }
        catch (hresult_error const& error)
        {
            m_updating_catalogs = false;
            UpdateCatalogControls();
            CatalogOperationStatusText().Text(Text(L"CatalogLoadFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            m_updating_catalogs = false;
            UpdateCatalogControls();
            CatalogOperationStatusText().Text(Text(L"CatalogLoadFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    void MainWindow::UpdateCatalogControls()
    {
        auto const busy = m_catalog_operation_running || m_catalog_package_operation_running
            || m_profile_mod_operation_running || m_profile_mod_update_confirmation_open;
        auto const selected_index = CatalogSourcesList().SelectedIndex();
        auto const has_selection = selected_index >= 0 && static_cast<std::size_t>(selected_index) < m_catalogs.size();
        CatalogSourcesList().IsEnabled(!busy);
        if (!has_selection)
        {
            CatalogSourceDetailsText().Text(Text(L"CatalogNoSelectionStatus"));
            RefreshCatalogButton().IsEnabled(false);
            SetCatalogEnabledButton().IsEnabled(false);
            RemoveCustomCatalogButton().IsEnabled(false);
            AddCustomCatalogButton().IsEnabled(!busy);
            return;
        }

        auto const& catalog = m_catalogs[static_cast<std::size_t>(selected_index)];
        auto const origin = catalog.origin == "included"
            ? Text(L"CatalogOriginIncluded")
            : catalog.origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
        auto const freshness = catalog.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
            : catalog.freshness == "stale" ? Text(L"CatalogFreshnessStale")
            : catalog.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
            : catalog.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
        auto refresh_details = Text(L"CatalogRefreshSessionLabel") + L": "
            + Text(catalog.last_refresh_status == "succeeded" ? L"CatalogRefreshSessionSucceeded"
                : catalog.last_refresh_status == "failed" ? L"CatalogRefreshSessionFailed"
                : catalog.last_refresh_status == "running" ? L"CatalogRefreshSessionRunning"
                : L"CatalogRefreshSessionNotChecked");
        if (!catalog.last_refresh_error_code.empty())
        {
            refresh_details = refresh_details + L" · " + FromUtf8(catalog.last_refresh_error_code);
        }
        auto details = Text(L"CatalogSourceNameLabel") + L": " + FromUtf8(catalog.name) + L"\n"
            + Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(catalog.id) + L"\n"
            + Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(catalog.index_url) + L"\n"
            + Text(L"CatalogProvenanceLabel") + L": " + origin + L"\n"
            + Text(L"CatalogFreshnessLabel") + L": " + freshness + L"\n"
            + refresh_details + L"\n"
            + Text(L"CatalogEnabledLabel") + L": " + Text(catalog.enabled ? L"EnabledValue" : L"DisabledValue");
        if (catalog.cached_package_count)
        {
            details = details + L"\n" + FormatCount(Text(L"CatalogCachedPackageCount"), *catalog.cached_package_count);
        }
        if (catalog.fetched_at_unix_seconds)
        {
            auto const formatted = FormatUtcTimestamp(*catalog.fetched_at_unix_seconds);
            if (!formatted.empty())
            {
                details = details + L"\n" + Text(L"CatalogLastFetchedLabel") + L": " + hstring(formatted);
            }
        }
        if (catalog.last_refresh_attempt_at_unix_seconds)
        {
            auto const formatted = FormatUtcTimestamp(*catalog.last_refresh_attempt_at_unix_seconds);
            if (!formatted.empty())
            {
                details = details + L"\n" + Text(L"CatalogRefreshAttemptedLabel") + L": " + hstring(formatted);
            }
        }
        if (catalog.origin == "user-added")
        {
            details = details + L"\n" + Text(L"CatalogUntrustedNotice");
        }
        CatalogSourceDetailsText().Text(details);
        RefreshCatalogButton().IsEnabled(!busy && catalog.enabled);
        SetCatalogEnabledButton().Content(winrt::box_value(Text(catalog.enabled ? L"DisableCatalogButton" : L"EnableCatalogButton")));
        SetCatalogEnabledButton().IsEnabled(!busy);
        RemoveCustomCatalogButton().IsEnabled(!busy && catalog.origin == "user-added");
        AddCustomCatalogButton().IsEnabled(!busy);
    }

    void MainWindow::SetCatalogOperationBusy(bool busy)
    {
        m_catalog_operation_running = busy;
        SearchCatalogsButton().IsEnabled(!busy);
        CatalogSearchBox().IsEnabled(!busy);
        CatalogSearchSourceCombo().IsEnabled(!busy);
        CatalogProfileFilterCombo().IsEnabled(!busy);
        CatalogSourcesList().IsEnabled(!busy);
        CatalogProgressRing().IsActive(busy);
        CatalogProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateCatalogControls();
        UpdateCatalogReleaseControls();
    }

    void MainWindow::CatalogSourcesList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_catalogs)
        {
            UpdateCatalogControls();
        }
    }

    winrt::fire_and_forget MainWindow::AddCustomCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running)
        {
            co_return;
        }
        try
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
            TextBlock trust_notice;
            trust_notice.Text(Text(L"CatalogAddTrustNotice"));
            trust_notice.TextWrapping(TextWrapping::Wrap);
            StackPanel fields;
            fields.Spacing(10);
            fields.Children().Append(id_box);
            fields.Children().Append(name_box);
            fields.Children().Append(url_box);
            fields.Children().Append(trust_notice);

            ContentDialog form;
            form.XamlRoot(MainRoot().XamlRoot());
            form.Title(winrt::box_value(Text(L"AddCustomCatalogTitle")));
            form.Content(fields);
            form.PrimaryButtonText(Text(L"ReviewCatalogSourceButton"));
            form.CloseButtonText(Text(L"CancelButton"));
            form.DefaultButton(ContentDialogButton::Primary);
            if (co_await form.ShowAsync() != ContentDialogResult::Primary)
            {
                co_return;
            }

            auto const id = Utf8(id_box.Text());
            auto const name = Utf8(name_box.Text());
            auto const index_url = Utf8(url_box.Text());
            if (id.empty() || name.empty() || index_url.empty())
            {
                CatalogOperationStatusText().Text(Text(L"CatalogRequiredFieldsStatus"));
                co_return;
            }

            ContentDialog review;
            review.XamlRoot(MainRoot().XamlRoot());
            review.Title(winrt::box_value(Text(L"ConfirmAddCatalogTitle")));
            review.Content(winrt::box_value(Text(L"ConfirmAddCatalogDescription") + L"\n\n"
                + Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(id) + L"\n"
                + Text(L"CatalogSourceNameLabel") + L": " + FromUtf8(name) + L"\n"
                + Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(index_url)));
            review.PrimaryButtonText(Text(L"AddCatalogConfirmAction"));
            review.CloseButtonText(Text(L"CancelButton"));
            review.DefaultButton(ContentDialogButton::Close);
            if (co_await review.ShowAsync() != ContentDialogResult::Primary)
            {
                co_return;
            }

            auto command = MakeCommand(L"add-custom-catalog");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(id)));
            command.Insert(L"name", JsonValue::CreateStringValue(FromUtf8(name)));
            command.Insert(L"index_url", JsonValue::CreateStringValue(FromUtf8(index_url)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            m_core->Request(command);
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(L"CatalogAddedStatus"));
            if (m_catalog_search_has_run)
            {
                BeginCatalogSearch();
            }
        }
        catch (hresult_error const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    void MainWindow::SetCatalogEnabled_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core || m_catalog_operation_running)
        {
            return;
        }
        auto const index = CatalogSourcesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_catalogs.size())
        {
            return;
        }
        auto const selected = m_catalogs[static_cast<std::size_t>(index)];
        try
        {
            auto command = MakeCommand(L"set-catalog-enabled");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(selected.id)));
            command.Insert(L"enabled", JsonValue::CreateBooleanValue(!selected.enabled));
            m_core->Request(command);
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(selected.enabled ? L"CatalogDisabledStatus" : L"CatalogEnabledStatus"));
            if (m_catalog_search_has_run)
            {
                BeginCatalogSearch();
            }
        }
        catch (hresult_error const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    winrt::fire_and_forget MainWindow::RemoveCustomCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running)
        {
            co_return;
        }
        auto const index = CatalogSourcesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_catalogs.size())
        {
            co_return;
        }
        auto const selected = m_catalogs[static_cast<std::size_t>(index)];
        if (selected.origin != "user-added")
        {
            co_return;
        }

        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"RemoveCustomCatalogTitle")));
        confirm.Content(winrt::box_value(Text(L"RemoveCustomCatalogDescription") + L"\n\n" + FromUtf8(selected.name)
            + L"\n" + FromUtf8(selected.index_url)));
        confirm.PrimaryButtonText(Text(L"RemoveCatalogConfirmAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
        {
            co_return;
        }

        try
        {
            auto command = MakeCommand(L"remove-custom-catalog");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(selected.id)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            m_core->Request(command);
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(L"CatalogRemovedStatus"));
            if (m_catalog_search_has_run)
            {
                BeginCatalogSearch();
            }
        }
        catch (hresult_error const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }
}
