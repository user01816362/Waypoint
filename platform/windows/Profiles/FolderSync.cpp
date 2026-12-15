#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ClearProfileFolderSyncConflict()
    {
        m_profile_folder_sync_conflict.reset();
        ProfileFolderSyncConflictText().Text(hstring{});
        ProfileFolderSyncConflictText().Visibility(Visibility::Collapsed);
        ProfileFolderSyncResolutionPanel().Visibility(Visibility::Collapsed);
        UpdateProfileFolderSyncControls();
    }

    void MainWindow::UpdateProfileFolderSyncControls()
    {
        auto const active_profile = ActiveProfile();
        auto const selected_profile = SelectedProfile();
        auto const busy = m_profile_folder_sync_running || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_mod_update_confirmation_open
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        auto const conflict_exists = m_profile_folder_sync_conflict.has_value();
        auto const manager_available = m_core != nullptr;
        auto const conflict_matches_active = m_profile_folder_sync_conflict
            && active_profile && m_profile_folder_sync_conflict->profile_id == active_profile->id;
        SyncProfileFolderButton().IsEnabled(manager_available && active_profile.has_value() && !busy && !conflict_exists);
        UseLocalProfileCopyButton().IsEnabled(conflict_matches_active && !busy);
        UseSharedProfileCopyButton().IsEnabled(conflict_matches_active && !busy
            && m_profile_folder_sync_conflict->shared_revision.has_value()
            && m_profile_folder_sync_conflict->shared_copy.has_value());
        if (conflict_exists && !conflict_matches_active)
        {
            auto const pending_profile = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& row)
            {
                return row.id == m_profile_folder_sync_conflict->profile_id;
            });
            auto const profile_name = pending_profile == m_profiles.end()
                ? FromUtf8(m_profile_folder_sync_conflict->profile_id)
                : FromUtf8(pending_profile->name);
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncConflictOtherProfileStatus") + L" " + profile_name);
        }
        ProfileFolderSyncProgressRing().IsActive(busy);
        ProfileFolderSyncProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        ProfilesList().IsEnabled(!busy);
        CreateProfileButton().IsEnabled(manager_available && !busy);
        if (ImportShareCodeButton()) ImportShareCodeButton().IsEnabled(manager_available && !busy && !conflict_matches_active);
        ImportProfileButton().IsEnabled(manager_available && !busy && !conflict_matches_active);
        EnableProfileActions(manager_available && !busy && selected_profile.has_value());
        DeleteProfileButton().IsEnabled(manager_available && !busy && selected_profile.has_value()
            && (!m_profile_folder_sync_conflict || m_profile_folder_sync_conflict->profile_id != selected_profile->id));
        RestoreProfileButton().IsEnabled(manager_available && !busy && selected_profile.has_value()
            && (!m_profile_folder_sync_conflict || m_profile_folder_sync_conflict->profile_id != selected_profile->id));

        auto const selected_installation = std::find_if(m_game_installations.begin(), m_game_installations.end(), [](auto const& row)
        {
            return row.selected && row.present;
        });
        bool target_changes{};
        bool can_unassign{};
        if (selected_profile)
        {
            can_unassign = selected_profile->target_kind != "unassigned";
            if (selected_installation != m_game_installations.end())
            {
                auto const game_target = selected_installation->identity_status == "game-validated"
                    && selected_installation->game_id.has_value();
                auto const target_kind = game_target ? std::string{"game"} : std::string{"installation"};
                auto const target_id = game_target ? *selected_installation->game_id : selected_installation->id;
                ChangeProfileTargetButton().Content(winrt::box_value(Text(game_target
                    ? L"ProfileAssignToSelectedGameButton"
                    : L"ProfileAssignToSelectedInstallationButton")));
                target_changes = selected_profile->target_kind != target_kind
                    || selected_profile->target_id != std::optional<std::string>{target_id};
            }
            else
            {
                ChangeProfileTargetButton().Content(winrt::box_value(Text(L"ProfileAssignToSelectedInstallationButton")));
            }
        }
        ChangeProfileTargetButton().IsEnabled(manager_available && !busy && selected_profile.has_value()
            && selected_installation != m_game_installations.end() && target_changes);
        MoveProfileToUnassignedButton().IsEnabled(manager_available && !busy && can_unassign);
    }

    void MainWindow::BeginProfileFolderSync(
        std::string profile_id,
        std::string folder_path,
        std::optional<std::string> resolution)
    {
        if (!m_core || m_profile_folder_sync_running || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || profile_id.empty() || folder_path.empty())
        {
            return;
        }
        if (!resolution)
        {
            ClearProfileFolderSyncConflict();
        }
        auto const profile = std::find_if(m_profiles.begin(), m_profiles.end(), [&profile_id](auto const& row)
        {
            return row.id == profile_id;
        });
        if (profile == m_profiles.end())
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            return;
        }
        m_profile_folder_sync_running = true;
        ProfileFolderSyncStatusText().Text(Text(resolution ? L"ProfileFolderSyncResolvingStatus" : L"ProfileFolderSyncRunningStatus"));
        UpdateProfileModControls();
        ProfileFolderSyncAsync(std::move(profile_id), std::move(folder_path), std::move(resolution), profile->revision);
    }

    winrt::fire_and_forget MainWindow::ProfileFolderSyncAsync(
        std::string profile_id,
        std::string folder_path,
        std::optional<std::string> resolution,
        std::uint64_t local_revision)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(resolution ? L"resolve-profile-folder-sync" : L"sync-profile-folder");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"folder_path", JsonValue::CreateStringValue(FromUtf8(folder_path)));
        if (resolution)
        {
            JsonObject choice;
            choice.Insert(L"type", JsonValue::CreateStringValue(FromUtf8(*resolution)));
            command.Insert(L"resolution", choice);
        }

        hstring error_message;
        std::string outcome;
        std::optional<std::uint64_t> shared_revision;
        std::optional<std::uint64_t> pulled_local_revision;
        std::string local_copy;
        std::optional<std::string> shared_copy;
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile_id = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const sync = TryGetObject(result, L"sync");
            if (returned_profile_id == profile_id && sync)
            {
                outcome = Utf8(sync.GetNamedString(L"status", L""));
                shared_revision = TryGetUnsigned(sync, L"shared_revision");
                pulled_local_revision = TryGetUnsigned(sync, L"local_revision");
                auto const shared_revision_value = sync.GetNamedValue(L"shared_revision", nullptr);
                auto const shared_revision_valid = shared_revision_value
                    && (shared_revision_value.ValueType() == JsonValueType::Null
                        || (shared_revision_value.ValueType() == JsonValueType::Number && shared_revision.has_value()));
                if (outcome == "conflict")
                {
                    local_copy = Utf8(sync.GetNamedString(L"local_copy", L""));
                    auto const shared_copy_value = sync.GetNamedValue(L"shared_copy", nullptr);
                    auto const shared_copy_valid = shared_copy_value
                        && (shared_copy_value.ValueType() == JsonValueType::Null
                            || shared_copy_value.ValueType() == JsonValueType::String);
                    if (shared_copy_value && shared_copy_value.ValueType() == JsonValueType::String)
                    {
                        auto path = Utf8(shared_copy_value.GetString());
                        if (!path.empty()) shared_copy = std::move(path);
                    }
                    valid_result = shared_revision_valid && shared_copy_valid && !local_copy.empty();
                }
                else
                {
                    valid_result = shared_revision_valid && shared_revision.has_value()
                        && (outcome == "published" || outcome == "pulled" || outcome == "unchanged");
                    if (outcome == "pulled") valid_result = valid_result && pulled_local_revision.has_value();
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
        m_profile_folder_sync_running = false;
        if (!error_message.empty())
        {
            ProfileFolderSyncStatusText().Text(
                Text(resolution ? L"ProfileFolderSyncResolveFailedStatus" : L"ProfileFolderSyncFailedStatus")
                + L" " + error_message);
            UpdateProfileModControls();
            co_return;
        }
        if (!valid_result)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncInvalidResponseStatus"));
            UpdateProfileModControls();
            co_return;
        }

        RefreshProfiles();
        if (outcome == "conflict")
        {
            m_profile_folder_sync_conflict = ProfileFolderSyncConflict{
                profile_id,
                folder_path,
                local_revision,
                shared_revision,
                local_copy,
                shared_copy
            };
            auto const shared_revision_text = shared_revision
                ? to_hstring(*shared_revision) : Text(L"ProfileFolderSyncNoSharedRevisionValue");
            auto const shared_copy_text = shared_copy
                ? FromUtf8(*shared_copy) : Text(L"ProfileFolderSyncSharedCopyUnavailableValue");
            auto const shared_resolution_note = shared_revision
                ? hstring{} : Text(L"ProfileFolderSyncSharedResolutionUnavailableValue");
            auto conflict_details =
                Text(L"ProfileFolderSyncConflictDescription") + L"\n"
                + Text(L"ProfileFolderSyncProfileLabel") + L": " + FromUtf8(profile_id) + L"\n"
                + Text(L"ProfileFolderSyncFolderLabel") + L": " + FromUtf8(folder_path) + L"\n"
                + Text(L"ProfileFolderSyncLocalRevisionLabel") + L": " + to_hstring(local_revision) + L"\n"
                + Text(L"ProfileFolderSyncSharedRevisionLabel") + L": " + shared_revision_text + L"\n"
                + Text(L"ProfileFolderSyncLocalCopyLabel") + L":\n" + FromUtf8(local_copy) + L"\n"
                + Text(L"ProfileFolderSyncSharedCopyLabel") + L":\n" + shared_copy_text;
            if (!shared_resolution_note.empty())
            {
                conflict_details = conflict_details + L"\n" + shared_resolution_note;
            }
            ProfileFolderSyncConflictText().Text(conflict_details);
            ProfileFolderSyncConflictText().Visibility(Visibility::Visible);
            ProfileFolderSyncResolutionPanel().Visibility(Visibility::Visible);
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncConflictStatus"));
        }
        else
        {
            ClearProfileFolderSyncConflict();
            auto status = Text(L"ProfileFolderSyncInvalidResponseStatus");
            if (outcome == "published")
            {
                status = resolution == std::optional<std::string>{"use-local"}
                    ? Text(L"ProfileFolderSyncLocalPublishedStatus")
                    : resolution == std::optional<std::string>{"use-shared"}
                        ? Text(L"ProfileFolderSyncSharedAppliedStatus")
                        : Text(L"ProfileFolderSyncPublishedStatus");
                if (shared_revision) status = status + L" " + to_hstring(*shared_revision);
            }
            else if (outcome == "pulled" && shared_revision && pulled_local_revision)
            {
                status = Text(L"ProfileFolderSyncPulledStatus") + L" " + to_hstring(*shared_revision)
                    + L" · " + Text(L"ProfileFolderSyncLocalRevisionLabel") + L" " + to_hstring(*pulled_local_revision);
            }
            else if (outcome == "unchanged" && shared_revision)
            {
                status = Text(L"ProfileFolderSyncUnchangedStatus") + L" " + to_hstring(*shared_revision);
            }
            ProfileFolderSyncStatusText().Text(status);
        }
        UpdateProfileModControls();
    }

    void MainWindow::SyncProfileFolder_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core || m_profile_folder_sync_running || m_profile_mod_operation_running
            || m_profile_mod_toggle_running)
        {
            return;
        }
        auto const profile = ActiveProfile();
        if (!profile)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            return;
        }
        try
        {
            auto const selected_folder = ShowPickFolder(Text(L"ProfileFolderSyncPickerTitle"));
            if (!selected_folder)
            {
                return;
            }
            BeginProfileFolderSync(profile->id, Utf8(*selected_folder), std::nullopt);
        }
        catch (hresult_error const& error)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncFailedStatus") + L" " + error.message());
        }
    }

    winrt::fire_and_forget MainWindow::ResolveProfileFolderSync_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_profile_folder_sync_running || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || !m_profile_folder_sync_conflict)
        {
            co_return;
        }
        auto const conflict = *m_profile_folder_sync_conflict;
        auto const active_profile = ActiveProfile();
        if (!active_profile || active_profile->id != conflict.profile_id)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            co_return;
        }
        auto const resolution = Utf8(unbox_value<hstring>(sender.as<Button>().Tag()));
        if (resolution != "use-local" && (resolution != "use-shared"
            || !conflict.shared_revision || !conflict.shared_copy))
        {
            co_return;
        }

        ContentDialog confirm;
        auto const use_local = resolution == "use-local";
        confirm.Title(winrt::box_value(Text(use_local ? L"ProfileFolderSyncUseLocalTitle" : L"ProfileFolderSyncUseSharedTitle")));
        confirm.Content(winrt::box_value(Text(use_local ? L"ProfileFolderSyncUseLocalDescription" : L"ProfileFolderSyncUseSharedDescription")
            + L"\n\n" + Text(L"ProfileFolderSyncFolderLabel") + L": " + FromUtf8(conflict.folder_path)));
        confirm.PrimaryButtonText(Text(use_local ? L"UseLocalProfileCopyLabel" : L"UseSharedProfileCopyLabel"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        if (m_profile_folder_sync_running || m_profile_mod_operation_running || m_profile_mod_toggle_running)
        {
            co_return;
        }
        auto const latest_profile = ActiveProfile();
        if (!latest_profile || latest_profile->id != conflict.profile_id
            || !m_profile_folder_sync_conflict
            || m_profile_folder_sync_conflict->folder_path != conflict.folder_path)
        {
            co_return;
        }
        BeginProfileFolderSync(conflict.profile_id, conflict.folder_path, resolution);
    }
}
