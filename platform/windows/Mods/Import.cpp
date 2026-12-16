#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    bool MainWindow::CanAcceptModDrop(DragEventArgs const& args)
    {
        using namespace winrt::Windows::ApplicationModel::DataTransfer;
        return m_dragged_mod_package_id.empty()
            && ModsInstalled()
            && ModsInstalled().Visibility() == Visibility::Visible
            && ImportLocalPackageButton()
            && ImportLocalPackageButton().IsEnabled()
            && args.DataView()
            && args.DataView().Contains(StandardDataFormats::StorageItems());
    }

    void MainWindow::Mods_DragEnter(IInspectable const&, DragEventArgs const& args)
    {
        using namespace winrt::Windows::ApplicationModel::DataTransfer;
        bool const can_accept = CanAcceptModDrop(args);
        if (can_accept)
        {
            args.AcceptedOperation(DataPackageOperation::Copy);
        }
        if (ModsDropOverlay())
        {
            ModsDropOverlay().Visibility(can_accept ? Visibility::Visible : Visibility::Collapsed);
        }
    }

    void MainWindow::Mods_DragOver(IInspectable const&, DragEventArgs const& args)
    {
        using namespace winrt::Windows::ApplicationModel::DataTransfer;
        bool const can_accept = CanAcceptModDrop(args);
        if (can_accept)
        {
            args.AcceptedOperation(DataPackageOperation::Copy);
        }
        if (ModsDropOverlay())
        {
            ModsDropOverlay().Visibility(can_accept ? Visibility::Visible : Visibility::Collapsed);
        }
    }

    void MainWindow::Mods_DragLeave(IInspectable const&, DragEventArgs const&)
    {
        if (ModsDropOverlay())
        {
            ModsDropOverlay().Visibility(Visibility::Collapsed);
        }
    }

    winrt::fire_and_forget MainWindow::Mods_Drop(IInspectable const&, DragEventArgs args)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (ModsDropOverlay())
        {
            ModsDropOverlay().Visibility(Visibility::Collapsed);
        }
        auto const profile = ActiveProfile();
        if (!profile || !CanAcceptModDrop(args)) co_return;
        auto const id = profile->id;
        auto const deferral = args.GetDeferral();
        try
        {
            auto const items = co_await args.DataView().GetStorageItemsAsync();
            auto const active = ActiveProfile();
            if (active && active->id == id && items.Size() == 1 && !items.GetAt(0).Path().empty()
                && items.GetAt(0).IsOfType(winrt::Windows::Storage::StorageItemTypes::File))
            {
                ReviewModFile(items.GetAt(0).Path());
            }
            else
            {
                auto const drop_message = Text(L"DropOneMod");
                ProfileModsStatusText().Text(drop_message);
                SetStatus(drop_message);
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
        deferral.Complete();
    }

    void MainWindow::ImportLocalPackage_Click(IInspectable const&, RoutedEventArgs const&)
    {
        ReviewModFile({});
    }

    winrt::fire_and_forget MainWindow::ReviewModFile(hstring dropped)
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
            ProfileModsStatusText().Text(Text(L"ProfileModsNoActiveProfileStatus"));
            co_return;
        }

        std::string pending_review_id;
        try
        {
            auto const selected_path = !dropped.empty() ? std::optional<hstring>{dropped} : ShowOpenZipFile(Text(L"ChooseLocalPackageTitle"), Text(L"ZipArchiveFileType"));
            if (!selected_path)
            {
                co_return;
            }

            struct PreviewEntry
            {
                std::string path;
                std::uint64_t bytes{};
                bool directory{};
            };
            struct Preview
            {
                std::string review_id;
                hstring suggested_id;
                hstring suggested_version;
                hstring details;
                std::string file_name;
                std::string archive_sha256;
                std::uint64_t archive_bytes{};
                std::uint64_t uncompressed_bytes{};
                std::uint32_t total_entries{};
                std::vector<PreviewEntry> entries;
            } preview;

            auto review_command = StringCommand(L"review-local-package", L"archive_path", *selected_path);
            SetProfileModOperationBusy(true);
            ProfileModsStatusText().Text(Text(L"LocalPackageReviewingStatus"));
            winrt::apartment_context ui_thread;
            hstring error_message;
            bool valid_preview{};
            co_await winrt::resume_background();
            try
            {
                auto const result = m_core->Request(review_command).GetObject();
                preview.review_id = Utf8(result.GetNamedString(L"review_id", L""));
                pending_review_id = preview.review_id;
                if (auto const fields = TryGetObject(result, L"suggestions"))
                {
                    preview.suggested_id = fields.GetNamedString(L"package_id", L"");
                    preview.suggested_version = fields.GetNamedString(L"version", L"");
                    preview.details = fields.GetNamedString(L"details", L"");
                }
                preview.file_name = Utf8(result.GetNamedString(L"file_name", L""));
                preview.archive_sha256 = Utf8(result.GetNamedString(L"archive_sha256", L""));
                auto const archive_bytes = result.GetNamedNumber(L"archive_bytes", -1.0);
                auto const uncompressed_bytes = result.GetNamedNumber(L"uncompressed_bytes", -1.0);
                auto const entries = TryGetArray(result, L"entries");
                if (!preview.review_id.empty() && !preview.file_name.empty() && IsSha256Hex(preview.archive_sha256)
                    && std::isfinite(archive_bytes) && archive_bytes >= 0.0
                    && std::floor(archive_bytes) == archive_bytes
                    && archive_bytes < static_cast<double>(std::numeric_limits<std::int64_t>::max())
                    && std::isfinite(uncompressed_bytes) && uncompressed_bytes >= 0.0
                    && std::floor(uncompressed_bytes) == uncompressed_bytes
                    && uncompressed_bytes < static_cast<double>(std::numeric_limits<std::int64_t>::max())
                    && entries && entries->Size() > 0)
                {
                    preview.archive_bytes = static_cast<std::uint64_t>(archive_bytes);
                    preview.uncompressed_bytes = static_cast<std::uint64_t>(uncompressed_bytes);
                    preview.total_entries = entries->Size();
                    preview.entries.reserve(std::min(entries->Size(), LocalPackagePreviewEntryLimit));
                    bool entries_valid = true;
                    for (std::uint32_t index = 0; index < entries->Size(); ++index)
                    {
                        auto const value = entries->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            entries_valid = false;
                            break;
                        }
                        auto const entry = value.GetObject();
                        auto const raw_size = entry.GetNamedNumber(L"uncompressed_bytes", -1.0);
                        if (!std::isfinite(raw_size) || raw_size < 0.0
                            || std::floor(raw_size) != raw_size
                            || raw_size >= static_cast<double>(std::numeric_limits<std::int64_t>::max()))
                        {
                            entries_valid = false;
                            break;
                        }
                        auto path = Utf8(entry.GetNamedString(L"relative_path", L""));
                        auto const is_directory = entry.GetNamedValue(L"is_directory", nullptr);
                        if (path.empty() || !is_directory || is_directory.ValueType() != JsonValueType::Boolean)
                        {
                            entries_valid = false;
                            break;
                        }
                        if (index < LocalPackagePreviewEntryLimit)
                        {
                            preview.entries.push_back(PreviewEntry{
                                std::move(path),
                                static_cast<std::uint64_t>(raw_size),
                                is_directory.GetBoolean()
                            });
                        }
                    }
                    valid_preview = entries_valid;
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
                CancelLocalPackageReviewAsync(std::move(pending_review_id));
                SetProfileModOperationBusy(false);
                ProfileModsStatusText().Text(Text(L"LocalPackageReviewFailedStatus") + L" " + error_message);
                co_return;
            }
            if (!valid_preview)
            {
                CancelLocalPackageReviewAsync(std::move(pending_review_id));
                SetProfileModOperationBusy(false);
                ProfileModsStatusText().Text(Text(L"LocalPackageReviewInvalidStatus"));
                co_return;
            }

            TextBox package_id_box;
            package_id_box.Header(winrt::box_value(Text(L"LocalPackageIdLabel")));
            package_id_box.PlaceholderText(Text(L"LocalPackageIdPlaceholder"));
            AutomationProperties::SetName(package_id_box, Text(L"LocalPackageIdLabel"));
            TextBox version_box;
            version_box.Header(winrt::box_value(Text(L"LocalPackageVersionLabel")));
            version_box.PlaceholderText(Text(L"LocalPackageVersionPlaceholder"));
            AutomationProperties::SetName(version_box, Text(L"LocalPackageVersionLabel"));
            TextBlock summary;
            package_id_box.Text(preview.suggested_id);
            version_box.Text(preview.suggested_version);
            summary.Text((preview.details.empty() ? hstring{} : preview.details + L"\n") + Text(L"LocalPackageFileLabel") + L": " + FromUtf8(preview.file_name) + L"\n"
                + Text(L"LocalPackageArchiveBytesLabel") + L": " + FormatByteSize(preview.archive_bytes) + L"\n"
                + Text(L"LocalPackageUncompressedBytesLabel") + L": " + FormatByteSize(preview.uncompressed_bytes) + L"\n"
                + Text(L"LocalPackageSha256Label") + L": " + FromUtf8(preview.archive_sha256));
            summary.TextWrapping(TextWrapping::Wrap);
            summary.IsTextSelectionEnabled(true);
            ListView entries_list;
            entries_list.SelectionMode(ListViewSelectionMode::None);
            entries_list.IsSwipeEnabled(false);
            entries_list.MaxHeight(220);
            AutomationProperties::SetName(entries_list, Text(L"LocalPackageEntriesLabel"));
            for (auto const& entry : preview.entries)
            {
                auto const entry_kind = entry.directory ? Text(L"LocalPackageDirectoryEntry") : Text(L"LocalPackageFileEntry");
                entries_list.Items().Append(box_value(entry_kind + L" · " + FromUtf8(entry.path)
                    + L" · " + FormatByteSize(entry.bytes)));
            }
            TextBlock boundary_notice;
            boundary_notice.Text(Text(L"LocalPackageImportBoundaryNotice"));
            boundary_notice.TextWrapping(TextWrapping::Wrap);
            StackPanel review_fields;
            review_fields.Spacing(10);
            review_fields.Children().Append(summary);
            review_fields.Children().Append(package_id_box);
            review_fields.Children().Append(version_box);
            review_fields.Children().Append(boundary_notice);
            auto entries_heading = TextBlock{};
            entries_heading.Text(Text(L"LocalPackageEntriesLabel") + L" (" + to_hstring(preview.total_entries) + L")");
            review_fields.Children().Append(entries_heading);
            if (preview.total_entries > LocalPackagePreviewEntryLimit)
            {
                TextBlock entries_note;
                entries_note.Text(Text(L"LocalPackageEntryPreviewTruncatedNotice") + L" " + to_hstring(preview.total_entries));
                entries_note.TextWrapping(TextWrapping::Wrap);
                review_fields.Children().Append(entries_note);
            }
            review_fields.Children().Append(entries_list);
            ScrollViewer review_scroll;
            review_scroll.Content(review_fields);
            review_scroll.MaxHeight(480);

            ContentDialog review_dialog;
            review_dialog.Title(winrt::box_value(Text(L"LocalPackageReviewTitle")));
            review_dialog.Content(review_scroll);
            review_dialog.PrimaryButtonText(Text(L"LocalPackageImportConfirmAction"));
            review_dialog.CloseButtonText(Text(L"CancelButton"));
            review_dialog.DefaultButton(ContentDialogButton::Close);
            if (co_await ShowDialogSafelyAsync(review_dialog) != ContentDialogResult::Primary)
            {
                CancelLocalPackageReviewAsync(std::move(pending_review_id));
                SetProfileModOperationBusy(false);
                ProfileModsStatusText().Text(Text(L"LocalPackageImportCancelledStatus"));
                co_return;
            }

            auto trim = [](hstring const& value)
            {
                std::wstring text_value(value.c_str());
                auto const first = std::find_if_not(text_value.begin(), text_value.end(), [](wchar_t ch) { return std::iswspace(ch) != 0; });
                auto const last = std::find_if_not(text_value.rbegin(), text_value.rend(), [](wchar_t ch) { return std::iswspace(ch) != 0; }).base();
                if (first >= last) return hstring{};
                return hstring(std::wstring(first, last));
            };
            auto const package_id = trim(package_id_box.Text());
            auto const version = trim(version_box.Text());
            if (package_id.empty() || version.empty())
            {
                CancelLocalPackageReviewAsync(std::move(pending_review_id));
                SetProfileModOperationBusy(false);
                ProfileModsStatusText().Text(Text(L"LocalPackageRequiredFieldsStatus"));
                co_return;
            }
            auto const current_profile = ActiveProfile();
            if (!current_profile || current_profile->id != profile->id || m_profile_mods_profile_id != profile->id)
            {
                CancelLocalPackageReviewAsync(std::move(pending_review_id));
                SetProfileModOperationBusy(false);
                m_profile_mod_refresh_notice = Text(L"LocalPackageProfileChangedStatus");
                BeginProfileModsRefresh();
                co_return;
            }

            auto import_command = MakeCommand(L"import-local-package");
            import_command.Insert(L"review_id", JsonValue::CreateStringValue(FromUtf8(preview.review_id)));
            import_command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(current_profile->id)));
            import_command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
            import_command.Insert(L"package_id", JsonValue::CreateStringValue(package_id));
            import_command.Insert(L"version", JsonValue::CreateStringValue(version));
            import_command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            ProfileModsStatusText().Text(Text(L"LocalPackageImportingStatus"));
            auto const expected_profile_id = current_profile->id;
            auto const expected_package_id = Utf8(package_id);
            auto const expected_version = Utf8(version);
            hstring import_error;
            bool imported{};
            bool reused_existing{};
            bool cleanup_pending{};
            co_await winrt::resume_background();
            try
            {
                auto const result = m_core->Request(import_command).GetObject();
                auto const raw_revision_value = result.GetNamedValue(L"revision", nullptr);
                auto const raw_enabled = result.GetNamedValue(L"enabled", nullptr);
                auto const raw_reused_existing = result.GetNamedValue(L"reused_existing", nullptr);
                auto const raw_cleanup_pending = result.GetNamedValue(L"cleanup_pending", nullptr);
                auto const source_sha256 = Utf8(result.GetNamedString(L"source_sha256", L""));
                bool const valid_sha256 = source_sha256.size() == 64
                    && std::all_of(source_sha256.begin(), source_sha256.end(), [](unsigned char ch)
                    {
                        return (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');
                    });
                bool const valid_revision = raw_revision_value && raw_revision_value.ValueType() == JsonValueType::Number
                    && std::isfinite(raw_revision_value.GetNumber())
                    && raw_revision_value.GetNumber() >= 0.0
                    && std::floor(raw_revision_value.GetNumber()) == raw_revision_value.GetNumber()
                    && raw_revision_value.GetNumber() < static_cast<double>(std::numeric_limits<std::int64_t>::max());
                bool const valid_flags = raw_enabled && raw_enabled.ValueType() == JsonValueType::Boolean
                    && raw_reused_existing && raw_reused_existing.ValueType() == JsonValueType::Boolean
                    && raw_cleanup_pending && raw_cleanup_pending.ValueType() == JsonValueType::Boolean;
                imported = Utf8(result.GetNamedString(L"profile_id", L"")) == expected_profile_id
                    && Utf8(result.GetNamedString(L"package_id", L"")) == expected_package_id
                    && Utf8(result.GetNamedString(L"version", L"")) == expected_version
                    && valid_revision
                    && valid_flags
                    && !raw_enabled.GetBoolean()
                    && valid_sha256;
                if (imported)
                {
                    reused_existing = raw_reused_existing.GetBoolean();
                    cleanup_pending = raw_cleanup_pending.GetBoolean();
                }
            }
            catch (hresult_error const& error)
            {
                import_error = error.message();
            }
            catch (std::exception const& error)
            {
                import_error = to_hstring(error.what());
            }
            co_await ui_thread;
            SetProfileModOperationBusy(false);
            if (!import_error.empty() || !imported)
            {
                CancelLocalPackageReviewAsync(std::move(pending_review_id));
                if (!import_error.empty())
                {
                    std::wstring normalized_error(import_error.c_str());
                    std::transform(normalized_error.begin(), normalized_error.end(), normalized_error.begin(),
                        [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
                    auto const stale = import_error == Text(L"ManagerError_review_changed")
                        || normalized_error.find(L"revision") != std::wstring::npos
                        || normalized_error.find(L"stale") != std::wstring::npos;
                    m_profile_mod_refresh_notice = (stale ? Text(L"LocalPackageStaleRevisionStatus") : Text(L"LocalPackageImportFailedStatus"))
                        + L" " + import_error;
                }
                else
                {
                    m_profile_mod_refresh_notice = Text(L"LocalPackageImportInvalidStatus");
                }
                RefreshProfiles();
                BeginProfileModsRefresh();
                co_return;
            }
            pending_review_id.clear();
            auto status = reused_existing ? Text(L"LocalPackageReusedStatus") : Text(L"LocalPackageImportedStatus");
            if (cleanup_pending) status = status + L" " + Text(L"LocalPackageCleanupPendingStatus");
            m_profile_mod_refresh_notice = status;
            RefreshProfiles();
            BeginProfileModsRefresh();
        }
        catch (hresult_error const& error)
        {
            CancelLocalPackageReviewAsync(std::move(pending_review_id));
            SetProfileModOperationBusy(false);
            ProfileModsStatusText().Text(Text(L"LocalPackageReviewFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CancelLocalPackageReviewAsync(std::move(pending_review_id));
            SetProfileModOperationBusy(false);
            ProfileModsStatusText().Text(Text(L"LocalPackageReviewFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    winrt::fire_and_forget MainWindow::CancelLocalPackageReviewAsync(std::string review_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || review_id.empty())
        {
            co_return;
        }
        auto command = MakeCommand(L"cancel-local-package-review");
        command.Insert(L"review_id", JsonValue::CreateStringValue(FromUtf8(review_id)));
        co_await winrt::resume_background();
        try
        {
            (void)m_core->Request(command);
        }
        catch (...)
        {
        }
    }
}
