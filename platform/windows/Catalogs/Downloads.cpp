#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::SetCatalogPackageOperationBusy(bool busy)
    {
        m_catalog_package_operation_running = busy;
        CatalogPackageProgressRing().IsActive(busy);
        CatalogPackageProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateCatalogControls();
        UpdateCatalogReleaseControls();
        if (!busy)
        {
            UpdateDownloadsPollingTimer();
        }
    }

    winrt::fire_and_forget MainWindow::DownloadCatalogPackage_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            co_return;
        }
        auto const selected_index = CatalogPackageVersionCombo().SelectedIndex();
        if (selected_index < 0 || static_cast<std::size_t>(selected_index) >= m_catalog_releases.size())
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
            co_return;
        }
        auto const profile = ActiveProfile();
        if (!profile || profile->id != m_profile_mods_profile_id || m_profile_mods_loading
            || m_profile_mod_operation_running || IsModToggleBusy()
            || m_profile_folder_sync_running)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageProfileRequiredStatus"));
            co_return;
        }
        auto const selected_profile_revision = m_profile_mods_revision;

        auto const release = m_catalog_releases[static_cast<std::size_t>(selected_index)];
        auto const version = TryGetString(release, L"version").value_or(hstring{});
        auto const artifacts = TryGetArray(release, L"artifacts");
        bool has_platform_artifact{};
        if (artifacts)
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
        if (!has_platform_artifact || version.empty())
        {
            UpdateCatalogReleaseControls();
            co_return;
        }

        auto const selected_catalog_id = m_catalog_detail_id;
        auto const selected_package_id = m_catalog_detail_package_id;
        auto const selected_package_name = m_catalog_detail_package_name;
        auto const detail_generation = m_catalog_detail_generation;
        auto const profile_snapshot = *profile;
        SetCatalogPackageOperationBusy(true);
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageResolvingPlanStatus"));
        auto preview_command = MakeCommand(L"preview-catalog-package-install");
        preview_command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(selected_catalog_id)));
        preview_command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected_package_id)));
        preview_command.Insert(L"version", JsonValue::CreateStringValue(version));
        preview_command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_snapshot.id)));
        preview_command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected_profile_revision)));
        JsonObject install_preview{ nullptr };
        hstring preview_error;
        winrt::apartment_context preview_ui_thread;
        co_await winrt::resume_background();
        try
        {
            install_preview = m_core->Request(preview_command).GetObject();
        }
        catch (hresult_error const& error)
        {
            preview_error = error.message();
        }
        catch (std::exception const& error)
        {
            preview_error = to_hstring(error.what());
        }
        co_await preview_ui_thread;
        SetCatalogPackageOperationBusy(false);
        if (detail_generation != m_catalog_detail_generation)
        {
            co_return;
        }
        if (!preview_error.empty())
        {
            CatalogPackageOperationStatusText().Text(
                Text(L"CatalogPackagePlanBlockedStatus") + L" " + preview_error);
            co_return;
        }
        auto const plan_sha256 = TryGetString(install_preview, L"plan_sha256");
        auto const planned_packages = TryGetArray(install_preview, L"plan_packages");
        auto const preview_profile_id = TryGetString(install_preview, L"profile_id");
        auto const preview_catalog_id = TryGetString(install_preview, L"catalog_id");
        auto const preview_package_id = TryGetString(install_preview, L"package_id");
        auto const preview_version = TryGetString(install_preview, L"version");
        auto const preview_revision = TryGetNonnegativeInteger(install_preview, L"revision");
        auto const preview_game_files_modified = install_preview.GetNamedValue(L"game_files_modified", nullptr);
        bool valid_preview = plan_sha256 && IsSha256Hex(Utf8(*plan_sha256))
            && std::none_of(plan_sha256->begin(), plan_sha256->end(), [](wchar_t character) { return character >= L'A' && character <= L'F'; })
            && planned_packages && planned_packages->Size() > 0 && planned_packages->Size() <= 256
            && preview_profile_id && Utf8(*preview_profile_id) == profile_snapshot.id
            && preview_catalog_id && Utf8(*preview_catalog_id) == selected_catalog_id
            && preview_package_id && Utf8(*preview_package_id) == selected_package_id
            && preview_version && *preview_version == version
            && preview_revision && *preview_revision == selected_profile_revision
            && preview_game_files_modified && preview_game_files_modified.ValueType() == JsonValueType::Boolean
            && !preview_game_files_modified.GetBoolean();
        std::wstring planned_package_text;
        bool root_found{};
        if (valid_preview)
        {
            for (std::uint32_t index = 0; index < planned_packages->Size(); ++index)
            {
                auto const value = planned_packages->GetAt(index);
                if (value.ValueType() != JsonValueType::Object)
                {
                    valid_preview = false;
                    break;
                }
                auto const item = value.GetObject();
                auto const item_catalog = TryGetString(item, L"catalog_id");
                auto const item_package = TryGetString(item, L"package_id");
                auto const item_version = TryGetString(item, L"version");
                auto const action = TryGetString(item, L"action");
                auto const enabled_value = item.GetNamedValue(L"enabled", nullptr);
                auto const dependencies = TryGetArray(item, L"dependencies");
                auto const raw_previous = item.GetNamedValue(L"previous_version", nullptr);
                auto const artifact = TryGetObject(item, L"artifact");
                auto const filename = artifact ? TryGetString(artifact, L"filename") : std::optional<hstring>{};
                auto const artifact_sha = artifact ? TryGetString(artifact, L"sha256") : std::optional<hstring>{};
                auto const checksum_status = artifact ? TryGetString(artifact, L"checksum_status") : std::optional<hstring>{};
                auto const artifact_size = artifact ? TryGetPositiveInteger(artifact, L"size_bytes") : std::optional<std::uint64_t>{};
                std::optional<hstring> previous_version;
                if (raw_previous && raw_previous.ValueType() == JsonValueType::String)
                {
                    previous_version = raw_previous.GetString();
                }
                else if (raw_previous && raw_previous.ValueType() != JsonValueType::Null)
                {
                    valid_preview = false;
                    break;
                }
                bool const sha_valid = (artifact_sha && IsSha256Hex(Utf8(*artifact_sha)))
                    || (!artifact_sha && checksum_status && *checksum_status == L"computed-on-download");
                if (!item_catalog || item_catalog->empty() || !item_package || item_package->empty()
                    || !item_version || item_version->empty() || !action
                    || (*action != L"add" && *action != L"update" && *action != L"keep")
                    || !enabled_value || enabled_value.ValueType() != JsonValueType::Boolean
                    || !dependencies || dependencies->Size() > 256
                    || !filename || filename->empty() || !sha_valid || !artifact_size)
                {
                    valid_preview = false;
                    break;
                }
                if (Utf8(*item_package) == selected_package_id)
                {
                    root_found = Utf8(*item_version) == Utf8(version);
                }
                std::wstring dependency_text;
                for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                {
                    auto const dependency = dependencies->GetAt(dependency_index);
                    if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                    {
                        valid_preview = false;
                        break;
                    }
                    if (!dependency_text.empty())
                    {
                        dependency_text += L", ";
                    }
                    dependency_text += dependency.GetString().c_str();
                }
                if (!valid_preview)
                {
                    break;
                }
                auto const action_label = *action == L"add" ? Text(L"CatalogPackagePlanActionAdd")
                    : *action == L"update" ? Text(L"CatalogPackagePlanActionUpdate")
                    : Text(L"CatalogPackagePlanActionKeep");
                hstring previous_label;
                if (previous_version && !previous_version->empty())
                {
                    previous_label = hstring(L" · ") + Text(L"CatalogPackagePlanPreviousPrefix")
                        + L" " + *previous_version;
                }
                auto const hash_display = artifact_sha
                    ? *artifact_sha
                    : Text(L"CatalogChecksumComputedOnDownload");
                auto const line = hstring(L"• ") + *item_package + L" · " + *item_version
                    + L" · " + action_label + previous_label + L" · "
                    + Text(L"CatalogPackagePlanEnabledPrefix") + L" "
                    + Text(enabled_value.GetBoolean() ? L"CatalogPackagePlanEnabledYes" : L"CatalogPackagePlanEnabledNo") + L"\n"
                    + L"  " + Text(L"CatalogPackagePlanDependenciesPrefix") + L" " + dependency_text + L"\n"
                    + L"  " + *filename + L" · " + FormatByteSize(*artifact_size)
                    + L" · " + Text(L"CatalogArtifactHashLabel") + L": " + hash_display + L"\n";
                planned_package_text.append(line.c_str());
            }
            valid_preview = valid_preview && root_found;
        }
        if (!valid_preview)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackagePlanBlockedStatus"));
            co_return;
        }

        std::wstring plan_text = Text(L"CatalogPackageReviewIntro").c_str();
        plan_text += L"\n\n";
        auto const package_line = Text(L"CatalogPackageReviewPackagePrefix")
            + L" " + FromUtf8(selected_package_name)
            + L" · " + FromUtf8(selected_package_id)
            + L" · " + version + L"\n"
            + Text(L"CatalogPackageReviewCatalogPrefix") + L" " + FromUtf8(selected_catalog_id)
            + L"\n\n";
        plan_text.append(package_line.c_str());
        plan_text.append(planned_package_text);
        auto const fingerprint_line = hstring(L"\n") + Text(L"CatalogPackagePlanFingerprintPrefix")
            + L" " + *plan_sha256 + L"\n";
        plan_text.append(fingerprint_line.c_str());
        auto const profile_line = hstring(L"\n") + Text(L"CatalogPackageProfilePrefix") + L" "
            + FromUtf8(profile_snapshot.name) + L"\n\n" + Text(L"CatalogPackageReviewBoundary");
        plan_text.append(profile_line.c_str());

        TextBlock review_text;
        review_text.Text(hstring(plan_text));
        review_text.TextWrapping(TextWrapping::Wrap);
        review_text.IsTextSelectionEnabled(true);
        ScrollViewer review_scroll;
        review_scroll.Content(review_text);
        review_scroll.MaxHeight(420);

        m_catalog_package_confirmation_open = true;
        UpdateCatalogReleaseControls();
        ContentDialog confirmation;
        confirmation.Title(winrt::box_value(Text(L"CatalogPackageReviewTitle")));
        confirmation.Content(review_scroll);
        confirmation.PrimaryButtonText(Text(L"CatalogPackageDownloadConfirmAction"));
        confirmation.CloseButtonText(Text(L"CancelButton"));
        confirmation.DefaultButton(ContentDialogButton::Close);
        auto const decision = co_await ShowDialogSafelyAsync(confirmation);
        m_catalog_package_confirmation_open = false;
        if (decision != ContentDialogResult::Primary)
        {
            UpdateCatalogControls();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageCancelledStatus"));
            co_return;
        }

        auto const current_profile = ActiveProfile();
        if (!current_profile || current_profile->id != profile_snapshot.id
            || m_profile_mods_profile_id != profile_snapshot.id
            || m_profile_mods_revision != selected_profile_revision
            || m_catalog_detail_id != selected_catalog_id
            || m_catalog_detail_package_id != selected_package_id
            || m_catalog_detail_generation != detail_generation)
        {
            BeginProfileModsRefresh();
            UpdateCatalogControls();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageProfileChangedStatus"));
            co_return;
        }

        auto command = MakeCommand(L"download-catalog-package");
        command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(selected_catalog_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected_package_id)));
        command.Insert(L"version", JsonValue::CreateStringValue(version));
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(current_profile->id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected_profile_revision)));
        command.Insert(L"expected_plan_sha256", JsonValue::CreateStringValue(*plan_sha256));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        auto const expected_profile_id = current_profile->id;
        auto const expected_package_id = selected_package_id;
        auto const expected_version = Utf8(version);

        SetCatalogPackageOperationBusy(true);
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDownloadingStatus"));
        UpdateDownloadsPollingTimer();

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t package_count{};
        std::uint64_t downloaded_count{};
        std::uint64_t reused_count{};
        bool valid_result{};
        bool invalid_response{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const raw_profile_id = result.GetNamedValue(L"profile_id", nullptr);
            auto const raw_root_package_id = result.GetNamedValue(L"root_package_id", nullptr);
            auto const raw_root_version = result.GetNamedValue(L"root_version", nullptr);
            auto const raw_revision = result.GetNamedValue(L"revision", nullptr);
            auto const raw_package_count = result.GetNamedValue(L"package_count", nullptr);
            auto const raw_downloaded_count = result.GetNamedValue(L"downloaded_count", nullptr);
            auto const raw_reused_count = result.GetNamedValue(L"reused_count", nullptr);
            auto const raw_cleanup_pending = result.GetNamedValue(L"cleanup_pending", nullptr);
            auto const raw_game_files_modified = result.GetNamedValue(L"game_files_modified", nullptr);
            auto const raw_modded_launch_available = result.GetNamedValue(L"modded_launch_available", nullptr);

            auto parse_nonnegative_integer = [](JsonValue const& value, std::uint64_t& parsed)
            {
                if (value.ValueType() != JsonValueType::Number)
                {
                    return false;
                }
                auto const number = value.GetNumber();
                if (!std::isfinite(number) || number < 0.0 || std::floor(number) != number
                    || number >= static_cast<double>(std::numeric_limits<std::int64_t>::max()))
                {
                    return false;
                }
                parsed = static_cast<std::uint64_t>(number);
                return true;
            };

            std::uint64_t response_revision{};
            std::uint64_t response_package_count{};
            std::uint64_t response_downloaded_count{};
            std::uint64_t response_reused_count{};
            bool const valid_counts = raw_revision && parse_nonnegative_integer(raw_revision, response_revision)
                && raw_package_count && parse_nonnegative_integer(raw_package_count, response_package_count)
                && raw_downloaded_count && parse_nonnegative_integer(raw_downloaded_count, response_downloaded_count)
                && raw_reused_count && parse_nonnegative_integer(raw_reused_count, response_reused_count)
                && response_revision >= selected_profile_revision
                && response_package_count > 0
                && response_downloaded_count <= response_package_count
                && response_reused_count == response_package_count - response_downloaded_count;
            bool const valid_flags = raw_cleanup_pending && raw_cleanup_pending.ValueType() == JsonValueType::Boolean
                && raw_game_files_modified && raw_game_files_modified.ValueType() == JsonValueType::Boolean
                && !raw_game_files_modified.GetBoolean()
                && raw_modded_launch_available && raw_modded_launch_available.ValueType() == JsonValueType::Boolean;
            valid_result = raw_profile_id && raw_profile_id.ValueType() == JsonValueType::String
                && Utf8(raw_profile_id.GetString()) == expected_profile_id
                && raw_root_package_id && raw_root_package_id.ValueType() == JsonValueType::String
                && Utf8(raw_root_package_id.GetString()) == expected_package_id
                && raw_root_version && raw_root_version.ValueType() == JsonValueType::String
                && Utf8(raw_root_version.GetString()) == expected_version
                && valid_counts && valid_flags;
            if (!valid_result)
            {
                invalid_response = true;
            }
            else
            {
                package_count = response_package_count;
                downloaded_count = response_downloaded_count;
                reused_count = response_reused_count;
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
        SetCatalogPackageOperationBusy(false);
        RefreshDownloads();
        RefreshPackageRecovery();
        hstring completion_status;
        if (invalid_response)
        {
            completion_status = Text(L"CatalogPackageActionFailedStatus") + L" " + Text(L"CatalogPackageInvalidResponseStatus");
        }
        else if (!error_message.empty())
        {
            completion_status = Text(L"CatalogPackageActionFailedStatus") + L" " + error_message;
        }
        else
        {
            completion_status =
                Text(L"CatalogPackageAddedStatus") + L" " + to_hstring(package_count)
                + L" · " + Text(L"CatalogPackageDownloadedCount") + L" " + to_hstring(downloaded_count)
                + L" · " + Text(L"CatalogPackageReusedCount") + L" " + to_hstring(reused_count);
            RefreshProfiles();
            BeginProfileModsRefresh();
        }
        UpdateCatalogReleaseControls();
        CatalogPackageOperationStatusText().Text(completion_status);
    }
}
