#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (m_catalog_operation_running)
        {
            return;
        }
        auto const index = CatalogSourcesList().SelectedIndex();
        if (index >= 0 && static_cast<std::size_t>(index) < m_catalogs.size())
        {
            BeginCatalogRefresh(m_catalogs[static_cast<std::size_t>(index)].id);
        }
    }

    void MainWindow::BeginCatalogRefresh(std::string catalog_id)
    {
        if (!m_core || catalog_id.empty() || m_catalog_operation_running)
        {
            return;
        }
        ++m_catalog_detail_generation;
        SetCatalogOperationBusy(true);
        CatalogOperationStatusText().Text(Text(L"CatalogRefreshingStatus"));
        RefreshCatalogAsync(std::move(catalog_id));
    }

    winrt::fire_and_forget MainWindow::RefreshCatalogAsync(std::string catalog_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"refresh-catalog");
        command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(catalog_id)));
        hstring error_message;
        std::uint64_t package_count{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const count = result.GetNamedNumber(L"package_count", -1.0);
            if (std::isfinite(count) && count >= 0.0 && std::floor(count) == count
                && count < static_cast<double>(std::numeric_limits<std::int64_t>::max()))
            {
                package_count = static_cast<std::uint64_t>(count);
                auto const catalog = TryGetObject(result, L"catalog");
                if (catalog)
                {
                    auto const refresh_status = TryGetString(catalog, L"last_refresh_status");
                    auto const refresh_attempt = TryGetUnsigned(catalog, L"last_refresh_attempt_at_unix_seconds");
                    auto const refresh_error = catalog.GetNamedValue(L"last_refresh_error_code", nullptr);
                    valid_result = Utf8(catalog.GetNamedString(L"id", L"")) == catalog_id
                        && refresh_status && Utf8(*refresh_status) == "succeeded"
                        && TryGetUnsigned(catalog, L"cached_package_count") == package_count
                        && refresh_attempt.has_value()
                        && refresh_error && refresh_error.ValueType() == JsonValueType::Null;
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
        SetCatalogOperationBusy(false);
        if (!error_message.empty())
        {
            RefreshCatalogs(Text(L"CatalogRefreshFailedStatus") + L" " + error_message, false);
            co_return;
        }
        if (!valid_result)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogRefreshInvalidResponseStatus"));
            co_return;
        }
        RefreshCatalogs(FormatCount(Text(L"CatalogRefreshedStatus"), package_count), true);
    }

    void MainWindow::SearchCatalogs_Click(IInspectable const&, RoutedEventArgs const&)
    {
        BeginCatalogSearch();
    }

    void MainWindow::BeginCatalogSearch()
    {
        if (!m_core || m_catalog_operation_running)
        {
            return;
        }
        auto const query = Utf8(CatalogSearchBox().Text());
        std::optional<std::string> source_id;
        if (auto const selected = CatalogSearchSourceCombo().SelectedItem().try_as<ComboBoxItem>();
            selected && selected.Tag())
        {
            auto const selected_id = Utf8(unbox_value<hstring>(selected.Tag()));
            if (!selected_id.empty())
            {
                source_id = selected_id;
            }
        }
        auto const selected_filter = CatalogProfileFilterCombo().SelectedItem().try_as<ComboBoxItem>();
        auto const installed_filter = selected_filter
            ? Utf8(unbox_value<hstring>(selected_filter.Tag()))
            : std::string{"all"};
        ++m_catalog_detail_generation;
        m_catalog_detail_id.clear();
        m_catalog_detail_package_id.clear();
        m_catalog_detail_package_name.clear();
        m_catalog_releases.clear();
        m_updating_catalog_release_selection = true;
        CatalogPackageVersionCombo().Items().Clear();
        CatalogPackageVersionCombo().SelectedIndex(-1);
        m_updating_catalog_release_selection = false;
        m_updating_catalog_results = true;
        CatalogResultsList().Items().Clear();
        m_catalog_results.clear();
        CatalogPackageDetailsText().Text(Text(L"CatalogSelectPackageStatus"));
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
        m_updating_catalog_results = false;
        SetCatalogOperationBusy(true);
        CatalogSearchStatusText().Text(Text(L"CatalogSearchingStatus"));
        SearchCatalogsAsync(query, std::move(source_id), installed_filter);
    }

    winrt::fire_and_forget MainWindow::SearchCatalogsAsync(
        std::string query,
        std::optional<std::string> source_id,
        std::string installed_filter)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"search-catalogs");
        command.Insert(L"query", JsonValue::CreateStringValue(FromUtf8(query)));
        command.Insert(L"source_id", source_id
            ? JsonValue::CreateStringValue(FromUtf8(*source_id))
            : JsonValue::CreateNullValue());
        command.Insert(L"game_id", JsonValue::CreateNullValue());
        command.Insert(L"installed_filter", JsonValue::CreateStringValue(FromUtf8(installed_filter)));
        hstring error_message;
        std::vector<CatalogPackageRow> results;
        bool truncated{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            truncated = response.GetNamedBoolean(L"truncated", false);
            auto const values = TryGetArray(response, L"results");
            if (values)
            {
                valid_result = true;
                results.reserve(values->Size());
                for (std::uint32_t index = 0; index < values->Size(); ++index)
                {
                    auto const value = values->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const hit = value.GetObject();
                    auto const package = TryGetObject(hit, L"package");
                    if (!package)
                    {
                        continue;
                    }
                    CatalogPackageRow row{
                        Utf8(hit.GetNamedString(L"catalog_id", L"")),
                        Utf8(hit.GetNamedString(L"catalog_name", L"")),
                        Utf8(hit.GetNamedString(L"origin", L"")),
                        Utf8(hit.GetNamedString(L"freshness", L"missing")),
                        Utf8(package.GetNamedString(L"id", L"")),
                        Utf8(package.GetNamedString(L"name", L"")),
                        Utf8(package.GetNamedString(L"author", L""))
                    };
                    if (!row.catalog_id.empty() && !row.package_id.empty() && !row.name.empty())
                    {
                        results.emplace_back(std::move(row));
                    }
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
        SetCatalogOperationBusy(false);
        m_updating_catalog_results = true;
        CatalogResultsList().Items().Clear();
        m_catalog_results.clear();
        CatalogPackageDetailsText().Text(Text(L"CatalogSelectPackageStatus"));
        m_updating_catalog_results = false;
        if (!error_message.empty())
        {
            CatalogSearchStatusText().Text(Text(L"CatalogSearchFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_result)
        {
            CatalogSearchStatusText().Text(Text(L"CatalogSearchInvalidResponseStatus"));
            co_return;
        }
        m_catalog_results = std::move(results);
        m_catalog_search_has_run = true;
        for (auto const& row : m_catalog_results)
        {
            auto const origin = row.origin == "included" ? Text(L"CatalogOriginIncluded")
                : row.origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
            auto const freshness = row.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
                : row.freshness == "stale" ? Text(L"CatalogFreshnessStale")
                : row.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
                : row.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
            StackPanel item_content;
            item_content.Spacing(2);
            TextBlock title;
            title.Text(FromUtf8(row.name) + L" · " + Text(L"CatalogPackageIdLabel") + L": " + FromUtf8(row.package_id));
            title.TextWrapping(TextWrapping::Wrap);
            TextBlock summary;
            summary.Text(Text(L"CatalogAuthorLabel") + L": " + FromUtf8(row.author)
                + L" · " + FromUtf8(row.catalog_name) + L" · " + origin + L" · " + freshness);
            summary.TextWrapping(TextWrapping::Wrap);
            item_content.Children().Append(title);
            item_content.Children().Append(summary);
            ListViewItem item;
            item.Content(item_content);
            CatalogResultsList().Items().Append(item);
        }
        auto status = m_catalog_results.empty() ? Text(L"CatalogSearchEmptyStatus")
            : FormatCount(Text(L"CatalogSearchCompleteStatus"), m_catalog_results.size());
        if (truncated)
        {
            status = status + L" " + Text(L"CatalogResultsTruncatedStatus");
        }
        CatalogSearchStatusText().Text(status);
    }

    void MainWindow::CatalogResultsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_catalog_results || !m_core)
        {
            return;
        }
        auto const index = CatalogResultsList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_catalog_results.size())
        {
            return;
        }
        auto const& selected = m_catalog_results[static_cast<std::size_t>(index)];
        BeginCatalogPackageDetails(selected.catalog_id, selected.package_id);
    }

    void MainWindow::BeginCatalogPackageDetails(std::string catalog_id, std::string package_id)
    {
        if (!m_core || catalog_id.empty() || package_id.empty())
        {
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsUnavailableStatus"));
            return;
        }
        m_catalog_detail_id = catalog_id;
        m_catalog_detail_package_id = package_id;
        m_catalog_detail_package_name.clear();
        m_catalog_releases.clear();
        m_updating_catalog_release_selection = true;
        CatalogPackageVersionCombo().Items().Clear();
        CatalogPackageVersionCombo().SelectedIndex(-1);
        m_updating_catalog_release_selection = false;
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
        UpdateCatalogReleaseControls();
        auto const generation = ++m_catalog_detail_generation;
        CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsLoadingStatus"));
        GetCatalogPackageAsync(std::move(catalog_id), std::move(package_id), generation);
    }

    winrt::fire_and_forget MainWindow::GetCatalogPackageAsync(
        std::string catalog_id,
        std::string package_id,
        std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"get-catalog-package");
        command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(catalog_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        hstring error_message;
        JsonObject result{ nullptr };

        co_await winrt::resume_background();
        try
        {
            result = m_core->Request(command).GetObject();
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
        if (generation != m_catalog_detail_generation)
        {
            co_return;
        }
        if (!error_message.empty())
        {
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsFailedStatus") + L" " + error_message);
            m_catalog_releases.clear();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
            co_return;
        }
        try
        {
            CatalogPackageDetailsText().Text(FormatCatalogPackageDetails(result));
            auto const package = TryGetObject(result, L"package");
            auto const releases = package
                ? TryGetArray(package, L"releases")
                : std::optional<JsonArray>{};
            m_catalog_detail_package_name = package
                ? Utf8(package.GetNamedString(L"name", L""))
                : std::string{};
            m_catalog_releases.clear();
            m_updating_catalog_release_selection = true;
            CatalogPackageVersionCombo().Items().Clear();
            CatalogPackageVersionCombo().SelectedIndex(-1);
            if (releases)
            {
                m_catalog_releases.reserve(releases->Size());
                for (std::uint32_t index = 0; index < releases->Size(); ++index)
                {
                    auto const value = releases->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const release = value.GetObject();
                    m_catalog_releases.push_back(release);
                    CatalogPackageVersionCombo().Items().Append(
                        box_value(release.GetNamedString(L"version", L"")));
                }
            }
            m_updating_catalog_release_selection = false;
            CatalogPackageOperationStatusText().Text(m_catalog_releases.empty()
                ? Text(L"CatalogPackageNoReleasesStatus")
                : Text(L"CatalogPackageSelectReleaseStatus"));
            UpdateCatalogReleaseControls();
        }
        catch (hresult_error const& error)
        {
            m_updating_catalog_release_selection = false;
            m_catalog_releases.clear();
            CatalogPackageVersionCombo().Items().Clear();
            UpdateCatalogReleaseControls();
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsFailedStatus") + L" " + error.message());
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
        }
        catch (std::exception const& error)
        {
            m_updating_catalog_release_selection = false;
            m_catalog_releases.clear();
            CatalogPackageVersionCombo().Items().Clear();
            UpdateCatalogReleaseControls();
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsFailedStatus") + L" " + to_hstring(error.what()));
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
        }
    }

    void MainWindow::CatalogPackageVersion_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_catalog_release_selection)
        {
            UpdateCatalogReleaseControls();
        }
    }

    void MainWindow::UpdateCatalogReleaseControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id
            && !m_profile_mods_loading && !m_profile_mod_operation_running
            && !m_profile_mod_toggle_running && !m_profile_folder_sync_running;
        auto const selected_index = CatalogPackageVersionCombo().SelectedIndex();
        auto const has_release = selected_index >= 0
            && static_cast<std::size_t>(selected_index) < m_catalog_releases.size();
        auto const busy = m_catalog_package_operation_running || m_catalog_package_confirmation_open
            || m_catalog_operation_running || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open;
        auto const search_busy = m_catalog_package_operation_running || m_catalog_operation_running
            || m_profile_mod_operation_running || m_profile_mod_toggle_running
            || m_profile_folder_sync_running || m_profile_mod_update_confirmation_open;
        CatalogPackageVersionCombo().IsEnabled(!busy && !m_catalog_releases.empty());
        CatalogResultsList().IsEnabled(!m_catalog_package_operation_running && !m_profile_mod_operation_running
            && !m_profile_mod_toggle_running && !m_profile_folder_sync_running);
        SearchCatalogsButton().IsEnabled(!search_busy);
        CatalogSearchBox().IsEnabled(!search_busy);
        CatalogSearchSourceCombo().IsEnabled(!search_busy);
        CatalogProfileFilterCombo().IsEnabled(!search_busy);

        bool resolution_ready{};
        bool has_platform_artifact{};
        if (has_release)
        {
            auto const& release = m_catalog_releases[static_cast<std::size_t>(selected_index)];
            if (auto const preview = TryGetObject(release, L"resolution_preview"))
            {
                resolution_ready = preview.GetNamedString(L"status", L"") == L"ready";
            }
            if (auto const artifacts = TryGetArray(release, L"artifacts"))
            {
                for (std::uint32_t index = 0; index < artifacts->Size(); ++index)
                {
                    auto const value = artifacts->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const artifact = value.GetObject();
                    if (artifact.GetNamedString(L"operating_system", L"") == L"windows"
                        && artifact.GetNamedString(L"architecture", L"") == CurrentCatalogArchitecture())
                    {
                        has_platform_artifact = true;
                        break;
                    }
                }
            }
        }

        DownloadCatalogPackageButton().IsEnabled(
            !busy && has_release && resolution_ready && has_platform_artifact && profile_loaded);
        if (m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            return;
        }
        if (m_catalog_releases.empty())
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageNoReleasesStatus"));
        }
        else if (!has_release)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
        }
        else if (!profile_loaded)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageProfileRequiredStatus"));
        }
        else if (!resolution_ready)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackagePlanBlockedStatus"));
        }
        else if (!has_platform_artifact)
        {
#if defined(_M_ARM64)
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageNoArtifactArm64Status"));
#else
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageNoArtifactStatus"));
#endif
        }
        else
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageReadyStatus"));
        }
    }
}
