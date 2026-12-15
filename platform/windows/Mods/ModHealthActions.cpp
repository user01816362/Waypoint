#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::ShowProfileHealthDialogAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_profile_health)
        {
            co_return;
        }
        auto const health = *m_profile_health;
        auto const section_style = LookupStyle(L"WaypointSectionHeaderStyle");
        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const critical_style = LookupStyle(L"WaypointCriticalTextStyle");
        auto const caution_style = LookupStyle(L"WaypointCautionTextStyle");
        auto const critical_brush = LookupThemeBrush(L"SystemFillColorCriticalBrush");
        auto const caution_brush = LookupThemeBrush(L"SystemFillColorCautionBrush");
        auto const success_brush = LookupThemeBrush(L"SystemFillColorSuccessBrush");

        StackPanel stack;
        stack.Spacing(10);

        TextBlock summary;
        summary.Text(
            Text(L"ProfileHealthErrorsLabel") + L": " + to_hstring(health.error_count)
            + L" · " + Text(L"ProfileHealthWarningsLabel") + L": " + to_hstring(health.warning_count)
            + L" · " + Text(L"ProfileHealthConflictsLabel") + L": " + to_hstring(health.file_conflict_count)
            + L"\n" + Text(L"ProfileHealthMissingDepsLabel") + L": " + to_hstring(health.missing_dependency_count)
            + L" · " + Text(L"ProfileHealthDisabledDepsLabel") + L": " + to_hstring(health.disabled_dependency_count)
            + L" · " + Text(L"ProfileHealthUpdatesLabel") + L": " + to_hstring(health.update_available_count));
        summary.TextWrapping(TextWrapping::Wrap);
        stack.Children().Append(summary);

        std::set<std::string> deps_to_enable_fix;
        if (health.issues.empty())
        {
            StackPanel healthy_row;
            healthy_row.Orientation(Orientation::Horizontal);
            healthy_row.Spacing(8);
            FontIcon ok_icon;
            ok_icon.Glyph(L"\uE73E");
            ok_icon.FontSize(14.0);
            if (success_brush) ok_icon.Foreground(success_brush);
            healthy_row.Children().Append(ok_icon);
            TextBlock clean_text;
            clean_text.Text(Text(L"ProfileHealthNoIssuesStatus"));
            if (secondary_style) clean_text.Style(secondary_style);
            healthy_row.Children().Append(clean_text);
            stack.Children().Append(healthy_row);
        }
        else
        {
            TextBlock issues_heading;
            issues_heading.Text(Text(L"ProfileHealthIssuesHeading"));
            if (section_style) issues_heading.Style(section_style);
            stack.Children().Append(issues_heading);

            for (auto const& issue : health.issues)
            {
                if (issue.fixable_action && *issue.fixable_action == "enable-dependencies")
                {
                    for (auto const& dep : issue.related_packages)
                    {
                        deps_to_enable_fix.insert(dep);
                    }
                }

                StackPanel row;
                row.Spacing(2);

                StackPanel header_row;
                header_row.Orientation(Orientation::Horizontal);
                header_row.Spacing(6);
                header_row.VerticalAlignment(VerticalAlignment::Center);

                FontIcon sev_icon;
                sev_icon.FontSize(13.0);
                sev_icon.VerticalAlignment(VerticalAlignment::Center);
                if (issue.severity == "error")
                {
                    sev_icon.Glyph(L"\uE783");
                    if (critical_brush) sev_icon.Foreground(critical_brush);
                }
                else if (issue.severity == "warning")
                {
                    sev_icon.Glyph(L"\uE7BA");
                    if (caution_brush) sev_icon.Foreground(caution_brush);
                }
                else
                {
                    sev_icon.Glyph(L"\uE946");
                }
                header_row.Children().Append(sev_icon);

                TextBlock header;
                auto const sev_label = issue.severity == "error" ? Text(L"ActivityLevelError")
                    : issue.severity == "warning" ? Text(L"ActivityLevelWarning")
                    : Text(L"ActivityLevelInformation");
                auto heading = sev_label;
                if (issue.package_id)
                {
                    heading = heading + L" · " + FromUtf8(*issue.package_id);
                }
                header.Text(heading);
                header.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                if (issue.severity == "error" && critical_style) header.Style(critical_style);
                else if (issue.severity == "warning" && caution_style) header.Style(caution_style);
                header_row.Children().Append(header);
                row.Children().Append(header_row);

                TextBlock detail;
                auto detail_text = FromUtf8(issue.detail);
                if (!issue.related_packages.empty())
                {
                    std::wstring joined;
                    for (std::size_t i = 0; i < issue.related_packages.size(); ++i)
                    {
                        if (i != 0) joined += L", ";
                        joined += FromUtf8(issue.related_packages[i]).c_str();
                    }
                    detail_text = detail_text + L" (" + hstring(joined) + L")";
                }
                detail.Text(detail_text);
                if (secondary_style) detail.Style(secondary_style);
                row.Children().Append(detail);
                stack.Children().Append(row);
            }
        }

        ScrollViewer scroll;
        scroll.Content(stack);
        scroll.MaxHeight(440);

        ContentDialog dialog;
        dialog.Title(winrt::box_value(Text(L"ProfileHealthDialogTitle")));
        dialog.Content(scroll);
        bool const has_enable_fix = !deps_to_enable_fix.empty();
        bool const has_updates_fix = health.update_available_count > 0;
        if (has_enable_fix)
        {
            dialog.PrimaryButtonText(Text(L"ProfileHealthEnableDepsAction"));
            if (has_updates_fix)
            {
                dialog.SecondaryButtonText(Text(L"ProfileHealthReviewUpdatesAction"));
            }
        }
        else if (has_updates_fix)
        {
            dialog.PrimaryButtonText(Text(L"ProfileHealthReviewUpdatesAction"));
        }
        dialog.CloseButtonText(Text(L"CloseButton"));
        dialog.DefaultButton((has_enable_fix || has_updates_fix) ? ContentDialogButton::Primary : ContentDialogButton::Close);
        auto const decision = co_await ShowDialogSafelyAsync(dialog);
        if (decision == ContentDialogResult::Primary)
        {
            if (has_enable_fix)
            {
                std::vector<std::string> to_enable(deps_to_enable_fix.begin(), deps_to_enable_fix.end());
                EnableDisabledDependenciesAsync(std::move(to_enable));
            }
            else if (has_updates_fix)
            {
                ReviewProfileModUpdatesAsync({});
            }
        }
        else if (decision == ContentDialogResult::Secondary && has_updates_fix)
        {
            ReviewProfileModUpdatesAsync({});
        }
    }

    winrt::fire_and_forget MainWindow::EnableDisabledDependenciesAsync(std::vector<std::string> package_ids)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || package_ids.empty() || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running || m_deployment_operation_running)
        {
            co_return;
        }
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id)
        {
            co_return;
        }
        auto const profile_id = profile->id;
        auto const expected_revision = m_profile_mods_revision;

        JsonArray ids_json;
        for (auto const& dep_id : package_ids)
        {
            ids_json.Append(JsonValue::CreateStringValue(FromUtf8(dep_id)));
        }
        auto command = MakeCommand(L"bulk-profile-mods");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"action", JsonValue::CreateStringValue(L"enable"));
        command.Insert(L"package_ids", ids_json);
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        command.Insert(L"cascade", JsonValue::CreateBooleanValue(true));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(false));

        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::size_t enabled_total{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const changed = TryGetArray(result, L"changed_packages"))
            {
                enabled_total += changed->Size();
            }
            if (auto const affected = TryGetArray(result, L"affected_dependencies"))
            {
                enabled_total += affected->Size();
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
            m_profile_mod_refresh_notice = Text(L"ProfileModMutationFailedStatus") + L" " + error_message;
        }
        else
        {
            m_profile_mod_refresh_notice = FormatCount(Text(L"ProfileHealthDepsEnabledStatus"), enabled_total);
        }
        RefreshProfiles();
        BeginProfileModsRefresh();
    }

    void MainWindow::RefreshDeploymentStatus()
    {
        auto const active_game = ActiveGameInstallation();
        if (!m_core || !active_game)
        {
            ++m_deployment_generation;
            m_deployment_status.reset();
            UpdateDeploymentStatusUI();
            UpdateGlobalRecoveryBanner();
            return;
        }
        auto const generation = ++m_deployment_generation;
        RefreshDeploymentStatusAsync(active_game->id, generation);
    }

    winrt::fire_and_forget MainWindow::RefreshDeploymentStatusAsync(std::string installation_id, std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"get-deployment-status");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(installation_id)));
        std::optional<DeploymentStatusInfo> parsed;

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            DeploymentStatusInfo info;
            info.installation_id = Utf8(result.GetNamedString(L"installation_id", L""));
            info.has_deployment = result.GetNamedBoolean(L"has_deployment", false);
            if (auto const op = TryGetString(result, L"operation_id"); op && !op->empty())
            {
                info.operation_id = Utf8(*op);
            }
            if (auto const prof = TryGetString(result, L"profile_id"); prof && !prof->empty())
            {
                info.profile_id = Utf8(*prof);
            }
            if (auto const ph = TryGetString(result, L"phase"); ph && !ph->empty())
            {
                info.phase = Utf8(*ph);
            }
            info.deployed_file_count = TryGetUnsigned(result, L"deployed_file_count").value_or(0);
            info.backup_count = TryGetUnsigned(result, L"backup_count").value_or(0);
            info.game_files_modified = result.GetNamedBoolean(L"game_files_modified", false);
            info.modded_launch_available = result.GetNamedBoolean(L"modded_launch_available", false);
            if (info.installation_id == installation_id)
            {
                parsed = std::move(info);
            }
        }
        catch (...)
        {
            co_return;
        }

        co_await ui_thread;
        if (generation != m_deployment_generation)
        {
            co_return;
        }
        m_deployment_status = std::move(parsed);
        UpdateDeploymentStatusUI();
        UpdateGlobalRecoveryBanner();
    }

    void MainWindow::UpdateDeploymentStatusUI()
    {
        if (!DeploymentStatusButton() || !DeploymentStatusIcon() || !DeploymentStatusText())
        {
            return;
        }
        auto const active_game = ActiveGameInstallation();
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_deployment_operation_running || m_profile_folder_sync_running;
        if (!active_game)
        {
            DeploymentStatusButton().IsEnabled(false);
            DeploymentStatusIcon().Glyph(L"\uE896");
            if (auto const brush = LookupThemeBrush(L"TextFillColorSecondaryBrush"))
            {
                DeploymentStatusIcon().Foreground(brush);
            }
            DeploymentStatusText().Text(Text(L"DeploymentStatusNoGameLabel"));
            return;
        }
        DeploymentStatusButton().IsEnabled(!busy);
        if (IsDeploymentInterrupted())
        {
            DeploymentStatusIcon().Glyph(L"\uE7BA");
            if (auto const brush = LookupThemeBrush(L"SystemFillColorCriticalBrush"))
            {
                DeploymentStatusIcon().Foreground(brush);
            }
            DeploymentStatusText().Text(Text(L"DeploymentStatusInterruptedLabel"));
        }
        else if (m_deployment_status && m_deployment_status->has_deployment
            && m_deployment_status->phase && *m_deployment_status->phase == "committed")
        {
            DeploymentStatusIcon().Glyph(L"\uE73E");
            if (auto const brush = LookupThemeBrush(L"SystemFillColorSuccessBrush"))
            {
                DeploymentStatusIcon().Foreground(brush);
            }
            DeploymentStatusText().Text(FormatCount(
                Text(L"DeploymentStatusDeployedCount"),
                m_deployment_status->deployed_file_count));
        }
        else
        {
            DeploymentStatusIcon().Glyph(L"\uE896");
            if (auto const brush = LookupThemeBrush(L"TextFillColorSecondaryBrush"))
            {
                DeploymentStatusIcon().Foreground(brush);
            }
            DeploymentStatusText().Text(Text(L"DeploymentStatusVanillaLabel"));
        }
    }

    void MainWindow::DeploymentMenuFlyout_Opening(IInspectable const&, IInspectable const&)
    {
        auto const active_game = ActiveGameInstallation();
        auto const active_profile = ActiveProfile();
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_deployment_operation_running || m_profile_folder_sync_running;
        bool const interrupted = IsDeploymentInterrupted();
        bool const committed = m_deployment_status && m_deployment_status->has_deployment
            && m_deployment_status->phase && *m_deployment_status->phase == "committed";

        if (DeployProfileMenuItem())
        {
            DeployProfileMenuItem().IsEnabled(
                active_game.has_value() && active_profile.has_value()
                && m_profile_mods_profile_id == active_profile->id
                && !busy && !interrupted);
        }
        if (VerifyDeploymentMenuItem())
        {
            VerifyDeploymentMenuItem().IsEnabled(active_game.has_value() && committed && !busy);
        }
        if (RestoreVanillaMenuItem())
        {
            RestoreVanillaMenuItem().IsEnabled(active_game.has_value() && committed && !busy);
        }
        if (RecoverDeploymentMenuItem())
        {
            RecoverDeploymentMenuItem().Visibility(interrupted ? Visibility::Visible : Visibility::Collapsed);
            RecoverDeploymentMenuItem().IsEnabled(active_game.has_value() && interrupted && !busy);
        }
        if (OpenDeploymentConfigFolderMenuItem())
        {
            OpenDeploymentConfigFolderMenuItem().IsEnabled(active_game.has_value() && !busy);
        }
    }

    void MainWindow::DeployProfile_Click(IInspectable const&, RoutedEventArgs const&)
    {
        PreviewAndDeployProfileAsync();
    }

    void MainWindow::VerifyDeployment_Click(IInspectable const&, RoutedEventArgs const&)
    {
        VerifyProfileDeploymentAsync();
    }

    void MainWindow::RestoreVanilla_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RestoreInstallationVanillaAsync();
    }

    void MainWindow::RecoverDeployment_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RecoverInstallationDeploymentAsync();
    }

    winrt::fire_and_forget MainWindow::PreviewAndDeployProfileAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_deployment_operation_running || m_profile_mods_loading
            || m_profile_mod_operation_running || IsModToggleBusy())
        {
            co_return;
        }
        auto const active_game = ActiveGameInstallation();
        auto const active_profile = ActiveProfile();
        if (!active_game || !active_profile || m_profile_mods_profile_id != active_profile->id)
        {
            co_return;
        }
        auto const profile_id = active_profile->id;
        auto const installation_id = active_game->id;
        auto const expected_revision = m_profile_mods_revision;

        m_deployment_operation_running = true;
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"DeploymentPreviewingStatus"));

        auto preview_cmd = MakeCommand(L"preview-profile-deployment");
        preview_cmd.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        preview_cmd.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(installation_id)));
        preview_cmd.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t file_count{};
        std::uint64_t total_bytes{};
        std::uint64_t backup_count{};
        std::uint64_t config_override_count{};
        std::uint64_t conflict_count{};
        bool replace_existing{};
        bool files_truncated{};
        std::vector<hstring> sample_files;

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(preview_cmd).GetObject();
            file_count = TryGetUnsigned(result, L"file_count").value_or(0);
            total_bytes = TryGetUnsigned(result, L"total_bytes").value_or(0);
            backup_count = TryGetUnsigned(result, L"backup_count").value_or(0);
            config_override_count = TryGetUnsigned(result, L"config_override_count").value_or(0);
            conflict_count = TryGetUnsigned(result, L"conflict_count").value_or(0);
            files_truncated = result.GetNamedBoolean(L"files_truncated", false);
            if (auto const current_phase = TryGetString(result, L"current_deployment_phase"))
            {
                replace_existing = (*current_phase == L"committed");
            }
            if (auto const files = TryGetArray(result, L"files"))
            {
                auto const limit = std::min<std::uint32_t>(files->Size(), 40U);
                sample_files.reserve(limit);
                for (std::uint32_t i = 0; i < limit; ++i)
                {
                    if (files->GetAt(i).ValueType() != JsonValueType::Object) continue;
                    auto const f = files->GetObjectAt(i);
                    auto const rel = f.GetNamedString(L"relative_path", L"");
                    auto const bytes = TryGetUnsigned(f, L"size_bytes").value_or(0);
                    auto const src = f.GetNamedString(L"source_package_id", L"");
                    sample_files.push_back(rel + L" · " + FormatByteSize(bytes) + L" (" + src + L")");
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
        if (!error_message.empty())
        {
            m_deployment_operation_running = false;
            UpdateProfileModControls();
            ProfileModsStatusText().Text(Text(L"DeploymentFailedStatus") + L" " + error_message);
            co_return;
        }

        std::wstring body;
        body += Text(L"DeploymentPreviewTargetPrefix").c_str();
        body += L" ";
        body += FromUtf8(active_game->display_name).c_str();
        body += L"\n";
        body += Text(L"DeploymentPreviewSummaryFilesLabel").c_str();
        body += L": ";
        body += std::to_wstring(file_count);
        body += L" · ";
        body += FormatByteSize(total_bytes).c_str();
        body += L"\n";
        body += Text(L"DeploymentPreviewSummaryBackupsLabel").c_str();
        body += L": ";
        body += std::to_wstring(backup_count);
        body += L" · ";
        body += Text(L"DeploymentPreviewSummaryOverridesLabel").c_str();
        body += L": ";
        body += std::to_wstring(config_override_count);
        if (conflict_count > 0)
        {
            body += L" · ";
            body += Text(L"ProfileHealthConflictsLabel").c_str();
            body += L": ";
            body += std::to_wstring(conflict_count);
        }
        if (replace_existing)
        {
            body += L"\n\n";
            body += Text(L"DeploymentReplaceExistingNotice").c_str();
        }
        if (!sample_files.empty())
        {
            body += L"\n\n";
            for (auto const& line : sample_files)
            {
                body += L"• ";
                body += line.c_str();
                body += L"\n";
            }
            if (files_truncated || file_count > sample_files.size())
            {
                body += L"…\n";
            }
        }

        TextBlock preview_text;
        preview_text.Text(hstring(body));
        preview_text.TextWrapping(TextWrapping::Wrap);
        preview_text.IsTextSelectionEnabled(true);
        ScrollViewer scroll;
        scroll.Content(preview_text);
        scroll.MaxHeight(420);

        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"DeploymentPreviewDialogTitle")));
        confirm.Content(scroll);
        confirm.PrimaryButtonText(Text(L"DeploymentConfirmAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Primary);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            m_deployment_operation_running = false;
            UpdateProfileModControls();
            ProfileModsStatusText().Text(Text(L"DeploymentCancelledStatus"));
            co_return;
        }
        auto const latest_game = ActiveGameInstallation();
        auto const latest_profile = ActiveProfile();
        if (!m_core || !latest_game || latest_game->id != installation_id
            || !latest_profile || latest_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id
            || m_profile_mods_revision != expected_revision)
        {
            m_deployment_operation_running = false;
            UpdateProfileModControls();
            ProfileModsStatusText().Text(Text(L"ProfileModStaleRevisionStatus"));
            BeginProfileModsRefresh();
            co_return;
        }

        ProfileModsStatusText().Text(Text(L"DeploymentDeployingStatus"));
        auto deploy_cmd = MakeCommand(L"deploy-profile-to-installation");
        deploy_cmd.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        deploy_cmd.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(installation_id)));
        deploy_cmd.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        deploy_cmd.Insert(L"replace_existing", JsonValue::CreateBooleanValue(replace_existing));
        deploy_cmd.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

        hstring deploy_error;
        std::uint64_t deployed_files{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(deploy_cmd).GetObject();
            deployed_files = TryGetUnsigned(result, L"deployed_file_count").value_or(0);
        }
        catch (hresult_error const& error)
        {
            deploy_error = error.message();
        }
        catch (std::exception const& error)
        {
            deploy_error = to_hstring(error.what());
        }

        co_await ui_thread;
        m_deployment_operation_running = false;
        UpdateProfileModControls();
        if (!deploy_error.empty())
        {
            ProfileModsStatusText().Text(Text(L"DeploymentFailedStatus") + L" " + deploy_error);
        }
        else
        {
            ProfileModsStatusText().Text(FormatCount(Text(L"DeploymentCompletedStatus"), deployed_files));
        }
        RefreshDeploymentStatus();
        RefreshGameInstallations();
    }

    winrt::fire_and_forget MainWindow::VerifyProfileDeploymentAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const active_game = ActiveGameInstallation();
        if (!m_core || !active_game || m_deployment_operation_running)
        {
            co_return;
        }
        m_deployment_operation_running = true;
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"DeploymentVerifyingStatus"));

        auto command = MakeCommand(L"verify-profile-deployment");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(active_game->id)));

        winrt::apartment_context ui_thread;
        hstring error_message;
        bool intact{};
        std::vector<hstring> missing_files;
        std::vector<hstring> modified_files;
        std::vector<hstring> missing_backups;

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            intact = result.GetNamedBoolean(L"intact", false);
            auto read_arr = [](JsonObject const& obj, wchar_t const* key, std::vector<hstring>& out)
            {
                if (auto const arr = TryGetArray(obj, key))
                {
                    for (std::uint32_t i = 0; i < arr->Size(); ++i)
                    {
                        if (arr->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            out.push_back(arr->GetStringAt(i));
                        }
                    }
                }
            };
            read_arr(result, L"missing_files", missing_files);
            read_arr(result, L"modified_files", modified_files);
            read_arr(result, L"missing_backups", missing_backups);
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
        m_deployment_operation_running = false;
        UpdateProfileModControls();
        if (!error_message.empty())
        {
            ProfileModsStatusText().Text(Text(L"DeploymentVerifyFailedStatus") + L" " + error_message);
            co_return;
        }

        std::wstring body;
        if (intact)
        {
            body = Text(L"DeploymentVerifyIntactMessage").c_str();
            ProfileModsStatusText().Text(Text(L"DeploymentVerifyIntactMessage"));
        }
        else
        {
            body = Text(L"DeploymentVerifyDriftMessage").c_str();
            auto append_section = [&body](hstring const& heading, std::vector<hstring> const& entries)
            {
                if (entries.empty()) return;
                body += L"\n\n";
                body += heading.c_str();
                body += L" (" + std::to_wstring(entries.size()) + L"):\n";
                auto const limit = std::min<std::size_t>(entries.size(), 25U);
                for (std::size_t i = 0; i < limit; ++i)
                {
                    body += L"• ";
                    body += entries[i].c_str();
                    body += L"\n";
                }
            };
            append_section(Text(L"DeploymentVerifyMissingFilesLabel"), missing_files);
            append_section(Text(L"DeploymentVerifyModifiedFilesLabel"), modified_files);
            append_section(Text(L"DeploymentVerifyMissingBackupsLabel"), missing_backups);
            ProfileModsStatusText().Text(Text(L"DeploymentVerifyDriftMessage"));
        }

        TextBlock result_text;
        result_text.Text(hstring(body));
        result_text.TextWrapping(TextWrapping::Wrap);
        result_text.IsTextSelectionEnabled(true);
        ScrollViewer scroll;
        scroll.Content(result_text);
        scroll.MaxHeight(400);

        ContentDialog dialog;
        dialog.Title(winrt::box_value(Text(L"DeploymentVerifyDialogTitle")));
        dialog.Content(scroll);
        dialog.CloseButtonText(Text(L"CloseButton"));
        dialog.DefaultButton(ContentDialogButton::Close);
        (void)co_await ShowDialogSafelyAsync(dialog);
    }

    winrt::fire_and_forget MainWindow::RestoreInstallationVanillaAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const active_game = ActiveGameInstallation();
        if (!m_core || !active_game || m_deployment_operation_running
            || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running)
        {
            co_return;
        }
        auto const target_installation_id = active_game->id;
        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"DeploymentRestoreVanillaTitle")));
        confirm.Content(winrt::box_value(Text(L"DeploymentRestoreVanillaDescription")
            + L"\n\n" + FromUtf8(active_game->display_name)));
        confirm.PrimaryButtonText(Text(L"DeploymentRestoreVanillaAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        auto const current_game = ActiveGameInstallation();
        if (!m_core || m_deployment_operation_running
            || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || !current_game || current_game->id != target_installation_id)
        {
            co_return;
        }

        m_deployment_operation_running = true;
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"DeploymentRestoringVanillaStatus"));

        auto command = MakeCommand(L"restore-installation-vanilla");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(target_installation_id)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::size_t removed_count{};
        std::size_t restored_count{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            if (auto const removed = TryGetArray(result, L"removed_files")) removed_count = removed->Size();
            if (auto const restored = TryGetArray(result, L"restored_backups")) restored_count = restored->Size();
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
        m_deployment_operation_running = false;
        UpdateProfileModControls();
        if (!error_message.empty())
        {
            ProfileModsStatusText().Text(Text(L"DeploymentRestoreFailedStatus") + L" " + error_message);
        }
        else
        {
            ProfileModsStatusText().Text(
                Text(L"DeploymentRestoredVanillaStatus") + L" ("
                + to_hstring(removed_count) + L" / " + to_hstring(restored_count) + L")");
        }
        RefreshDeploymentStatus();
        RefreshGameInstallations();
    }

    winrt::fire_and_forget MainWindow::RecoverInstallationDeploymentAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const active_game = ActiveGameInstallation();
        if (!m_core || !active_game || m_deployment_operation_running
            || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running)
        {
            co_return;
        }
        auto const target_installation_id = active_game->id;
        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(L"DeploymentRecoverTitle")));
        confirm.Content(winrt::box_value(Text(L"DeploymentRecoverDescription")
            + L"\n\n" + FromUtf8(active_game->display_name)));
        confirm.PrimaryButtonText(Text(L"DeploymentRecoverAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Primary);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }
        auto const current_game = ActiveGameInstallation();
        if (!m_core || m_deployment_operation_running
            || m_profile_mods_loading || m_profile_mod_operation_running
            || IsModToggleBusy() || m_profile_folder_sync_running
            || !current_game || current_game->id != target_installation_id
            || !IsDeploymentInterrupted())
        {
            co_return;
        }

        m_deployment_operation_running = true;
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"DeploymentRecoveringStatus"));

        auto command = MakeCommand(L"recover-installation-deployment");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(target_installation_id)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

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
        m_deployment_operation_running = false;
        UpdateProfileModControls();
        if (!error_message.empty())
        {
            ProfileModsStatusText().Text(Text(L"DeploymentRecoverFailedStatus") + L" " + error_message);
        }
        else
        {
            ProfileModsStatusText().Text(Text(L"DeploymentRecoveredStatus"));
        }
        RefreshDeploymentStatus();
        RefreshGameInstallations();
        RefreshActivity();
    }
}
