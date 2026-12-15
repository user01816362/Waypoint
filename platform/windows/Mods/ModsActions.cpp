#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    namespace
    {
        std::vector<std::string> OrderPackagesForBulkRemove(
            std::vector<std::string> const& targets,
            std::map<std::string, std::vector<std::string>> const& dependencies_by_package)
        {
            std::set<std::string> selected(targets.begin(), targets.end());
            std::map<std::string, std::set<std::string>> selected_deps;
            std::map<std::string, std::size_t> dependent_count;
            for (auto const& id : selected)
            {
                dependent_count.emplace(id, 0U);
            }
            for (auto const& id : selected)
            {
                auto const it = dependencies_by_package.find(id);
                if (it == dependencies_by_package.end())
                {
                    continue;
                }
                auto& deps = selected_deps[id];
                for (auto const& dep : it->second)
                {
                    if (dep != id && selected.contains(dep) && deps.insert(dep).second)
                    {
                        ++dependent_count[dep];
                    }
                }
            }

            std::set<std::string> ready;
            for (auto const& [id, count] : dependent_count)
            {
                if (count == 0U)
                {
                    ready.insert(id);
                }
            }

            std::vector<std::string> ordered;
            ordered.reserve(selected.size());
            std::set<std::string> placed;
            while (!ready.empty())
            {
                auto const first = ready.begin();
                auto current = *first;
                ready.erase(first);
                placed.insert(current);
                if (auto const dep_it = selected_deps.find(current); dep_it != selected_deps.end())
                {
                    for (auto const& dep : dep_it->second)
                    {
                        auto& remaining = dependent_count[dep];
                        if (remaining > 0U)
                        {
                            --remaining;
                            if (remaining == 0U && !placed.contains(dep))
                            {
                                ready.insert(dep);
                            }
                        }
                    }
                }
                ordered.emplace_back(std::move(current));
            }

            for (auto const& id : selected)
            {
                if (!placed.contains(id))
                {
                    ordered.push_back(id);
                }
            }
            return ordered;
        }
    }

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
        auto expected_revision = m_profile_mods_revision;

        toggle.IsEnabled(false);
        m_profile_mod_toggle_running = true;
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        UpdateProfileModControls();

        winrt::apartment_context ui_thread;

        // Step 1: Preview toggle to detect dependencies/dependants/missing dependencies
        auto preview_command = MakeCommand(L"preview-mod-toggle");
        preview_command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        preview_command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        preview_command.Insert(L"enabled", JsonValue::CreateBooleanValue(desired_enabled));

        hstring preview_error;
        bool already_in_state{};
        std::vector<std::string> deps_to_enable;
        std::vector<std::string> missing_deps;
        std::vector<std::string> dependants_to_disable;

        co_await winrt::resume_background();
        try
        {
            auto const preview = m_core->Request(preview_command).GetObject();
            already_in_state = preview.GetNamedBoolean(L"already_in_state", false);
            auto read_string_list = [](JsonObject const& obj, wchar_t const* field, std::vector<std::string>& out)
            {
                if (auto const arr = TryGetArray(obj, field))
                {
                    for (std::uint32_t i = 0; i < arr->Size(); ++i)
                    {
                        if (arr->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            out.emplace_back(Utf8(arr->GetStringAt(i)));
                        }
                    }
                }
            };
            read_string_list(preview, L"dependencies_to_enable", deps_to_enable);
            read_string_list(preview, L"missing_dependencies", missing_deps);
            read_string_list(preview, L"dependants_to_disable", dependants_to_disable);
        }
        catch (hresult_error const& error)
        {
            preview_error = error.message();
        }
        catch (std::exception const& error)
        {
            preview_error = to_hstring(error.what());
        }

        co_await ui_thread;
        if (m_profile_mods_profile_id != profile_id)
        {
            m_profile_mod_toggle_running = false;
            UpdateProfileModControls();
            co_return;
        }
        if (!preview_error.empty())
        {
            m_profile_mod_toggle_running = false;
            revert_toggle();
            ProfileModsStatusText().Text(Text(L"ProfileModMutationFailedStatus") + L" " + preview_error);
            UpdateProfileModControls();
            co_return;
        }
        if (already_in_state)
        {
            m_profile_mod_toggle_running = false;
            toggle.IsEnabled(true);
            UpdateProfileModControls();
            co_return;
        }
        if (!missing_deps.empty())
        {
            m_profile_mod_toggle_running = false;
            revert_toggle();
            UpdateProfileModControls();

            std::wstring missing_body = Text(L"ProfileModMissingDepsDialogIntro").c_str();
            missing_body += L"\n\n";
            for (auto const& dep : missing_deps)
            {
                missing_body += L"• ";
                missing_body += FromUtf8(dep).c_str();
                missing_body += L"\n";
            }
            TextBlock body_text;
            body_text.Text(hstring(missing_body));
            body_text.TextWrapping(TextWrapping::Wrap);
            ContentDialog blocked_dialog;
            blocked_dialog.Title(winrt::box_value(Text(L"ProfileModMissingDepsDialogTitle")));
            blocked_dialog.Content(body_text);
            blocked_dialog.CloseButtonText(Text(L"CloseButton"));
            blocked_dialog.DefaultButton(ContentDialogButton::Close);
            (void)co_await ShowDialogSafelyAsync(blocked_dialog);
            ProfileModsStatusText().Text(Text(L"ManagerError_dependency_required"));
            co_return;
        }

        bool use_cascade{};
        auto const& affected_list = desired_enabled ? deps_to_enable : dependants_to_disable;
        if (!affected_list.empty())
        {
            std::wstring cascade_body = Text(desired_enabled
                ? L"ProfileModCascadeEnableIntro"
                : L"ProfileModCascadeDisableIntro").c_str();
            cascade_body += L"\n\n";
            for (auto const& related : affected_list)
            {
                cascade_body += L"• ";
                cascade_body += FromUtf8(related).c_str();
                cascade_body += L"\n";
            }
            TextBlock cascade_text;
            cascade_text.Text(hstring(cascade_body));
            cascade_text.TextWrapping(TextWrapping::Wrap);
            ScrollViewer cascade_scroll;
            cascade_scroll.Content(cascade_text);
            cascade_scroll.MaxHeight(340);

            ContentDialog cascade_dialog;
            cascade_dialog.Title(winrt::box_value(Text(desired_enabled
                ? L"ProfileModCascadeEnableTitle"
                : L"ProfileModCascadeDisableTitle")));
            cascade_dialog.Content(cascade_scroll);
            cascade_dialog.PrimaryButtonText(Text(desired_enabled
                ? L"ProfileModCascadeEnableAction"
                : L"ProfileModCascadeDisableAction"));
            cascade_dialog.CloseButtonText(Text(L"CancelButton"));
            cascade_dialog.DefaultButton(ContentDialogButton::Primary);
            if (co_await ShowDialogSafelyAsync(cascade_dialog) != ContentDialogResult::Primary)
            {
                m_profile_mod_toggle_running = false;
                revert_toggle();
                ProfileModsStatusText().Text(Text(L"ProfileModToggleCancelledStatus"));
                UpdateProfileModControls();
                co_return;
            }
            if (m_profile_mods_profile_id != profile_id)
            {
                m_profile_mod_toggle_running = false;
                UpdateProfileModControls();
                co_return;
            }
            expected_revision = m_profile_mods_revision;
            use_cascade = true;
        }

        // Step 2: Apply set-profile-mod-enabled
        auto command = MakeCommand(L"set-profile-mod-enabled");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"enabled", JsonValue::CreateBooleanValue(desired_enabled));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        command.Insert(L"cascade", JsonValue::CreateBooleanValue(use_cascade));

        hstring error_message;
        bool valid_result{};
        std::uint64_t new_revision{ expected_revision };
        std::vector<std::string> affected_packages;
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
                if (auto const affected = TryGetArray(result, L"affected_packages"))
                {
                    affected_packages.reserve(affected->Size());
                    for (std::uint32_t i = 0; i < affected->Size(); ++i)
                    {
                        if (affected->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            affected_packages.emplace_back(Utf8(affected->GetStringAt(i)));
                        }
                    }
                }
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
        std::set<std::string> affected_set(affected_packages.begin(), affected_packages.end());
        affected_set.insert(package_id);
        std::uint64_t enabled_count{};
        bool load_order_changed{};
        bool had_conflict_state = !m_profile_file_conflicts.empty();
        if (has_load_order)
        {
            if (m_profile_load_order != updated_load_order)
            {
                m_profile_load_order = updated_load_order;
                load_order_changed = true;
            }
        }
        for (auto& row : m_profile_mods)
        {
            if (affected_set.contains(row.package_id))
            {
                if (row.conflict_count > 0)
                {
                    had_conflict_state = true;
                }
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

        auto const toggle_status = Text(desired_enabled ? L"ProfileModEnabledStatus" : L"ProfileModDisabledStatus");
        if (had_conflict_state)
        {
            m_profile_mod_refresh_notice = toggle_status;
            BeginProfileModsRefresh();
            co_return;
        }

        std::string filter_tag = "all";
        if (ProfileModsFilterCombo())
        {
            if (auto const item = ProfileModsFilterCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                filter_tag = Utf8(unbox_value<hstring>(item.Tag()));
            }
        }
        std::string sort_tag = "load-order";
        if (ProfileModsSortCombo())
        {
            if (auto const item = ProfileModsSortCombo().SelectedItem().try_as<ComboBoxItem>(); item && item.Tag())
            {
                sort_tag = Utf8(unbox_value<hstring>(item.Tag()));
            }
        }
        if (use_cascade || affected_set.size() > 1U || filter_tag != "all"
            || sort_tag == "enabled" || sort_tag == "conflicts" || load_order_changed)
        {
            RebuildProfileModsList();
        }
        else
        {
            UpdateProfileModControls();
        }
        ProfileModsStatusText().Text(toggle_status);
        auto const health_gen = ++m_profile_health_generation;
        RefreshProfileHealthAsync(profile_id, health_gen, true);
    }

    winrt::fire_and_forget MainWindow::SetAllProfileModsEnabledAsync(bool desired_enabled)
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
        if (!profile || m_profile_mods_profile_id != profile->id)
        {
            co_return;
        }
        auto const profile_id = profile->id;
        auto const expected_revision = m_profile_mods_revision;
        auto command = MakeCommand(L"set-all-profile-mods-enabled");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"enabled", JsonValue::CreateBooleanValue(desired_enabled));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));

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
            if (auto const skipped = TryGetObject(result, L"skipped_missing_dependencies"))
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
        if (!error_message.empty())
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModMutationFailedStatus") + L" " + error_message;
        }
        else
        {
            auto notice = FormatCount(
                Text(desired_enabled ? L"ProfileModEnableAllCompletedStatus" : L"ProfileModDisableAllCompletedStatus"),
                changed_count);
            if (skipped_count > 0)
            {
                notice = notice + L" · " + FormatCount(Text(L"ProfileModEnableAllSkippedStatus"), skipped_count);
            }
            m_profile_mod_refresh_notice = notice;
        }
        RefreshProfiles();
        BeginProfileModsRefresh();
    }

    winrt::fire_and_forget MainWindow::ReorderProfileModAsync(std::string package_id, int delta)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || delta == 0 || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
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
        auto const target_index = static_cast<std::size_t>(target_signed);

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
            TextBlock clean_text;
            clean_text.Text(Text(L"ProfileHealthNoIssuesStatus"));
            if (secondary_style) clean_text.Style(secondary_style);
            stack.Children().Append(clean_text);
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
                row.Children().Append(header);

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
        if (!deps_to_enable_fix.empty())
        {
            dialog.PrimaryButtonText(Text(L"ProfileHealthEnableDepsAction"));
        }
        dialog.CloseButtonText(Text(L"CloseButton"));
        dialog.DefaultButton(deps_to_enable_fix.empty() ? ContentDialogButton::Close : ContentDialogButton::Primary);
        auto const decision = co_await ShowDialogSafelyAsync(dialog);
        if (decision == ContentDialogResult::Primary && !deps_to_enable_fix.empty())
        {
            std::vector<std::string> to_enable(deps_to_enable_fix.begin(), deps_to_enable_fix.end());
            EnableDisabledDependenciesAsync(std::move(to_enable));
        }
    }

    winrt::fire_and_forget MainWindow::EnableDisabledDependenciesAsync(std::vector<std::string> package_ids)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || package_ids.empty() || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running)
        {
            co_return;
        }
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id)
        {
            co_return;
        }
        auto const profile_id = profile->id;
        auto current_revision = m_profile_mods_revision;
        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::size_t enabled_total{};
        co_await winrt::resume_background();
        try
        {
            for (auto const& dep_id : package_ids)
            {
                auto command = MakeCommand(L"set-profile-mod-enabled");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
                command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(dep_id)));
                command.Insert(L"enabled", JsonValue::CreateBooleanValue(true));
                command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(current_revision)));
                command.Insert(L"cascade", JsonValue::CreateBooleanValue(true));
                auto const result = m_core->Request(command).GetObject();
                if (auto const rev = TryGetNonnegativeInteger(result, L"revision"))
                {
                    current_revision = *rev;
                }
                if (auto const affected = TryGetArray(result, L"affected_packages"))
                {
                    enabled_total += affected->Size();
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

    winrt::fire_and_forget MainWindow::RunBulkModsActionAsync(std::string action_name)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (action_name == "clear")
        {
            m_checked_profile_mods.clear();
            RebuildProfileModsList();
            co_return;
        }
        if (!m_core || m_checked_profile_mods.empty() || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_toggle_running || m_profile_folder_sync_running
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
        auto current_revision = m_profile_mods_revision;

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
                || m_profile_mod_toggle_running || m_profile_folder_sync_running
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
            current_revision = m_profile_mods_revision;
            std::map<std::string, std::vector<std::string>> dependencies_by_package;
            for (auto const& mod : m_profile_mods)
            {
                dependencies_by_package.emplace(mod.package_id, mod.dependency_ids);
            }
            targets = OrderPackagesForBulkRemove(targets, dependencies_by_package);
        }

        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        std::size_t succeeded{};

        co_await winrt::resume_background();
        try
        {
            for (auto const& target_id : targets)
            {
                if (action_name == "enable" || action_name == "disable")
                {
                    auto command = MakeCommand(L"set-profile-mod-enabled");
                    command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
                    command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(target_id)));
                    command.Insert(L"enabled", JsonValue::CreateBooleanValue(action_name == "enable"));
                    command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(current_revision)));
                    command.Insert(L"cascade", JsonValue::CreateBooleanValue(true));
                    auto const result = m_core->Request(command).GetObject();
                    if (auto const rev = TryGetNonnegativeInteger(result, L"revision"))
                    {
                        current_revision = *rev;
                    }
                    ++succeeded;
                }
                else if (action_name == "remove")
                {
                    auto command = MakeCommand(L"remove-profile-mod");
                    command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
                    command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(target_id)));
                    command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(current_revision)));
                    command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                    auto const result = m_core->Request(command).GetObject();
                    if (auto const rev = TryGetNonnegativeInteger(result, L"revision"))
                    {
                        current_revision = *rev;
                    }
                    ++succeeded;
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
        SetProfileModOperationBusy(false);
        m_checked_profile_mods.clear();
        if (!error_message.empty())
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModMutationFailedStatus") + L" " + error_message;
        }
        else if (action_name == "remove")
        {
            m_profile_mod_refresh_notice = FormatCount(Text(L"ProfileModsBulkRemovedStatus"), succeeded);
        }
        else
        {
            m_profile_mod_refresh_notice = FormatCount(
                Text(action_name == "enable" ? L"ProfileModEnableAllCompletedStatus" : L"ProfileModDisableAllCompletedStatus"),
                succeeded);
        }
        RefreshProfiles();
        BeginProfileModsRefresh();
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
        auto full_details = Text(L"ProfileModPackageIdLabel") + L": " + FromUtf8(mod->package_id) + L"\n"
            + Text(L"ProfileModVersionLabel") + L": " + FromUtf8(mod->version) + L"\n"
            + Text(L"ProfileModStateLabel") + L": "
            + Text(mod->enabled ? L"ProfileModEnabledInProfile" : L"ProfileModDisabledInProfile") + L"\n"
            + Text(L"ProfileModLoadOrderLabel") + L": "
            + (mod->load_order_index ? to_hstring(*mod->load_order_index + 1) : Text(L"ProfileModOrderUnavailable")) + L"\n"
            + FormatProfileModDetails(*mod);

        TextBlock details_text;
        details_text.Text(full_details);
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
            RefreshPackageRecovery();
        }
        m_profile_mod_refresh_notice = result_status;
        RefreshProfiles();
        BeginProfileModsRefresh();
    }
}
