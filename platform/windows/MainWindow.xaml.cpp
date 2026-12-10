#include "pch.h"
#include "MainWindow.xaml.h"
#include "NativeFileDialogs.h"
#include <cwctype>
#if __has_include("MainWindow.g.cpp")
#include "MainWindow.g.cpp"
#endif

using namespace winrt;
using namespace winrt::Windows::Data::Json;
using namespace winrt::Windows::Foundation;
using namespace winrt::Microsoft::UI::Xaml;
using namespace winrt::Microsoft::UI::Xaml::Controls;
using namespace winrt::Microsoft::Windows::ApplicationModel::Resources;

namespace
{
    JsonObject StringCommand(hstring const& type, wchar_t const* key, hstring const& value)
    {
        JsonObject command;
        command.Insert(L"type", JsonValue::CreateStringValue(type));
        command.Insert(key, JsonValue::CreateStringValue(value));
        return command;
    }

    std::string Utf8(hstring const& value)
    {
        if (value.empty())
        {
            return {};
        }
        auto const required = WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, value.c_str(), static_cast<int>(value.size()), nullptr, 0, nullptr, nullptr);
        if (required <= 0)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"The selected value cannot be encoded.");
        }
        std::string result(static_cast<std::size_t>(required), '\0');
        auto const written = WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, value.c_str(), static_cast<int>(value.size()), result.data(), required, nullptr, nullptr);
        if (written != required)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"The selected value cannot be encoded.");
        }
        return result;
    }

    hstring FromUtf8(std::string_view value)
    {
        if (value.empty())
        {
            return {};
        }
        auto const required = MultiByteToWideChar(
            CP_UTF8, MB_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), nullptr, 0);
        if (required <= 0)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"The selected file is not valid UTF-8.");
        }
        std::wstring result(static_cast<std::size_t>(required), L'\0');
        auto const written = MultiByteToWideChar(
            CP_UTF8, MB_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), result.data(), required);
        if (written != required)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"The selected file is not valid UTF-8.");
        }
        return hstring(result);
    }

    std::string ReadTextFile(hstring const& path)
    {
        constexpr std::uintmax_t maximum_size = 15 * 1024 * 1024;
        std::error_code error;
        auto const size = std::filesystem::file_size(std::filesystem::path(path.c_str()), error);
        if (error || size > maximum_size)
        {
            throw hresult_error(E_FAIL, L"The selected profile file could not be read or is too large.");
        }
        std::ifstream file(std::filesystem::path(path.c_str()), std::ios::binary);
        if (!file)
        {
            throw hresult_error(E_FAIL, L"The selected profile file could not be opened.");
        }
        std::string bytes(static_cast<std::size_t>(size), '\0');
        if (!bytes.empty() && !file.read(bytes.data(), static_cast<std::streamsize>(bytes.size())))
        {
            throw hresult_error(E_FAIL, L"The selected profile file could not be read.");
        }
        return bytes;
    }

    void WriteTextFile(hstring const& path, std::string_view contents)
    {
        constexpr std::size_t maximum_size = 15 * 1024 * 1024;
        if (contents.size() > maximum_size)
        {
            throw hresult_error(E_FAIL, L"The exported data exceeds the supported file size.");
        }
        std::ofstream file(std::filesystem::path(path.c_str()), std::ios::binary | std::ios::trunc);
        if (!file || (!contents.empty() && !file.write(contents.data(), static_cast<std::streamsize>(contents.size()))))
        {
            throw hresult_error(E_FAIL, L"The selected file could not be written.");
        }
        file.flush();
        if (!file)
        {
            throw hresult_error(E_FAIL, L"The selected file could not be saved completely.");
        }
    }

    std::string ProfileIdForImport(std::uint64_t value)
    {
        return "imported-" + std::to_string(value);
    }

    bool IsRightToLeftLanguage(std::wstring_view locale)
    {
        auto const separator = locale.find_first_of(L"-_");
        auto const language = locale.substr(0, separator);
        return language == L"ar" || language == L"he" || language == L"fa" || language == L"ur";
    }

    bool SystemLanguageIsRightToLeft()
    {
        auto const language_id = GetUserDefaultUILanguage();
        auto const primary = PRIMARYLANGID(language_id);
        return primary == LANG_ARABIC || primary == LANG_HEBREW || primary == LANG_PERSIAN || primary == LANG_URDU;
    }
}

