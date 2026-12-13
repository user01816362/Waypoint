#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::DiscoverGames_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running)
        {
            co_return;
        }
        SetGameInstallationBusy(true);
        GameInstallationsStatusText().Text(Text(L"GameInstallationDiscoveryRunningStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t provider_warning_count{};
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto command = MakeCommand(L"discover-games");
            auto const response = m_core->Request(command).GetObject();
            std::vector<GameInstallationRow> discovered;
            std::uint64_t total_installations{};
            auto const raw_total = response.GetNamedValue(L"total_installations", nullptr);
            auto const raw_game_files_modified = response.GetNamedValue(L"game_files_modified", nullptr);
            auto const raw_modded_launch = response.GetNamedValue(L"modded_launch_available", nullptr);
            auto const raw_provider_warnings = response.GetNamedValue(L"provider_warnings", nullptr);
            auto const total_number = raw_total && raw_total.ValueType() == JsonValueType::Number
                ? raw_total.GetNumber() : -1.0;
            auto const valid_total = std::isfinite(total_number) && total_number >= 0.0
                && std::floor(total_number) == total_number
                && total_number < static_cast<double>(std::numeric_limits<std::int64_t>::max());
            if (valid_total)
            {
                total_installations = static_cast<std::uint64_t>(total_number);
            }
            auto const valid_warnings = raw_provider_warnings
                && raw_provider_warnings.ValueType() == JsonValueType::Array
                && raw_provider_warnings.GetArray().Size() <= 128;
            if (valid_warnings)
            {
                provider_warning_count = raw_provider_warnings.GetArray().Size();
            }
            valid_response = ParseGameInstallations(response, discovered)
                && valid_total && total_installations >= discovered.size() && valid_warnings
                && raw_game_files_modified && raw_game_files_modified.ValueType() == JsonValueType::Boolean
                && !raw_game_files_modified.GetBoolean()
                && raw_modded_launch && raw_modded_launch.ValueType() == JsonValueType::Boolean
                && !raw_modded_launch.GetBoolean();
            if (!valid_response)
            {
                error_message = L"invalid-response";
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
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationDiscoveryFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        auto status = Text(L"GameInstallationDiscoveryCompleteStatus");
        if (provider_warning_count > 0)
        {
            status = Text(L"GameInstallationDiscoveryWarningsStatus")
                + L" " + to_hstring(provider_warning_count);
        }
        RefreshGameInstallationsAsync(status);
    }

    void MainWindow::ChooseGameFolder_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core || m_game_installation_operation_running)
        {
            return;
        }
        try
        {
            auto const folder = ShowPickFolder(Text(L"GameInstallationPickerTitle"));
            if (folder)
            {
                AddGameInstallationAsync(Utf8(*folder));
            }
        }
        catch (hresult_error const& error)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationAddFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationAddFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    winrt::fire_and_forget MainWindow::AddGameInstallationAsync(std::string path)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running || path.empty())
        {
            co_return;
        }
        SetGameInstallationBusy(true);
        GameInstallationsStatusText().Text(Text(L"GameInstallationAddRunningStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto command = MakeCommand(L"add-game-installation");
            command.Insert(L"path", JsonValue::CreateStringValue(FromUtf8(path)));
            auto const response = m_core->Request(command).GetObject();
            GameInstallationRow row;
            valid_response = ParseGameInstallation(response, row)
                && row.source == "manual" && row.present && !row.standard_launch_available;
            if (!valid_response)
            {
                error_message = L"invalid-response";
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
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationAddFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"GameInstallationAddedStatus"));
    }

    winrt::fire_and_forget MainWindow::SelectGameInstallation_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = SelectedGameInstallation();
        if (!m_core || m_game_installation_operation_running || !selected || !selected->present)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }
        SetGameInstallationBusy(true);
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"select-game-installation");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
        hstring error_message;
        bool valid_response{};
        auto const selected_id = selected->id;
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_id = response.GetNamedValue(L"installation_id", nullptr);
            auto const raw_selected = response.GetNamedValue(L"selected", nullptr);
            valid_response = raw_id && raw_id.ValueType() == JsonValueType::String
                && Utf8(raw_id.GetString()) == selected_id
                && raw_selected && raw_selected.ValueType() == JsonValueType::Boolean
                && raw_selected.GetBoolean();
            if (!valid_response)
            {
                error_message = L"invalid-response";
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
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationSelectFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"GameInstallationSelectedStatus"), true);
    }

    winrt::fire_and_forget MainWindow::RemoveGameInstallation_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = SelectedGameInstallation();
        if (!m_core || m_game_installation_operation_running || !selected)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }
        ContentDialog confirmation;
        confirmation.XamlRoot(MainRoot().XamlRoot());
        confirmation.Title(winrt::box_value(Text(L"GameInstallationRemoveConfirmTitle")));
        confirmation.Content(winrt::box_value(Text(L"GameInstallationRemoveConfirmDescription") + L"\n\n"
            + FromUtf8(selected->display_name) + L"\n" + FromUtf8(selected->path)));
        confirmation.PrimaryButtonText(Text(L"GameInstallationRemoveConfirmAction"));
        confirmation.CloseButtonText(Text(L"CancelButton"));
        confirmation.DefaultButton(ContentDialogButton::Close);
        ContentDialogResult decision{ ContentDialogResult::None };
        try
        {
            decision = co_await confirmation.ShowAsync();
        }
        catch (hresult_error const& error)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationRemoveFailedStatus") + L" " + error.message());
            co_return;
        }
        if (decision != ContentDialogResult::Primary)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationRemoveCancelledStatus"));
            co_return;
        }

        SetGameInstallationBusy(true);
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"remove-game-installation");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        auto const selected_id = selected->id;
        hstring error_message;
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_id = response.GetNamedValue(L"installation_id", nullptr);
            auto const raw_removed = response.GetNamedValue(L"removed", nullptr);
            auto const raw_files_modified = response.GetNamedValue(L"game_files_modified", nullptr);
            valid_response = raw_id && raw_id.ValueType() == JsonValueType::String
                && Utf8(raw_id.GetString()) == selected_id
                && raw_removed && raw_removed.ValueType() == JsonValueType::Boolean && raw_removed.GetBoolean()
                && raw_files_modified && raw_files_modified.ValueType() == JsonValueType::Boolean
                && !raw_files_modified.GetBoolean();
            if (!valid_response)
            {
                error_message = L"invalid-response";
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
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationRemoveFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"GameInstallationRemovedStatus"));
    }

    winrt::fire_and_forget MainWindow::LaunchStandardGame_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = SelectedGameInstallation();
        if (!m_core || m_game_installation_operation_running || !selected || !selected->selected || !selected->present
            || !selected->standard_launch_available || !selected->provider_product_id)
        {
            GameInstallationsStatusText().Text(Text(L"StandardLaunchUnavailableStatus"));
            co_return;
        }

        SetGameInstallationBusy(true);
        GameInstallationsStatusText().Text(Text(L"StandardLaunchStartingStatus"));
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"get-standard-launch-uri");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
        auto const installation_id = selected->id;
        auto const expected_uri = std::string("steam://rungameid/") + *selected->provider_product_id;
        hstring error_message;
        std::string uri;
        bool invalid_response{};
        bool launch_attempted{};
        bool handed_off{};
        bool record_failed{};

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_uri = response.GetNamedValue(L"uri", nullptr);
            auto const raw_provider_product_id = response.GetNamedValue(L"provider_product_id", nullptr);
            auto const raw_handoff_only = response.GetNamedValue(L"handoff_only", nullptr);
            auto const raw_process_tracked = response.GetNamedValue(L"game_process_tracked", nullptr);
            auto const raw_modded_launch = response.GetNamedValue(L"modded_launch_available", nullptr);
            bool const valid_response = raw_uri && raw_uri.ValueType() == JsonValueType::String
                && Utf8(raw_uri.GetString()) == expected_uri
                && raw_provider_product_id && raw_provider_product_id.ValueType() == JsonValueType::String
                && Utf8(raw_provider_product_id.GetString()) == *selected->provider_product_id
                && raw_handoff_only && raw_handoff_only.ValueType() == JsonValueType::Boolean
                && raw_handoff_only.GetBoolean()
                && raw_process_tracked && raw_process_tracked.ValueType() == JsonValueType::Boolean
                && !raw_process_tracked.GetBoolean()
                && raw_modded_launch && raw_modded_launch.ValueType() == JsonValueType::Boolean
                && !raw_modded_launch.GetBoolean();
            if (!valid_response)
            {
                invalid_response = true;
            }
            else
            {
                uri = Utf8(raw_uri.GetString());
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

        if (!uri.empty())
        {
            co_await ui_thread;
            launch_attempted = true;
            try
            {
                handed_off = co_await Windows::System::Launcher::LaunchUriAsync(Uri(FromUtf8(uri)));
            }
            catch (hresult_error const& error)
            {
                error_message = error.message();
            }
            catch (std::exception const& error)
            {
                error_message = to_hstring(error.what());
            }
        }

        if (launch_attempted)
        {
            co_await winrt::resume_background();
            try
            {
                auto record_command = MakeCommand(L"record-standard-launch-handoff");
                record_command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(installation_id)));
                record_command.Insert(L"handed_off", JsonValue::CreateBooleanValue(handed_off));
                auto const record = m_core->Request(record_command).GetObject();
                auto const raw_recorded = record.GetNamedValue(L"recorded", nullptr);
                record_failed = !raw_recorded || raw_recorded.ValueType() != JsonValueType::Boolean
                    || !raw_recorded.GetBoolean();
            }
            catch (...)
            {
                record_failed = true;
            }
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (invalid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
        }
        else if (!uri.empty() && handed_off)
        {
            auto status = Text(L"StandardLaunchHandoffSuccessStatus");
            if (record_failed)
            {
                status = status + L" " + Text(L"StandardLaunchRecordFailedSuffix");
            }
            GameInstallationsStatusText().Text(status);
        }
        else
        {
            auto status = uri.empty()
                ? Text(L"StandardLaunchPrepareFailedStatus")
                : Text(L"StandardLaunchHandoffFailedStatus");
            if (!error_message.empty())
            {
                status = status + L" " + error_message;
            }
            if (record_failed)
            {
                status = status + L" " + Text(L"StandardLaunchRecordFailedSuffix");
            }
            GameInstallationsStatusText().Text(status);
        }
    }
}
