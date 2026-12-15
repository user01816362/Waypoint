#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::ClearActivity_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core) co_return;
        try
        {
            (void)co_await CoreRequestAsync(MakeCommand(L"clear-recent-activity"));
            RefreshActivity();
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

    void MainWindow::RefreshActivity_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshActivity();
    }

    hstring MainWindow::ActivityTitle(hstring const& code) const
    {
        if (code == L"app_update_checked") return Text(L"ActivityAppUpdateChecked");
        if (code == L"app_update_operation_failed") return Text(L"ActivityAppUpdateOperationFailed");
        if (code == L"app_update_staged") return Text(L"ActivityAppUpdateStaged");
        if (code == L"catalog_cache_unavailable") return Text(L"ActivityCatalogCacheUnavailable");
        if (code == L"catalog_disabled") return Text(L"ActivityCatalogDisabled");
        if (code == L"catalog_enabled") return Text(L"ActivityCatalogEnabled");
        if (code == L"catalog_package_download_failed") return Text(L"ActivityCatalogPackageDownloadFailed");
        if (code == L"catalog_packages_staged") return Text(L"ActivityCatalogPackagesStaged");
        if (code == L"catalog_refresh_failed") return Text(L"ActivityCatalogRefreshFailed");
        if (code == L"catalog_refreshed") return Text(L"ActivityCatalogRefreshed");
        if (code == L"catalog_source_added") return Text(L"ActivityCatalogSourceAdded");
        if (code == L"catalog_source_removed") return Text(L"ActivityCatalogSourceRemoved");
        if (code == L"diagnostic_log_lines_skipped") return Text(L"ActivityDiagnosticLogLinesSkipped");
        if (code == L"download_cancelled") return Text(L"ActivityDownloadCancelled");
        if (code == L"epic_launcher_manifest_directory_unreadable") return Text(L"ActivityEpicLauncherManifestDirectoryUnreadable");
        if (code == L"epic_launcher_manifest_entry_limit") return Text(L"ActivityEpicLauncherManifestEntryLimit");
        if (code == L"epic_launcher_manifest_entry_unreadable") return Text(L"ActivityEpicLauncherManifestEntryUnreadable");
        if (code == L"epic_launcher_manifest_invalid") return Text(L"ActivityEpicLauncherManifestInvalid");
        if (code == L"epic_launcher_manifest_record_skipped") return Text(L"ActivityEpicLauncherManifestRecordSkipped");
        if (code == L"epic_launcher_registry_update_failed") return Text(L"ActivityEpicLauncherRegistryUpdateFailed");
        if (code == L"game_discovery_completed") return Text(L"ActivityGameDiscoveryCompleted");
        if (code == L"game_installation_added") return Text(L"ActivityGameInstallationAdded");
        if (code == L"game_installation_removed") return Text(L"ActivityGameInstallationRemoved");
        if (code == L"game_installation_selected") return Text(L"ActivityGameInstallationSelected");
        if (code == L"game_registry_unavailable") return Text(L"ActivityGameRegistryUnavailable");
        if (code == L"heroic_epic_metadata_invalid") return Text(L"ActivityHeroicEpicMetadataInvalid");
        if (code == L"heroic_epic_metadata_unreadable") return Text(L"ActivityHeroicEpicMetadataUnreadable");
        if (code == L"heroic_gog_metadata_invalid") return Text(L"ActivityHeroicGogMetadataInvalid");
        if (code == L"heroic_gog_metadata_unreadable") return Text(L"ActivityHeroicGogMetadataUnreadable");
        if (code == L"heroic_registry_update_failed") return Text(L"ActivityHeroicRegistryUpdateFailed");
        if (code == L"installation_deployment_committed") return Text(L"ActivityInstallationDeploymentCommitted");
        if (code == L"installation_deployment_failed") return Text(L"ActivityInstallationDeploymentFailed");
        if (code == L"installation_deployment_recovered") return Text(L"ActivityInstallationDeploymentRecovered");
        if (code == L"installation_launch_options_saved") return Text(L"ActivityInstallationLaunchOptionsSaved");
        if (code == L"installation_vanilla_restored") return Text(L"ActivityInstallationVanillaRestored");
        if (code == L"local_package_import_failed") return Text(L"ActivityLocalPackageImportFailed");
        if (code == L"local_package_imported") return Text(L"ActivityLocalPackageImported");
        if (code == L"local_package_profile_save_failed") return Text(L"ActivityLocalPackageProfileSaveFailed");
        if (code == L"local_package_store_retained") return Text(L"ActivityLocalPackageStoreRetained");
        if (code == L"manager_request_failed") return Text(L"ActivityManagerRequestFailed");
        if (code == L"manager_state_lock_recovered") return Text(L"ActivityManagerStateLockRecovered");
        if (code == L"official_catalog_source_migrated") return Text(L"ActivityOfficialCatalogSourceMigrated");
        if (code == L"package_recovery_failed") return Text(L"ActivityPackageRecoveryFailed");
        if (code == L"package_staging_discarded") return Text(L"ActivityPackageStagingDiscarded");
        if (code == L"package_uninstall_restored") return Text(L"ActivityPackageUninstallRestored");
        if (code == L"profile_bundle_exported") return Text(L"ActivityProfileBundleExported");
        if (code == L"profile_bundle_imported") return Text(L"ActivityProfileBundleImported");
        if (code == L"profile_cloned") return Text(L"ActivityProfileCloned");
        if (code == L"profile_code_exported") return Text(L"ActivityProfileCodeExported");
        if (code == L"profile_code_imported") return Text(L"ActivityProfileCodeImported");
        if (code == L"profile_config_file_reset") return Text(L"ActivityProfileConfigFileReset");
        if (code == L"profile_config_file_saved") return Text(L"ActivityProfileConfigFileSaved");
        if (code == L"profile_created") return Text(L"ActivityProfileCreated");
        if (code == L"profile_deleted") return Text(L"ActivityProfileDeleted");
        if (code == L"profile_exported") return Text(L"ActivityProfileExported");
        if (code == L"profile_folder_sync_checked") return Text(L"ActivityProfileFolderSyncChecked");
        if (code == L"profile_folder_sync_resolved") return Text(L"ActivityProfileFolderSyncResolved");
        if (code == L"profile_imported") return Text(L"ActivityProfileImported");
        if (code == L"profile_load_order_changed") return Text(L"ActivityProfileLoadOrderChanged");
        if (code == L"profile_mod_configuration_reset") return Text(L"ActivityProfileModConfigurationReset");
        if (code == L"profile_mod_configuration_saved") return Text(L"ActivityProfileModConfigurationSaved");
        if (code == L"profile_mod_disabled") return Text(L"ActivityProfileModDisabled");
        if (code == L"profile_mod_enabled") return Text(L"ActivityProfileModEnabled");
        if (code == L"profile_mod_ignore_changed") return Text(L"ActivityProfileModIgnoreChanged");
        if (code == L"profile_mod_pin_changed") return Text(L"ActivityProfileModPinChanged");
        if (code == L"profile_mod_removed") return Text(L"ActivityProfileModRemoved");
        if (code == L"profile_mods_all_disabled") return Text(L"ActivityProfileModsAllDisabled");
        if (code == L"profile_mods_all_enabled") return Text(L"ActivityProfileModsAllEnabled");
        if (code == L"profile_mods_bulk_disabled") return Text(L"ActivityProfileModsBulkDisabled");
        if (code == L"profile_mods_bulk_enabled") return Text(L"ActivityProfileModsBulkEnabled");
        if (code == L"profile_mods_bulk_removed") return Text(L"ActivityProfileModsBulkRemoved");
        if (code == L"profile_renamed") return Text(L"ActivityProfileRenamed");
        if (code == L"profile_restored") return Text(L"ActivityProfileRestored");
        if (code == L"profile_selected") return Text(L"ActivityProfileSelected");
        if (code == L"profile_target_changed") return Text(L"ActivityProfileTargetChanged");
        if (code == L"settings_saved") return Text(L"ActivitySettingsSaved");
        if (code == L"setup_advanced") return Text(L"ActivitySetupAdvanced");
        if (code == L"setup_installation_selected") return Text(L"ActivitySetupInstallationSelected");
        if (code == L"setup_profile_selected") return Text(L"ActivitySetupProfileSelected");
        if (code == L"setup_reset") return Text(L"ActivitySetupReset");
        if (code == L"setup_resumed") return Text(L"ActivitySetupResumed");
        if (code == L"setup_reviewed") return Text(L"ActivitySetupReviewed");
        if (code == L"setup_skipped") return Text(L"ActivitySetupSkipped");
        if (code == L"staged_update_recovered") return Text(L"ActivityStagedUpdateRecovered");
        if (code == L"standard_launch_handed_off") return Text(L"ActivityStandardLaunchHandedOff");
        if (code == L"standard_launch_handoff_failed") return Text(L"ActivityStandardLaunchHandoffFailed");
        if (code == L"steam_app_manifest_unreadable") return Text(L"ActivitySteamAppManifestUnreadable");
        if (code == L"steam_library_list_unreadable") return Text(L"ActivitySteamLibraryListUnreadable");
        if (code == L"steam_library_unreadable") return Text(L"ActivitySteamLibraryUnreadable");
        if (code == L"steam_scan_failed") return Text(L"ActivitySteamScanFailed");
        if (code == L"unused_packages_pruned") return Text(L"ActivityUnusedPackagesPruned");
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
        if (!m_core)
        {
            ActivityEvents().Children().Clear();
            SetStatus(Text(L"CoreUnavailableStatus"));
            return;
        }
        auto const generation = ++m_activity_generation;
        RefreshActivityAsync(generation);
    }

    winrt::fire_and_forget MainWindow::CancelDownloadAsync(std::uint64_t download_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core) co_return;
        try
        {
            auto request = MakeCommand(L"cancel-download");
            request.Insert(L"id", JsonValue::CreateNumberValue(static_cast<double>(download_id)));
            (void)co_await CoreRequestAsync(request);
            RefreshDownloads();
            RefreshActivity();
        }
        catch (...)
        {
            SetStatus(Text(L"DownloadEnded"));
        }
    }

    winrt::fire_and_forget MainWindow::RefreshActivityAsync(std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }

        struct EventRow
        {
            double timestamp_unix_millis{};
            std::string code;
            std::string component;
            std::string level;
        };

        auto list_downloads_command = MakeCommand(L"list-downloads");
        auto list_activity_command = MakeCommand(L"list-recent-activity");
        list_activity_command.Insert(L"limit", JsonValue::CreateNumberValue(100));

        winrt::apartment_context ui_thread;
        std::vector<ActiveDownloadRow> download_rows;
        std::vector<EventRow> event_rows;
        hstring error_message;

        co_await winrt::resume_background();
        try
        {
            auto const downloads_obj = m_core->Request(list_downloads_command).GetObject();
            if (auto const downloads = TryGetArray(downloads_obj, L"downloads"))
            {
                for (std::uint32_t index = 0; index < downloads->Size(); ++index)
                {
                    auto const value = downloads->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object) continue;
                    auto const row = value.GetObject();
                    auto const id = TryGetUnsigned(row, L"id");
                    if (!id) continue;
                    download_rows.push_back(ActiveDownloadRow{
                        *id,
                        Utf8(row.GetNamedString(L"kind", L"")),
                        TryGetUnsigned(row, L"completed_bytes").value_or(0),
                        TryGetUnsigned(row, L"total_bytes").value_or(0),
                        row.GetNamedBoolean(L"cancel_requested", false)
                    });
                }
            }
            auto const events = m_core->Request(list_activity_command).GetArray();
            event_rows.reserve(events.Size());
            for (std::uint32_t index = 0; index < events.Size(); ++index)
            {
                auto const value = events.GetAt(index);
                if (value.ValueType() != JsonValueType::Object) continue;
                auto const event = value.GetObject();
                event_rows.push_back(EventRow{
                    event.GetNamedNumber(L"timestamp_unix_millis", 0.0),
                    Utf8(event.GetNamedString(L"code", L"")),
                    Utf8(event.GetNamedString(L"component", L"")),
                    Utf8(event.GetNamedString(L"level", L""))
                });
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
        if (generation != m_activity_generation)
        {
            co_return;
        }
        ActivityEvents().Children().Clear();
        if (!error_message.empty())
        {
            SetStatus(Text(L"OperationFailedPrefix") + L" " + error_message);
            co_return;
        }

        m_active_downloads = download_rows;
        UpdateDownloadsHeaderUI();
        UpdateDownloadsPollingTimer();

        if (event_rows.empty())
        {
            TextBlock empty;
            empty.Text(Text(L"NoRecentActivityStatus"));
            empty.TextWrapping(TextWrapping::Wrap);
            ActivityEvents().Children().Append(empty);
            co_return;
        }

        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        for (auto const& event : event_rows)
        {
            auto const timestamp = event.timestamp_unix_millis;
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

            auto const code = FromUtf8(event.code);
            auto const component = ActivityComponent(FromUtf8(event.component));
            auto const level = ActivityLevel(FromUtf8(event.level));
            StackPanel row;
            row.Spacing(2);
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
            if (secondary_style) details.Style(secondary_style);
            else details.TextWrapping(TextWrapping::Wrap);
            row.Children().Append(title);
            row.Children().Append(details);
            ActivityEvents().Children().Append(row);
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
            auto const preview = (co_await CoreRequestAsync(MakeCommand(L"preview-diagnostics"))).Stringify();
            DiagnosticsPreview().Text(preview);
            m_diagnosticPreview = Utf8(preview);
            SaveDiagnosticsButton().IsEnabled(true);
            SetStatus(Text(L"DiagnosticsPreviewReadyStatus"));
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