namespace winrt::WaypointWindows::implementation
{
    MainWindow::MainWindow()
    {
        InitializeComponent();
        m_resources = ResourceLoader();
        Title(Text(L"AppDisplayName"));
        RootNavigation().SelectedItem(RootNavigation().MenuItems().GetAt(0));
        ShowPage(L"library");

        try
        {
            m_core = std::make_unique<CoreClient>();
            RefreshLibrary();
            RefreshProfiles();
            RefreshSettings();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    hstring MainWindow::Text(wchar_t const* key) const
    {
        return m_resources.GetString(key);
    }

    void MainWindow::SetStatus(hstring const& value)
    {
        StatusText().Text(value);
    }

    void MainWindow::EnableProfileActions(bool enabled)
    {
        CloneProfileButton().IsEnabled(enabled);
        RenameProfileButton().IsEnabled(enabled);
        DeleteProfileButton().IsEnabled(enabled);
        ExportProfileButton().IsEnabled(enabled);
        RestoreProfileButton().IsEnabled(enabled);
    }

    void MainWindow::ReportFailure(hresult_error const& error)
    {
        SetStatus(Text(L"OperationFailedPrefix") + L" " + error.message());
    }

    JsonObject MainWindow::MakeCommand(hstring const& type) const
    {
        JsonObject command;
        command.Insert(L"type", JsonValue::CreateStringValue(type));
        return command;
    }

    void MainWindow::ShowPage(hstring const& page)
    {
        LibraryPanel().Visibility(Visibility::Collapsed);
        ProfilesPanel().Visibility(Visibility::Collapsed);
        ModsPanel().Visibility(Visibility::Collapsed);
        ConfigurationPanel().Visibility(Visibility::Collapsed);
        ActivityPanel().Visibility(Visibility::Collapsed);
        SettingsPanel().Visibility(Visibility::Collapsed);

        if (page == L"library")
        {
            LibraryPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"LibraryHeading"));
            PageSummary().Text(Text(L"LibrarySummary"));
            RefreshLibrary();
        }
        else if (page == L"profiles")
        {
            ProfilesPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ProfilesHeading"));
            PageSummary().Text(Text(L"ProfilesSummary"));
            RefreshProfiles();
        }
        else if (page == L"mods")
        {
            ModsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ModsHeading"));
            PageSummary().Text(Text(L"ModsSummary"));
        }
        else if (page == L"configuration")
        {
            ConfigurationPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ConfigurationHeading"));
            PageSummary().Text(Text(L"ConfigurationSummary"));
        }
        else if (page == L"activity")
        {
            ActivityPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ActivityHeading"));
            PageSummary().Text(Text(L"ActivitySummary"));
        }
        else if (page == L"settings")
        {
            SettingsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"SettingsHeading"));
            PageSummary().Text(Text(L"SettingsSummary"));
            RefreshSettings();
        }
    }

    void MainWindow::NavigationView_SelectionChanged(
        NavigationView const&,
        NavigationViewSelectionChangedEventArgs const& args)
    {
        auto const item = args.SelectedItem().try_as<NavigationViewItem>();
        if (item)
        {
            ShowPage(unbox_value<hstring>(item.Tag()));
        }
    }

    void MainWindow::RefreshLibrary()
    {
        if (!m_core)
        {
            return;
        }
        try
        {
            auto const overview = m_core->Request(MakeCommand(L"get-overview")).GetObject();
            auto const verified_cells = overview.GetNamedNumber(L"runtime_verified_cells", 0);
            auto const app_version = overview.GetNamedString(L"app_version", L"");
            auto const modded_launch_available = overview.GetNamedBoolean(L"modded_launch_available", false);
            SupportSummary().Text(Text(L"NoVerifiedGameSupport"));
            if (verified_cells > 0)
            {
                CompatibilitySummary().Text(Text(L"VerifiedCompatibilityCellsPrefix") + L" " + to_hstring(verified_cells));
            }
            else
            {
                CompatibilitySummary().Text(Text(L"CompatibilityEvidencePending"));
            }
            auto version_text = Text(L"AppVersionPrefix") + L" " + app_version;
            auto const launch_text = modded_launch_available ? Text(L"ModdedLaunchAvailable") : Text(L"ModdedLaunchUnavailable");
            SetStatus(version_text + L" · " + launch_text);

            auto const onboarding = m_core->Request(MakeCommand(L"get-onboarding")).GetObject();
            auto const step = onboarding.GetNamedString(L"step", L"welcome");
            if (step == L"welcome")
            {
                OnboardingSummary().Text(Text(L"OnboardingWelcomeSummary"));
            }
            else if (step == L"game-selection")
            {
                OnboardingSummary().Text(Text(L"OnboardingGameSelectionSummary"));
            }
            else if (step == L"compatibility")
            {
                OnboardingSummary().Text(Text(L"OnboardingCompatibilitySummary"));
            }
            else if (step == L"profile-selection")
            {
                OnboardingSummary().Text(Text(L"OnboardingProfileSelectionSummary"));
            }
            else if (step == L"review")
            {
                OnboardingSummary().Text(Text(L"OnboardingReviewSummary"));
            }
            else
            {
                OnboardingSummary().Text(Text(L"OnboardingReadySummary"));
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    void MainWindow::RefreshProfiles()
    {
        if (!m_core)
        {
            EnableProfileActions(false);
            return;
        }
        try
        {
            m_updating_profiles = true;
            m_profiles.clear();
            ProfilesList().Items().Clear();
            EnableProfileActions(false);
            auto const profiles = m_core->Request(MakeCommand(L"list-profiles")).GetArray();
            for (auto const& value : profiles)
            {
                auto const profile = value.GetObject();
                ProfileRow row{
                    Utf8(profile.GetNamedString(L"id", L"")),
                    Utf8(profile.GetNamedString(L"name", L"")),
                    static_cast<std::uint64_t>(profile.GetNamedNumber(L"revision", 0)),
                    profile.GetNamedBoolean(L"is_active", false)
                };
                auto display = profile.GetNamedString(L"name", L"");
                auto const enabled_count = profile.GetNamedNumber(L"enabled_package_count", 0);
                display = display + L" · " + (row.active ? Text(L"ActiveProfileLabel") : Text(L"InactiveProfileLabel"));
                display = display + L" · " + to_hstring(enabled_count) + L" " + Text(L"EnabledModsSuffix");
                ProfilesList().Items().Append(box_value(display));
                m_profiles.emplace_back(std::move(row));
            }
            if (m_profiles.empty())
            {
                SetStatus(Text(L"NoProfilesStatus"));
            }
            else
            {
                auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [](auto const& profile) { return profile.active; });
                if (active != m_profiles.end())
                {
                    ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), active)));
                    EnableProfileActions(true);
                }
                SetStatus(Text(L"ProfileCountPrefix") + L" " + to_hstring(m_profiles.size()));
            }
            m_updating_profiles = false;
        }
        catch (hresult_error const& error)
        {
            m_updating_profiles = false;
            ReportFailure(error);
        }
    }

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
        auto const& selected = m_profiles[static_cast<std::size_t>(index)];
        if (selected.active)
        {
            return;
        }
        try
        {
            auto command = MakeCommand(L"select-profile");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected.id)));
            m_core->Request(command);
            EnableProfileActions(true);
            SetStatus(Text(L"ProfileSelectedStatus") + L" " + FromUtf8(selected.name));
            RefreshProfiles();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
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
        auto const selected_index = ProfilesList().SelectedIndex();
        std::optional<ProfileRow> selected;
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < m_profiles.size())
        {
            selected = m_profiles[static_cast<std::size_t>(selected_index)];
        }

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
                dialog.XamlRoot(MainRoot().XamlRoot());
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
                auto const result = co_await dialog.ShowAsync();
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
                    m_core->Request(StringCommand(L"create-profile", L"name", name));
                }
                else if (action == L"clone")
                {
                    auto command = StringCommand(L"clone-profile", L"name", name);
                    command.Insert(L"source_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                    m_core->Request(command);
                }
                else
                {
                    auto command = StringCommand(L"rename-profile", L"name", name);
                    command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                    command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                    m_core->Request(command);
                }
                SetStatus(Text(L"ProfileSavedStatus"));
                RefreshProfiles();
                co_return;
            }

            if (action == L"import")
            {
                auto const selected_file = ShowOpenJsonFile(Text(L"ImportProfileDialogTitle"), Text(L"JsonFileTypeLabel"));
                if (!selected_file)
                {
                    co_return;
                }
                auto const archive_json = ReadTextFile(*selected_file);
                auto preview_command = StringCommand(L"preview-profile-import", L"archive_json", FromUtf8(archive_json));
                auto const preview = m_core->Request(preview_command).GetObject();
                auto const profile_name = preview.GetNamedString(L"name", L"");
                auto const mod_count = preview.GetNamedNumber(L"mod_count", 0);
                auto const has_conflict = preview.GetNamedValue(L"existing_revision").ValueType() != JsonValueType::Null;

                ContentDialog dialog;
                dialog.XamlRoot(MainRoot().XamlRoot());
                dialog.Title(box_value(has_conflict ? Text(L"ProfileImportConflictTitle") : Text(L"ImportProfileTitle")));
                dialog.Content(box_value(Text(L"ImportProfilePreviewPrefix") + L" " + profile_name + L" · " +
                    to_hstring(mod_count) + L" " + Text(L"ImportProfilePreviewSuffix")));
                dialog.PrimaryButtonText(has_conflict ? Text(L"KeepBothButton") : Text(L"ImportProfileConfirmButton"));
                if (has_conflict)
                {
                    dialog.SecondaryButtonText(Text(L"ReplaceProfileButton"));
                }
                dialog.CloseButtonText(Text(L"CancelButton"));
                dialog.DefaultButton(ContentDialogButton::Primary);
                auto const decision = co_await dialog.ShowAsync();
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
                    auto const profiles = m_core->Request(MakeCommand(L"list-profiles")).GetArray();
                    std::vector<std::string> ids;
                    for (auto const& value : profiles)
                    {
                        ids.push_back(Utf8(value.GetObject().GetNamedString(L"id", L"")));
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
                    confirm.XamlRoot(MainRoot().XamlRoot());
                    confirm.Title(box_value(Text(L"ReplaceProfileConfirmTitle")));
                    confirm.Content(box_value(Text(L"ReplaceProfileConfirmDescription") + L" " + profile_name));
                    confirm.PrimaryButtonText(Text(L"ReplaceProfileButton"));
                    confirm.CloseButtonText(Text(L"CancelButton"));
                    confirm.DefaultButton(ContentDialogButton::Close);
                    if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
                    {
                        co_return;
                    }
                    resolution.Insert(L"type", JsonValue::CreateStringValue(L"replace-existing"));
                    resolution.Insert(L"expected_revision", preview.GetNamedValue(L"existing_revision"));
                }

                auto command = MakeCommand(L"commit-profile-import");
                command.Insert(L"archive_json", JsonValue::CreateStringValue(FromUtf8(archive_json)));
                command.Insert(L"resolution", resolution);
                m_core->Request(command);
                SetStatus(Text(L"ProfileImportedStatus"));
                RefreshProfiles();
                co_return;
            }

            if (!selected)
            {
                SetStatus(Text(L"SelectProfileFirstStatus"));
                co_return;
            }

            if (action == L"export")
            {
                auto command = MakeCommand(L"export-profile");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                auto const result = m_core->Request(command).GetObject();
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
                confirm.XamlRoot(MainRoot().XamlRoot());
                confirm.Title(box_value(Text(L"DeleteProfileTitle")));
                confirm.Content(box_value(Text(L"DeleteProfileConfirmation") + L" " + FromUtf8(selected->name)));
                confirm.PrimaryButtonText(Text(L"DeleteProfileButton"));
                confirm.CloseButtonText(Text(L"CancelButton"));
                confirm.DefaultButton(ContentDialogButton::Close);
                if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto command = MakeCommand(L"delete-profile");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                m_core->Request(command);
                SetStatus(Text(L"ProfileDeletedStatus"));
                RefreshProfiles();
                co_return;
            }

            if (action == L"restore")
            {
                auto command = MakeCommand(L"list-profile-history");
                command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                auto const history = m_core->Request(command).GetArray();
                std::vector<std::uint64_t> revisions;
                ComboBox revision_picker;
                for (auto const& entry_value : history)
                {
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
                choose_revision.XamlRoot(MainRoot().XamlRoot());
                choose_revision.Title(box_value(Text(L"RestoreProfileTitle")));
                choose_revision.Content(revision_picker);
                choose_revision.PrimaryButtonText(Text(L"ContinueButton"));
                choose_revision.CloseButtonText(Text(L"CancelButton"));
                if (co_await choose_revision.ShowAsync() != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto const revision_index = revision_picker.SelectedIndex();
                if (revision_index < 0 || static_cast<std::size_t>(revision_index) >= revisions.size())
                {
                    co_return;
                }
                ContentDialog confirm;
                confirm.XamlRoot(MainRoot().XamlRoot());
                confirm.Title(box_value(Text(L"RestoreProfileConfirmTitle")));
                confirm.Content(box_value(Text(L"RestoreProfileConfirmDescription")));
                confirm.PrimaryButtonText(Text(L"RestoreProfileButton"));
                confirm.CloseButtonText(Text(L"CancelButton"));
                confirm.DefaultButton(ContentDialogButton::Close);
                if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
                {
                    co_return;
                }
                auto restore = MakeCommand(L"restore-profile");
                restore.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
                restore.Insert(L"source_revision", JsonValue::CreateNumberValue(static_cast<double>(revisions[static_cast<std::size_t>(revision_index)])));
                restore.Insert(L"expected_current_revision", JsonValue::CreateNumberValue(static_cast<double>(selected->revision)));
                restore.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
                m_core->Request(restore);
                SetStatus(Text(L"ProfileRestoredStatus"));
                RefreshProfiles();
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

    winrt::fire_and_forget MainWindow::Onboarding_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }
        try
        {
            auto const button = sender.as<Button>();
            auto const action = unbox_value<hstring>(button.Tag());
            auto command = MakeCommand(action == L"begin" ? L"begin-or-resume-onboarding" : action == L"skip" ? L"skip-onboarding" : L"reset-onboarding");
            m_core->Request(command);
            RefreshLibrary();
            SetStatus(action == L"begin" ? Text(L"OnboardingStartedStatus") : action == L"skip" ? Text(L"OnboardingSkippedStatus") : Text(L"OnboardingResetStatus"));
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    winrt::fire_and_forget MainWindow::RefreshDiagnostics_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }
        try
        {
            DiagnosticsPreview().Text(m_core->Request(MakeCommand(L"preview-diagnostics")).Stringify());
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
        try
        {
            auto const preview = m_core->Request(MakeCommand(L"preview-diagnostics"));
            DiagnosticsPreview().Text(preview.Stringify());
            auto const path = ShowSaveJsonFile(
                Text(L"SaveDiagnosticsDialogTitle"), Text(L"JsonFileTypeLabel"), Text(L"DefaultDiagnosticsFileName"));
            if (path)
            {
                WriteTextFile(*path, Utf8(preview.Stringify()));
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

    void MainWindow::SetSettingsAppearance(JsonObject const& settings)
    {
        auto const appearance = settings.GetNamedString(L"appearance", L"system");
        auto const channel = settings.GetNamedString(L"update_channel", L"stable");
        auto const appearance_index = appearance == L"light" ? 1 : appearance == L"dark" ? 2 : 0;
        auto const channel_index = channel == L"nightly" ? 1 : 0;
        AppearanceCombo().SelectedIndex(appearance_index);
        UpdateChannelCombo().SelectedIndex(channel_index);
        CheckUpdatesOnStart().IsChecked(settings.GetNamedBoolean(L"check_for_updates_on_start", true));
        DownloadUpdatesAutomatically().IsChecked(settings.GetNamedBoolean(L"download_updates_automatically", false));
        HighContrastEnabled().IsChecked(settings.GetNamedBoolean(L"high_contrast", false));
        ReducedMotionEnabled().IsChecked(settings.GetNamedBoolean(L"reduced_motion", false));
        UiScaleSlider().Value(settings.GetNamedNumber(L"ui_scale_percent", 100));
        auto const locale = settings.GetNamedString(L"locale", L"system");
        auto const rtl = locale == L"system" ? SystemLanguageIsRightToLeft() : IsRightToLeftLanguage(locale.c_str());
        RootNavigation().FlowDirection(rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight);
        MainRoot().FlowDirection(rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight);
        auto const theme = appearance == L"light" ? ElementTheme::Light : appearance == L"dark" ? ElementTheme::Dark : ElementTheme::Default;
        RootNavigation().RequestedTheme(theme);
        MainRoot().RequestedTheme(theme);
    }

    void MainWindow::RefreshSettings()
    {
        if (!m_core)
        {
            return;
        }
        try
        {
            SetSettingsAppearance(m_core->Request(MakeCommand(L"get-settings")).GetObject());
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    winrt::fire_and_forget MainWindow::SaveSettings_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }
        try
        {
            auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
            auto const appearance_item = AppearanceCombo().SelectedItem().as<ComboBoxItem>();
            auto const channel_item = UpdateChannelCombo().SelectedItem().as<ComboBoxItem>();
            settings.SetNamedValue(L"appearance", JsonValue::CreateStringValue(unbox_value<hstring>(appearance_item.Tag())));
            settings.SetNamedValue(L"update_channel", JsonValue::CreateStringValue(unbox_value<hstring>(channel_item.Tag())));
            settings.SetNamedValue(L"check_for_updates_on_start", JsonValue::CreateBooleanValue(CheckUpdatesOnStart().IsChecked().Value()));
            settings.SetNamedValue(L"download_updates_automatically", JsonValue::CreateBooleanValue(DownloadUpdatesAutomatically().IsChecked().Value()));
            settings.SetNamedValue(L"high_contrast", JsonValue::CreateBooleanValue(HighContrastEnabled().IsChecked().Value()));
            settings.SetNamedValue(L"reduced_motion", JsonValue::CreateBooleanValue(ReducedMotionEnabled().IsChecked().Value()));
            settings.SetNamedValue(L"ui_scale_percent", JsonValue::CreateNumberValue(UiScaleSlider().Value()));
            auto command = MakeCommand(L"save-settings");
            command.Insert(L"settings", settings);
            m_core->Request(command);
            SetSettingsAppearance(settings);
            SetStatus(Text(L"SettingsSavedStatus"));
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }
}
