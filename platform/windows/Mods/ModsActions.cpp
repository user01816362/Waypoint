#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::ProfileModAction_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running)
        {
            co_return;
        }
        auto const index = ProfileModsList().SelectedIndex();
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id || index < 0
            || static_cast<std::size_t>(index) >= m_profile_mods.size())
        {
            co_return;
        }
        auto const selected = m_profile_mods[static_cast<std::size_t>(index)];
        auto const action = unbox_value<hstring>(sender.as<FrameworkElement>().Tag());
        auto const action_name = Utf8(action);
        auto const version_value = ProfileModVersionBox().Text();
        auto command = MakeCommand(L"set-profile-mod-enabled");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected.package_id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
        hstring success_status;
        if (action_name == "toggle")
        {
            command.Insert(L"enabled", JsonValue::CreateBooleanValue(!selected.enabled));
            success_status = Text(selected.enabled ? L"ProfileModDisabledStatus" : L"ProfileModEnabledStatus");
        }
        else if (action_name == "pin" || action_name == "clear-pin" || action_name == "ignore" || action_name == "clear-ignore")
        {
            bool const pin = action_name == "pin" || action_name == "clear-pin";
            auto const type = pin ? L"set-profile-mod-pin" : L"set-profile-mod-ignore";
            command = MakeCommand(type);
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected.package_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
            if (action_name == "clear-pin" || action_name == "clear-ignore")
            {
                command.Insert(L"version", JsonValue::CreateNullValue());
                success_status = Text(pin ? L"ProfileModPinClearedStatus" : L"ProfileModIgnoreClearedStatus");
            }
            else
            {
                auto selected_version = version_value;
                if (selected_version.empty()) selected_version = FromUtf8(selected.version);
                command.Insert(L"version", JsonValue::CreateStringValue(selected_version));
                success_status = Text(pin ? L"ProfileModPinnedStatus" : L"ProfileModIgnoredStatus");
            }
        }
        else if (action_name == "remove")
        {
            ContentDialog confirm;
            confirm.XamlRoot(MainRoot().XamlRoot());
            confirm.Title(winrt::box_value(Text(L"RemoveProfileModTitle")));
            confirm.Content(winrt::box_value(Text(L"RemoveProfileModDescription") + L"\n\n" + FromUtf8(selected.package_id)
                + L" · " + FromUtf8(selected.version)));
            confirm.PrimaryButtonText(Text(L"RemoveProfileModConfirmAction"));
            confirm.CloseButtonText(Text(L"CancelButton"));
            confirm.DefaultButton(ContentDialogButton::Close);
            if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
            {
                co_return;
            }
            command = MakeCommand(L"remove-profile-mod");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected.package_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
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
            auto const is_stale = stale.find(L"revision") != std::wstring::npos || stale.find(L"stale") != std::wstring::npos;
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
