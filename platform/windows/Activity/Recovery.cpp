#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshPackageRecovery_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshPackageRecovery();
    }

    void MainWindow::RefreshPackageRecovery()
    {
        if (m_package_recovery_loading)
        {
            return;
        }
        if (!m_core)
        {
            PackageRecoveryStatusText().Text(Text(L"CoreUnavailableStatus"));
            return;
        }
        m_package_recovery_loading = true;
        PackageRecoveryStatusText().Text(Text(L"PackageRecoveryLoadingStatus"));
        RefreshPackageRecoveryAsync();
    }

    winrt::fire_and_forget MainWindow::RefreshPackageRecoveryAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        std::vector<PendingPackageOperation> operations;
        hstring error_message;
        try
        {
            co_await winrt::resume_background();
            auto const values = m_core->Request(MakeCommand(L"list-package-recovery")).GetArray();
            operations.reserve(values.Size());
            for (std::uint32_t index = 0; index < values.Size(); ++index)
            {
                auto const value = values.GetAt(index);
                if (value.ValueType() != JsonValueType::Object)
                {
                    throw std::runtime_error("recovery record is not an object");
                }
                auto const record = value.GetObject();
                auto const operation_id = TryGetString(record, L"operation_id");
                auto const kind = TryGetString(record, L"kind");
                auto const can_restore = record.GetNamedValue(L"can_restore", nullptr);
                auto const files = TryGetArray(record, L"affected_files");
                auto const total_file_count = TryGetUnsigned(record, L"total_file_count");
                auto const total_file_bytes = TryGetUnsigned(record, L"total_file_bytes");
                if (!operation_id || operation_id->empty() || !kind || !can_restore
                    || can_restore.ValueType() != JsonValueType::Boolean || !files
                    || !total_file_count || !total_file_bytes)
                {
                    throw std::runtime_error("recovery record is incomplete");
                }
                PendingPackageOperation operation;
                operation.operation_id = Utf8(*operation_id);
                operation.kind = Utf8(*kind);
                if (auto const package_id = TryGetString(record, L"package_id"))
                {
                    operation.package_id = Utf8(*package_id);
                }
                if (auto const version = TryGetString(record, L"version"))
                {
                    operation.version = Utf8(*version);
                }
                if (auto const reason_code = TryGetString(record, L"reason_code"))
                {
                    operation.reason_code = Utf8(*reason_code);
                }
                operation.can_restore = can_restore.GetBoolean();
                operation.total_file_count = *total_file_count;
                operation.total_file_bytes = *total_file_bytes;
                operation.affected_files.reserve(files->Size());
                for (std::uint32_t file_index = 0; file_index < files->Size(); ++file_index)
                {
                    auto const file = files->GetAt(file_index);
                    if (file.ValueType() != JsonValueType::String)
                    {
                        throw std::runtime_error("recovery file entry is invalid");
                    }
                    operation.affected_files.push_back(Utf8(file.GetString()));
                }
                operations.push_back(std::move(operation));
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
        m_package_recovery_loading = false;
        PackageRecoveryEvents().Children().Clear();
        if (!error_message.empty())
        {
            PackageRecoveryStatusText().Text(Text(L"PackageRecoveryLoadFailedStatus") + L" " + error_message);
            co_return;
        }
        m_pending_package_operations = std::move(operations);
        UpdateGlobalRecoveryBanner();
        if (m_pending_package_operations.empty())
        {
            PackageRecoveryStatusText().Text(Text(L"PackageRecoveryEmptyStatus"));
            co_return;
        }
        PackageRecoveryStatusText().Text(Text(L"PackageRecoveryPendingCountStatus") + L" "
            + to_hstring(m_pending_package_operations.size()));

        auto const recovery_card_style = LookupStyle(L"WaypointRecoveryCardStyle");
        for (auto const& operation : m_pending_package_operations)
        {
            auto const title_text = operation.package_id && operation.version
                ? FromUtf8(*operation.package_id) + L" · " + FromUtf8(*operation.version)
                : FromUtf8(operation.operation_id);
            Border card;
            if (recovery_card_style)
            {
                card.Style(recovery_card_style);
            }
            else
            {
                card.Padding(Thickness{ 12, 12, 12, 12 });
                card.CornerRadius(CornerRadius{ 8, 8, 8, 8 });
                card.BorderThickness(Thickness{ 1, 1, 1, 1 });
                card.Margin(Thickness{ 0, 6, 0, 6 });
            }
            StackPanel body;
            body.Spacing(6);
            TextBlock title;
            title.Text(title_text);
            title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            title.TextWrapping(TextWrapping::Wrap);
            title.IsTextSelectionEnabled(true);
            body.Children().Append(title);

            auto const reason_code = FromUtf8(operation.reason_code);
            auto const reason = reason_code == L"ownership-record-missing" ? Text(L"PackageRecoveryReasonOwnershipRecordMissing")
                : reason_code == L"destination-exists" ? Text(L"PackageRecoveryReasonDestinationExists")
                : reason_code == L"ownership-verification-failed" ? Text(L"PackageRecoveryReasonOwnershipVerificationFailed")
                : reason_code == L"incomplete-staging" ? Text(L"PackageRecoveryReasonIncompleteStaging")
                : reason_code == L"verification-required" ? Text(L"PackageRecoveryReasonVerificationRequired")
                : reason_code.empty() ? hstring{} : Text(L"PackageRecoveryReasonUnavailable");
            TextBlock summary;
            auto summary_text = reason.empty() ? Text(L"PackageRecoveryVerifiedOperationStatus") : reason;
            if (operation.total_file_bytes > 0)
            {
                summary_text = summary_text + L" · " + FormatByteSize(operation.total_file_bytes);
            }
            summary.Text(summary_text);
            summary.TextWrapping(TextWrapping::Wrap);
            body.Children().Append(summary);

            auto const displayed_file_count = std::min<std::size_t>(operation.affected_files.size(), 20);
            for (std::size_t file_index = 0; file_index < displayed_file_count; ++file_index)
            {
                TextBlock file;
                file.Text(FromUtf8(operation.affected_files[file_index]));
                file.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
                file.TextWrapping(TextWrapping::Wrap);
                file.IsTextSelectionEnabled(true);
                body.Children().Append(file);
            }
            if (operation.total_file_count > displayed_file_count)
            {
                TextBlock more;
                more.Text(Text(L"PackageRecoveryFilePreviewCountStatus") + L" "
                    + to_hstring(displayed_file_count) + L" / " + to_hstring(operation.total_file_count));
                more.TextWrapping(TextWrapping::Wrap);
                body.Children().Append(more);
            }

            StackPanel actions;
            actions.Orientation(Orientation::Horizontal);
            actions.Spacing(8);
            if (operation.kind == "interrupted-uninstall" && operation.can_restore)
            {
                Button restore;
                restore.Content(winrt::box_value(Text(L"PackageRecoveryRestoreAction")));
                auto const id = operation.operation_id;
                restore.Click([weak = get_weak(), id](IInspectable const&, RoutedEventArgs const&) {
                    if (auto self = weak.get())
                    {
                        self->PackageRecoveryActionAsync(id, true);
                    }
                });
                actions.Children().Append(restore);
            }
            else if (operation.kind == "incomplete-staging")
            {
                Button discard;
                discard.Content(winrt::box_value(Text(L"PackageRecoveryDiscardAction")));
                auto const id = operation.operation_id;
                discard.Click([weak = get_weak(), id](IInspectable const&, RoutedEventArgs const&) {
                    if (auto self = weak.get())
                    {
                        self->PackageRecoveryActionAsync(id, false);
                    }
                });
                actions.Children().Append(discard);
            }
            if (actions.Children().Size() > 0)
            {
                body.Children().Append(actions);
            }
            card.Child(body);
            PackageRecoveryEvents().Children().Append(card);
        }
    }

    winrt::fire_and_forget MainWindow::PackageRecoveryActionAsync(std::string operation_id, bool restore)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto preview_command = MakeCommand(L"preview-package-recovery");
        preview_command.Insert(L"operation_id", JsonValue::CreateStringValue(FromUtf8(operation_id)));
        JsonObject preview;
        hstring error_message;
        try
        {
            co_await winrt::resume_background();
            preview = m_core->Request(preview_command).GetObject();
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
            PackageRecoveryStatusText().Text(Text(L"PackageRecoveryActionFailedStatus") + L" " + error_message);
            RefreshPackageRecovery();
            co_return;
        }

        auto const kind = preview.GetNamedString(L"kind", L"");
        auto const can_restore = preview.GetNamedBoolean(L"can_restore", false);
        if ((restore && (kind != L"interrupted-uninstall" || !can_restore))
            || (!restore && kind != L"incomplete-staging"))
        {
            PackageRecoveryStatusText().Text(Text(L"PackageRecoveryNoLongerAvailableStatus"));
            RefreshPackageRecovery();
            co_return;
        }

        std::wostringstream confirmation;
        confirmation << TryGetString(preview, L"package_id").value_or(FromUtf8(operation_id)).c_str();
        if (auto const version = TryGetString(preview, L"version").value_or(hstring{}); !version.empty())
        {
            confirmation << L" · " << version.c_str();
        }
        confirmation << L"\n\n";
        auto const reason_code = TryGetString(preview, L"reason_code").value_or(hstring{});
        auto const reason = reason_code == L"ownership-record-missing" ? Text(L"PackageRecoveryReasonOwnershipRecordMissing")
            : reason_code == L"destination-exists" ? Text(L"PackageRecoveryReasonDestinationExists")
            : reason_code == L"ownership-verification-failed" ? Text(L"PackageRecoveryReasonOwnershipVerificationFailed")
            : reason_code == L"incomplete-staging" ? Text(L"PackageRecoveryReasonIncompleteStaging")
            : reason_code == L"verification-required" ? Text(L"PackageRecoveryReasonVerificationRequired")
            : reason_code.empty() ? hstring{} : Text(L"PackageRecoveryReasonUnavailable");
        if (!reason.empty())
        {
            confirmation << reason.c_str() << L"\n\n";
        }
        auto const files_value = preview.GetNamedValue(L"affected_files", nullptr);
        if (files_value && files_value.ValueType() == JsonValueType::Array)
        {
            auto const files = files_value.GetArray();
            confirmation << Text(L"PackageRecoveryFilesPreviewHeading").c_str() << L"\n";
            auto const count = std::min<std::uint32_t>(files.Size(), 20);
            for (std::uint32_t index = 0; index < count; ++index)
            {
                if (files.GetAt(index).ValueType() == JsonValueType::String)
                {
                    confirmation << L"• " << files.GetStringAt(index).c_str() << L"\n";
                }
            }
            auto const total_file_count = TryGetUnsigned(preview, L"total_file_count").value_or(files.Size());
            auto const total_file_bytes = TryGetUnsigned(preview, L"total_file_bytes").value_or(0);
            if (total_file_count > count)
            {
                confirmation << Text(L"PackageRecoveryFilePreviewCountStatus").c_str() << L" "
                    << count << L" / " << total_file_count << L"\n";
            }
            if (total_file_bytes > 0)
            {
                confirmation << FormatByteSize(total_file_bytes).c_str() << L"\n";
            }
        }

        ContentDialog confirm;
        confirm.Title(winrt::box_value(Text(restore ? L"PackageRecoveryConfirmRestoreTitle" : L"PackageRecoveryConfirmDiscardTitle")));
        confirm.Content(box_value(confirmation.str()));
        confirm.PrimaryButtonText(Text(restore ? L"PackageRecoveryRestoreAction" : L"PackageRecoveryDiscardAction"));
        confirm.CloseButtonText(Text(L"CancelAction"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await ShowDialogSafelyAsync(confirm) != ContentDialogResult::Primary)
        {
            co_return;
        }

        auto command = MakeCommand(restore ? L"restore-package-recovery" : L"discard-package-recovery");
        command.Insert(L"operation_id", JsonValue::CreateStringValue(FromUtf8(operation_id)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        std::optional<hstring> failure;
        try
        {
            co_await winrt::resume_background();
            (void)m_core->Request(command);
        }
        catch (hresult_error const& error)
        {
            failure = error.message();
        }
        catch (std::exception const& error)
        {
            failure = to_hstring(error.what());
        }
        co_await ui_thread;
        if (!failure)
        {
            PackageRecoveryStatusText().Text(Text(restore ? L"PackageRecoveryRestoreCompleteStatus" : L"PackageRecoveryDiscardCompleteStatus"));
            RefreshActivity();
        }
        else
        {
            PackageRecoveryStatusText().Text(Text(L"PackageRecoveryActionFailedStatus") + L" " + *failure);
        }
        RefreshPackageRecovery();
    }
}
