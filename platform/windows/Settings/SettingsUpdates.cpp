#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::SetAppUpdateBusy(bool busy)
    {
        m_app_update_operation_running = busy;
        CheckForUpdatesButton().IsEnabled(!busy);
        StageAppUpdateButton().IsEnabled(!busy && m_availableAppUpdate.has_value());
        if (RefreshStagedUpdatesButton()) RefreshStagedUpdatesButton().IsEnabled(!busy && !m_staged_updates_loading);
        AppUpdateProgressRing().IsActive(busy);
        AppUpdateProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        if (!busy)
        {
            UpdateDownloadsPollingTimer();
        }
    }

    void MainWindow::BeginAppUpdateCheck(bool allowAutomaticStaging)
    {
        if (!m_core)
        {
            AppUpdateStatusText().Text(Text(L"CoreUnavailableStatus"));
            return;
        }
        if (m_app_update_operation_running)
        {
            return;
        }
        m_availableAppUpdate.reset();
        SetAppUpdateBusy(true);
        StageAppUpdateButton().IsEnabled(false);
        AppUpdateStatusText().Text(Text(L"AppUpdateCheckingStatus"));
        AppUpdateDetailsText().Visibility(Visibility::Collapsed);
        CheckAppUpdateAsync(allowAutomaticStaging);
    }

    void MainWindow::BeginAppUpdateStage(std::string expected_tag, bool automatic)
    {
        if (!m_core || expected_tag.empty() || m_app_update_operation_running)
        {
            return;
        }
        SetAppUpdateBusy(true);
        AppUpdateStatusText().Text(Text(automatic ? L"AppUpdateAutoStagingStatus" : L"AppUpdateStagingStatus"));
        StageAppUpdateAsync(expected_tag, automatic);
    }

    winrt::fire_and_forget MainWindow::CheckAppUpdateAsync(bool allowAutomaticStaging)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"check-app-update");
        auto const channel_item = UpdateChannelCombo().SelectedItem().try_as<ComboBoxItem>();
        auto const expected_channel = (channel_item && channel_item.Tag())
            ? Utf8(unbox_value<hstring>(channel_item.Tag()))
            : std::string{ "stable" };
        bool update_available{};
        bool up_to_date{};
        bool malformed_response{};
        AvailableAppUpdate update;
        hstring error_message;

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const status = TryGetString(response, L"status");
            if (!status)
            {
                malformed_response = true;
            }
            else if (*status == L"up-to-date")
            {
                auto const channel = TryGetString(response, L"channel");
                up_to_date = channel && Utf8(*channel) == expected_channel
                    && (expected_channel == "stable" || expected_channel == "nightly");
                malformed_response = !up_to_date;
            }
            else if (*status == L"update-available")
            {
                auto const update_json = TryGetObject(response, L"update");
                std::optional<hstring> tag;
                std::optional<hstring> channel;
                std::optional<hstring> release_notes;
                std::optional<hstring> published_at;
                std::optional<hstring> source;
                JsonValue raw_version{ nullptr };
                JsonObject asset{ nullptr };
                if (update_json)
                {
                    tag = TryGetString(update_json, L"tag");
                    channel = TryGetString(update_json, L"channel");
                    release_notes = TryGetString(update_json, L"release_notes");
                    published_at = TryGetString(update_json, L"published_at");
                    source = TryGetString(update_json, L"source");
                    raw_version = update_json.GetNamedValue(L"version", nullptr);
                    asset = TryGetObject(update_json, L"asset");
                }
                std::optional<hstring> asset_name;
                std::optional<hstring> download_url;
                std::optional<std::uint64_t> size;
                std::optional<hstring> sha256;
                std::optional<hstring> signature_status;
                if (asset)
                {
                    asset_name = TryGetString(asset, L"name");
                    download_url = TryGetString(asset, L"download_url");
                    size = TryGetPositiveInteger(asset, L"size_bytes");
                    sha256 = TryGetString(asset, L"sha256");
                    signature_status = TryGetString(asset, L"signature_status");
                }
                auto const version_is_string = raw_version && raw_version.ValueType() == JsonValueType::String;
                auto const version_is_null = raw_version && raw_version.ValueType() == JsonValueType::Null;
                auto const version_text = version_is_string
                    ? raw_version.GetString()
                    : hstring{};
                auto const channel_is_valid = channel && Utf8(*channel) == expected_channel
                    && (expected_channel == "stable" || expected_channel == "nightly");
                auto const version_matches_channel = channel_is_valid
                    && ((*channel == L"stable" && version_is_string && !version_text.empty()
                            && version_text.size() <= 64
                            && std::none_of(version_text.begin(), version_text.end(), [](wchar_t character) { return std::iswcntrl(character); }))
                        || (*channel == L"nightly" && version_is_null));
                std::wstring tag_text = tag ? std::wstring(tag->c_str(), tag->size()) : std::wstring{};
                std::wstring download_url_text = download_url
                    ? std::wstring(download_url->c_str(), download_url->size())
                    : std::wstring{};
                auto const valid_tag = tag && !tag->empty() && tag->size() <= 64
                    && std::none_of(tag_text.begin(), tag_text.end(), [](wchar_t character) { return std::iswcntrl(character); })
                    && tag_text.find(L'/') == std::wstring::npos
                    && tag_text.find(L'\\') == std::wstring::npos
                    && ((expected_channel == "stable" && tag_text[0] == L'v')
                        || (expected_channel == "nightly" && std::wstring_view(tag_text).rfind(L"nightly-", 0) == 0));
                constexpr std::uint64_t MaxUpdateAssetBytes = 2ULL * 1024ULL * 1024ULL * 1024ULL;
                auto const valid_response = update_json
                    && valid_tag
                    && channel_is_valid
                    && version_matches_channel
                    && release_notes && release_notes->size() <= 512U * 1024U
                    && published_at && !published_at->empty() && published_at->size() <= 128
                    && source && *source == L"GitHub Releases"
                    && asset_name && *asset_name == CurrentUpdateAssetName()
                    && download_url && IsTrustedGithubReleaseUrl(std::wstring_view(download_url_text))
                    && size && *size <= MaxUpdateAssetBytes
                    && sha256 && IsSha256Hex(Utf8(*sha256))
                    && std::none_of(sha256->begin(), sha256->end(), [](wchar_t character) { return character >= L'A' && character <= L'F'; })
                    && signature_status && *signature_status == L"unsigned";
                if (valid_response)
                {
                    update.tag = Utf8(*tag);
                    update.version = version_is_string ? Utf8(version_text) : std::string{};
                    update.published_at = Utf8(*published_at);
                    update.release_notes = Utf8(*release_notes);
                    update.source = Utf8(*source);
                    update.asset_name = Utf8(*asset_name);
                    update.size_bytes = *size;
                    update.expected_sha256 = Utf8(*sha256);
                    update_available = true;
                }
                else
                {
                    malformed_response = true;
                }
            }
            else
            {
                malformed_response = true;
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
        SetAppUpdateBusy(false);
        RefreshDownloads();
        if (malformed_response)
        {
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckFailedStatus") + L" " + Text(L"AppUpdateMalformedResponseError"));
            co_return;
        }
        if (!error_message.empty())
        {
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckFailedStatus") + L" " + error_message);
            co_return;
        }
        if (up_to_date)
        {
            m_availableAppUpdate.reset();
            StageAppUpdateButton().IsEnabled(false);
            AppUpdateDetailsText().Text(L"");
            AppUpdateDetailsText().Visibility(Visibility::Collapsed);
            AppUpdateStatusText().Text(Text(L"AppUpdateUpToDateStatus"));
            co_return;
        }
        if (update_available)
        {
            ShowAvailableAppUpdate(update);
            if (allowAutomaticStaging && m_download_updates_automatically && DownloadUpdatesAutomaticallyToggle().IsOn())
            {
                BeginAppUpdateStage(update.tag, true);
            }
            co_return;
        }

        m_availableAppUpdate.reset();
        StageAppUpdateButton().IsEnabled(false);
        AppUpdateDetailsText().Text(L"");
        AppUpdateDetailsText().Visibility(Visibility::Collapsed);
        AppUpdateStatusText().Text(Text(L"AppUpdateUnavailableStatus"));
    }

    void MainWindow::ShowAvailableAppUpdate(AvailableAppUpdate const& update)
    {
        m_availableAppUpdate = update;
        auto const visible_version = update.version.empty() ? update.tag : update.version;
        AppUpdateStatusText().Text(Text(L"AppUpdateAvailableStatus") + L" " + FromUtf8(visible_version));

        auto details = Text(L"AppUpdateTagLabel") + L": " + FromUtf8(update.tag) + L"\n";
        if (!update.version.empty())
        {
            details = details + Text(L"AppUpdateVersionLabel") + L": " + FromUtf8(update.version) + L"\n";
        }
        auto const source = update.source == "GitHub Releases"
            ? Text(L"AppUpdateSourceGitHubReleases")
            : FromUtf8(update.source);
        details = details
            + Text(L"AppUpdateSourceLabel") + L": " + source + L"\n"
            + Text(L"AppUpdatePublishedLabel") + L": " + FromUtf8(update.published_at) + L"\n"
            + Text(L"AppUpdateAssetLabel") + L": " + FromUtf8(update.asset_name) + L"\n"
            + Text(L"AppUpdateSizeLabel") + L": " + FormatByteSize(update.size_bytes) + L"\n"
            + Text(L"AppUpdateExpectedHashLabel") + L": " + FromUtf8(update.expected_sha256) + L"\n"
            + Text(L"AppUpdateSignatureLabel") + L": " + Text(L"AppUpdateSignatureUnsigned");
        if (!update.release_notes.empty())
        {
            details = details + L"\n\n" + Text(L"AppUpdateReleaseNotesLabel") + L":\n" + FromUtf8(update.release_notes);
        }
        AppUpdateDetailsText().Text(details);
        AppUpdateDetailsText().Visibility(Visibility::Visible);
        StageAppUpdateButton().IsEnabled(!m_app_update_operation_running);
    }

    winrt::fire_and_forget MainWindow::CheckForUpdates_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!co_await SaveSettingsFromControlsAsync())
        {
            co_return;
        }
        BeginAppUpdateCheck();
    }

    winrt::fire_and_forget MainWindow::StageAppUpdate_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_availableAppUpdate || m_app_update_operation_running)
        {
            co_return;
        }
        if (!co_await SaveSettingsFromControlsAsync())
        {
            co_return;
        }
        if (!m_availableAppUpdate || m_app_update_operation_running)
        {
            co_return;
        }

        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"AppUpdateConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"AppUpdateConfirmDescription") + L"\n\n" + Text(L"AppUpdateTagLabel")
            + L": " + FromUtf8(m_availableAppUpdate->tag)
            + L" (" + FormatByteSize(m_availableAppUpdate->size_bytes) + L")"));
        confirm.PrimaryButtonText(Text(L"AppUpdateConfirmStage"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        auto const expected_tag = m_availableAppUpdate->tag;
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        BeginAppUpdateStage(expected_tag, false);
    }

    winrt::fire_and_forget MainWindow::StageAppUpdateAsync(std::string expected_tag, bool automatic)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto const selected_update = m_availableAppUpdate;
        auto command = MakeCommand(L"stage-app-update");
        command.Insert(L"expected_tag", JsonValue::CreateStringValue(FromUtf8(expected_tag)));
        if (!selected_update || selected_update->tag != expected_tag
            || !IsSha256Hex(selected_update->expected_sha256)
            || selected_update->size_bytes == 0 || selected_update->size_bytes > 2'147'483'648ULL)
        {
            SetAppUpdateBusy(false);
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckAgainStatus"));
            co_return;
        }
        auto const expected_size = selected_update->size_bytes;
        command.Insert(L"expected_sha256", JsonValue::CreateStringValue(FromUtf8(selected_update->expected_sha256)));
        command.Insert(L"expected_size", JsonValue::CreateNumberValue(static_cast<double>(expected_size)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        UpdateDownloadsPollingTimer();

        hstring error_message;
        std::string staged_path;
        std::string verified_hash;
        std::string integrity_status;
        std::string tag;
        std::string platform_target;
        std::uint64_t staged_size_bytes{};
        bool malformed_response{};

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_path = TryGetString(response, L"path");
            auto const raw_hash = TryGetString(response, L"sha256");
            auto const raw_integrity = TryGetString(response, L"integrity_status");
            auto const raw_tag = TryGetString(response, L"tag");
            auto const raw_platform_target = TryGetString(response, L"platform_target");
            auto const raw_signature = TryGetString(response, L"signature_status");
            auto const size = TryGetPositiveInteger(response, L"size_bytes");
            if (selected_update && selected_update->tag == expected_tag
                && raw_path && !raw_path->empty()
                && raw_hash && IsSha256Hex(Utf8(*raw_hash))
                && Utf8(*raw_hash) == selected_update->expected_sha256
                && raw_integrity && *raw_integrity == L"sha256-verified"
                && raw_tag && Utf8(*raw_tag) == expected_tag
                && raw_platform_target && *raw_platform_target == CurrentUpdatePlatformTarget()
                && raw_signature && *raw_signature == L"unsigned"
                && size && *size == selected_update->size_bytes)
            {
                staged_path = Utf8(*raw_path);
                verified_hash = Utf8(*raw_hash);
                integrity_status = Utf8(*raw_integrity);
                tag = Utf8(*raw_tag);
                platform_target = Utf8(*raw_platform_target);
                staged_size_bytes = *size;
            }
            else
            {
                malformed_response = true;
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
        SetAppUpdateBusy(false);
        RefreshDownloads();
        if (malformed_response)
        {
            auto const failure_status = automatic ? L"AppUpdateAutoStageFailedStatus" : L"AppUpdateStageFailedStatus";
            AppUpdateStatusText().Text(Text(failure_status) + L" " + Text(L"AppUpdateMalformedResponseError"));
            co_return;
        }
        if (!error_message.empty())
        {
            auto const failure_status = automatic ? L"AppUpdateAutoStageFailedStatus" : L"AppUpdateStageFailedStatus";
            AppUpdateStatusText().Text(Text(failure_status) + L" " + error_message);
            co_return;
        }
        if (staged_path.empty() || verified_hash.empty() || tag.empty())
        {
            AppUpdateStatusText().Text(Text(L"AppUpdateUnavailableStatus"));
            co_return;
        }

        m_availableAppUpdate.reset();
        StageAppUpdateButton().IsEnabled(false);
        auto details = Text(L"AppUpdateTagLabel") + L": " + FromUtf8(tag) + L"\n"
            + Text(L"AppUpdatePlatformLabel") + L": " + FromUtf8(platform_target) + L"\n"
            + Text(L"AppUpdateStagedPathLabel") + L": " + FromUtf8(staged_path) + L"\n"
            + Text(L"AppUpdateSizeLabel") + L": " + FormatByteSize(staged_size_bytes) + L"\n"
            + Text(L"AppUpdateVerifiedHashLabel") + L": " + FromUtf8(verified_hash) + L"\n"
            + Text(L"AppUpdateSignatureLabel") + L": " + Text(L"AppUpdateSignatureUnsigned");
        if (!integrity_status.empty())
        {
            auto const integrity = integrity_status == "sha256-verified"
                ? Text(L"AppUpdateIntegritySha256Verified")
                : FromUtf8(integrity_status);
            details = details + L"\n" + Text(L"AppUpdateIntegrityLabel") + L": " + integrity;
        }
        AppUpdateDetailsText().Text(details);
        AppUpdateDetailsText().Visibility(Visibility::Visible);
        AppUpdateStatusText().Text(Text(automatic ? L"AppUpdateAutoStagedStatus" : L"AppUpdateStagedStatus"));
        RefreshStagedUpdates();
    }

    void MainWindow::RefreshStagedUpdates_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (StagedUpdatesSection())
        {
            StagedUpdatesSection().Visibility(Visibility::Visible);
        }
        RefreshStagedUpdates();
    }

    void MainWindow::RefreshStagedUpdates()
    {
        if (!m_core || m_staged_updates_loading)
        {
            return;
        }
        m_staged_updates_loading = true;
        if (RefreshStagedUpdatesButton()) RefreshStagedUpdatesButton().IsEnabled(false);
        RefreshStagedUpdatesAsync();
    }

    winrt::fire_and_forget MainWindow::RefreshStagedUpdatesAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        std::vector<std::string> tags;
        hstring error_message;

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(MakeCommand(L"list-staged-updates")).GetObject();
            if (auto const arr = TryGetArray(result, L"tags"))
            {
                tags.reserve(arr->Size());
                for (std::uint32_t i = 0; i < arr->Size(); ++i)
                {
                    if (arr->GetAt(i).ValueType() == JsonValueType::String)
                    {
                        auto tag = Utf8(arr->GetStringAt(i));
                        if (!tag.empty()) tags.emplace_back(std::move(tag));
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
        m_staged_updates_loading = false;
        if (RefreshStagedUpdatesButton()) RefreshStagedUpdatesButton().IsEnabled(!m_app_update_operation_running);
        if (!StagedUpdatesSection() || !StagedUpdatesList() || !StagedUpdatesStatusText())
        {
            co_return;
        }
        StagedUpdatesList().Children().Clear();
        if (!error_message.empty())
        {
            StagedUpdatesStatusText().Text(Text(L"OperationFailedPrefix") + L" " + error_message);
            co_return;
        }
        m_staged_update_tags = std::move(tags);
        if (m_staged_update_tags.empty())
        {
            StagedUpdatesStatusText().Text(Text(L"StagedUpdatesNoneStatus"));
            co_return;
        }
        StagedUpdatesSection().Visibility(Visibility::Visible);
        StagedUpdatesStatusText().Text(FormatCount(Text(L"StagedUpdatesCountStatus"), m_staged_update_tags.size()));
        for (auto const& tag : m_staged_update_tags)
        {
            Grid row;
            row.ColumnSpacing(8);
            ColumnDefinition label_col;
            label_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
            ColumnDefinition action_col;
            action_col.Width(GridLengthHelper::Auto());
            row.ColumnDefinitions().Append(label_col);
            row.ColumnDefinitions().Append(action_col);

            TextBlock tag_text;
            tag_text.Text(FromUtf8(tag));
            tag_text.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
            tag_text.VerticalAlignment(VerticalAlignment::Center);
            Grid::SetColumn(tag_text, 0);
            row.Children().Append(tag_text);

            Button recover_btn;
            recover_btn.Content(winrt::box_value(Text(L"RecoverStagedUpdateButton")));
            recover_btn.Click([weak = get_weak(), tag](IInspectable const&, RoutedEventArgs const&)
            {
                if (auto self = weak.get())
                {
                    self->RecoverStagedUpdateAsync(tag);
                }
            });
            Grid::SetColumn(recover_btn, 1);
            row.Children().Append(recover_btn);

            StagedUpdatesList().Children().Append(row);
        }
    }

    winrt::fire_and_forget MainWindow::RecoverStagedUpdateAsync(std::string tag)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || tag.empty() || m_app_update_operation_running)
        {
            co_return;
        }
        SetAppUpdateBusy(true);
        AppUpdateStatusText().Text(Text(L"StagedUpdateRecoveringStatus"));

        auto command = MakeCommand(L"recover-staged-update");
        command.Insert(L"tag", JsonValue::CreateStringValue(FromUtf8(tag)));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::string recovered_tag;
        std::string platform_target;
        std::string path;
        std::uint64_t size_bytes{};
        std::string sha256;
        std::string integrity_status;

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            recovered_tag = Utf8(result.GetNamedString(L"tag", L""));
            platform_target = Utf8(result.GetNamedString(L"platform_target", L""));
            path = Utf8(result.GetNamedString(L"path", L""));
            size_bytes = TryGetUnsigned(result, L"size_bytes").value_or(0);
            sha256 = Utf8(TryGetString(result, L"sha256").value_or(L""));
            integrity_status = Utf8(result.GetNamedString(L"integrity_status", L""));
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
        SetAppUpdateBusy(false);
        if (!error_message.empty())
        {
            AppUpdateStatusText().Text(Text(L"StagedUpdateRecoverFailedStatus") + L" " + error_message);
            co_return;
        }
        auto details = Text(L"AppUpdateTagLabel") + L": " + FromUtf8(recovered_tag) + L"\n"
            + Text(L"AppUpdatePlatformLabel") + L": " + FromUtf8(platform_target) + L"\n"
            + Text(L"AppUpdateStagedPathLabel") + L": " + FromUtf8(path) + L"\n"
            + Text(L"AppUpdateSizeLabel") + L": " + FormatByteSize(size_bytes) + L"\n"
            + Text(L"AppUpdateVerifiedHashLabel") + L": " + FromUtf8(sha256) + L"\n"
            + Text(L"AppUpdateSignatureLabel") + L": " + Text(L"AppUpdateSignatureUnsigned");
        if (!integrity_status.empty())
        {
            auto const integrity = integrity_status == "sha256-verified"
                ? Text(L"AppUpdateIntegritySha256Verified")
                : FromUtf8(integrity_status);
            details = details + L"\n" + Text(L"AppUpdateIntegrityLabel") + L": " + integrity;
        }
        AppUpdateDetailsText().Text(details);
        AppUpdateDetailsText().Visibility(Visibility::Visible);
        AppUpdateStatusText().Text(Text(L"StagedUpdateRecoveredStatus"));
        RefreshStagedUpdates();
        RefreshActivity();
    }

    void MainWindow::ClearStorageCleanupScanResults()
    {
        if (m_storage_cleanup_running)
        {
            return;
        }
        m_unused_packages.clear();
        m_unused_total_reclaimable_bytes = 0;
        m_last_scan_include_history = false;
        if (PruneStorageCleanupButton())
        {
            PruneStorageCleanupButton().IsEnabled(false);
        }
        if (StorageCleanupDetailsText())
        {
            StorageCleanupDetailsText().Text({});
            StorageCleanupDetailsText().Visibility(Visibility::Collapsed);
        }
        if (StorageCleanupStatusText())
        {
            StorageCleanupStatusText().Text(Text(L"StorageCleanupRescanPromptStatus"));
        }
    }

    void MainWindow::ScanStorageCleanup_Click(IInspectable const&, RoutedEventArgs const&)
    {
        ScanStorageCleanup();
    }

    void MainWindow::ScanStorageCleanup()
    {
        if (!m_core || m_storage_cleanup_running)
        {
            return;
        }
        bool const include_history = IncludeHistoryRetainedCheckBox()
            && IncludeHistoryRetainedCheckBox().IsChecked()
            && IncludeHistoryRetainedCheckBox().IsChecked().Value();
        ScanStorageCleanupAsync(include_history);
    }

    winrt::fire_and_forget MainWindow::ScanStorageCleanupAsync(bool include_history_retained)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_storage_cleanup_running)
        {
            co_return;
        }
        m_storage_cleanup_running = true;
        if (IncludeHistoryRetainedCheckBox()) IncludeHistoryRetainedCheckBox().IsEnabled(false);
        if (ScanStorageCleanupButton()) ScanStorageCleanupButton().IsEnabled(false);
        if (PruneStorageCleanupButton()) PruneStorageCleanupButton().IsEnabled(false);
        if (StorageCleanupProgressRing())
        {
            StorageCleanupProgressRing().IsActive(true);
            StorageCleanupProgressRing().Visibility(Visibility::Visible);
        }
        if (StorageCleanupStatusText())
        {
            StorageCleanupStatusText().Text(Text(L"StorageCleanupScanningStatus"));
        }

        auto command = MakeCommand(L"list-unused-packages");
        command.Insert(L"include_history_retained", JsonValue::CreateBooleanValue(include_history_retained));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::vector<UnusedPackageRow> rows;
        std::uint64_t total_reclaimable_bytes{};
        std::uint64_t total_stored_bytes{};
        std::uint64_t total_stored_count{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            total_reclaimable_bytes = TryGetUnsigned(result, L"total_reclaimable_bytes").value_or(0);
            total_stored_bytes = TryGetUnsigned(result, L"total_stored_bytes").value_or(0);
            total_stored_count = TryGetUnsigned(result, L"total_stored_count").value_or(0);
            if (auto const pkgs = TryGetArray(result, L"packages"))
            {
                rows.reserve(pkgs->Size());
                for (std::uint32_t i = 0; i < pkgs->Size(); ++i)
                {
                    if (pkgs->GetAt(i).ValueType() != JsonValueType::Object) continue;
                    auto const pkg = pkgs->GetObjectAt(i);
                    UnusedPackageRow row;
                    row.package_id = Utf8(pkg.GetNamedString(L"package_id", L""));
                    row.version = Utf8(pkg.GetNamedString(L"version", L""));
                    row.file_count = TryGetUnsigned(pkg, L"file_count").value_or(0);
                    row.total_bytes = TryGetUnsigned(pkg, L"total_bytes").value_or(0);
                    row.retained_for_history = pkg.GetNamedBoolean(L"retained_for_history", false);
                    if (!row.package_id.empty() && !row.version.empty())
                    {
                        rows.emplace_back(std::move(row));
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
        m_storage_cleanup_running = false;
        if (IncludeHistoryRetainedCheckBox()) IncludeHistoryRetainedCheckBox().IsEnabled(true);
        if (ScanStorageCleanupButton()) ScanStorageCleanupButton().IsEnabled(true);
        if (StorageCleanupProgressRing())
        {
            StorageCleanupProgressRing().IsActive(false);
            StorageCleanupProgressRing().Visibility(Visibility::Collapsed);
        }
        if (!error_message.empty())
        {
            if (PruneStorageCleanupButton())
            {
                PruneStorageCleanupButton().IsEnabled(!m_unused_packages.empty());
            }
            if (StorageCleanupStatusText())
            {
                StorageCleanupStatusText().Text(Text(L"StorageCleanupFailedStatus") + L" " + error_message);
            }
            co_return;
        }

        m_unused_packages = std::move(rows);
        m_unused_total_reclaimable_bytes = total_reclaimable_bytes;
        m_unused_total_stored_bytes = total_stored_bytes;
        m_unused_total_stored_count = total_stored_count;
        m_last_scan_include_history = include_history_retained;

        if (PruneStorageCleanupButton())
        {
            PruneStorageCleanupButton().IsEnabled(!m_unused_packages.empty());
        }
        if (StorageCleanupStatusText())
        {
            if (m_unused_packages.empty())
            {
                StorageCleanupStatusText().Text(
                    Text(L"StorageCleanupNoneFoundStatus") + L" · "
                    + Text(L"StorageCleanupStoredTotalPrefix") + L" "
                    + FormatByteSize(m_unused_total_stored_bytes)
                    + L" (" + to_hstring(m_unused_total_stored_count) + L")");
            }
            else
            {
                StorageCleanupStatusText().Text(
                    FormatCount(Text(L"StorageCleanupReclaimableCountStatus"), m_unused_packages.size())
                    + L" · " + FormatByteSize(m_unused_total_reclaimable_bytes)
                    + L" / " + FormatByteSize(m_unused_total_stored_bytes));
            }
        }
        if (StorageCleanupDetailsText())
        {
            if (m_unused_packages.empty())
            {
                StorageCleanupDetailsText().Text({});
                StorageCleanupDetailsText().Visibility(Visibility::Collapsed);
            }
            else
            {
                std::wstring lines;
                auto const limit = std::min<std::size_t>(m_unused_packages.size(), 20U);
                for (std::size_t i = 0; i < limit; ++i)
                {
                    auto const& pkg = m_unused_packages[i];
                    if (i != 0U) lines += L"\n";
                    lines += L"• ";
                    lines += FromUtf8(pkg.package_id).c_str();
                    lines += L" ";
                    lines += FromUtf8(pkg.version).c_str();
                    lines += L" · ";
                    lines += FormatByteSize(pkg.total_bytes).c_str();
                }
                if (m_unused_packages.size() > limit)
                {
                    lines += L"\n…";
                }
                StorageCleanupDetailsText().Text(hstring(lines));
                StorageCleanupDetailsText().Visibility(Visibility::Visible);
            }
        }
    }

    winrt::fire_and_forget MainWindow::PruneStorageCleanup_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_storage_cleanup_running || m_unused_packages.empty())
        {
            co_return;
        }
        bool const include_history = m_last_scan_include_history;
        auto const packages_snapshot = m_unused_packages;
        auto const reclaimable_snapshot = m_unused_total_reclaimable_bytes;

        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"StorageCleanupConfirmTitle")));
        confirm.Content(winrt::box_value(
            Text(L"StorageCleanupConfirmDescription") + L"\n\n"
            + FormatCount(Text(L"StorageCleanupReclaimableCountStatus"), packages_snapshot.size())
            + L" · " + FormatByteSize(reclaimable_snapshot)));
        confirm.PrimaryButtonText(Text(L"StorageCleanupConfirmAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        if (!m_core || m_storage_cleanup_running || m_unused_packages.empty()
            || m_last_scan_include_history != include_history
            || m_unused_packages != packages_snapshot)
        {
            co_return;
        }

        m_storage_cleanup_running = true;
        if (IncludeHistoryRetainedCheckBox()) IncludeHistoryRetainedCheckBox().IsEnabled(false);
        if (ScanStorageCleanupButton()) ScanStorageCleanupButton().IsEnabled(false);
        if (PruneStorageCleanupButton()) PruneStorageCleanupButton().IsEnabled(false);
        if (StorageCleanupProgressRing())
        {
            StorageCleanupProgressRing().IsActive(true);
            StorageCleanupProgressRing().Visibility(Visibility::Visible);
        }
        if (StorageCleanupStatusText())
        {
            StorageCleanupStatusText().Text(Text(L"StorageCleanupPruningStatus"));
        }

        JsonArray pkgs_json;
        for (auto const& pkg : packages_snapshot)
        {
            JsonObject entry;
            entry.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(pkg.package_id)));
            entry.Insert(L"version", JsonValue::CreateStringValue(FromUtf8(pkg.version)));
            pkgs_json.Append(entry);
        }
        auto command = MakeCommand(L"prune-unused-packages");
        command.Insert(L"packages", pkgs_json);
        command.Insert(L"include_history_retained", JsonValue::CreateBooleanValue(include_history));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::size_t removed_count{};
        std::size_t skipped_referenced_count{};
        std::size_t skipped_modified_count{};
        std::size_t pending_recovery_count{};
        std::uint64_t reclaimed_bytes{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const removed = TryGetArray(result, L"removed")) removed_count = removed->Size();
            if (auto const skipped_ref = TryGetArray(result, L"skipped_referenced")) skipped_referenced_count = skipped_ref->Size();
            if (auto const skipped_mod = TryGetArray(result, L"skipped_modified")) skipped_modified_count = skipped_mod->Size();
            if (auto const pending = TryGetArray(result, L"pending_recovery")) pending_recovery_count = pending->Size();
            reclaimed_bytes = TryGetUnsigned(result, L"reclaimed_bytes").value_or(0);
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
        m_storage_cleanup_running = false;
        if (IncludeHistoryRetainedCheckBox()) IncludeHistoryRetainedCheckBox().IsEnabled(true);
        if (ScanStorageCleanupButton()) ScanStorageCleanupButton().IsEnabled(true);
        if (StorageCleanupProgressRing())
        {
            StorageCleanupProgressRing().IsActive(false);
            StorageCleanupProgressRing().Visibility(Visibility::Collapsed);
        }
        if (!error_message.empty())
        {
            if (PruneStorageCleanupButton())
            {
                PruneStorageCleanupButton().IsEnabled(!m_unused_packages.empty());
            }
            if (StorageCleanupStatusText())
            {
                StorageCleanupStatusText().Text(Text(L"StorageCleanupFailedStatus") + L" " + error_message);
            }
            co_return;
        }
        m_unused_packages.clear();
        m_unused_total_reclaimable_bytes = 0;
        if (PruneStorageCleanupButton())
        {
            PruneStorageCleanupButton().IsEnabled(false);
        }
        if (StorageCleanupDetailsText())
        {
            StorageCleanupDetailsText().Text({});
            StorageCleanupDetailsText().Visibility(Visibility::Collapsed);
        }
        if (StorageCleanupStatusText())
        {
            auto status = FormatCount(Text(L"StorageCleanupPrunedStatus"), removed_count)
                + L" · " + FormatByteSize(reclaimed_bytes);
            if (skipped_referenced_count > 0U)
            {
                status = status + L" · " + FormatCount(Text(L"StorageCleanupSkippedReferencedCount"), skipped_referenced_count);
            }
            if (skipped_modified_count > 0U)
            {
                status = status + L" · " + FormatCount(Text(L"StorageCleanupSkippedModifiedCount"), skipped_modified_count);
            }
            if (pending_recovery_count > 0U)
            {
                status = status + L" · " + FormatCount(Text(L"StorageCleanupPendingRecoveryCount"), pending_recovery_count);
            }
            StorageCleanupStatusText().Text(status);
        }
        if (pending_recovery_count > 0U)
        {
            RefreshPackageRecovery();
        }
        RefreshActivity();
    }

    winrt::fire_and_forget MainWindow::SaveSettings_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        (void)co_await SaveSettingsFromControlsAsync();
    }
}
