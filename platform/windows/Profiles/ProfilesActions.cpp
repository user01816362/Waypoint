#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::ProfilesList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_profiles || !m_core)
        {
            return;
        }
        auto const index = ProfilesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profiles.size())
        {
            return;
        }
        auto const selected = m_profiles[static_cast<std::size_t>(index)];
        UpdateProfileFolderSyncControls();
        if (selected.active)
        {
            return;
        }
        SelectProfileAsync(selected.id, selected.name);
    }

    winrt::fire_and_forget MainWindow::SelectProfileAsync(std::string profile_id, std::string profile_name)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        try
        {
            auto command = MakeCommand(L"select-profile");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            (void)co_await CoreRequestAsync(command);
            auto const refresh_mods = m_current_page == L"mods" || m_current_page == L"configuration";
            RefreshProfiles(false, Text(L"ProfileSelectedStatus") + L" " + FromUtf8(profile_name), refresh_mods);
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

    winrt::Windows::Foundation::IAsyncOperation<JsonObject> MainWindow::ProfileFileRequest(JsonObject command)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            throw hresult_error(E_FAIL, Text(L"ErrorTheWaypointRustCoreIsNotAvailable"));
        }
        co_await winrt::resume_background();
        try
        {
            co_return m_core->Request(command).GetObject();
        }
        catch (std::exception const& error)
        {
            throw hresult_error(E_FAIL, to_hstring(error.what()));
        }
    }

    void MainWindow::ProfileAction_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        auto const button = sender.as<Button>();
        HandleProfileAction(unbox_value<hstring>(button.Tag()));
    }

    winrt::fire_and_forget MainWindow::HandleProfileAction(hstring action)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }
        auto const selected = SelectedProfile();

        try
        {
            if (action == L"create" || action == L"clone" || action == L"rename")
            {
                if (action != L"create" && !selected)
                {
                    SetStatus(Text(L"SelectProfileFirstStatus"));
                    co_return;
                }
                ContentDialog dialog;
                TextBox name_box;
                name_box.PlaceholderText(Text(L"ProfileNamePlaceholder"));
                if (action == L"rename")
                {
                    name_box.Text(FromUtf8(selected->name));
                    dialog.Title(box_value(Text(L"RenameProfileTitle")));
                    dialog.PrimaryButtonText(Text(L"RenameProfileButton"));
                }
                else if (action == L"clone")
                {
                    dialog.Title(box_value(Text(L"CloneProfileTitle")));
                    dialog.PrimaryButtonText(Text(L"CloneProfileButton"));
                }
                else
                {
                    dialog.Title(box_value(Text(L"CreateProfileTitle")));
                    dialog.PrimaryButtonText(Text(L"CreateProfileButton"));
                }
                dialog.CloseButtonText(Text(L"CancelButton"));
                dialog.DefaultButton(ContentDialogButton::Primary);
                dialog.Content(name_box);
                auto const result = co_await ShowDialogSafelyAsync(dialog);
                if (result != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto const name = name_box.Text();
                if (name.empty() || std::all_of(name.begin(), name.end(), [](wchar_t character) { return iswspace(character) != 0; }))
                {
                    SetStatus(Text(L"ProfileNameRequiredStatus"));
                    co_return;
                }
                if (action == L"create")
                {
                    (void)co_await CoreRequestAsync(StringCommand(L"create-profile", L"name", name));
                }
                else if (action == L"clone")
                {
                    auto command = StringCommand(L"clone-profile", L"name", name);
                    command.Insert(L"source_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                    (void)co_await CoreRequestAsync(command);
                }
                else
                {
                    auto command = StringCommand(L"rename-profile", L"name", name);
                    command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                    command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                    (void)co_await CoreRequestAsync(command);
                }
                RefreshProfiles(false, Text(L"ProfileSavedStatus"));
                co_return;
            }

            if (action == L"import-code")
            {
                TextBox code_box;
                code_box.Header(winrt::box_value(Text(L"ProfileShareCodeInputLabel")));
                code_box.PlaceholderText(Text(L"ProfileShareCodeInputPlaceholder"));
                code_box.AcceptsReturn(true);
                code_box.TextWrapping(TextWrapping::Wrap);
                code_box.MinHeight(96.0);
                code_box.MaxHeight(220.0);
                AutomationProperties::SetName(code_box, Text(L"ProfileShareCodeInputLabel"));

                ContentDialog code_dialog;
                code_dialog.Title(winrt::box_value(Text(L"ImportShareCodeTitle")));
                code_dialog.Content(code_box);
                code_dialog.PrimaryButtonText(Text(L"ImportShareCodePreviewAction"));
                code_dialog.CloseButtonText(Text(L"CancelButton"));
                code_dialog.DefaultButton(ContentDialogButton::Primary);
                if (co_await ShowDialogSafelyAsync(code_dialog) != ContentDialogResult::Primary)
                {
                    co_return;
                }

                std::wstring raw_code(code_box.Text().c_str());
                auto const first = std::find_if_not(raw_code.begin(), raw_code.end(),
                    [](wchar_t ch) { return std::iswspace(ch) != 0; });
                auto const last = std::find_if_not(raw_code.rbegin(), raw_code.rend(),
                    [](wchar_t ch) { return std::iswspace(ch) != 0; }).base();
                if (first >= last)
                {
                    SetStatus(Text(L"ProfileShareCodeRequiredStatus"));
                    co_return;
                }
                hstring const share_code(std::wstring(first, last));
                auto preview_cmd = StringCommand(L"preview-profile-code", L"code", share_code);

                while (true)
                {
                    auto const preview = co_await ProfileFileRequest(preview_cmd);
                    auto const profile_name = preview.GetNamedString(L"profile_name", preview.GetNamedString(L"name", L""));
                    auto const profile_id_str = preview.GetNamedString(L"profile_id", L"");
                    auto const mod_count = TryGetUnsigned(preview, L"mod_count").value_or(0);
                    auto const enabled_count = TryGetUnsigned(preview, L"enabled_count").value_or(0);
                    auto const existing_revision = preview.GetNamedValue(L"existing_revision", nullptr);
                    auto const has_conflict = preview.GetNamedBoolean(L"collision", false)
                        || (existing_revision && existing_revision.ValueType() != JsonValueType::Null);
                    auto const import_target = TryGetObject(preview, L"target");
                    auto const source_target = TryGetObject(preview, L"source_target");
                    if (!import_target || !source_target)
                    {
                        SetStatus(Text(L"OperationFailedPrefix"));
                        co_return;
                    }
                    auto format_target = [this](JsonObject const& value, hstring const& display_name)
                    {
                        auto const kind = value.GetNamedString(L"kind", L"unassigned");
                        if (kind == L"unassigned") return Text(L"ProfileTargetUnassigned");
                        return Text(kind == L"game" ? L"ProfileTargetGamePrefix" : L"ProfileTargetInstallationPrefix")
                            + L" " + display_name;
                    };
                    auto const destination_scope = format_target(
                        import_target,
                        TryGetString(preview, L"target_display_name").value_or(hstring{}));
                    auto const source_scope = format_target(
                        source_target,
                        TryGetString(preview, L"source_target_display_name").value_or(hstring{}));
                    auto const scope_changed = preview.GetNamedBoolean(L"scope_changed", false);

                    StackPanel preview_stack;
                    preview_stack.Spacing(8);
                    TextBlock summary;
                    summary.Text(Text(L"ImportProfilePreviewPrefix") + L" " + profile_name
                        + (profile_id_str.empty() ? hstring{} : (L" (" + profile_id_str + L")"))
                        + L"\n" + to_hstring(enabled_count) + L" / " + to_hstring(mod_count)
                        + L" " + Text(L"EnabledModsSuffix"));
                    summary.TextWrapping(TextWrapping::Wrap);
                    preview_stack.Children().Append(summary);

                    TextBlock scope_summary;
                    scope_summary.Text(scope_changed
                        ? Text(L"ProfileImportScopeRemappedPrefix") + L" " + source_scope + L" → " + destination_scope
                        : Text(L"ProfileImportDestinationPrefix") + L" " + destination_scope);
                    scope_summary.TextWrapping(TextWrapping::Wrap);
                    preview_stack.Children().Append(scope_summary);

                    if (has_conflict)
                    {
                        TextBlock conflict_note;
                        conflict_note.Text(Text(L"ProfileShareCodeConflictNotice"));
                        conflict_note.TextWrapping(TextWrapping::Wrap);
                        preview_stack.Children().Append(conflict_note);
                    }

                    ContentDialog preview_dialog;
                    preview_dialog.Title(winrt::box_value(has_conflict
                        ? Text(L"ProfileImportConflictTitle")
                        : Text(L"ImportShareCodeTitle")));
                    preview_dialog.Content(preview_stack);
                    preview_dialog.PrimaryButtonText(has_conflict
                        ? Text(L"KeepBothButton")
                        : Text(L"ImportProfileConfirmButton"));
                    if (has_conflict)
                    {
                        preview_dialog.SecondaryButtonText(Text(L"ReplaceProfileButton"));
                    }
                    preview_dialog.CloseButtonText(Text(L"CancelButton"));
                    preview_dialog.DefaultButton(ContentDialogButton::Primary);
                    auto const decision = co_await ShowDialogSafelyAsync(preview_dialog);
                    if (decision == ContentDialogResult::None)
                    {
                        co_return;
                    }

                    JsonObject resolution;
                    if (!has_conflict)
                    {
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"use-archive-id"));
                    }
                    else if (decision == ContentDialogResult::Primary)
                    {
                        auto const profiles = (co_await CoreRequestAsync(MakeCommand(L"list-profiles"))).GetArray();
                        std::vector<std::string> ids;
                        for (auto const& value : profiles)
                        {
                            if (value.ValueType() == JsonValueType::Object)
                            {
                                ids.push_back(Utf8(value.GetObject().GetNamedString(L"id", L"")));
                            }
                        }
                        auto candidate = static_cast<std::uint64_t>(GetTickCount64());
                        auto new_id = ProfileIdForImport(candidate);
                        while (std::find(ids.begin(), ids.end(), new_id) != ids.end())
                        {
                            new_id = ProfileIdForImport(++candidate);
                        }
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"keep-both"));
                        resolution.Insert(L"new_id", JsonValue::CreateStringValue(FromUtf8(new_id)));
                    }
                    else
                    {
                        ContentDialog confirm;
                        confirm.Title(winrt::box_value(Text(L"ReplaceProfileConfirmTitle")));
                        confirm.Content(winrt::box_value(Text(L"ReplaceProfileConfirmDescription") + L" " + profile_name));
                        confirm.PrimaryButtonText(Text(L"ReplaceProfileButton"));
                        confirm.CloseButtonText(Text(L"CancelButton"));
                        confirm.DefaultButton(ContentDialogButton::Close);
                        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
                        {
                            continue;
                        }
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"replace-existing"));
                        resolution.Insert(L"expected_revision", existing_revision);
                    }

                    auto commit_cmd = StringCommand(L"commit-profile-code", L"code", share_code);
                    commit_cmd.Insert(L"resolution", resolution);
                    commit_cmd.Insert(L"target", import_target);
                    (void)co_await ProfileFileRequest(commit_cmd);
                    RefreshProfiles(false, Text(L"ProfileShareCodeImportedStatus"));
                    co_return;
                }
            }

            if (action == L"import")
            {
                auto const selected_file = ShowOpenJsonFile(Text(L"ImportProfileDialogTitle"), Text(L"ProfileFormats"));
                if (!selected_file)
                {
                    co_return;
                }
                bool const bundle = _wcsicmp(std::filesystem::path(selected_file->c_str()).extension().c_str(), L".zip") == 0;
                auto const archive_json = bundle ? std::string{} : ReadTextFile(*selected_file);
                auto preview_command = bundle
                    ? StringCommand(L"preview-profile-bundle", L"archive_path", *selected_file)
                    : StringCommand(L"preview-profile-import", L"archive_json", FromUtf8(archive_json));

                while (true)
                {
                    auto const preview = co_await ProfileFileRequest(preview_command);
                    auto const profile_name = preview.GetNamedString(L"name", L"");
                    auto const mod_count = preview.GetNamedNumber(L"mod_count", 0);
                    auto const existing_revision = preview.GetNamedValue(L"existing_revision", nullptr);
                    auto const has_conflict = existing_revision && existing_revision.ValueType() != JsonValueType::Null;
                    auto const import_target = TryGetObject(preview, L"target");
                    auto const source_target = TryGetObject(preview, L"source_target");
                    if (!import_target || !source_target)
                    {
                        SetStatus(Text(L"OperationFailedPrefix"));
                        co_return;
                    }
                    auto target_label = [this](JsonObject const& value, hstring const& display_name)
                    {
                        auto const kind = value.GetNamedString(L"kind", L"unassigned");
                        if (kind == L"unassigned") return Text(L"ProfileTargetUnassigned");
                        return Text(kind == L"game" ? L"ProfileTargetGamePrefix" : L"ProfileTargetInstallationPrefix")
                            + L" " + display_name;
                    };
                    auto const destination_scope = target_label(
                        import_target,
                        TryGetString(preview, L"target_display_name").value_or(hstring{}));
                    auto const source_scope = target_label(
                        source_target,
                        TryGetString(preview, L"source_target_display_name").value_or(hstring{}));
                    auto const scope_changed = preview.GetNamedBoolean(L"scope_changed", false);
                    ContentDialog dialog;
                    dialog.Title(box_value(has_conflict ? Text(L"ProfileImportConflictTitle") : Text(L"ImportProfileTitle")));
                    StackPanel review_content;
                    review_content.Spacing(8);
                    TextBlock summary;
                    summary.Text(Text(L"ImportProfilePreviewPrefix") + L" " + profile_name + L" · " +
                        to_hstring(mod_count) + L" " + Text(L"ImportProfilePreviewSuffix"));
                    summary.TextWrapping(TextWrapping::Wrap);
                    TextBlock scope_summary;
                    scope_summary.Text(scope_changed
                        ? Text(L"ProfileImportScopeRemappedPrefix") + L" " + source_scope + L" → " + destination_scope
                        : Text(L"ProfileImportDestinationPrefix") + L" " + destination_scope);
                    scope_summary.TextWrapping(TextWrapping::Wrap);
                    TextBlock inspection_description;
                    inspection_description.Text(Text(L"ImportArchiveInspectionDescription"));
                    inspection_description.TextWrapping(TextWrapping::Wrap);
                    TextBlock archive_heading;
                    archive_heading.Text(Text(L"ImportArchiveContentsHeading"));
                    TextBox archive_preview;
                    archive_preview.IsReadOnly(true);
                    archive_preview.AcceptsReturn(true);
                    archive_preview.TextWrapping(TextWrapping::Wrap);
                    auto const bundle_packages = TryGetArray(preview, L"packages");
                    archive_preview.Text(bundle ? Text(L"BundleReview") + L"\n"
                        + FormatCount(Text(L"BundleBytes"), TryGetUnsigned(preview, L"total_bytes").value_or(0))
                        + L"\n" + (bundle_packages ? bundle_packages->Stringify() : hstring(L"[]"))
                        + L"\n" + preview.GetNamedString(L"archive_json", L"") : FromUtf8(archive_json));
                    AutomationProperties::SetName(archive_preview, Text(L"ImportArchiveContentsHeading"));
                    archive_preview.MaxHeight(320);
                    ScrollViewer::SetVerticalScrollBarVisibility(archive_preview, ScrollBarVisibility::Auto);
                    review_content.Children().Append(summary);
                    review_content.Children().Append(scope_summary);
                    review_content.Children().Append(inspection_description);
                    review_content.Children().Append(archive_heading);
                    review_content.Children().Append(archive_preview);
                    dialog.Content(review_content);
                    dialog.PrimaryButtonText(has_conflict ? Text(L"KeepBothButton") : Text(L"ImportProfileConfirmButton"));
                    if (has_conflict)
                    {
                        dialog.SecondaryButtonText(Text(L"ReplaceProfileButton"));
                    }
                    dialog.CloseButtonText(Text(L"CancelButton"));
                    dialog.DefaultButton(ContentDialogButton::Primary);
                    auto const decision = co_await ShowDialogSafelyAsync(dialog);
                    if (decision == ContentDialogResult::None)
                    {
                        co_return;
                    }

                    JsonObject resolution;
                    if (!has_conflict)
                    {
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"use-archive-id"));
                    }
                    else if (decision == ContentDialogResult::Primary)
                    {
                        auto const profiles = (co_await CoreRequestAsync(MakeCommand(L"list-profiles"))).GetArray();
                        std::vector<std::string> ids;
                        for (auto const& value : profiles)
                        {
                            if (value.ValueType() == JsonValueType::Object)
                            {
                                ids.push_back(Utf8(value.GetObject().GetNamedString(L"id", L"")));
                            }
                        }
                        auto candidate = static_cast<std::uint64_t>(GetTickCount64());
                        auto new_id = ProfileIdForImport(candidate);
                        while (std::find(ids.begin(), ids.end(), new_id) != ids.end())
                        {
                            new_id = ProfileIdForImport(++candidate);
                        }
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"keep-both"));
                        resolution.Insert(L"new_id", JsonValue::CreateStringValue(FromUtf8(new_id)));
                    }
                    else
                    {
                        ContentDialog confirm;
                        confirm.Title(box_value(Text(L"ReplaceProfileConfirmTitle")));
                        confirm.Content(box_value(Text(L"ReplaceProfileConfirmDescription") + L" " + profile_name));
                        confirm.PrimaryButtonText(Text(L"ReplaceProfileButton"));
                        confirm.CloseButtonText(Text(L"CancelButton"));
                        confirm.DefaultButton(ContentDialogButton::Close);
                        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
                        {
                            continue;
                        }
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"replace-existing"));
                        resolution.Insert(L"expected_revision", existing_revision);
                    }

                    auto command = bundle
                        ? StringCommand(L"import-profile-bundle", L"archive_path", *selected_file)
                        : StringCommand(L"commit-profile-import", L"archive_json", FromUtf8(archive_json));
                    if (bundle)
                    {
                        command.Insert(L"expected_sha256", preview.GetNamedValue(L"sha256"));
                        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                    }
                    command.Insert(L"target", import_target);
                    command.Insert(L"resolution", resolution);
                    try
                    {
                        (void)co_await ProfileFileRequest(command);
                        RefreshProfiles(false, Text(L"ProfileImportedStatus"));
                        co_return;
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

            if (action == L"change-scope" || action == L"unassign-scope")
            {
                if (!selected)
                {
                    SetStatus(Text(L"SelectProfileFirstStatus"));
                    co_return;
                }
                auto read_active_installation = [this](JsonObject const& response) -> std::optional<GameInstallationRow>
                {
                    std::vector<GameInstallationRow> rows;
                    if (!ParseGameInstallations(response, rows))
                    {
                        throw hresult_error(E_FAIL, Text(L"ErrorTheCurrentInstallationSelectionCouldNotBeVerified"));
                    }
                    auto const active = std::find_if(rows.begin(), rows.end(), [](auto const& row)
                    {
                        return row.selected;
                    });
                    if (active == rows.end())
                    {
                        return std::nullopt;
                    }
                    if (!active->present)
                    {
                        throw hresult_error(E_FAIL, Text(L"ErrorTheSelectedInstallationIsNoLongerPresent"));
                    }
                    return *active;
                };

                auto const unassign = action == L"unassign-scope";
                std::optional<GameInstallationRow> initial_target;
                if (!unassign)
                {
                    auto const response = (co_await CoreRequestAsync(MakeCommand(L"list-game-installations"))).GetObject();
                    initial_target = read_active_installation(response);
                }
                auto scope_for_installation = [](GameInstallationRow const& installation)
                {
                    if (installation.identity_status == "game-validated" && installation.game_id)
                    {
                        return std::pair<std::string, std::string>{"game", *installation.game_id};
                    }
                    return std::pair<std::string, std::string>{"installation", installation.id};
                };
                if (!unassign && !initial_target)
                {
                    SetStatus(Text(L"ProfileTargetSelectInstallationFirstStatus"));
                    co_return;
                }
                auto const initial_scope = initial_target
                    ? scope_for_installation(*initial_target)
                    : std::pair<std::string, std::string>{"unassigned", {}};
                auto const already_matches = unassign
                    ? selected->target_kind == "unassigned"
                    : selected->target_kind == initial_scope.first
                        && selected->target_id == std::optional<std::string>{initial_scope.second};
                if (already_matches)
                {
                    SetStatus(Text(L"ProfileTargetAlreadyMatchesStatus"));
                    co_return;
                }

                auto const destination_label = unassign
                    ? Text(L"ProfileTargetUnassigned")
                    : Text(initial_scope.first == "game"
                        ? L"ProfileTargetGamePrefix"
                        : L"ProfileTargetInstallationPrefix") + L" " + FromUtf8(initial_target->display_name);
                ContentDialog confirmation;
                confirmation.Title(winrt::box_value(Text(L"ProfileTargetChangeConfirmTitle")));
                confirmation.Content(winrt::box_value(Text(L"ProfileTargetChangeConfirmDescription") + L"\n\n"
                    + FromUtf8(selected->name) + L"\n"
                    + Text(L"ProfileTargetCurrentLabel") + L": " + ProfileTargetLabel(*selected) + L"\n"
                    + Text(L"ProfileTargetDestinationLabel") + L": " + destination_label));
                confirmation.PrimaryButtonText(Text(L"ProfileTargetChangeConfirmAction"));
                confirmation.CloseButtonText(Text(L"CancelButton"));
                confirmation.DefaultButton(ContentDialogButton::Close);
                if (co_await ShowDialogSafelyAsync(confirmation) != ContentDialogResult::Primary)
                {
                    co_return;
                }

                std::optional<GameInstallationRow> latest_target;
                if (!unassign)
                {
                    auto const response = (co_await CoreRequestAsync(MakeCommand(L"list-game-installations"))).GetObject();
                    latest_target = read_active_installation(response);
                }
                if (!unassign && (!latest_target || !initial_target
                    || initial_target->id != latest_target->id))
                {
                    SetStatus(Text(L"ProfileTargetSelectionChangedStatus"));
                    co_return;
                }

                JsonObject target;
                if (latest_target && !unassign)
                {
                    auto const latest_scope = scope_for_installation(*latest_target);
                    if (latest_scope != initial_scope)
                    {
                        SetStatus(Text(L"ProfileTargetSelectionChangedStatus"));
                        co_return;
                    }
                    target.Insert(L"kind", JsonValue::CreateStringValue(FromUtf8(latest_scope.first)));
                    target.Insert(latest_scope.first == "game" ? L"game_id" : L"installation_id",
                        JsonValue::CreateStringValue(FromUtf8(latest_scope.second)));
                }
                else
                {
                    target.Insert(L"kind", JsonValue::CreateStringValue(L"unassigned"));
                }
                auto command = MakeCommand(L"set-profile-target");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                command.Insert(L"target", target);
                command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                (void)co_await CoreRequestAsync(command);
                RefreshProfiles(false, Text(L"ProfileTargetChangedStatus"));
                co_return;
            }

            if (!selected)
            {
                SetStatus(Text(L"SelectProfileFirstStatus"));
                co_return;
            }

            if (action == L"export-code")
            {
                auto command = MakeCommand(L"export-profile-code");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                auto const result = co_await ProfileFileRequest(command);
                auto const share_code = result.GetNamedString(L"code", L"");
                if (share_code.empty())
                {
                    SetStatus(Text(L"OperationFailedPrefix"));
                    co_return;
                }
                winrt::Windows::ApplicationModel::DataTransfer::DataPackage package;
                package.SetText(share_code);
                winrt::Windows::ApplicationModel::DataTransfer::Clipboard::SetContent(package);
                winrt::Windows::ApplicationModel::DataTransfer::Clipboard::Flush();
                SetStatus(Text(L"ProfileShareCodeCopiedStatus"));
                co_return;
            }

            if (action == L"export-bundle")
            {
                auto const id = FromUtf8(selected->id);
                auto const data = co_await ProfileFileRequest(StringCommand(L"export-profile", L"profile_id", id));
                JsonObject parsed_archive{ nullptr };
                JsonObject profile_object{ nullptr };
                JsonObject mods{ nullptr };
                if (JsonObject::TryParse(data.GetNamedString(L"archive_json", L""), parsed_archive) && parsed_archive)
                {
                    profile_object = TryGetObject(parsed_archive, L"profile");
                    if (profile_object)
                    {
                        mods = TryGetObject(profile_object, L"mods");
                    }
                }
                if (!mods)
                {
                    SetStatus(Text(L"OperationFailedPrefix"));
                    co_return;
                }
                ListView choices;
                choices.SelectionMode(ListViewSelectionMode::Multiple);
                choices.MaxHeight(320);
                for (auto const& entry : mods)
                {
                    if (entry.Value().ValueType() != JsonValueType::Object) continue;
                    auto const source = TryGetObject(entry.Value().GetObject(), L"source");
                    if (source && source.GetNamedString(L"kind", L"") == L"local")
                    {
                        choices.Items().Append(box_value(entry.Key()));
                    }
                }
                ContentDialog review;
                review.Title(box_value(Text(L"BundleChoose")));
                review.Content(choices);
                review.PrimaryButtonText(Text(L"ExportProfileLabel"));
                review.CloseButtonText(Text(L"CancelButton"));
                if (co_await ShowDialogSafelyAsync(review) != ContentDialogResult::Primary) co_return;
                auto const destination = ShowSaveJsonFile(Text(L"ExportProfileDialogTitle"),
                    Text(L"BundleType"), Text(L"DefaultProfileBundleFileName"), true);
                if (!destination) co_return;
                JsonArray packages;
                for (auto const& item : choices.SelectedItems())
                {
                    packages.Append(JsonValue::CreateStringValue(unbox_value<hstring>(item)));
                }
                auto command = StringCommand(L"export-profile-bundle", L"profile_id", id);
                command.Insert(L"archive_path", JsonValue::CreateStringValue(*destination));
                command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                command.Insert(L"selected", packages);
                (void)co_await ProfileFileRequest(command);
                SetStatus(Text(L"ProfileExportedStatus"));
                co_return;
            }

            if (action == L"export")
            {
                auto command = MakeCommand(L"export-profile");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                auto const result = co_await ProfileFileRequest(command);
                auto const save_path = ShowSaveJsonFile(
                    Text(L"ExportProfileDialogTitle"), Text(L"JsonFileTypeLabel"), Text(L"DefaultProfileFileName"));
                if (save_path)
                {
                    auto const archive_json = Utf8(result.GetNamedString(L"archive_json", L""));
                    WriteTextFile(*save_path, archive_json);
                    SetStatus(Text(L"ProfileExportedStatus"));
                }
                co_return;
            }

            if (action == L"delete")
            {
                ContentDialog confirm;
                confirm.Title(box_value(Text(L"DeleteProfileTitle")));
                confirm.Content(box_value(Text(L"DeleteProfileConfirmation") + L" " + FromUtf8(selected->name)));
                confirm.PrimaryButtonText(Text(L"DeleteProfileButton"));
                confirm.CloseButtonText(Text(L"CancelButton"));
                confirm.DefaultButton(ContentDialogButton::Close);
                if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto command = MakeCommand(L"delete-profile");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                (void)co_await CoreRequestAsync(command);
                RefreshProfiles(false, Text(L"ProfileDeletedStatus"));
                co_return;
            }

            if (action == L"restore")
            {
                auto command = MakeCommand(L"list-profile-history");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                auto const history = (co_await CoreRequestAsync(command)).GetArray();
                std::vector<std::uint64_t> revisions;
                ComboBox revision_picker;
                for (auto const& entry_value : history)
                {
                    if (entry_value.ValueType() != JsonValueType::Object) continue;
                    auto const entry = entry_value.GetObject();
                    auto const revision = static_cast<std::uint64_t>(entry.GetNamedNumber(L"revision", 0));
                    if (!entry.GetNamedBoolean(L"deleted", false) && revision < selected->revision)
                    {
                        revisions.push_back(revision);
                        revision_picker.Items().Append(box_value(Text(L"RevisionLabel") + L" " + to_hstring(revision)));
                    }
                }
                if (revisions.empty())
                {
                    SetStatus(Text(L"NoProfileHistoryStatus"));
                    co_return;
                }
                revision_picker.SelectedIndex(0);
                ContentDialog choose_revision;
                choose_revision.Title(box_value(Text(L"RestoreProfileTitle")));
                choose_revision.Content(revision_picker);
                choose_revision.PrimaryButtonText(Text(L"ContinueButton"));
                choose_revision.CloseButtonText(Text(L"CancelButton"));
                if (co_await ShowDialogSafelyAsync(choose_revision) != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto const revision_index = revision_picker.SelectedIndex();
                if (revision_index < 0 || static_cast<std::size_t>(revision_index) >= revisions.size())
                {
                    co_return;
                }
                ContentDialog confirm;
                confirm.Title(box_value(Text(L"RestoreProfileConfirmTitle")));
                confirm.Content(box_value(Text(L"RestoreProfileConfirmDescription")));
                confirm.PrimaryButtonText(Text(L"RestoreProfileButton"));
                confirm.CloseButtonText(Text(L"CancelButton"));
                confirm.DefaultButton(ContentDialogButton::Close);
                if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto restore = MakeCommand(L"restore-profile");
                restore.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                restore.Insert(L"source_revision", JsonValue::CreateNumberValue(static_cast<double>(revisions[static_cast<std::size_t>(revision_index)])));
                restore.Insert(L"expected_current_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                restore.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                (void)co_await CoreRequestAsync(restore);
                RefreshProfiles(false, Text(L"ProfileRestoredStatus"));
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
