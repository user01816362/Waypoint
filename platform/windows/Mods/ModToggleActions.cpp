#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::SyncToggleSwitchVisual(std::string const& package_id, bool is_on)
    {
        if (!ProfileModsList() || package_id.empty())
        {
            return;
        }
        auto const expected_tag = FromUtf8(package_id);
        for (auto const& entry : ProfileModsList().Items())
        {
            auto const item = entry.try_as<ListViewItem>();
            if (!item || !item.Tag() || unbox_value<hstring>(item.Tag()) != expected_tag)
            {
                continue;
            }
            auto const card = item.Content().try_as<Border>();
            auto const row_grid = card ? card.Child().try_as<Grid>() : nullptr;
            if (!row_grid) return;
            for (auto const& child : row_grid.Children())
            {
                if (auto const panel = child.try_as<StackPanel>();
                    panel && panel.Orientation() == Orientation::Horizontal)
                {
                    for (auto const& panel_child : panel.Children())
                    {
                        if (auto const toggle = panel_child.try_as<ToggleSwitch>();
                            toggle && toggle.Tag() && unbox_value<hstring>(toggle.Tag()) == L"mod-enabled-toggle")
                        {
                            BoolGuard guard{ m_updating_profile_mods };
                            toggle.IsOn(is_on);
                            return;
                        }
                    }
                }
            }
            return;
        }
    }

    void MainWindow::EnqueueProfileModToggle(std::string package_id, bool desired_enabled)
    {
        auto const heavy_busy = !m_core || m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_folder_sync_running || m_deployment_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        auto const profile = ActiveProfile();
        auto const mod = FindProfileMod(package_id);
        if (heavy_busy || !profile || m_profile_mods_profile_id != profile->id || !mod)
        {
            SyncToggleSwitchVisual(package_id, mod ? mod->enabled : !desired_enabled);
            return;
        }

        // Coalesce pending toggles for the same package that have not yet started executing
        bool coalesced{};
        for (auto& pending : m_pending_mod_toggles)
        {
            if (pending.package_id == package_id)
            {
                pending.desired_enabled = desired_enabled;
                coalesced = true;
                break;
            }
        }
        if (!coalesced)
        {
            m_pending_mod_toggles.push_back(PendingModToggle{ std::move(package_id), desired_enabled });
        }

        ProfileModsStatusText().Text(Text(L"ProfileModUpdatingStatus"));
        if (!m_mod_toggle_queue_draining)
        {
            DrainModToggleQueueAsync();
        }
    }

    winrt::fire_and_forget MainWindow::DrainModToggleQueueAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_mod_toggle_queue_draining)
        {
            co_return;
        }
        m_mod_toggle_queue_draining = true;
        UpdateProfileModControls();

        winrt::apartment_context ui_thread;
        bool any_succeeded{};
        bool needs_full_refresh{};
        bool needs_list_rebuild{};
        hstring last_status;
        std::string last_profile_id;

        while (!m_pending_mod_toggles.empty())
        {
            auto const item = std::move(m_pending_mod_toggles.front());
            m_pending_mod_toggles.pop_front();

            if (!m_core)
            {
                m_pending_mod_toggles.clear();
                break;
            }
            auto const profile = ActiveProfile();
            auto const mod = FindProfileMod(item.package_id);
            if (!profile || m_profile_mods_profile_id != profile->id)
            {
                m_pending_mod_toggles.clear();
                break;
            }
            if (!mod)
            {
                continue;
            }
            if (mod->enabled == item.desired_enabled)
            {
                SyncToggleSwitchVisual(item.package_id, mod->enabled);
                continue;
            }

            auto const profile_id = profile->id;
            last_profile_id = profile_id;
            auto expected_revision = m_profile_mods_revision;

            // Step 1: Preview toggle
            auto preview_command = MakeCommand(L"preview-mod-toggle");
            preview_command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            preview_command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(item.package_id)));
            preview_command.Insert(L"enabled", JsonValue::CreateBooleanValue(item.desired_enabled));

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
                m_pending_mod_toggles.clear();
                break;
            }
            if (!preview_error.empty())
            {
                SyncToggleSwitchVisual(item.package_id, !item.desired_enabled);
                last_status = Text(L"ProfileModMutationFailedStatus") + L" " + preview_error;
                ProfileModsStatusText().Text(last_status);
                continue;
            }
            if (already_in_state)
            {
                continue;
            }
            if (!missing_deps.empty())
            {
                SyncToggleSwitchVisual(item.package_id, !item.desired_enabled);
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
                last_status = Text(L"ManagerError_dependency_required");
                ProfileModsStatusText().Text(last_status);
                continue;
            }

            bool use_cascade{};
            auto const& affected_list = item.desired_enabled ? deps_to_enable : dependants_to_disable;
            if (!affected_list.empty())
            {
                std::wstring cascade_body = Text(item.desired_enabled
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
                cascade_dialog.Title(winrt::box_value(Text(item.desired_enabled
                    ? L"ProfileModCascadeEnableTitle"
                    : L"ProfileModCascadeDisableTitle")));
                cascade_dialog.Content(cascade_scroll);
                cascade_dialog.PrimaryButtonText(Text(item.desired_enabled
                    ? L"ProfileModCascadeEnableAction"
                    : L"ProfileModCascadeDisableAction"));
                cascade_dialog.CloseButtonText(Text(L"CancelButton"));
                cascade_dialog.DefaultButton(ContentDialogButton::Primary);
                if (co_await ShowDialogSafelyAsync(cascade_dialog) != ContentDialogResult::Primary)
                {
                    SyncToggleSwitchVisual(item.package_id, !item.desired_enabled);
                    last_status = Text(L"ProfileModToggleCancelledStatus");
                    ProfileModsStatusText().Text(last_status);
                    continue;
                }
                if (m_profile_mods_profile_id != profile_id)
                {
                    m_pending_mod_toggles.clear();
                    break;
                }
                expected_revision = m_profile_mods_revision;
                use_cascade = true;
            }

            // Step 2: Apply set-profile-mod-enabled
            auto command = MakeCommand(L"set-profile-mod-enabled");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(item.package_id)));
            command.Insert(L"enabled", JsonValue::CreateBooleanValue(item.desired_enabled));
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
                    && returned_package == item.package_id
                    && returned_enabled && returned_enabled.ValueType() == JsonValueType::Boolean
                    && returned_enabled.GetBoolean() == item.desired_enabled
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
            if (m_profile_mods_profile_id != profile_id)
            {
                m_pending_mod_toggles.clear();
                break;
            }
            if (!error_message.empty() || !valid_result)
            {
                SyncToggleSwitchVisual(item.package_id, !item.desired_enabled);
                if (!error_message.empty())
                {
                    std::wstring lower(error_message.c_str());
                    std::transform(lower.begin(), lower.end(), lower.begin(),
                        [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
                    auto const is_stale = error_message == Text(L"ManagerError_review_changed")
                        || lower.find(L"revision") != std::wstring::npos
                        || lower.find(L"stale") != std::wstring::npos;
                    last_status = (is_stale ? Text(L"ProfileModStaleRevisionStatus") : Text(L"ProfileModMutationFailedStatus"))
                        + L" " + error_message;
                    ProfileModsStatusText().Text(last_status);
                    if (is_stale)
                    {
                        m_pending_mod_toggles.clear();
                        needs_full_refresh = true;
                        break;
                    }
                }
                else
                {
                    last_status = Text(L"ProfileModMutationInvalidStatus");
                    m_pending_mod_toggles.clear();
                    needs_full_refresh = true;
                    break;
                }
                continue;
            }

            any_succeeded = true;
            m_profile_mods_revision = new_revision;
            std::set<std::string> affected_set(affected_packages.begin(), affected_packages.end());
            affected_set.insert(item.package_id);
            std::uint64_t enabled_count{};
            bool load_order_changed{};
            bool had_conflict_state = !m_profile_file_conflicts.empty();
            if (has_load_order && m_profile_load_order != updated_load_order)
            {
                m_profile_load_order = updated_load_order;
                load_order_changed = true;
            }
            for (auto& row : m_profile_mods)
            {
                if (affected_set.contains(row.package_id))
                {
                    if (row.conflict_count > 0)
                    {
                        had_conflict_state = true;
                    }
                    row.enabled = item.desired_enabled;
                    if (row.package_id != item.package_id)
                    {
                        SyncToggleSwitchVisual(row.package_id, item.desired_enabled);
                    }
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
            UpdateModsHeroHeader();

            last_status = Text(item.desired_enabled ? L"ProfileModEnabledStatus" : L"ProfileModDisabledStatus");
            if (had_conflict_state)
            {
                needs_full_refresh = true;
            }

            std::string filter_tag = "all";
            if (ProfileModsFilterCombo())
            {
                if (auto const combo_item = ProfileModsFilterCombo().SelectedItem().try_as<ComboBoxItem>(); combo_item && combo_item.Tag())
                {
                    filter_tag = Utf8(unbox_value<hstring>(combo_item.Tag()));
                }
            }
            std::string sort_tag = "load-order";
            if (ProfileModsSortCombo())
            {
                if (auto const combo_item = ProfileModsSortCombo().SelectedItem().try_as<ComboBoxItem>(); combo_item && combo_item.Tag())
                {
                    sort_tag = Utf8(unbox_value<hstring>(combo_item.Tag()));
                }
            }
            if (use_cascade || affected_set.size() > 1U || filter_tag != "all"
                || sort_tag == "enabled" || sort_tag == "conflicts" || load_order_changed)
            {
                needs_list_rebuild = true;
            }
        }

        m_mod_toggle_queue_draining = false;
        if (needs_full_refresh)
        {
            if (!last_status.empty())
            {
                m_profile_mod_refresh_notice = last_status;
            }
            RefreshProfiles();
            BeginProfileModsRefresh();
            co_return;
        }
        if (needs_list_rebuild)
        {
            RebuildProfileModsList();
        }
        else
        {
            UpdateProfileModControls();
        }
        if (!last_status.empty())
        {
            ProfileModsStatusText().Text(last_status);
        }
        if (any_succeeded && !last_profile_id.empty() && m_profile_mods_profile_id == last_profile_id)
        {
            auto const health_gen = ++m_profile_health_generation;
            RefreshProfileHealthAsync(last_profile_id, health_gen, true);
        }
    }

    winrt::fire_and_forget MainWindow::SetAllProfileModsEnabledAsync(bool desired_enabled)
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
}
