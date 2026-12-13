#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ClearActivity_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core) return;
        try
        {
            (void)m_core->Request(MakeCommand(L"clear-recent-activity"));
            RefreshActivity();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    void MainWindow::ManageProfiles_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RootNavigation().SelectedItem(ProfilesNavigationItem());
    }

    void MainWindow::RefreshActivity_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshActivity();
    }

    hstring MainWindow::ActivityTitle(hstring const& code) const
    {
        if (code == L"profile_created") return Text(L"ActivityProfileCreated");
        if (code == L"profile_selected") return Text(L"ActivityProfileSelected");
        if (code == L"profile_cloned") return Text(L"ActivityProfileCloned");
        if (code == L"profile_renamed") return Text(L"ActivityProfileRenamed");
        if (code == L"profile_deleted") return Text(L"ActivityProfileDeleted");
        if (code == L"profile_restored") return Text(L"ActivityProfileRestored");
        if (code == L"profile_exported") return Text(L"ActivityProfileExported");
        if (code == L"profile_imported") return Text(L"ActivityProfileImported");
        if (code == L"package_staging_discarded") return Text(L"ActivityPackageStagingDiscarded");
        if (code == L"package_uninstall_restored") return Text(L"ActivityPackageUninstallRestored");
        if (code == L"settings_saved") return Text(L"ActivitySettingsSaved");
        if (code == L"setup_resumed") return Text(L"ActivitySetupResumed");
        if (code == L"setup_advanced") return Text(L"ActivitySetupAdvanced");
        if (code == L"setup_skipped") return Text(L"ActivitySetupSkipped");
        if (code == L"setup_reset") return Text(L"ActivitySetupReset");
        if (code == L"setup_installation_selected") return Text(L"ActivitySetupInstallationSelected");
        if (code == L"setup_profile_selected") return Text(L"ActivitySetupProfileSelected");
        if (code == L"setup_reviewed") return Text(L"ActivitySetupReviewed");
        if (code == L"manager_request_failed") return Text(L"ActivityManagerRequestFailed");
        return Text(L"ActivityUnknownOperation");
    }

    hstring MainWindow::ActivityComponent(hstring const& component) const
    {
        if (component == L"catalog") return Text(L"ActivityComponentCatalog");
        if (component == L"package") return Text(L"ActivityComponentPackage");
        if (component == L"profile") return Text(L"ActivityComponentProfile");
        if (component == L"loader") return Text(L"ActivityComponentLoader");
        if (component == L"payload") return Text(L"ActivityComponentGameIntegration");
        if (component == L"update") return Text(L"ActivityComponentUpdate");
        if (component == L"recovery") return Text(L"ActivityComponentRecovery");
        return Text(L"ActivityComponentManager");
    }

    hstring MainWindow::ActivityLevel(hstring const& level) const
    {
        if (level == L"warning") return Text(L"ActivityLevelWarning");
        if (level == L"error") return Text(L"ActivityLevelError");
        return Text(L"ActivityLevelInformation");
    }

    void MainWindow::RefreshActivity()
    {
        ActivityEvents().Children().Clear();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            return;
        }
        try
        {
            auto const downloads = m_core->Request(MakeCommand(L"list-downloads")).GetObject().GetNamedArray(L"downloads");
            for (auto const& value : downloads)
            {
                auto const row = value.GetObject();
                auto const id = TryGetUnsigned(row, L"id");
                if (!id) continue;
                TextBlock bytes;
                bytes.Text((row.GetNamedString(L"kind") == L"manager" ? hstring(L"Waypoint") : Text(L"DownloadMods"))
                    + L" · " + to_hstring(TryGetUnsigned(row, L"completed_bytes").value_or(0))
                    + L" / " + FormatCount(Text(L"DownloadBytes"), TryGetUnsigned(row, L"total_bytes").value_or(0)));
                ActivityEvents().Children().Append(bytes);
                Button cancel;
                cancel.Content(box_value(Text(L"DownloadCancel")));
                cancel.IsEnabled(!row.GetNamedBoolean(L"cancel_requested"));
                cancel.Click([weak = get_weak(), id = *id](auto const&, auto const&) {
                    if (auto self = weak.get())
                    {
                        try
                        {
                            auto request = self->MakeCommand(L"cancel-download");
                            request.Insert(L"id", JsonValue::CreateNumberValue(static_cast<double>(id)));
                            self->m_core->Request(request);
                            self->RefreshActivity();
                        }
                        catch (...) { self->SetStatus(self->Text(L"DownloadEnded")); }
                    }
                });
                ActivityEvents().Children().Append(cancel);
            }
            auto command = MakeCommand(L"list-recent-activity");
            command.Insert(L"limit", JsonValue::CreateNumberValue(100));
            auto const events = m_core->Request(command).GetArray();
            if (events.Size() == 0)
            {
                TextBlock empty;
                empty.Text(Text(L"NoRecentActivityStatus"));
                empty.TextWrapping(TextWrapping::Wrap);
                ActivityEvents().Children().Append(empty);
                return;
            }

            for (std::uint32_t index = 0; index < events.Size(); ++index)
            {
                auto const event = events.GetAt(index).GetObject();
                auto const timestamp = event.GetNamedNumber(L"timestamp_unix_millis", 0);
                constexpr double latest_supported_timestamp = 253402300799999.0;
                auto const valid_timestamp = std::isfinite(timestamp)
                    && timestamp > 0
                    && timestamp <= latest_supported_timestamp;
                auto const milliseconds = valid_timestamp
                    ? static_cast<std::int64_t>(timestamp)
                    : std::int64_t{};
                auto const point = std::chrono::system_clock::time_point{
                    std::chrono::milliseconds{milliseconds}};
                auto const time = std::chrono::system_clock::to_time_t(point);
                std::tm utc{};
                std::wostringstream formatted_time;
                if (valid_timestamp && gmtime_s(&utc, &time) == 0)
                {
                    formatted_time << std::put_time(&utc, L"%Y-%m-%d %H:%M UTC");
                }
                else
                {
                    formatted_time << Text(L"UnknownActivityTime").c_str();
                }

                auto const code = event.GetNamedString(L"code", L"");
                auto const component = ActivityComponent(event.GetNamedString(L"component", L""));
                auto const level = ActivityLevel(event.GetNamedString(L"level", L""));
                StackPanel row;
                row.Spacing(3);
                TextBlock title;
                auto title_text = formatted_time.str();
                title_text += L" · ";
                title_text += ActivityTitle(code).c_str();
                title.Text(title_text);
                title.TextWrapping(TextWrapping::Wrap);
                TextBlock details;
                std::wstring details_text{component.c_str()};
                details_text += L" · ";
                details_text += level.c_str();
                details.Text(details_text);
                details.TextWrapping(TextWrapping::Wrap);
                row.Children().Append(title);
                row.Children().Append(details);
                ActivityEvents().Children().Append(row);
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    winrt::fire_and_forget MainWindow::RefreshDiagnostics_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        m_diagnosticPreview.reset();
        DiagnosticsPreview().Text(L"");
        SaveDiagnosticsButton().IsEnabled(false);
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }
        try
        {
            auto const preview = m_core->Request(MakeCommand(L"preview-diagnostics")).Stringify();
            DiagnosticsPreview().Text(preview);
            m_diagnosticPreview = Utf8(preview);
            SaveDiagnosticsButton().IsEnabled(true);
            SetStatus(Text(L"DiagnosticsPreviewReadyStatus"));
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    winrt::fire_and_forget MainWindow::SaveDiagnostics_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }
        if (!m_diagnosticPreview)
        {
            SetStatus(Text(L"DiagnosticsPreviewRequiredStatus"));
            co_return;
        }
        try
        {
            auto const path = ShowSaveJsonFile(
                Text(L"SaveDiagnosticsDialogTitle"), Text(L"JsonFileTypeLabel"), Text(L"DefaultDiagnosticsFileName"));
            if (path)
            {
                WriteTextFile(*path, *m_diagnosticPreview);
                SetStatus(Text(L"DiagnosticsSavedStatus"));
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
        catch (std::exception const&)
        {
            SetStatus(Text(L"OperationFailedPrefix"));
        }
    }
}
