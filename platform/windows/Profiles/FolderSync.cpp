#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::UpdateProfileFolderSyncControls()
    {
        auto const busy = m_profile_folder_sync_running || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_mod_update_confirmation_open
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open
            || m_deployment_operation_running;
        auto const manager_available = m_core != nullptr;
        if (ProfileFolderSyncProgressRing())
        {
            ProfileFolderSyncProgressRing().IsActive(m_profile_folder_sync_running);
            ProfileFolderSyncProgressRing().Visibility(m_profile_folder_sync_running ? Visibility::Visible : Visibility::Collapsed);
        }
        if (ProfilesList()) ProfilesList().IsEnabled(!busy);
        if (CreateProfileButton()) CreateProfileButton().IsEnabled(manager_available && !busy);
        if (ImportShareCodeButton()) ImportShareCodeButton().IsEnabled(manager_available && !busy);
        if (ImportProfileButton()) ImportProfileButton().IsEnabled(manager_available && !busy);
    }

    winrt::fire_and_forget MainWindow::ShowProfileFolderSyncDialogAsync(std::string profile_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const is_blocked = [this]()
        {
            return !m_core || m_profile_folder_sync_running || m_profile_mod_operation_running
                || IsModToggleBusy() || m_profile_mod_update_confirmation_open
                || m_catalog_package_operation_running || m_catalog_package_confirmation_open
                || m_deployment_operation_running;
        };
        if (is_blocked() || profile_id.empty())
        {
            co_return;
        }
        auto const profile = FindProfileById(profile_id);
        if (!profile)
        {
            SetStatus(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            co_return;
        }

        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");

        // If a pending conflict already exists for this preset, let the user resolve it directly.
        bool resolving_existing_conflict = m_profile_folder_sync_conflict
            && m_profile_folder_sync_conflict->profile_id == profile_id;
        std::string folder_path;
        std::optional<std::string> resolution;

        if (!resolving_existing_conflict)
        {
            StackPanel intro_stack;
            intro_stack.Spacing(8);
            TextBlock preset_label;
            preset_label.Text(FromUtf8(profile->name) + L" · " + ProfileTargetLabel(*profile));
            preset_label.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            preset_label.TextWrapping(TextWrapping::Wrap);
            intro_stack.Children().Append(preset_label);

            TextBlock desc;
            desc.Text(Text(L"ProfileFolderSyncDialogDescription"));
            if (secondary_style) desc.Style(secondary_style);
            intro_stack.Children().Append(desc);

            ContentDialog intro_dialog;
            intro_dialog.Title(winrt::box_value(Text(L"ProfileFolderSyncDialogTitle")));
            intro_dialog.Content(intro_stack);
            intro_dialog.PrimaryButtonText(Text(L"SyncProfileFolderButtonLabel"));
            intro_dialog.CloseButtonText(Text(L"CancelButton"));
            intro_dialog.DefaultButton(ContentDialogButton::Primary);
            if (co_await ShowDialogSafelyAsync(intro_dialog) != ContentDialogResult::Primary)
            {
                co_return;
            }
            if (is_blocked() || !FindProfileById(profile_id))
            {
                SetStatus(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
                co_return;
            }

            try
            {
                auto const selected_folder = ShowPickFolder(Text(L"ProfileFolderSyncPickerTitle"));
                if (!selected_folder)
                {
                    co_return;
                }
                folder_path = Utf8(*selected_folder);
            }
            catch (hresult_error const& error)
            {
                SetStatus(Text(L"ProfileFolderSyncFailedStatus") + L" " + error.message());
                co_return;
            }
            if (is_blocked() || !FindProfileById(profile_id))
            {
                SetStatus(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
                co_return;
            }
        }
        else
        {
            folder_path = m_profile_folder_sync_conflict->folder_path;
        }

        while (true)
        {
            if (resolving_existing_conflict && m_profile_folder_sync_conflict)
            {
                auto const conflict = *m_profile_folder_sync_conflict;
                auto const shared_revision_text = conflict.shared_revision
                    ? to_hstring(*conflict.shared_revision) : Text(L"ProfileFolderSyncNoSharedRevisionValue");
                auto const shared_copy_text = conflict.shared_copy
                    ? FromUtf8(*conflict.shared_copy) : Text(L"ProfileFolderSyncSharedCopyUnavailableValue");
                auto const shared_resolution_note = conflict.shared_revision
                    ? hstring{} : Text(L"ProfileFolderSyncSharedResolutionUnavailableValue");

                auto conflict_details =
                    Text(L"ProfileFolderSyncConflictDescription") + L"\n\n"
                    + Text(L"ProfileFolderSyncProfileLabel") + L": " + FromUtf8(conflict.profile_id) + L"\n"
                    + Text(L"ProfileFolderSyncFolderLabel") + L": " + FromUtf8(conflict.folder_path) + L"\n"
                    + Text(L"ProfileFolderSyncLocalRevisionLabel") + L": " + to_hstring(conflict.local_revision) + L"\n"
                    + Text(L"ProfileFolderSyncSharedRevisionLabel") + L": " + shared_revision_text + L"\n"
                    + Text(L"ProfileFolderSyncLocalCopyLabel") + L":\n" + FromUtf8(conflict.local_copy) + L"\n"
                    + Text(L"ProfileFolderSyncSharedCopyLabel") + L":\n" + shared_copy_text;
                if (!shared_resolution_note.empty())
                {
                    conflict_details = conflict_details + L"\n\n" + shared_resolution_note;
                }

                TextBlock conflict_text;
                conflict_text.Text(conflict_details);
                conflict_text.TextWrapping(TextWrapping::Wrap);
                conflict_text.IsTextSelectionEnabled(true);
                ScrollViewer scroll;
                scroll.Content(conflict_text);
                scroll.MaxHeight(420);

                ContentDialog conflict_dialog;
                conflict_dialog.Title(winrt::box_value(Text(L"ProfileFolderSyncConflictTitle")));
                conflict_dialog.Content(scroll);
                conflict_dialog.PrimaryButtonText(Text(L"UseLocalProfileCopyLabel"));
                if (conflict.shared_revision.has_value() && conflict.shared_copy.has_value())
                {
                    conflict_dialog.SecondaryButtonText(Text(L"UseSharedProfileCopyLabel"));
                }
                conflict_dialog.CloseButtonText(Text(L"CancelButton"));
                conflict_dialog.DefaultButton(ContentDialogButton::Close);
                auto const choice = co_await ShowDialogSafelyAsync(conflict_dialog);
                if (choice == ContentDialogResult::None)
                {
                    co_return;
                }
                if (is_blocked() || !FindProfileById(profile_id)
                    || !m_profile_folder_sync_conflict
                    || m_profile_folder_sync_conflict->profile_id != profile_id
                    || m_profile_folder_sync_conflict->folder_path != conflict.folder_path)
                {
                    co_return;
                }
                bool const use_local = choice == ContentDialogResult::Primary;
                resolution = use_local ? std::string{ "use-local" } : std::string{ "use-shared" };

                ContentDialog confirm;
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
                if (is_blocked() || !FindProfileById(profile_id)
                    || !m_profile_folder_sync_conflict
                    || m_profile_folder_sync_conflict->profile_id != profile_id
                    || m_profile_folder_sync_conflict->folder_path != conflict.folder_path)
                {
                    co_return;
                }
                folder_path = conflict.folder_path;
            }

            auto const latest_profile = FindProfileById(profile_id);
            if (is_blocked() || !latest_profile)
            {
                SetStatus(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
                co_return;
            }
            auto const local_revision = latest_profile->revision;

            m_profile_folder_sync_running = true;
            SetStatus(Text(resolution ? L"ProfileFolderSyncResolvingStatus" : L"ProfileFolderSyncRunningStatus"));
            UpdateProfileModControls();

            winrt::apartment_context ui_thread;
            auto command = MakeCommand(resolution ? L"resolve-profile-folder-sync" : L"sync-profile-folder");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            command.Insert(L"folder_path", JsonValue::CreateStringValue(FromUtf8(folder_path)));
            if (resolution)
            {
                JsonObject choice_obj;
                choice_obj.Insert(L"type", JsonValue::CreateStringValue(FromUtf8(*resolution)));
                command.Insert(L"resolution", choice_obj);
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
                SetStatus(Text(resolution ? L"ProfileFolderSyncResolveFailedStatus" : L"ProfileFolderSyncFailedStatus")
                    + L" " + error_message);
                UpdateProfileModControls();
                co_return;
            }
            if (!valid_result)
            {
                SetStatus(Text(L"ProfileFolderSyncInvalidResponseStatus"));
                UpdateProfileModControls();
                co_return;
            }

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
                SetStatus(Text(L"ProfileFolderSyncConflictStatus"));
                UpdateProfileModControls();
                RefreshProfiles();
                resolving_existing_conflict = true;
                resolution.reset();
                continue;
            }

            m_profile_folder_sync_conflict.reset();
            auto status = Text(L"ProfileFolderSyncInvalidResponseStatus");
            if (outcome == "published")
            {
                status = resolution == std::optional<std::string>{ "use-local" }
                    ? Text(L"ProfileFolderSyncLocalPublishedStatus")
                    : resolution == std::optional<std::string>{ "use-shared" }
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
            SetStatus(status);
            UpdateProfileModControls();
            RefreshProfiles(false, status, m_current_page == L"mods" || m_current_page == L"configuration");
            co_return;
        }
    }
}
