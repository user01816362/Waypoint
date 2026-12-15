#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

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

    void MainWindow::CatalogSearchBox_KeyDown(IInspectable const&, Microsoft::UI::Xaml::Input::KeyRoutedEventArgs const& args)
    {
        if (args.Key() == Windows::System::VirtualKey::Enter)
        {
            args.Handled(true);
            BeginCatalogSearch();
        }
    }

    void MainWindow::CatalogGameScope_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_catalogs && m_catalog_search_has_run)
        {
            BeginCatalogSearch();
        }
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
        std::optional<std::string> game_id;
        if (CatalogGameScopeCombo())
        {
            if (auto const scope_item = CatalogGameScopeCombo().SelectedItem().try_as<ComboBoxItem>();
                scope_item && scope_item.Tag() && unbox_value<hstring>(scope_item.Tag()) == L"active-game")
            {
                if (auto const active_game = ActiveGameInstallation(); active_game && active_game->game_id)
                {
                    game_id = *active_game->game_id;
                }
            }
        }
        auto const selected_filter = CatalogProfileFilterCombo().SelectedItem().try_as<ComboBoxItem>();
        auto const installed_filter = selected_filter
            ? Utf8(unbox_value<hstring>(selected_filter.Tag()))
            : std::string{ "all" };
        ++m_catalog_detail_generation;
        m_catalog_detail_id.clear();
        m_catalog_detail_package_id.clear();
        m_catalog_detail_package_name.clear();
        m_catalog_releases.clear();
        m_catalog_detail_json = nullptr;
        if (BrowseDetailSplitView())
        {
            BrowseDetailSplitView().IsPaneOpen(false);
        }
        m_updating_catalog_release_selection = true;
        CatalogPackageVersionCombo().Items().Clear();
        CatalogPackageVersionCombo().SelectedIndex(-1);
        m_updating_catalog_release_selection = false;
        m_updating_catalog_results = true;
        CatalogResultsList().Items().Clear();
        m_catalog_results.clear();
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
        m_updating_catalog_results = false;
        SetCatalogOperationBusy(true);
        CatalogSearchStatusText().Text(Text(L"CatalogSearchingStatus"));
        SearchCatalogsAsync(query, std::move(source_id), std::move(game_id), installed_filter);
    }

    winrt::fire_and_forget MainWindow::SearchCatalogsAsync(
        std::string query,
        std::optional<std::string> source_id,
        std::optional<std::string> game_id,
        std::string installed_filter)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"search-catalogs");
        command.Insert(L"query", JsonValue::CreateStringValue(FromUtf8(query)));
        command.Insert(L"source_id", source_id
            ? JsonValue::CreateStringValue(FromUtf8(*source_id))
            : JsonValue::CreateNullValue());
        command.Insert(L"game_id", game_id
            ? JsonValue::CreateStringValue(FromUtf8(*game_id))
            : JsonValue::CreateNullValue());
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
                    CatalogPackageRow row;
                    row.catalog_id = Utf8(TryGetString(hit, L"catalog_id").value_or(hstring{}));
                    row.catalog_name = Utf8(TryGetString(hit, L"catalog_name").value_or(hstring{}));
                    row.origin = Utf8(TryGetString(hit, L"origin").value_or(hstring{}));
                    row.format = Utf8(TryGetString(hit, L"format").value_or(hstring{ L"waypoint-v1" }));
                    row.freshness = Utf8(TryGetString(hit, L"freshness").value_or(hstring{ L"missing" }));
                    row.package_id = Utf8(TryGetString(package, L"id").value_or(hstring{}));
                    row.name = Utf8(TryGetString(package, L"name").value_or(hstring{}));
                    row.author = Utf8(TryGetString(package, L"author").value_or(hstring{}));
                    row.description = Utf8(TryGetString(package, L"description").value_or(hstring{}));
                    row.is_deprecated = package.GetNamedBoolean(L"is_deprecated", false);
                    row.downloads = TryGetUnsigned(package, L"downloads");
                    row.rating_score = TryGetUnsigned(package, L"rating_score");
                    if (auto const latest = TryGetString(package, L"latest_version"); latest && !latest->empty())
                    {
                        row.latest_version = Utf8(*latest);
                    }
                    if (auto const cats = TryGetArray(package, L"categories"))
                    {
                        for (std::uint32_t c = 0; c < cats->Size(); ++c)
                        {
                            if (cats->GetAt(c).ValueType() == JsonValueType::String)
                            {
                                row.categories.emplace_back(Utf8(cats->GetStringAt(c)));
                            }
                        }
                    }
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

        auto const card_style = LookupStyle(L"WaypointCardStyle");
        auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const caution_style = LookupStyle(L"WaypointCautionTextStyle");

        for (auto const& row : m_catalog_results)
        {
            Border card;
            if (card_style) card.Style(card_style);
            card.Padding(Thickness{ 12, 8, 12, 8 });

            StackPanel item_content;
            item_content.Spacing(3);

            StackPanel title_row;
            title_row.Orientation(Orientation::Horizontal);
            title_row.Spacing(8);

            TextBlock title;
            title.Text(FromUtf8(row.name));
            title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            title.TextTrimming(TextTrimming::CharacterEllipsis);
            title.VerticalAlignment(VerticalAlignment::Center);
            title_row.Children().Append(title);

            if (row.latest_version)
            {
                Border ver_pill;
                if (muted_badge_style) ver_pill.Style(muted_badge_style);
                TextBlock ver_text;
                ver_text.Text(FromUtf8(*row.latest_version));
                ver_text.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
                if (secondary_style) ver_text.Style(secondary_style);
                ver_pill.Child(ver_text);
                title_row.Children().Append(ver_pill);
            }

            if (row.is_deprecated)
            {
                Border dep_pill;
                if (muted_badge_style) dep_pill.Style(muted_badge_style);
                TextBlock dep_text;
                dep_text.Text(Text(L"CatalogPackageDeprecatedBadge"));
                if (caution_style) dep_text.Style(caution_style);
                dep_pill.Child(dep_text);
                title_row.Children().Append(dep_pill);
            }

            item_content.Children().Append(title_row);

            if (!row.description.empty())
            {
                TextBlock desc;
                desc.Text(FromUtf8(row.description));
                if (secondary_style) desc.Style(secondary_style);
                desc.MaxLines(2);
                desc.TextTrimming(TextTrimming::CharacterEllipsis);
                item_content.Children().Append(desc);
            }

            auto meta = FromUtf8(row.author) + L" · " + FromUtf8(row.catalog_name);
            if (row.format == "thunderstore-v1")
            {
                meta = meta + L" · " + Text(L"CatalogFormatThunderstoreBadge");
            }
            if (row.downloads)
            {
                meta = meta + L" · " + FormatCount(Text(L"CatalogDownloadsCountLabel"), *row.downloads);
            }
            if (row.rating_score)
            {
                meta = meta + L" · ★ " + to_hstring(*row.rating_score);
            }
            TextBlock summary;
            summary.Text(meta);
            if (secondary_style) summary.Style(secondary_style);
            summary.MaxLines(1);
            summary.TextTrimming(TextTrimming::CharacterEllipsis);
            item_content.Children().Append(summary);

            card.Child(item_content);
            ListViewItem item;
            item.Content(card);
            item.HorizontalContentAlignment(HorizontalAlignment::Stretch);
            item.Padding(Thickness{ 0, 3, 0, 3 });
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
            if (BrowseDetailSplitView()) BrowseDetailSplitView().IsPaneOpen(false);
            return;
        }
        auto const& selected = m_catalog_results[static_cast<std::size_t>(index)];
        if (BrowseDetailSplitView()) BrowseDetailSplitView().IsPaneOpen(true);
        BeginCatalogPackageDetails(selected.catalog_id, selected.package_id);
    }

    void MainWindow::CatalogDetailClose_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (BrowseDetailSplitView())
        {
            BrowseDetailSplitView().IsPaneOpen(false);
        }
        m_updating_catalog_results = true;
        CatalogResultsList().SelectedIndex(-1);
        m_updating_catalog_results = false;
    }

    void MainWindow::BeginCatalogPackageDetails(std::string catalog_id, std::string package_id)
    {
        if (!m_core || catalog_id.empty() || package_id.empty())
        {
            CatalogDetailTitleText().Text(Text(L"CatalogPackageDetailsUnavailableStatus"));
            return;
        }
        m_catalog_detail_id = catalog_id;
        m_catalog_detail_package_id = package_id;
        m_catalog_detail_package_name.clear();
        m_catalog_releases.clear();
        m_catalog_detail_json = nullptr;
        m_updating_catalog_release_selection = true;
        CatalogPackageVersionCombo().Items().Clear();
        CatalogPackageVersionCombo().SelectedIndex(-1);
        m_updating_catalog_release_selection = false;
        CatalogDetailTitleText().Text(Text(L"CatalogPackageDetailsLoadingStatus"));
        CatalogDetailAuthorText().Text({});
        CatalogDetailBadgesPanel().Children().Clear();
        CatalogDetailDescriptionText().Text({});
        CatalogDetailCategoriesSection().Visibility(Visibility::Collapsed);
        CatalogDetailDependenciesSection().Visibility(Visibility::Collapsed);
        CatalogTechnicalDetailsText().Text({});
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsLoadingStatus"));
        UpdateCatalogReleaseControls();
        auto const generation = ++m_catalog_detail_generation;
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
            CatalogDetailTitleText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
            CatalogDetailDescriptionText().Text(error_message);
            m_catalog_releases.clear();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
            co_return;
        }
        try
        {
            m_catalog_detail_json = result;
            auto const package = TryGetObject(result, L"package");
            auto const releases = package
                ? TryGetArray(package, L"releases")
                : std::optional<JsonArray>{};
            m_catalog_detail_package_name = package
                ? Utf8(TryGetString(package, L"name").value_or(hstring{}))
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
                        box_value(TryGetString(release, L"version").value_or(hstring{})));
                }
            }
            if (!m_catalog_releases.empty())
            {
                CatalogPackageVersionCombo().SelectedIndex(0);
            }
            m_updating_catalog_release_selection = false;
            PopulateCatalogDetailPane(result);
            UpdateCatalogReleaseControls();
        }
        catch (hresult_error const& error)
        {
            m_updating_catalog_release_selection = false;
            m_catalog_releases.clear();
            CatalogPackageVersionCombo().Items().Clear();
            UpdateCatalogReleaseControls();
            CatalogDetailDescriptionText().Text(error.message());
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
        }
        catch (std::exception const& error)
        {
            m_updating_catalog_release_selection = false;
            m_catalog_releases.clear();
            CatalogPackageVersionCombo().Items().Clear();
            UpdateCatalogReleaseControls();
            CatalogDetailDescriptionText().Text(to_hstring(error.what()));
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
        }
    }

    void MainWindow::CatalogPackageVersion_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_catalog_release_selection)
        {
            if (m_catalog_detail_json)
            {
                PopulateCatalogDetailPane(m_catalog_detail_json);
            }
            UpdateCatalogReleaseControls();
        }
    }

    void MainWindow::UpdateCatalogReleaseControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id
            && !m_profile_mods_loading && !m_profile_mod_operation_running
            && !IsModToggleBusy() && !m_profile_folder_sync_running;
        auto const selected_index = CatalogPackageVersionCombo().SelectedIndex();
        auto const has_release = selected_index >= 0
            && static_cast<std::size_t>(selected_index) < m_catalog_releases.size();
        auto const busy = m_catalog_package_operation_running || m_catalog_package_confirmation_open
            || m_catalog_operation_running || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open;
        auto const search_busy = m_catalog_package_operation_running || m_catalog_operation_running
            || m_profile_mod_operation_running || IsModToggleBusy()
            || m_profile_folder_sync_running || m_profile_mod_update_confirmation_open;
        CatalogPackageVersionCombo().IsEnabled(!busy && !m_catalog_releases.empty());
        CatalogResultsList().IsEnabled(!m_catalog_package_operation_running && !m_profile_mod_operation_running
            && !IsModToggleBusy() && !m_profile_folder_sync_running);
        SearchCatalogsButton().IsEnabled(!search_busy);
        CatalogSearchBox().IsEnabled(!search_busy);
        CatalogSearchSourceCombo().IsEnabled(!search_busy);
        CatalogProfileFilterCombo().IsEnabled(!search_busy);
        if (CatalogGameScopeCombo()) CatalogGameScopeCombo().IsEnabled(!search_busy);

        bool resolution_ready{};
        bool has_platform_artifact{};
        if (has_release)
        {
            auto const& release = m_catalog_releases[static_cast<std::size_t>(selected_index)];
            if (auto const preview = TryGetObject(release, L"resolution_preview"))
            {
                resolution_ready = TryGetString(preview, L"status").value_or(hstring{}) == L"ready";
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
                    auto const os = TryGetString(artifact, L"operating_system").value_or(hstring{});
                    auto const arch = TryGetString(artifact, L"architecture").value_or(hstring{});
                    if (IsCompatibleCatalogPlatform(os, arch))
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
