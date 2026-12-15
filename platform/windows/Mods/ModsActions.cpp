#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::ToggleProfileModOptimisticallyAsync(
        std::string package_id,
        bool desired_enabled,
        ToggleSwitch toggle)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto revert_toggle = [this, &toggle, desired_enabled]()
        {
            {
                BoolGuard guard{ m_updating_profile_mods };
                toggle.IsOn(!desired_enabled);
            }
            toggle.IsEnabled(true);
        };

        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            revert_toggle();
            co_return;
        }
        auto const profile = ActiveProfile();
        auto const mod = FindProfileMod(package_id);
        if (!profile || m_profile_mods_profile_id != profile->id || !mod)
        {
            revert_toggle();
            co_return;
        }
        if (mod->enabled == desired_enabled)
        {
            co_return;
        }

        auto const profile_id = profile->id;
        auto const expected_revision = m_profile_mods_revision;
        auto command = MakeCommand(L"set-profile-mod-enabled");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"enabled", JsonValue::CreateBooleanValue(desired_enabled));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));

        toggle.IsEnabled(false);
        m_profile_mod_toggle_running = true;
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        UpdateProfileModControls();

        winrt::apartment_context ui_thread;
        hstring error_message;
        bool valid_result{};
        std::uint64_t new_revision{ expected_revision };
        std::vector<std::string> updated_load_order;
        bool has_load_order{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const returned_package = Utf8(result.GetNamedString(L"package_id", L""));
            auto const returned_enabled = result.GetNamedValue(L"enabled", nullptr);
            auto const returned_revision = TryGetNonnegativeInteger(result, L"revision");
            valid_result = returned_profile == profile_id
                && returned_package == package_id
                && returned_enabled && returned_enabled.ValueType() == JsonValueType::Boolean
                && returned_enabled.GetBoolean() == desired_enabled
                && returned_revision.has_value();
            if (valid_result)
            {
                new_revision = *returned_revision;
                if (auto const order = TryGetArray(result, L"load_order"))
                {
                    has_load_order = true;
                    updated_load_order.reserve(order->Size());
                    for (std::uint32_t index = 0; index < order->Size(); ++index)
                    {
                        if (order->GetAt(index).ValueType() == JsonValueType::String)
                        {
                            updated_load_order.emplace_back(Utf8(order->GetStringAt(index)));
                        }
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
        m_profile_mod_toggle_running = false;
        if (m_profile_mods_profile_id != profile_id)
        {
            UpdateProfileModControls();
            co_return;
        }
        if (!error_message.empty() || !valid_result)
        {
            revert_toggle();
            UpdateProfileModControls();
            if (!error_message.empty())
            {
                std::wstring lower(error_message.c_str());
                std::transform(lower.begin(), lower.end(), lower.begin(),
                    [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
                auto const is_stale = error_message == Text(L"ManagerError_review_changed")
                    || lower.find(L"revision") != std::wstring::npos
                    || lower.find(L"stale") != std::wstring::npos;
                auto const notice = (is_stale ? Text(L"ProfileModStaleRevisionStatus") : Text(L"ProfileModMutationFailedStatus"))
                    + L" " + error_message;
                ProfileModsStatusText().Text(notice);
                if (is_stale)
                {
                    m_profile_mod_refresh_notice = notice;
                    RefreshProfiles();
                    BeginProfileModsRefresh();
                }
            }
            else
            {
                m_profile_mod_refresh_notice = Text(L"ProfileModMutationInvalidStatus");
                RefreshProfiles();
                BeginProfileModsRefresh();
            }
            co_return;
        }

        toggle.IsEnabled(true);
        m_profile_mods_revision = new_revision;
        std::uint64_t enabled_count{};
        bool load_order_changed{};
        for (auto& row : m_profile_mods)
        {
            if (row.package_id == package_id)
            {
                row.enabled = desired_enabled;
            }
            if (row.enabled)
            {
                ++enabled_count;
            }
            if (has_load_order)
            {
                auto const previous_order = row.load_order_index;
                auto const pos = std::find(updated_load_order.begin(), updated_load_order.end(), row.package_id);
                if (pos != updated_load_order.end())
                {
                    row.load_order_index = static_cast<std::uint64_t>(std::distance(updated_load_order.begin(), pos));
                }
                else
                {
                    row.load_order_index.reset();
                }
                if (row.load_order_index != previous_order)
                {
                    load_order_changed = true;
                }
            }
        }
        for (std::size_t profile_index = 0; profile_index < m_profiles.size(); ++profile_index)
        {
            if (m_profiles[profile_index].id == profile_id)
            {
                m_profiles[profile_index].revision = new_revision;
                m_profiles[profile_index].enabled_package_count = enabled_count;
                UpdateProfileListItemDetails(profile_index);
                break;
            }
        }
        UpdateWorkspaceHeaderSummary();

        if (auto const selected = SelectedProfileMod())
        {
            ProfileModDetailsText().Text(FormatProfileModDetails(*selected));
        }

        std::string filter_tag = "all";
        if (ProfileModsFilterCombo())
        {
            if (auto const item = ProfileModsFilterCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                filter_tag = Utf8(unbox_value<hstring>(item.Tag()));
            }
        }
        std::string sort_tag = "name";
        if (ProfileModsSortCombo())
        {
            if (auto const item = ProfileModsSortCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                sort_tag = Utf8(unbox_value<hstring>(item.Tag()));
            }
        }
        if (filter_tag != "all" || sort_tag == "enabled" || load_order_changed)
        {
            RebuildProfileModsList();
        }
        else
        {
            UpdateProfileModControls();
        }
        ProfileModsStatusText().Text(Text(desired_enabled ? L"ProfileModEnabledStatus" : L"ProfileModDisabledStatus"));
    }

    winrt::fire_and_forget MainWindow::PromptProfileModVersionActionAsync(std::string package_id, bool pin)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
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
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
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

    winrt::fire_and_forget MainWindow::ShowProfileModDetailsDialogAsync(std::string package_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const mod = FindProfileMod(package_id);
        if (!mod)
        {
            co_return;
        }
        TextBlock details_text;
        details_text.Text(FormatProfileModDetails(*mod));
        details_text.TextWrapping(TextWrapping::Wrap);
        details_text.IsTextSelectionEnabled(true);
        ScrollViewer scroll;
        scroll.Content(details_text);
        scroll.MaxHeight(440);

        ContentDialog dialog;
        dialog.Title(winrt::box_value(FromUtf8(mod->package_id) + L" · " + FromUtf8(mod->version)));
        dialog.Content(scroll);
        dialog.CloseButtonText(Text(L"CloseButton"));
        dialog.DefaultButton(ContentDialogButton::Close);
        (void)co_await ShowDialogSafelyAsync(dialog);
    }

    winrt::fire_and_forget MainWindow::ProfileModAction_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = SelectedProfileMod();
        if (!selected)
        {
            co_return;
        }
        auto const action = unbox_value<hstring>(sender.as<FrameworkElement>().Tag());
        RunProfileModActionForPackageAsync(selected->package_id, Utf8(action), ProfileModVersionBox().Text());
        co_return;
    }

    winrt::fire_and_forget MainWindow::RunProfileModActionForPackageAsync(
        std::string package_id,
        std::string action_name,
        hstring version_override)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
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
                || m_profile_mod_toggle_running || m_profile_folder_sync_running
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
        }
        m_profile_mod_refresh_notice = result_status;
        RefreshProfiles();
        BeginProfileModsRefresh();
    }
}
