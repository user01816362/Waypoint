#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ProfileModUpdate_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        auto const button = sender.as<Button>();
        auto const package_id = Utf8(unbox_value<hstring>(button.Tag()));
        if (package_id.empty())
        {
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateUnavailableStatus"));
            return;
        }
        ReviewProfileModUpdatesAsync({ package_id });
    }

    void MainWindow::UpdateAllProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        ReviewProfileModUpdatesAsync({});
    }

    winrt::fire_and_forget MainWindow::ReviewProfileModUpdatesAsync(std::vector<std::string> package_ids)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            co_return;
        }
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id)
        {
            ProfileModsStatusText().Text(Text(L"ProfileModsNoActiveProfileStatus"));
            co_return;
        }
        auto const expected_revision = m_profile_mods_revision;
        std::vector<ProfileModUpdateCandidate> candidates;
        if (package_ids.empty())
        {
            for (auto const& mod : m_profile_mods)
            {
                if (mod.update_candidate && mod.update_candidate->status == "available")
                {
                    candidates.push_back(*mod.update_candidate);
                }
            }
        }
        else
        {
            for (auto const& package_id : package_ids)
            {
                auto const found = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&package_id](auto const& mod)
                {
                    return mod.package_id == package_id;
                });
                if (found == m_profile_mods.end() || !found->update_candidate
                    || found->update_candidate->status != "available"
                    || !found->update_candidate->candidate_version)
                {
                    ProfileModsStatusText().Text(Text(L"ProfileModUpdateUnavailableStatus"));
                    co_return;
                }
                candidates.push_back(*found->update_candidate);
            }
        }
        if (candidates.empty())
        {
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateNoneAvailableStatus"));
            co_return;
        }
        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatePreviewingStatus"));
        RunProfileModUpdatesAsync(std::move(candidates), profile->id, expected_revision);
    }

    winrt::fire_and_forget MainWindow::RunProfileModUpdatesAsync(
        std::vector<ProfileModUpdateCandidate> candidates,
        std::string profile_id,
        std::uint64_t expected_revision)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto current_revision = expected_revision;
        std::size_t completed_count{};
        std::size_t total_plan_package_count{};
        bool cleanup_pending{};
        bool invalid_response{};
        bool candidate_changed{};
        std::string failed_package_id;
        hstring error_message;
        std::vector<ReviewedProfileModUpdate> reviewed_updates;

        auto const current_profile = ActiveProfile();
        if (!current_profile || current_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id || m_profile_mods_revision != expected_revision)
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateProfileChangedStatus");
            SetProfileModOperationBusy(false);
            BeginProfileModsRefresh();
            co_return;
        }

        JsonArray update_requests;
        for (auto const& candidate : candidates)
        {
            auto const row = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&candidate](auto const& mod)
            {
                return mod.package_id == candidate.package_id;
            });
            if (row == m_profile_mods.end() || !row->update_candidate
                || row->update_candidate->catalog_id != candidate.catalog_id
                || row->update_candidate->current_version != candidate.current_version
                || row->update_candidate->status != candidate.status
                || row->update_candidate->cache_freshness != candidate.cache_freshness
                || row->update_candidate->candidate_version != candidate.candidate_version
                || row->update_candidate->dependency_count != candidate.dependency_count
                || row->update_candidate->artifact.has_value() != candidate.artifact.has_value()
                || (row->update_candidate->artifact && candidate.artifact
                    && (row->update_candidate->artifact->filename != candidate.artifact->filename
                        || row->update_candidate->artifact->size_bytes != candidate.artifact->size_bytes
                        || row->update_candidate->artifact->sha256 != candidate.artifact->sha256))
                || !candidate.candidate_version)
            {
                candidate_changed = true;
                failed_package_id = candidate.package_id;
                break;
            }
            auto const plan_entry = m_profile_mod_update_plan_sha256.find(candidate.package_id);
            if (plan_entry == m_profile_mod_update_plan_sha256.end() || !IsSha256Hex(plan_entry->second))
            {
                invalid_response = true;
                failed_package_id = candidate.package_id;
                break;
            }
            auto const plan_sha256 = FromUtf8(plan_entry->second);

            JsonObject update;
            update.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(candidate.catalog_id)));
            update.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(candidate.package_id)));
            update.Insert(L"current_version", JsonValue::CreateStringValue(FromUtf8(candidate.current_version)));
            update.Insert(L"candidate_version", JsonValue::CreateStringValue(FromUtf8(*candidate.candidate_version)));
            update.Insert(L"expected_plan_sha256", JsonValue::CreateStringValue(plan_sha256));
            update_requests.Append(update);
        }

        if (candidate_changed || invalid_response)
        {
            SetProfileModOperationBusy(false);
            if (candidate_changed)
            {
                m_profile_mod_refresh_notice = Text(L"ProfileModUpdateCandidateChangedStatus");
            }
            else
            {
                m_profile_mod_refresh_notice = Text(L"ProfileModUpdateInvalidPreviewStatus");
            }
            BeginProfileModsRefresh();
            co_return;
        }

        ProfileModsStatusText().Text(Text(L"ProfileModUpdatePreviewingStatus"));
        JsonObject preview;
        try
        {
            auto command = MakeCommand(L"preview-profile-mod-updates");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
            command.Insert(L"updates", update_requests);
            co_await winrt::resume_background();
            preview = m_core->Request(command).GetObject();

            auto const returned_profile = TryGetString(preview, L"profile_id");
            auto const returned_revision = TryGetNonnegativeInteger(preview, L"revision");
            auto const updates = TryGetArray(preview, L"updates");
            if (!returned_profile || Utf8(*returned_profile) != profile_id
                || !returned_revision || *returned_revision != expected_revision
                || !updates || updates->Size() != candidates.size())
            {
                invalid_response = true;
            }
            else
            {
                std::map<std::string, std::string> planned_versions;
                reviewed_updates.reserve(candidates.size());
                for (std::uint32_t index = 0; index < updates->Size(); ++index)
                {
                    auto const candidate_index = static_cast<std::size_t>(index);
                    auto const value = updates->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        invalid_response = true;
                        break;
                    }
                    auto const update = value.GetObject();
                    auto const& source_candidate = candidates[candidate_index];
                    auto const preview_catalog_id = TryGetString(update, L"catalog_id");
                    auto const preview_package_id = TryGetString(update, L"package_id");
                    auto const current_version = TryGetString(update, L"current_version");
                    auto const candidate_version = TryGetString(update, L"candidate_version");
                    auto const status = TryGetString(update, L"status");
                    auto const plan_packages = TryGetArray(update, L"plan_packages");
                    if (!preview_catalog_id || Utf8(*preview_catalog_id) != source_candidate.catalog_id
                        || !preview_package_id || Utf8(*preview_package_id) != source_candidate.package_id
                        || !current_version || Utf8(*current_version) != source_candidate.current_version
                        || !candidate_version || !source_candidate.candidate_version
                        || Utf8(*candidate_version) != *source_candidate.candidate_version
                        || !status || !plan_packages)
                    {
                        invalid_response = true;
                        failed_package_id = source_candidate.package_id;
                        break;
                    }

                    ReviewedProfileModUpdate reviewed;
                    reviewed.catalog_id = Utf8(*preview_catalog_id);
                    reviewed.package_id = Utf8(*preview_package_id);
                    reviewed.current_version = Utf8(*current_version);
                    reviewed.candidate_version = Utf8(*candidate_version);
                    reviewed.status = Utf8(*status);
                    if (reviewed.status == "included-in-update-plan")
                    {
                        auto const reason_code = TryGetString(update, L"reason_code");
                        if (!reason_code || *reason_code != L"dependency-included" || plan_packages->Size() != 0)
                        {
                            invalid_response = true;
                            failed_package_id = reviewed.package_id;
                            break;
                        }
                        reviewed.reason_code = Utf8(*reason_code);
                        auto const included = planned_versions.find(reviewed.package_id);
                        if (included == planned_versions.end() || included->second != reviewed.candidate_version)
                        {
                            invalid_response = true;
                            failed_package_id = reviewed.package_id;
                            break;
                        }
                        reviewed_updates.emplace_back(std::move(reviewed));
                        continue;
                    }
                    if (reviewed.status != "available")
                    {
                        candidate_changed = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }

                    auto const plan_sha256 = TryGetString(update, L"plan_sha256");
                    auto const dependency_count = TryGetNonnegativeInteger(update, L"dependency_count");
                    auto const root_artifact_json = TryGetObject(update, L"artifact");
                    auto const root_filename = root_artifact_json
                        ? TryGetString(root_artifact_json, L"filename") : std::optional<hstring>{};
                    auto const root_size = root_artifact_json
                        ? TryGetPositiveInteger(root_artifact_json, L"size_bytes") : std::optional<std::uint64_t>{};
                    auto const root_sha_val = root_artifact_json
                        ? root_artifact_json.GetNamedValue(L"sha256", nullptr) : nullptr;
                    auto const root_checksum_status = root_artifact_json
                        ? TryGetString(root_artifact_json, L"checksum_status") : std::optional<hstring>{};
                    std::optional<std::string> parsed_root_sha256;
                    bool valid_root_sha = true;
                    if (root_sha_val && root_sha_val.ValueType() == JsonValueType::String)
                    {
                        auto sha = Utf8(root_sha_val.GetString());
                        if (!IsSha256Hex(sha)) valid_root_sha = false;
                        else parsed_root_sha256 = std::move(sha);
                    }
                    else if (root_sha_val && root_sha_val.ValueType() != JsonValueType::Null)
                    {
                        valid_root_sha = false;
                    }
                    auto const root_checksum_str = root_checksum_status
                        ? Utf8(*root_checksum_status)
                        : (parsed_root_sha256 ? std::string("verified") : std::string("computed-on-download"));
                    if (!plan_sha256 || !IsSha256Hex(Utf8(*plan_sha256)) || !dependency_count
                        || plan_packages->Size() == 0 || *dependency_count != plan_packages->Size() - 1
                        || !root_filename || !root_size || !valid_root_sha
                        || (!parsed_root_sha256 && root_checksum_str != "computed-on-download")
                        || !source_candidate.artifact
                        || Utf8(*root_filename) != source_candidate.artifact->filename
                        || *root_size != source_candidate.artifact->size_bytes
                        || parsed_root_sha256 != source_candidate.artifact->sha256)
                    {
                        invalid_response = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }
                    reviewed.plan_sha256 = Utf8(*plan_sha256);
                    std::set<std::string> planned_ids;
                    bool root_present{};
                    for (std::uint32_t package_index = 0; package_index < plan_packages->Size(); ++package_index)
                    {
                        auto const package_value = plan_packages->GetAt(package_index);
                        if (package_value.ValueType() != JsonValueType::Object)
                        {
                            invalid_response = true;
                            break;
                        }
                        auto const package_json = package_value.GetObject();
                        auto const catalog_id = TryGetString(package_json, L"catalog_id");
                        auto const package_id = TryGetString(package_json, L"package_id");
                        auto const package_version = TryGetString(package_json, L"version");
                        auto const action = TryGetString(package_json, L"action");
                        auto const previous_version_value = package_json.GetNamedValue(L"previous_version", nullptr);
                        auto const dependencies = TryGetArray(package_json, L"dependencies");
                        auto const enabled = package_json.GetNamedValue(L"enabled", nullptr);
                        auto const artifact_json = TryGetObject(package_json, L"artifact");
                        auto const filename = artifact_json
                            ? TryGetString(artifact_json, L"filename") : std::optional<hstring>{};
                        auto const size_bytes = artifact_json
                            ? TryGetPositiveInteger(artifact_json, L"size_bytes") : std::optional<std::uint64_t>{};
                        auto const sha_val = artifact_json
                            ? artifact_json.GetNamedValue(L"sha256", nullptr) : nullptr;
                        auto const checksum_status = artifact_json
                            ? TryGetString(artifact_json, L"checksum_status") : std::optional<hstring>{};
                        std::optional<std::string> parsed_sha256;
                        bool valid_sha = true;
                        if (sha_val && sha_val.ValueType() == JsonValueType::String)
                        {
                            auto sha = Utf8(sha_val.GetString());
                            if (!IsSha256Hex(sha)) valid_sha = false;
                            else parsed_sha256 = std::move(sha);
                        }
                        else if (sha_val && sha_val.ValueType() != JsonValueType::Null)
                        {
                            valid_sha = false;
                        }
                        auto const checksum_str = checksum_status
                            ? Utf8(*checksum_status)
                            : (parsed_sha256 ? std::string("verified") : std::string("computed-on-download"));
                        if (!catalog_id || catalog_id->empty() || !package_id || package_id->empty() || !package_version
                            || package_version->empty() || !action
                            || (*action != L"add" && *action != L"update" && *action != L"keep")
                            || !previous_version_value || !dependencies || !enabled
                            || enabled.ValueType() != JsonValueType::Boolean
                            || !filename || filename->empty() || !size_bytes || !valid_sha
                            || (!parsed_sha256 && checksum_str != "computed-on-download")
                            || !planned_ids.insert(Utf8(*package_id)).second)
                        {
                            invalid_response = true;
                            break;
                        }
                        std::optional<std::string> previous_version;
                        if (previous_version_value.ValueType() == JsonValueType::String)
                        {
                            if (previous_version_value.GetString().empty())
                            {
                                invalid_response = true;
                                break;
                            }
                            previous_version = Utf8(previous_version_value.GetString());
                        }
                        else if (previous_version_value.ValueType() != JsonValueType::Null)
                        {
                            invalid_response = true;
                            break;
                        }
                        auto const action_text = Utf8(*action);
                        if ((action_text == "add" && previous_version)
                            || (action_text != "add" && !previous_version)
                            || (action_text == "keep" && *previous_version != Utf8(*package_version)))
                        {
                            invalid_response = true;
                            break;
                        }

                        ReviewedProfileModPlanPackage package;
                        package.catalog_id = Utf8(*catalog_id);
                        package.package_id = Utf8(*package_id);
                        package.version = Utf8(*package_version);
                        package.action = action_text;
                        package.previous_version = std::move(previous_version);
                        package.enabled = enabled.GetBoolean();
                        package.artifact = ReviewedProfileModArtifact{
                            Utf8(*filename), *size_bytes, std::move(parsed_sha256), checksum_str
                        };
                        for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                        {
                            auto const dependency = dependencies->GetAt(dependency_index);
                            if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                            {
                                invalid_response = true;
                                break;
                            }
                            package.dependencies.emplace_back(Utf8(dependency.GetString()));
                        }
                        if (invalid_response) break;
                        if (package.package_id == reviewed.package_id)
                        {
                            root_present = package.action == "update"
                                && package.previous_version.has_value()
                                && package.version == reviewed.candidate_version
                                && package.catalog_id == reviewed.catalog_id
                                && package.artifact.filename == Utf8(*root_filename)
                                && package.artifact.size_bytes == *root_size
                                && package.artifact.sha256 == parsed_root_sha256;
                        }
                        planned_versions[package.package_id] = package.version;
                        reviewed.plan_packages.emplace_back(std::move(package));
                    }
                    if (invalid_response || !root_present)
                    {
                        invalid_response = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }
                    total_plan_package_count += reviewed.plan_packages.size();
                    if (total_plan_package_count > 4096)
                    {
                        invalid_response = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }
                    reviewed_updates.emplace_back(std::move(reviewed));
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
        if (!error_message.empty() || invalid_response || candidate_changed)
        {
            SetProfileModOperationBusy(false);
            auto status = invalid_response
                ? Text(L"ProfileModUpdateInvalidPreviewStatus")
                : candidate_changed ? Text(L"ProfileModUpdateCandidateChangedStatus")
                    : Text(L"ProfileModUpdatePreviewFailedStatus");
            if (!error_message.empty()) status = status + L" " + error_message;
            m_profile_mod_refresh_notice = status;
            BeginProfileModsRefresh();
            co_return;
        }
        if (reviewed_updates.size() != candidates.size())
        {
            SetProfileModOperationBusy(false);
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateInvalidPreviewStatus");
            BeginProfileModsRefresh();
            co_return;
        }

        auto const latest_profile = ActiveProfile();
        if (!latest_profile || latest_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id || m_profile_mods_revision != expected_revision)
        {
            SetProfileModOperationBusy(false);
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateProfileChangedStatus");
            BeginProfileModsRefresh();
            co_return;
        }

        std::wstring review = Text(L"ProfileModUpdateReviewIntro").c_str();
        review += L"\n\n";
        for (auto const& update : reviewed_updates)
        {
            auto const title = FromUtf8(update.package_id) + L" · "
                + FromUtf8(update.current_version) + L" → " + FromUtf8(update.candidate_version)
                + L"\n" + Text(L"CatalogPackageReviewCatalogPrefix") + L" "
                + FromUtf8(update.catalog_id) + L"\n";
            review.append(title.c_str());
            if (update.status == "included-in-update-plan")
            {
                auto const included = Text(L"ProfileModUpdateIncludedInPlanStatus") + L"\n\n";
                review.append(included.c_str());
                continue;
            }
            auto const fingerprint = Text(L"ProfileModUpdatePlanFingerprintLabel") + L": "
                + FromUtf8(update.plan_sha256) + L"\n"
                + Text(L"ProfileModUpdateResolvedPlanLabel") + L"\n";
            review.append(fingerprint.c_str());
            for (auto const& package : update.plan_packages)
            {
                auto const action_label = package.action == "add" ? Text(L"ProfileModUpdatePlanActionAdd")
                    : package.action == "update" ? Text(L"ProfileModUpdatePlanActionUpdate")
                    : Text(L"ProfileModUpdatePlanActionKeep");
                auto const previous = package.previous_version
                    ? FromUtf8(*package.previous_version) : Text(L"ProfileModUpdatePlanNewPackage");
                auto const enabled_label = Text(package.enabled
                    ? L"ProfileModUpdatePlanCurrentlyEnabled" : L"ProfileModUpdatePlanCurrentlyDisabled");
                auto const hash_display = package.artifact.sha256
                    ? FromUtf8(*package.artifact.sha256)
                    : Text(L"CatalogChecksumComputedOnDownload");
                auto const package_line = hstring(L"• ") + action_label + L" · " + FromUtf8(package.package_id)
                    + L" · " + Text(L"ProfileModUpdateCandidateVersionLabel") + L" " + FromUtf8(package.version)
                    + L" · " + Text(L"ProfileModUpdatePlanPreviousVersion") + L" " + previous
                    + L" · " + enabled_label + L"\n"
                    + hstring(L"  ") + FromUtf8(package.artifact.filename) + L" · "
                    + Text(L"CatalogArtifactSizeLabel") + L" " + FormatByteSize(package.artifact.size_bytes)
                    + L" · " + Text(L"CatalogArtifactHashLabel") + L" " + hash_display + L"\n";
                review.append(package_line.c_str());
                if (!package.dependencies.empty())
                {
                    auto dependency_line = hstring(L"  ") + Text(L"ProfileModUpdatePlanDependenciesPrefix") + L": ";
                    for (std::size_t dependency_index = 0; dependency_index < package.dependencies.size(); ++dependency_index)
                    {
                        if (dependency_index != 0) dependency_line = dependency_line + L", ";
                        dependency_line = dependency_line + FromUtf8(package.dependencies[dependency_index]);
                    }
                    dependency_line = dependency_line + L"\n";
                    review.append(dependency_line.c_str());
                }
            }
            review += L"\n";
        }
        auto const boundary = Text(L"ProfileModUpdateReviewBoundary");
        review.append(boundary.c_str());

        TextBlock review_text;
        review_text.Text(hstring(review));
        review_text.TextWrapping(TextWrapping::Wrap);
        review_text.IsTextSelectionEnabled(true);
        ScrollViewer review_scroll;
        review_scroll.Content(review_text);
        review_scroll.MaxHeight(520);

        m_profile_mod_update_confirmation_open = true;
        UpdateProfileModControls();
        ContentDialog confirmation;
        confirmation.Title(winrt::box_value(Text(candidates.size() == 1
            ? L"ProfileModUpdateReviewTitle" : L"ProfileModUpdateAllReviewTitle")));
        confirmation.Content(review_scroll);
        confirmation.PrimaryButtonText(Text(L"ProfileModUpdateConfirmAction"));
        confirmation.CloseButtonText(Text(L"CancelButton"));
        confirmation.DefaultButton(ContentDialogButton::Close);
        auto const decision = co_await ShowDialogSafelyAsync(confirmation);
        m_profile_mod_update_confirmation_open = false;
        UpdateProfileModControls();
        if (decision != ContentDialogResult::Primary)
        {
            SetProfileModOperationBusy(false);
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateCancelledStatus"));
            co_return;
        }

        auto const confirmed_profile = ActiveProfile();
        if (!confirmed_profile || confirmed_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id || m_profile_mods_revision != expected_revision)
        {
            SetProfileModOperationBusy(false);
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateProfileChangedStatus");
            BeginProfileModsRefresh();
            co_return;
        }

        UpdateDownloadsPollingTimer();

        for (std::size_t index = 0; index < reviewed_updates.size(); ++index)
        {
            auto const& update = reviewed_updates[index];
            failed_package_id = update.package_id;
            co_await ui_thread;
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateProgressStatus") + L" "
                + to_hstring(index + 1) + L" / " + to_hstring(reviewed_updates.size()) + L" · "
                + FromUtf8(update.package_id) + L" · " + FromUtf8(update.candidate_version));
            if (update.status == "included-in-update-plan")
            {
                ++completed_count;
                continue;
            }
            co_await winrt::resume_background();
            auto command = MakeCommand(L"download-catalog-package");
            command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(update.catalog_id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(update.package_id)));
            command.Insert(L"version", JsonValue::CreateStringValue(FromUtf8(update.candidate_version)));
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(current_revision)));
            command.Insert(L"expected_plan_sha256", JsonValue::CreateStringValue(FromUtf8(update.plan_sha256)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

            try
            {
                auto const result = m_core->Request(command).GetObject();
                auto const parsed = TryParseCatalogPackageDownloadResult(
                    result, profile_id, update.package_id, update.candidate_version, current_revision);
                if (!parsed)
                {
                    invalid_response = true;
                    break;
                }
                current_revision = parsed->revision;
                cleanup_pending = cleanup_pending || parsed->cleanup_pending;
                ++completed_count;
            }
            catch (hresult_error const& error)
            {
                error_message = error.message();
                break;
            }
            catch (std::exception const& error)
            {
                error_message = to_hstring(error.what());
                break;
            }
        }

        co_await ui_thread;
        m_profile_mod_update_confirmation_open = false;
        SetProfileModOperationBusy(false);
        RefreshDownloads();
        if (cleanup_pending) RefreshPackageRecovery();
        hstring completion_status;
        if (!error_message.empty() || invalid_response || candidate_changed)
        {
            completion_status = completed_count == 0
                ? Text(L"ProfileModUpdateFailedStatus")
                : Text(L"ProfileModUpdatePartialFailureStatus") + L" "
                    + to_hstring(completed_count) + L" / " + to_hstring(reviewed_updates.size());
            completion_status = completion_status + L" " + Text(L"ProfileModUpdateFailedAtLabel")
                + L" " + FromUtf8(failed_package_id);
            if (invalid_response)
            {
                completion_status = completion_status + L" · " + Text(L"ProfileModUpdateInvalidResponseStatus");
            }
            else if (candidate_changed)
            {
                completion_status = completion_status + L" · " + Text(L"ProfileModUpdateCandidateChangedStatus");
            }
            else if (!error_message.empty())
            {
                completion_status = completion_status + L" · " + error_message;
            }
            completion_status = completion_status + L"\n" + Text(L"ProfileModUpdatePartialBoundary");
        }
        else
        {
            completion_status = Text(L"ProfileModUpdateCompletedStatus") + L" "
                + to_hstring(completed_count) + L" / " + to_hstring(reviewed_updates.size())
                + L"\n" + Text(L"ProfileModUpdateBoundary");
        }
        if (cleanup_pending)
        {
            completion_status = completion_status + L"\n" + Text(L"CatalogPackageCleanupPendingStatus");
        }
        m_profile_mod_refresh_notice = completion_status;
        RefreshProfiles();
        BeginProfileModsRefresh();
    }
}
