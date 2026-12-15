#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ProfileModsList_DragItemsStarting(IInspectable const&, DragItemsStartingEventArgs const& args)
    {
        using namespace winrt::Windows::ApplicationModel::DataTransfer;
        m_dragged_mod_package_id.clear();
        if (!CanDragReorderMods() || args.Items().Size() != 1U)
        {
            args.Cancel(true);
            return;
        }
        auto const dragged = args.Items().GetAt(0).try_as<FrameworkElement>();
        if (!dragged || !dragged.Tag())
        {
            args.Cancel(true);
            return;
        }
        auto const id = Utf8(unbox_value<hstring>(dragged.Tag()));
        if (id.empty())
        {
            args.Cancel(true);
            return;
        }
        m_dragged_mod_package_id = id;
        args.Data().RequestedOperation(DataPackageOperation::Move);
    }

    void MainWindow::ProfileModsList_DragItemsCompleted(ListViewBase const&, DragItemsCompletedEventArgs const& args)
    {
        using namespace winrt::Windows::ApplicationModel::DataTransfer;
        auto const dragged_id = std::move(m_dragged_mod_package_id);
        m_dragged_mod_package_id.clear();
        if (dragged_id.empty() || args.DropResult() != DataPackageOperation::Move || !ProfileModsList())
        {
            return;
        }
        auto const expected_tag = FromUtf8(dragged_id);
        std::optional<std::size_t> new_index;
        auto const items = ProfileModsList().Items();
        for (std::uint32_t i = 0; i < items.Size(); ++i)
        {
            if (auto const elem = items.GetAt(i).try_as<FrameworkElement>(); elem && elem.Tag())
            {
                if (unbox_value<hstring>(elem.Tag()) == expected_tag)
                {
                    new_index = static_cast<std::size_t>(i);
                    break;
                }
            }
        }
        if (!new_index || *new_index >= m_profile_load_order.size())
        {
            RebuildProfileModsList();
            return;
        }
        auto const pos = std::find(m_profile_load_order.begin(), m_profile_load_order.end(), dragged_id);
        if (pos == m_profile_load_order.end())
        {
            RebuildProfileModsList();
            return;
        }
        auto const old_index = static_cast<std::size_t>(std::distance(m_profile_load_order.begin(), pos));
        if (*new_index == old_index)
        {
            return;
        }
        ReorderProfileModToIndexAsync(dragged_id, *new_index);
    }

    winrt::fire_and_forget MainWindow::ReorderProfileModAsync(std::string package_id, int delta)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (delta == 0)
        {
            co_return;
        }
        auto const pos = std::find(m_profile_load_order.begin(), m_profile_load_order.end(), package_id);
        if (pos == m_profile_load_order.end())
        {
            co_return;
        }
        auto const current_index = static_cast<std::int64_t>(std::distance(m_profile_load_order.begin(), pos));
        auto const target_signed = current_index + static_cast<std::int64_t>(delta);
        if (target_signed < 0 || static_cast<std::size_t>(target_signed) >= m_profile_load_order.size())
        {
            co_return;
        }
        ReorderProfileModToIndexAsync(std::move(package_id), static_cast<std::size_t>(target_signed));
    }

    winrt::fire_and_forget MainWindow::ReorderProfileModToIndexAsync(std::string package_id, std::size_t target_index)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            RebuildProfileModsList();
            co_return;
        }
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id || target_index >= m_profile_load_order.size())
        {
            RebuildProfileModsList();
            co_return;
        }

        auto command = MakeCommand(L"reorder-profile-mod");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"target_index", JsonValue::CreateNumberValue(static_cast<double>(target_index)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));

        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        co_await winrt::resume_background();
        try
        {
            (void)m_core->Request(command).GetObject();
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
        SetProfileModOperationBusy(false);
        if (!error_message.empty())
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModMutationFailedStatus") + L" " + error_message;
        }
        else
        {
            m_selected_profile_mod_id = package_id;
            m_profile_mod_refresh_notice = Text(L"ProfileModReorderedStatus");
        }
        RefreshProfiles();
        BeginProfileModsRefresh();
    }

    winrt::fire_and_forget MainWindow::RunBulkModsActionAsync(std::string action_name)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (action_name == "clear")
        {
            m_checked_profile_mods.clear();
            RebuildProfileModsList();
            co_return;
        }
        if (action_name != "enable" && action_name != "disable" && action_name != "remove")
        {
            co_return;
        }
        if (!m_core || m_checked_profile_mods.empty() || m_profile_mods_loading || m_profile_mod_operation_running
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
            co_return;
        }
        std::vector<std::string> targets(m_checked_profile_mods.begin(), m_checked_profile_mods.end());
        auto const profile_id = profile->id;
        auto expected_revision = m_profile_mods_revision;

        if (action_name == "remove")
        {
            std::wstring confirm_body = Text(L"ProfileModsBulkRemoveConfirmDescription").c_str();
            confirm_body += L"\n\n";
            for (auto const& id : targets)
            {
                confirm_body += L"• ";
                confirm_body += FromUtf8(id).c_str();
                confirm_body += L"\n";
            }
            TextBlock body_text;
            body_text.Text(hstring(confirm_body));
            body_text.TextWrapping(TextWrapping::Wrap);
            ScrollViewer scroll;
            scroll.Content(body_text);
            scroll.MaxHeight(340);

            ContentDialog confirm;
            confirm.Title(winrt::box_value(FormatCount(Text(L"ProfileModsBulkRemoveConfirmTitle"), targets.size())));
            confirm.Content(scroll);
            confirm.PrimaryButtonText(Text(L"RemoveProfileModConfirmAction"));
            confirm.CloseButtonText(Text(L"CancelButton"));
            confirm.DefaultButton(ContentDialogButton::Close);
            if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
            {
                co_return;
            }
            if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
                || IsModToggleBusy() || m_profile_folder_sync_running
                || m_deployment_operation_running
                || m_profile_mod_update_confirmation_open || m_catalog_operation_running
                || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
            {
                co_return;
            }
            auto const latest_profile = ActiveProfile();
            if (!latest_profile || latest_profile->id != profile_id || m_profile_mods_profile_id != profile_id)
            {
                co_return;
            }
            expected_revision = m_profile_mods_revision;
        }

        JsonArray package_ids_json;
        for (auto const& target_id : targets)
        {
            package_ids_json.Append(JsonValue::CreateStringValue(FromUtf8(target_id)));
        }

        auto command = MakeCommand(L"bulk-profile-mods");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"action", JsonValue::CreateStringValue(FromUtf8(action_name)));
        command.Insert(L"package_ids", package_ids_json);
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        command.Insert(L"cascade", JsonValue::CreateBooleanValue(true));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(action_name == "remove"));

        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        std::size_t changed_count{};
        std::size_t skipped_count{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const changed = TryGetArray(result, L"changed_packages"))
            {
                changed_count = changed->Size();
            }
            if (auto const skipped = TryGetObject(result, L"skipped"))
            {
                skipped_count = skipped.Size();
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
        SetProfileModOperationBusy(false);
        m_checked_profile_mods.clear();
        if (!error_message.empty())
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModMutationFailedStatus") + L" " + error_message;
        }
        else
        {
            auto notice = action_name == "remove"
                ? FormatCount(Text(L"ProfileModsBulkRemovedStatus"), changed_count)
                : FormatCount(
                    Text(action_name == "enable" ? L"ProfileModEnableAllCompletedStatus" : L"ProfileModDisableAllCompletedStatus"),
                    changed_count);
            if (skipped_count > 0U)
            {
                notice = notice + L" · " + FormatCount(Text(L"ProfileModsBulkSkippedStatus"), skipped_count);
            }
            m_profile_mod_refresh_notice = notice;
        }
        RefreshProfiles();
        BeginProfileModsRefresh();
    }

    winrt::fire_and_forget MainWindow::PromptProfileModVersionActionAsync(std::string package_id, bool pin)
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
        auto const mod = FindProfileMod(package_id);
        if (!profile || m_profile_mods_profile_id != profile->id || !mod)
        {
            co_return;
        }
        auto const profile_id = profile->id;
        auto const expected_revision = m_profile_mods_revision;

        auto initial_version = mod->version;
        if (pin && mod->pinned_version)
        {
            initial_version = *mod->pinned_version;
        }
        else if (!pin && mod->ignored_version)
        {
            initial_version = *mod->ignored_version;
        }
        else if (!pin && mod->update_candidate && mod->update_candidate->candidate_version)
        {
            initial_version = *mod->update_candidate->candidate_version;
        }

        TextBox version_box;
        version_box.Header(winrt::box_value(Text(L"ProfileModVersionLabel")));
        version_box.Text(FromUtf8(initial_version));
        version_box.PlaceholderText(FromUtf8(mod->version));
        AutomationProperties::SetName(version_box, Text(L"ProfileModVersionLabel"));

        ContentDialog dialog;
        dialog.Title(winrt::box_value(
            Text(pin ? L"ProfileModPinDialogTitle" : L"ProfileModIgnoreDialogTitle")
            + L" — " + FromUtf8(mod->package_id)));
        dialog.Content(version_box);
        dialog.PrimaryButtonText(Text(pin ? L"ProfileModMenuPinLabel" : L"ProfileModMenuIgnoreLabel"));
        dialog.CloseButtonText(Text(L"CancelButton"));
        dialog.DefaultButton(ContentDialogButton::Primary);
        if (co_await ShowDialogSafelyAsync(dialog) != ContentDialogResult::Primary)
        {
            co_return;
        }
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            co_return;
        }
        auto const current_profile = ActiveProfile();
        if (!current_profile || current_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id
            || m_profile_mods_revision != expected_revision)
        {
            ProfileModsStatusText().Text(Text(L"ProfileModStaleRevisionStatus"));
            BeginProfileModsRefresh();
            co_return;
        }
        auto entered = version_box.Text();
        if (entered.empty())
        {
            entered = FromUtf8(mod->version);
        }
        RunProfileModActionForPackageAsync(package_id, pin ? "pin" : "ignore", entered);
    }

    winrt::fire_and_forget MainWindow::RunProfileModActionForPackageAsync(
        std::string package_id,
        std::string action_name,
        hstring version_override)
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
        auto const selected = FindProfileMod(package_id);
        if (!profile || m_profile_mods_profile_id != profile->id || !selected)
        {
            co_return;
        }
        auto const expected_revision = m_profile_mods_revision;

        auto command = MakeCommand(L"set-profile-mod-enabled");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected->package_id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        hstring success_status;

        if (action_name == "toggle")
        {
            command.Insert(L"enabled", JsonValue::CreateBooleanValue(!selected->enabled));
            command.Insert(L"cascade", JsonValue::CreateBooleanValue(false));
            success_status = Text(selected->enabled ? L"ProfileModDisabledStatus" : L"ProfileModEnabledStatus");
        }
        else if (action_name == "pin" || action_name == "clear-pin" || action_name == "ignore" || action_name == "clear-ignore")
        {
            bool const pin = action_name == "pin" || action_name == "clear-pin";
            auto const type = pin ? L"set-profile-mod-pin" : L"set-profile-mod-ignore";
            command = MakeCommand(type);
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected->package_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
            if (action_name == "clear-pin" || action_name == "clear-ignore")
            {
                command.Insert(L"version", JsonValue::CreateNullValue());
                success_status = Text(pin ? L"ProfileModPinClearedStatus" : L"ProfileModIgnoreClearedStatus");
            }
            else
            {
                auto selected_version = version_override;
                if (selected_version.empty()) selected_version = FromUtf8(selected->version);
                command.Insert(L"version", JsonValue::CreateStringValue(selected_version));
                success_status = Text(pin ? L"ProfileModPinnedStatus" : L"ProfileModIgnoredStatus");
            }
        }
        else if (action_name == "remove")
        {
            ContentDialog confirm;
            confirm.Title(winrt::box_value(Text(L"RemoveProfileModTitle")));
            confirm.Content(winrt::box_value(Text(L"RemoveProfileModDescription") + L"\n\n" + FromUtf8(selected->package_id)
                + L" · " + FromUtf8(selected->version)));
            confirm.PrimaryButtonText(Text(L"RemoveProfileModConfirmAction"));
            confirm.CloseButtonText(Text(L"CancelButton"));
            confirm.DefaultButton(ContentDialogButton::Close);
            if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
            {
                co_return;
            }
            if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
                || IsModToggleBusy() || m_profile_folder_sync_running
                || m_deployment_operation_running
                || m_profile_mod_update_confirmation_open || m_catalog_operation_running
                || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
            {
                co_return;
            }
            auto const current_profile = ActiveProfile();
            if (!current_profile || current_profile->id != profile->id
                || m_profile_mods_profile_id != profile->id
                || m_profile_mods_revision != expected_revision
                || !FindProfileMod(selected->package_id))
            {
                ProfileModsStatusText().Text(Text(L"ProfileModStaleRevisionStatus"));
                BeginProfileModsRefresh();
                co_return;
            }
            command = MakeCommand(L"remove-profile-mod");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected->package_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            success_status = Text(L"ProfileModRemovedStatus");
        }
        else
        {
            co_return;
        }

        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        SetProfileModOperationBusy(true);
        RunProfileModMutationAsync(std::move(command), std::move(success_status));
    }

    winrt::fire_and_forget MainWindow::RunProfileModMutationAsync(JsonObject command, hstring success_status)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        hstring error_message;
        hstring result_status = success_status;
        std::string cleanup_status;
        bool recovery_required{};
        bool valid_result{};
        auto const type = Utf8(command.GetNamedString(L"type", L""));
        auto const expected_profile_id = Utf8(command.GetNamedString(L"profile_id", L""));
        auto const expected_package_id = Utf8(command.GetNamedString(L"package_id", L""));
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            valid_result = !expected_profile_id.empty()
                && Utf8(result.GetNamedString(L"profile_id", L"")) == expected_profile_id;
            if (type == "remove-profile-mod")
            {
                valid_result = valid_result && result.GetNamedBoolean(L"removed", false)
                    && Utf8(result.GetNamedString(L"package_id", L"")) == expected_package_id;
                cleanup_status = Utf8(result.GetNamedString(L"store_cleanup_status", L""));
                auto const recovery = result.GetNamedValue(L"recovery_operation", nullptr);
                recovery_required = recovery && recovery.ValueType() != JsonValueType::Null;
            }
            else
            {
                valid_result = valid_result && Utf8(result.GetNamedString(L"package_id", L"")) == expected_package_id;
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
        SetProfileModOperationBusy(false);
        if (!error_message.empty())
        {
            std::wstring stale(error_message.c_str());
            std::transform(stale.begin(), stale.end(), stale.begin(), [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
            auto const is_stale = error_message == Text(L"ManagerError_review_changed")
                || stale.find(L"revision") != std::wstring::npos
                || stale.find(L"stale") != std::wstring::npos;
            m_profile_mod_refresh_notice = (is_stale ? Text(L"ProfileModStaleRevisionStatus") : Text(L"ProfileModMutationFailedStatus"))
                + L" " + error_message;
            RefreshProfiles();
            BeginProfileModsRefresh();
            co_return;
        }
        if (!valid_result)
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModMutationInvalidStatus");
            RefreshProfiles();
            BeginProfileModsRefresh();
            co_return;
        }
        if (cleanup_status == "retained-profile-history")
        {
            result_status = result_status + L" " + Text(L"ProfileModStoreRetainedStatus");
        }
        else if (cleanup_status == "not-local")
        {
            result_status = result_status + L" " + Text(L"ProfileModStoreNotLocalStatus");
        }
        else if (!cleanup_status.empty())
        {
            result_status = result_status + L" · " + Text(L"ProfileModStoreCleanupLabel") + L": " + FromUtf8(cleanup_status);
        }
        if (recovery_required)
        {
            result_status = result_status + L" · " + Text(L"ProfileModRecoveryRequiredStatus");
            RefreshPackageRecovery();
        }
        m_profile_mod_refresh_notice = result_status;
        RefreshProfiles();
        BeginProfileModsRefresh();
    }
}
