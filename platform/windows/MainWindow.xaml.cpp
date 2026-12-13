#include "pch.h"
#include <winrt/Microsoft.UI.Text.h>
#include <winrt/Microsoft.Windows.ApplicationModel.Resources.h>
#include "MainWindow.xaml.h"
#include "NativeFileDialogs.h"
#include <chrono>
#include <array>
#include <cmath>
#include <ctime>
#include <map>
#include <set>
#include <cwctype>
#include <iomanip>
#include <limits>
#include <sstream>
#include <winrt/Microsoft.UI.Windowing.h>
#include <winrt/Microsoft.UI.Xaml.Automation.h>
#include <winrt/Microsoft.UI.Xaml.Media.h>
#include <winrt/Windows.System.h>
#if __has_include("MainWindow.g.cpp")
#include "MainWindow.g.cpp"
#endif

using namespace winrt;
using namespace winrt::Windows::Data::Json;
using namespace winrt::Windows::Foundation;
using namespace winrt::Microsoft::UI::Xaml;
using namespace winrt::Microsoft::UI::Xaml::Automation;
using namespace winrt::Microsoft::UI::Xaml::Controls;
using namespace winrt::Microsoft::Windows::ApplicationModel::Resources;

namespace
{
    std::wstring SearchKey(hstring const& input)
    {
        std::wstring text(input);
        std::transform(text.begin(), text.end(), text.begin(), [](wchar_t value)
        {
            return static_cast<wchar_t>(std::towlower(value));
        });
        auto const begin = text.find_first_not_of(L" \t\r\n");
        if (begin == std::wstring::npos) return {};
        return text.substr(begin, text.find_last_not_of(L" \t\r\n") - begin + 1);
    }

    constexpr std::array<std::pair<wchar_t const*, wchar_t const*>, 6> NavigationShortcutActions{{
        { L"open-library", L"library" },
        { L"open-profiles", L"profiles" },
        { L"open-mods", L"mods" },
        { L"open-configuration", L"configuration" },
        { L"open-activity", L"activity" },
        { L"open-settings", L"settings" },
    }};

    std::optional<std::pair<std::wstring, std::wstring>> FindNavigationShortcutConflict(
        JsonObject const& shortcuts)
    {
        std::map<std::wstring, std::wstring> assigned;
        for (auto const& [action, page] : NavigationShortcutActions)
        {
            auto const action_value = shortcuts.GetNamedValue(action, nullptr);
            if (!action_value || action_value.ValueType() != JsonValueType::Object)
            {
                continue;
            }
            auto const entry = action_value.GetObject();
            auto const key = entry.GetNamedString(L"key", L"");
            if (key.empty())
            {
                continue;
            }
            std::wstring normalized_key(key);
            std::transform(normalized_key.begin(), normalized_key.end(), normalized_key.begin(),
                [](wchar_t value) { return static_cast<wchar_t>(std::towlower(value)); });
            std::vector<std::wstring> modifiers;
            auto const modifiers_value = entry.GetNamedValue(L"modifiers", nullptr);
            if (modifiers_value && modifiers_value.ValueType() == JsonValueType::Array)
            {
                auto const values = modifiers_value.GetArray();
                for (std::uint32_t index = 0; index < values.Size(); ++index)
                {
                    if (values.GetAt(index).ValueType() == JsonValueType::String)
                    {
                        modifiers.emplace_back(values.GetStringAt(index));
                    }
                }
            }
            std::sort(modifiers.begin(), modifiers.end());
            std::wstring signature = normalized_key;
            for (auto const& modifier : modifiers)
            {
                signature.push_back(L'+');
                signature.append(modifier);
            }
            auto const [previous, inserted] = assigned.emplace(std::move(signature), page);
            if (!inserted)
            {
                return std::pair{ previous->second, std::wstring(page) };
            }
        }
        return std::nullopt;
    }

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
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedValueCannotBeEncoded"));
        }
        std::string result(static_cast<std::size_t>(required), '\0');
        auto const written = WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, value.c_str(), static_cast<int>(value.size()), result.data(), required, nullptr, nullptr);
        if (written != required)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedValueCannotBeEncoded"));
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
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileIsNotValidUtf8"));
        }
        std::wstring result(static_cast<std::size_t>(required), L'\0');
        auto const written = MultiByteToWideChar(
            CP_UTF8, MB_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), result.data(), required);
        if (written != required)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileIsNotValidUtf8"));
        }
        return hstring(result);
    }

    std::optional<JsonArray> TryGetArray(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Array)
        {
            return std::nullopt;
        }
        return value.GetArray();
    }

    JsonObject TryGetObject(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Object)
        {
            return nullptr;
        }
        return value.GetObject();
    }

    std::optional<hstring> TryGetString(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::String)
        {
            return std::nullopt;
        }
        return value.GetString();
    }

    std::optional<std::uint64_t> TryGetUnsigned(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Number)
        {
            return std::nullopt;
        }
        auto const number = value.GetNumber();
        if (!std::isfinite(number) || number < 0.0
            || std::floor(number) != number
            || number >= static_cast<double>(std::numeric_limits<std::int64_t>::max()))
        {
            return std::nullopt;
        }
        return static_cast<std::uint64_t>(number);
    }

    bool TryGetNullableUnsigned(
        JsonObject const& object,
        wchar_t const* name,
        std::optional<std::uint64_t>& result)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value)
        {
            return false;
        }
        if (value.ValueType() == JsonValueType::Null)
        {
            result.reset();
            return true;
        }
        result = TryGetUnsigned(object, name);
        return result.has_value();
    }

    hstring FormatCount(hstring const& format, std::uint64_t count)
    {
        auto formatted = std::wstring(format);
        auto const placeholder = std::wstring(L"{count}");
        auto const value = std::wstring(to_hstring(count));
        std::size_t position{};
        while ((position = formatted.find(placeholder, position)) != std::wstring::npos)
        {
            formatted.replace(position, placeholder.size(), value);
            position += value.size();
        }
        return hstring(formatted);
    }

    std::optional<std::uint64_t> TryGetPositiveInteger(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Number)
        {
            return std::nullopt;
        }
        auto const number = value.GetNumber();
        if (!std::isfinite(number) || number <= 0.0 || std::floor(number) != number
            || number >= static_cast<double>(std::numeric_limits<std::int64_t>::max()))
        {
            return std::nullopt;
        }
        return static_cast<std::uint64_t>(number);
    }

    std::optional<std::uint64_t> TryGetNonnegativeInteger(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Number)
        {
            return std::nullopt;
        }
        auto const number = value.GetNumber();
        if (!std::isfinite(number) || number < 0.0 || std::floor(number) != number
            || number >= static_cast<double>(std::numeric_limits<std::int64_t>::max()))
        {
            return std::nullopt;
        }
        return static_cast<std::uint64_t>(number);
    }

    struct CatalogPackageDownloadResult
    {
        std::uint64_t revision{};
        std::uint64_t package_count{};
        std::uint64_t downloaded_count{};
        std::uint64_t reused_count{};
        bool cleanup_pending{};
    };

    struct ReviewedProfileModArtifact
    {
        std::string filename;
        std::uint64_t size_bytes{};
        std::string sha256;
    };

    struct ReviewedProfileModPlanPackage
    {
        std::string catalog_id;
        std::string package_id;
        std::string version;
        std::string action;
        std::optional<std::string> previous_version;
        std::vector<std::string> dependencies;
        bool enabled{};
        ReviewedProfileModArtifact artifact;
    };

    struct ReviewedProfileModUpdate
    {
        std::string catalog_id;
        std::string package_id;
        std::string current_version;
        std::string candidate_version;
        std::string status;
        std::string plan_sha256;
        std::string reason_code;
        std::vector<ReviewedProfileModPlanPackage> plan_packages;
    };

    std::optional<CatalogPackageDownloadResult> TryParseCatalogPackageDownloadResult(
        JsonObject const& result,
        std::string const& expected_profile_id,
        std::string const& expected_package_id,
        std::string const& expected_version,
        std::uint64_t expected_revision)
    {
        auto const profile_id = TryGetString(result, L"profile_id");
        auto const package_id = TryGetString(result, L"root_package_id");
        auto const version = TryGetString(result, L"root_version");
        auto const revision = TryGetNonnegativeInteger(result, L"revision");
        auto const package_count = TryGetPositiveInteger(result, L"package_count");
        auto const downloaded_count = TryGetNonnegativeInteger(result, L"downloaded_count");
        auto const reused_count = TryGetNonnegativeInteger(result, L"reused_count");
        auto const cleanup_pending = result.GetNamedValue(L"cleanup_pending", nullptr);
        auto const game_files_modified = result.GetNamedValue(L"game_files_modified", nullptr);
        auto const modded_launch_available = result.GetNamedValue(L"modded_launch_available", nullptr);
        if (!profile_id || Utf8(*profile_id) != expected_profile_id
            || !package_id || Utf8(*package_id) != expected_package_id
            || !version || Utf8(*version) != expected_version
            || !revision || *revision <= expected_revision
            || !package_count || !downloaded_count || !reused_count
            || *downloaded_count > *package_count
            || *reused_count != *package_count - *downloaded_count
            || !cleanup_pending || cleanup_pending.ValueType() != JsonValueType::Boolean
            || !game_files_modified || game_files_modified.ValueType() != JsonValueType::Boolean
            || game_files_modified.GetBoolean()
            || !modded_launch_available || modded_launch_available.ValueType() != JsonValueType::Boolean
            || modded_launch_available.GetBoolean())
        {
            return std::nullopt;
        }
        return CatalogPackageDownloadResult{
            *revision,
            *package_count,
            *downloaded_count,
            *reused_count,
            cleanup_pending.GetBoolean()
        };
    }

    bool IsSha256Hex(std::string_view value)
    {
        return value.size() == 64
            && std::all_of(value.begin(), value.end(), [](unsigned char ch)
            {
                return (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');
            });
    }

    bool IsTrustedGithubReleaseUrl(std::wstring_view value)
    {
        constexpr std::wstring_view scheme = L"https://";
        if (!value.starts_with(scheme))
        {
            return false;
        }
        auto const authority_and_path = value.substr(scheme.size());
        auto const path_separator = authority_and_path.find(L'/');
        if (path_separator == std::wstring_view::npos
            || authority_and_path.substr(0, path_separator) != L"github.com"
            || path_separator + 1 >= authority_and_path.size())
        {
            return false;
        }
        return std::all_of(value.begin(), value.end(), [](wchar_t character)
        {
            return character >= 0x21 && character <= 0x7e
                && character != L'\\' && character != L'#';
        });
    }

    constexpr std::uint32_t LocalPackagePreviewEntryLimit = 200;
    constexpr std::size_t MaxProfileConfigBytes = 1024U * 1024U;

    std::wstring FormatUtcTimestamp(std::uint64_t seconds)
    {
        if (seconds > 253402300799ULL)
        {
            return {};
        }
        auto const time = static_cast<std::time_t>(seconds);
        std::tm utc{};
        if (gmtime_s(&utc, &time) != 0)
        {
            return {};
        }
        std::wostringstream formatted;
        formatted << std::put_time(&utc, L"%Y-%m-%d %H:%M UTC");
        return formatted.str();
    }

    std::string ReadTextFile(hstring const& path)
    {
        constexpr std::uintmax_t maximum_size = 8 * 1024 * 1024;
        std::error_code error;
        auto const size = std::filesystem::file_size(std::filesystem::path(path.c_str()), error);
        if (error || size > maximum_size)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeReadOrIs"));
        }
        std::ifstream file(std::filesystem::path(path.c_str()), std::ios::binary);
        if (!file)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeOpened"));
        }
        std::string bytes(static_cast<std::size_t>(size), '\0');
        if (!bytes.empty() && !file.read(bytes.data(), static_cast<std::streamsize>(bytes.size())))
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeRead"));
        }
        return bytes;
    }

    void WriteTextFile(hstring const& path, std::string_view contents)
    {
        constexpr std::size_t maximum_size = 15 * 1024 * 1024;
        if (contents.size() > maximum_size)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheExportedDataExceedsTheSupportedFileSize"));
        }
        std::ofstream file(std::filesystem::path(path.c_str()), std::ios::binary | std::ios::trunc);
        if (!file || (!contents.empty() && !file.write(contents.data(), static_cast<std::streamsize>(contents.size()))))
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
        }
        file.flush();
        if (!file)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeSavedCompletely"));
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
        CheckForUpdatesToggle().Toggled([weak = get_weak()](auto const&, auto const&) {
            if (auto self = weak.get())
            {
                auto const enabled = self->CheckForUpdatesToggle().IsOn();
                self->DownloadUpdatesAutomaticallyToggle().IsEnabled(enabled);
                if (!enabled) self->DownloadUpdatesAutomaticallyToggle().IsOn(false);
            }
        });
        auto const shortcut_combos = std::array{
            LibraryShortcutCombo(), ProfilesShortcutCombo(), ModsShortcutCombo(),
            ConfigurationShortcutCombo(), ActivityShortcutCombo(), SettingsShortcutCombo()
        };
        for (auto const& combo : shortcut_combos)
        {
            ComboBoxItem off;
            off.Content(winrt::box_value(Text(L"ShortcutOff")));
            combo.Items().Append(off);
            for (std::uint32_t digit = 1; digit <= 9; ++digit)
            {
                ComboBoxItem number;
                number.Content(winrt::box_value(to_hstring(digit)));
                combo.Items().Append(number);
            }
            combo.SelectedIndex(0);
        }
        AppWindow().Closing({ this, &MainWindow::AppWindow_Closing });
        Title(Text(L"AppDisplayName"));
        RootNavigation().SelectedItem(RootNavigation().MenuItems().GetAt(0));
        m_current_navigation_item = RootNavigation().SelectedItem().try_as<NavigationViewItem>();
        ShowPage(L"library");

        try
        {
            m_core = std::make_unique<CoreClient>();
            RefreshLibrary();
            RefreshOnboarding();
            RefreshProfiles();
            RefreshSettings();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    void MainWindow::AppWindow_Closing(
        Microsoft::UI::Windowing::AppWindow const&,
        Microsoft::UI::Windowing::AppWindowClosingEventArgs const& args)
    {
        if (m_allow_app_close)
        {
            return;
        }
        if (m_configuration_operation_running)
        {
            args.Cancel(true);
            SetStatus(Text(L"ConfigurationWaitBeforeCloseStatus"));
            return;
        }
        if (!m_configuration_dirty)
        {
            return;
        }
        args.Cancel(true);
        if (!m_configuration_transition_running)
        {
            ResolveUnsavedConfigurationNavigationAsync(L"__close__");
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
        ExportBundleButton().IsEnabled(enabled);
        RestoreProfileButton().IsEnabled(enabled);
        ChangeProfileTargetButton().IsEnabled(false);
        MoveProfileToUnassignedButton().IsEnabled(false);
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
        m_current_page = page;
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
            RefreshOnboarding();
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
            BeginProfileModsRefresh();
            RefreshCatalogs();
        }
        else if (page == L"configuration")
        {
            ConfigurationPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ConfigurationHeading"));
            PageSummary().Text(Text(L"ConfigurationSummary"));
            auto const profile = ActiveProfile();
            ConfigurationProfileContextText().Text(profile
                ? Text(L"ConfigurationActiveProfilePrefix") + L" " + FromUtf8(profile->name)
                : Text(L"ConfigurationNoActiveProfileStatus"));
            BeginProfileModsRefresh();
        }
        else if (page == L"activity")
        {
            ActivityPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"ActivityHeading"));
            PageSummary().Text(Text(L"ActivitySummary"));
            RefreshActivity();
            RefreshPackageRecovery();
        }
        else if (page == L"settings")
        {
            SettingsPanel().Visibility(Visibility::Visible);
            PageTitle().Text(Text(L"SettingsHeading"));
            PageSummary().Text(Text(L"SettingsSummary"));
            RefreshSettings();
        }
    }

    void MainWindow::NavigateToPage(hstring const& page)
    {
        NavigationViewItem target{ nullptr };
        auto const find_item = [&page, &target](auto const& items)
        {
            for (auto const& value : items)
            {
                auto const item = value.try_as<NavigationViewItem>();
                if (item && unbox_value<hstring>(item.Tag()) == page)
                {
                    target = item;
                    return;
                }
            }
        };
        find_item(RootNavigation().MenuItems());
        if (!target)
        {
            find_item(RootNavigation().FooterMenuItems());
        }
        if (!target)
        {
            return;
        }
        m_navigation_selection_guard = true;
        RootNavigation().SelectedItem(target);
        m_navigation_selection_guard = false;
        m_current_navigation_item = target;
        ShowPage(page);
    }

    void MainWindow::RequestNavigationToPage(hstring const& page)
    {
        NavigationViewItem target{ nullptr };
        auto const find_item = [&page, &target](auto const& items)
        {
            for (auto const& value : items)
            {
                auto const item = value.try_as<NavigationViewItem>();
                if (item && unbox_value<hstring>(item.Tag()) == page)
                {
                    target = item;
                    return;
                }
            }
        };
        find_item(RootNavigation().MenuItems());
        if (!target)
        {
            find_item(RootNavigation().FooterMenuItems());
        }
        if (target)
        {
            RootNavigation().SelectedItem(target);
        }
    }

    winrt::fire_and_forget MainWindow::NavigationView_SelectionChanged(
        NavigationView const&,
        NavigationViewSelectionChangedEventArgs const& args)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_navigation_selection_guard)
        {
            co_return;
        }
        auto const item = args.SelectedItem().try_as<NavigationViewItem>();
        if (!item)
        {
            co_return;
        }
        auto const page = unbox_value<hstring>(item.Tag());
        if (m_current_page == L"configuration" && page != m_current_page
            && (m_configuration_operation_running || m_configuration_transition_running))
        {
            m_navigation_selection_guard = true;
            RootNavigation().SelectedItem(m_current_navigation_item);
            m_navigation_selection_guard = false;
            co_return;
        }
        if (m_current_page == L"configuration" && page != m_current_page && m_configuration_dirty)
        {
            m_navigation_selection_guard = true;
            RootNavigation().SelectedItem(m_current_navigation_item);
            m_navigation_selection_guard = false;
            ResolveUnsavedConfigurationNavigationAsync(page);
            co_return;
        }
        m_current_navigation_item = item;
        ShowPage(page);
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
            if (verified_cells > 0)
            {
                SupportSummary().Text(Text(L"VerifiedCompatibilityCellsPrefix") + L" " + to_hstring(verified_cells));
            }
            else
            {
                SupportSummary().Text(Text(L"NoVerifiedGameSupport"));
            }
            auto version_text = Text(L"AppVersionPrefix") + L" " + app_version;
            auto const launch_text = modded_launch_available ? Text(L"ModdedLaunchAvailable") : Text(L"ModdedLaunchUnavailable");
            CompatibilitySummary().Text(launch_text);
            SetStatus(version_text);
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
        RefreshGameInstallations();
    }

    bool MainWindow::ParseGameInstallation(JsonObject const& value, GameInstallationRow& row) const
    {
        auto const id = TryGetString(value, L"id");
        auto const raw_game_id = value.GetNamedValue(L"game_id", nullptr);
        auto const display_name = TryGetString(value, L"display_name");
        auto const path = TryGetString(value, L"path");
        auto const source = TryGetString(value, L"source");
        auto const identity_status = TryGetString(value, L"identity_status");
        auto const compatibility_status = TryGetString(value, L"compatibility_status");
        auto const raw_product_id = value.GetNamedValue(L"provider_product_id", nullptr);
        auto const raw_build_id = value.GetNamedValue(L"provider_build_id", nullptr);
        auto const evidence = TryGetArray(value, L"identity_evidence");
        auto const raw_selected = value.GetNamedValue(L"is_selected", nullptr);
        auto const raw_present = value.GetNamedValue(L"present", nullptr);
        auto const raw_standard_launch = value.GetNamedValue(L"standard_launch_available", nullptr);
        auto const raw_launch_reason = value.GetNamedValue(L"standard_launch_unavailable_reason", nullptr);
        auto const raw_modded_launch = value.GetNamedValue(L"modded_launch_available", nullptr);
        if (!id || id->empty() || !raw_game_id
            || !display_name || display_name->empty()
            || !path || path->empty() || !std::filesystem::path(std::wstring(path->c_str())).is_absolute()
            || !source
            || !identity_status
            || (Utf8(*identity_status) != "provider-reported" && Utf8(*identity_status) != "game-validated"
                && Utf8(*identity_status) != "unidentified")
            || !compatibility_status || Utf8(*compatibility_status) != "unsupported" || !evidence || evidence->Size() == 0
            || !raw_selected || raw_selected.ValueType() != JsonValueType::Boolean
            || !raw_present || raw_present.ValueType() != JsonValueType::Boolean
            || !raw_standard_launch || raw_standard_launch.ValueType() != JsonValueType::Boolean
            || !raw_launch_reason
            || !raw_modded_launch || raw_modded_launch.ValueType() != JsonValueType::Boolean
            || raw_modded_launch.GetBoolean())
        {
            return false;
        }

        std::vector<std::string> identity_evidence;
        std::set<std::string> unique_evidence;
        for (std::uint32_t index = 0; index < evidence->Size(); ++index)
        {
            if (evidence->GetAt(index).ValueType() != JsonValueType::String)
            {
                return false;
            }
            auto const item = Utf8(evidence->GetAt(index).GetString());
            if (item.empty() || !unique_evidence.emplace(item).second)
            {
                return false;
            }
            if (item != "provider-product-id" && item != "provider-display-name"
                && item != "user-selected-folder" && item != "game-adapter-match")
            {
                return false;
            }
            identity_evidence.push_back(item);
        }

        std::string launch_unavailable_reason;
        if (raw_launch_reason.ValueType() == JsonValueType::String)
        {
            launch_unavailable_reason = Utf8(raw_launch_reason.GetString());
        }
        else if (raw_launch_reason.ValueType() != JsonValueType::Null)
        {
            return false;
        }

        std::optional<std::string> game_id;
        if (raw_game_id.ValueType() == JsonValueType::String)
        {
            auto const candidate_game_id = Utf8(raw_game_id.GetString());
            auto const valid_game_id = !candidate_game_id.empty() && candidate_game_id.size() <= 80
                && ((candidate_game_id.front() >= 'a' && candidate_game_id.front() <= 'z')
                    || (candidate_game_id.front() >= '0' && candidate_game_id.front() <= '9'))
                && std::all_of(candidate_game_id.begin(), candidate_game_id.end(), [](unsigned char character) {
                    return (character >= 'a' && character <= 'z') || (character >= '0' && character <= '9')
                        || character == '-' || character == '_' || character == '.';
                });
            if (!valid_game_id)
            {
                return false;
            }
            game_id = candidate_game_id;
        }
        else if (raw_game_id.ValueType() != JsonValueType::Null)
        {
            return false;
        }

        std::optional<std::string> provider_product_id;
        if (raw_product_id && raw_product_id.ValueType() == JsonValueType::String)
        {
            auto const product_id = Utf8(raw_product_id.GetString());
            if (product_id.empty() || product_id.size() > 256
                || !std::all_of(product_id.begin(), product_id.end(), [](unsigned char character) {
                    return std::isalnum(character) || character == '-' || character == '_' || character == '.';
                }))
            {
                return false;
            }
            provider_product_id = product_id;
        }
        else if (!raw_product_id || raw_product_id.ValueType() != JsonValueType::Null)
        {
            return false;
        }
        auto const source_text = Utf8(*source);
        auto const identity_status_text = Utf8(*identity_status);
        auto const valid_source_id = !source_text.empty() && source_text.size() <= 64
            && ((source_text.front() >= 'a' && source_text.front() <= 'z')
                || (source_text.front() >= '0' && source_text.front() <= '9'))
            && std::all_of(source_text.begin(), source_text.end(), [](unsigned char character) {
                return (character >= 'a' && character <= 'z') || (character >= '0' && character <= '9')
                    || character == '-' || character == '_' || character == '.';
            });
        auto const present = raw_present.GetBoolean();
        auto const standard_launch_available = raw_standard_launch.GetBoolean();
        bool const numeric_product_id = provider_product_id.has_value()
            && std::all_of(provider_product_id->begin(), provider_product_id->end(), [](unsigned char character) {
                return std::isdigit(character);
            });
        std::set<std::string> const provider_evidence{ "provider-product-id", "provider-display-name" };
        std::set<std::string> const manual_evidence{ "user-selected-folder" };
        auto const valid_source_product_id = source_text == "manual"
            ? (identity_status_text == "unidentified" && !game_id && !provider_product_id
                    && unique_evidence == manual_evidence)
                || (identity_status_text == "game-validated" && game_id && !provider_product_id
                    && unique_evidence == std::set<std::string>{ "user-selected-folder", "game-adapter-match" })
            : (identity_status_text == "provider-reported" && !game_id && provider_product_id
                    && (source_text != "steam" || numeric_product_id) && unique_evidence == provider_evidence)
                || (identity_status_text == "game-validated" && game_id && provider_product_id
                    && (source_text != "steam" || numeric_product_id)
                    && unique_evidence == std::set<std::string>{ "provider-product-id", "provider-display-name", "game-adapter-match" });
        auto const valid_launch_reason = launch_unavailable_reason.empty()
            || launch_unavailable_reason == "installation-missing"
            || launch_unavailable_reason == "launcher-route-unavailable"
            || launch_unavailable_reason == "multiple-steam-installations";
        if (!valid_source_id || !valid_source_product_id || !valid_launch_reason
            || standard_launch_available != launch_unavailable_reason.empty()
            || (!present && launch_unavailable_reason != "installation-missing")
            || (present && source_text != "steam" && launch_unavailable_reason != "launcher-route-unavailable")
            || (present && source_text == "steam" && !standard_launch_available
                && launch_unavailable_reason != "multiple-steam-installations")
            || (standard_launch_available && (!present || source_text != "steam"))
            || (raw_selected.GetBoolean() && !present))
        {
            return false;
        }

        std::optional<std::string> provider_build_id;
        if (raw_build_id && raw_build_id.ValueType() == JsonValueType::String)
        {
            auto const raw_build_text = raw_build_id.GetString();
            auto const build_id = Utf8(raw_build_text);
            if (build_id.empty() || build_id.size() > 256
                || std::any_of(raw_build_text.begin(), raw_build_text.end(), [](wchar_t character) {
                    return std::iswcntrl(character) != 0;
                }))
            {
                return false;
            }
            provider_build_id = build_id;
        }
        else if (!raw_build_id || raw_build_id.ValueType() != JsonValueType::Null)
        {
            return false;
        }
        if (provider_build_id && source_text == "manual")
        {
            return false;
        }
        if (standard_launch_available && !provider_product_id)
        {
            return false;
        }

        row = GameInstallationRow{
            Utf8(*id),
            std::move(game_id),
            Utf8(*display_name),
            Utf8(*path),
            source_text,
            provider_product_id,
            std::move(provider_build_id),
            identity_status_text,
            Utf8(*compatibility_status),
            raw_selected.GetBoolean(),
            present,
            standard_launch_available,
            std::move(launch_unavailable_reason),
            std::move(identity_evidence)
        };
        return true;
    }

    bool MainWindow::ParseGameInstallations(
        JsonObject const& response,
        std::vector<GameInstallationRow>& rows) const
    {
        auto const values = TryGetArray(response, L"installations");
        if (!values)
        {
            return false;
        }
        std::set<std::string> ids;
        std::size_t selected_count{};
        std::vector<GameInstallationRow> parsed;
        parsed.reserve(values->Size());
        for (std::uint32_t index = 0; index < values->Size(); ++index)
        {
            auto const value = values->GetAt(index);
            if (value.ValueType() != JsonValueType::Object)
            {
                return false;
            }
            GameInstallationRow row;
            if (!ParseGameInstallation(value.GetObject(), row) || !ids.emplace(row.id).second)
            {
                return false;
            }
            selected_count += row.selected ? 1U : 0U;
            parsed.emplace_back(std::move(row));
        }
        if (selected_count > 1)
        {
            return false;
        }
        rows = std::move(parsed);
        return true;
    }

    std::optional<MainWindow::GameInstallationRow> MainWindow::SelectedGameInstallation()
    {
        auto const selected_index = GameInstallationsList().SelectedIndex();
        if (selected_index < 0 || static_cast<std::size_t>(selected_index) >= m_game_installations.size())
        {
            return std::nullopt;
        }
        return m_game_installations[static_cast<std::size_t>(selected_index)];
    }

    void MainWindow::ModsPage_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!ModsPage() || !ModsInstalled() || !ModsBrowse() || !ModsSources()) return;
        auto const page = ModsPage().SelectedIndex();
        ModsInstalled().Visibility(page == 0 ? Visibility::Visible : Visibility::Collapsed);
        ModsBrowse().Visibility(page == 1 ? Visibility::Visible : Visibility::Collapsed);
        ModsSources().Visibility(page == 2 ? Visibility::Visible : Visibility::Collapsed);
    }

    void MainWindow::GameSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (!m_updating_game_installations) ApplyGameFilter();
    }

    void MainWindow::ApplyGameFilter()
    {
        if (!GameSearchBox() || !GameInstallationsList() || !GameSearchEmpty()) return;
        GameSearchBox().Visibility(m_game_installations.empty() ? Visibility::Collapsed : Visibility::Visible);
        auto const query = SearchKey(GameSearchBox().Text());
        auto const items = GameInstallationsList().Items();
        auto const count = std::min<std::size_t>(items.Size(), m_game_installations.size());
        bool any{};
        for (std::size_t index = 0; index < count; ++index)
        {
            auto const& row = m_game_installations[index];
            auto const matches = query.empty() || SearchKey(FromUtf8(row.display_name)).find(query) != std::wstring::npos
                || SearchKey(FromUtf8(row.path)).find(query) != std::wstring::npos;
            auto item = items.GetAt(static_cast<std::uint32_t>(index)).as<ListViewItem>();
            item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
            if (!matches && item.IsSelected()) item.IsSelected(false);
            any = any || matches;
        }
        GameSearchEmpty().Visibility(count && !any ? Visibility::Visible : Visibility::Collapsed);
    }

    void MainWindow::UpdateGameInstallationControls()
    {
        auto const idle = !m_game_installation_operation_running;
        DiscoverGamesButton().IsEnabled(idle);
        ChooseGameFolderButton().IsEnabled(idle);
        RefreshGameInstallationsButton().IsEnabled(idle);
        GameInstallationsList().IsEnabled(idle);
    }

    void MainWindow::SetGameInstallationBusy(bool busy)
    {
        m_game_installation_operation_running = busy;
        GameInstallationsProgressRing().IsActive(busy);
        GameInstallationsProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateGameInstallationControls();
    }

    void MainWindow::RefreshGameInstallations()
    {
        if (!m_core || m_game_installation_operation_running)
        {
            return;
        }
        RefreshGameInstallationsAsync();
    }

    winrt::fire_and_forget MainWindow::RefreshGameInstallationsAsync(hstring completion_status)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running)
        {
            co_return;
        }
        auto const prior_selection = SelectedGameInstallation();
        auto const prior_id = prior_selection ? prior_selection->id : std::string{};
        SetGameInstallationBusy(true);
        winrt::apartment_context ui_thread;
        std::vector<GameInstallationRow> rows;
        hstring error_message;
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(MakeCommand(L"list-game-installations")).GetObject();
            valid_response = ParseGameInstallations(response, rows);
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
            m_game_installations.clear();
            GameSearchBox().Visibility(Visibility::Collapsed);
            GameSearchEmpty().Visibility(Visibility::Collapsed);
            GameInstallationsList().Items().Clear();
            GameInstallationsEmptyText().Visibility(Visibility::Visible);
            UpdateGameInstallationControls();
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationListFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }

        m_updating_game_installations = true;
        m_game_installations = std::move(rows);
        GameInstallationsList().Items().Clear();
        std::int32_t preferred_index{ -1 };
        std::int32_t active_index{ -1 };
        for (std::size_t index = 0; index < m_game_installations.size(); ++index)
        {
            auto const& row = m_game_installations[index];
            StackPanel item;
            item.Spacing(3);
            TextBlock title;
            title.Text(FromUtf8(row.display_name));
            title.TextWrapping(TextWrapping::Wrap);
            item.Children().Append(title);

            TextBlock path;
            path.Text(FromUtf8(row.path));
            path.TextWrapping(TextWrapping::Wrap);
            path.IsTextSelectionEnabled(true);
            item.Children().Append(path);

            auto const source = row.source == "steam" ? Text(L"GameInstallationSourceSteam")
                : row.source == "heroic-epic" ? Text(L"GameInstallationSourceHeroicEpic")
                : row.source == "heroic-gog" ? Text(L"GameInstallationSourceHeroicGog")
                : row.source == "epic-launcher" ? Text(L"GameInstallationSourceEpicLauncher")
                : row.source == "manual" ? Text(L"GameInstallationSourceManual")
                : Text(L"GameInstallationSourceProvider");
            auto const presence = row.present ? Text(L"GameInstallationPresent") : Text(L"GameInstallationMissing");
            auto const active = row.selected ? Text(L"GameInstallationActive") : Text(L"GameInstallationInactive");
            auto const build = row.provider_build_id
                ? Text(L"GameInstallationBuildPrefix") + L": " + FromUtf8(*row.provider_build_id)
                : Text(L"GameInstallationBuildUnknown");
            auto const app_id = row.provider_product_id
                ? Text(L"GameInstallationProductIdPrefix") + L": " + FromUtf8(*row.provider_product_id)
                : hstring{};
            auto const identity = row.identity_status == "provider-reported"
                ? Text(L"GameInstallationIdentityProviderReported")
                : row.identity_status == "game-validated" ? Text(L"GameInstallationIdentityGameValidated")
                : Text(L"GameInstallationIdentityUnidentified");
            TextBlock facts;
            facts.Text(source + L" · " + presence + L" · " + active + L" · " + identity + L" · " + build
                + (app_id.empty() ? hstring{} : hstring(L" · ") + app_id));
            facts.TextWrapping(TextWrapping::Wrap);
            item.Children().Append(facts);

            hstring evidence_text;
            auto append_evidence = [&evidence_text](hstring const& evidence)
            {
                if (!evidence_text.empty()) evidence_text = evidence_text + L" · ";
                evidence_text = evidence_text + evidence;
            };
            for (auto const& evidence : row.identity_evidence)
            {
                if (evidence == "provider-product-id") append_evidence(Text(L"GameEvidenceProviderProductId"));
                else if (evidence == "provider-display-name") append_evidence(Text(L"GameEvidenceProviderDisplayName"));
                else if (evidence == "user-selected-folder") append_evidence(Text(L"GameEvidenceUserSelectedFolder"));
                else if (evidence == "game-adapter-match") append_evidence(Text(L"GameEvidenceGameAdapterMatch"));
                else append_evidence(FromUtf8(evidence));
            }
            TextBlock identity_evidence;
            identity_evidence.Text(Text(L"GameInstallationIdentityEvidence") + L": " + evidence_text);
            identity_evidence.TextWrapping(TextWrapping::Wrap);
            item.Children().Append(identity_evidence);

            auto const compatibility = row.compatibility_status == "unsupported"
                ? Text(L"GameInstallationModdedLaunchUnavailable")
                : Text(L"GameInstallationCompatibilityNotVerified");
            auto const standard_launch = !row.present
                ? Text(L"GameInstallationStandardLaunchUnavailable")
                : row.standard_launch_available && !row.selected
                    ? Text(L"GameInstallationStandardLaunchNeedsActive")
                    : row.standard_launch_available
                        ? Text(L"GameInstallationStandardLaunchAvailable")
                        : row.standard_launch_unavailable_reason == "multiple-steam-installations"
                            ? Text(L"GameInstallationStandardLaunchAmbiguous")
                            : row.standard_launch_unavailable_reason == "launcher-route-unavailable"
                                ? Text(L"GameInstallationStandardLaunchRouteUnavailable")
                                : Text(L"GameInstallationStandardLaunchUnavailable");
            TextBlock launch_state;
            launch_state.Text(standard_launch + L" · " + compatibility);
            launch_state.TextWrapping(TextWrapping::Wrap);
            item.Children().Append(launch_state);
            StackPanel actions;
            actions.Orientation(Orientation::Horizontal);
            actions.Spacing(8);
            auto add_action = [&](wchar_t const* key, auto handler)
            {
                Button button;
                button.Content(winrt::box_value(Text(key)));
                button.Click([weak = get_weak(), index, handler](IInspectable const& sender, RoutedEventArgs const& args)
                {
                    if (auto self = weak.get())
                    {
                        self->GameInstallationsList().SelectedIndex(static_cast<std::int32_t>(index));
                        (self.get()->*handler)(sender, args);
                    }
                });
                actions.Children().Append(button);
            };
            if (row.present && !row.selected)
                add_action(L"SelectGameInstallationButton.Content", &MainWindow::SelectGameInstallation_Click);
            if (row.present && row.selected && row.standard_launch_available)
                add_action(L"LaunchStandardGameButton.Content", &MainWindow::LaunchStandardGame_Click);
            add_action(L"RemoveGameInstallationButton.Content", &MainWindow::RemoveGameInstallation_Click);
            item.Children().Append(actions);
            ListViewItem container;
            container.Content(item);
            container.HorizontalContentAlignment(HorizontalAlignment::Stretch);
            GameInstallationsList().Items().Append(container);

            if (row.id == prior_id)
            {
                preferred_index = static_cast<std::int32_t>(index);
            }
            if (row.selected)
            {
                active_index = static_cast<std::int32_t>(index);
            }
        }
        GameInstallationsEmptyText().Visibility(m_game_installations.empty()
            ? Visibility::Visible : Visibility::Collapsed);
        GameInstallationsList().SelectedIndex(preferred_index >= 0 ? preferred_index : active_index);
        m_updating_game_installations = false;
        ApplyGameFilter();
        UpdateGameInstallationControls();
        GameInstallationsStatusText().Text(!completion_status.empty()
            ? completion_status
            : Text(L"GameInstallationsCountPrefix") + L" " + to_hstring(m_game_installations.size()));
        RefreshProfiles();
    }

    void MainWindow::GameInstallationsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_game_installations)
        {
            UpdateGameInstallationControls();
        }
    }

    void MainWindow::RefreshGameInstallations_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshGameInstallations();
    }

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
        RefreshGameInstallationsAsync(Text(L"GameInstallationSelectedStatus"));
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

    void MainWindow::RefreshCatalogs()
    {
        if (!m_core)
        {
            CatalogOperationStatusText().Text(Text(L"CoreUnavailableStatus"));
            return;
        }

        auto selected_source_id = std::string{};
        if (auto const selected = CatalogSearchSourceCombo().SelectedItem().try_as<ComboBoxItem>())
        {
            selected_source_id = Utf8(unbox_value<hstring>(selected.Tag()));
        }
        auto selected_catalog_id = std::string{};
        auto const selected_catalog_index = CatalogSourcesList().SelectedIndex();
        if (selected_catalog_index >= 0 && static_cast<std::size_t>(selected_catalog_index) < m_catalogs.size())
        {
            selected_catalog_id = m_catalogs[static_cast<std::size_t>(selected_catalog_index)].id;
        }

        try
        {
            m_updating_catalogs = true;
            m_catalogs.clear();
            CatalogSourcesList().Items().Clear();
            CatalogSearchSourceCombo().Items().Clear();
            ComboBoxItem all_catalogs;
            all_catalogs.Content(winrt::box_value(Text(L"AllCatalogsOption.Content")));
            all_catalogs.Tag(box_value(L""));
            CatalogSearchSourceCombo().Items().Append(all_catalogs);

            auto const response = m_core->Request(MakeCommand(L"list-catalogs")).GetObject();
            auto const catalog_values = TryGetArray(response, L"catalogs");
            if (!catalog_values)
            {
                m_updating_catalogs = false;
                UpdateCatalogControls();
                CatalogOperationStatusText().Text(Text(L"CatalogListInvalidStatus"));
                return;
            }
            for (std::uint32_t index = 0; index < catalog_values->Size(); ++index)
            {
                auto const value = catalog_values->GetAt(index);
                if (value.ValueType() != JsonValueType::Object)
                {
                    continue;
                }
                auto const source = value.GetObject();
                CatalogRow row;
                row.id = Utf8(source.GetNamedString(L"id", L""));
                row.name = Utf8(source.GetNamedString(L"name", L""));
                row.index_url = Utf8(source.GetNamedString(L"index_url", L""));
                row.origin = Utf8(source.GetNamedString(L"origin", L""));
                row.freshness = Utf8(source.GetNamedString(L"freshness", L""));
                row.last_refresh_status = Utf8(source.GetNamedString(L"last_refresh_status", L""));
                auto const last_refresh_attempt = source.GetNamedValue(L"last_refresh_attempt_at_unix_seconds", nullptr);
                auto const last_refresh_error = source.GetNamedValue(L"last_refresh_error_code", nullptr);
                if (!last_refresh_attempt || !last_refresh_error)
                {
                    continue;
                }
                if (last_refresh_attempt.ValueType() == JsonValueType::Number)
                {
                    row.last_refresh_attempt_at_unix_seconds = TryGetUnsigned(source, L"last_refresh_attempt_at_unix_seconds");
                    if (!row.last_refresh_attempt_at_unix_seconds)
                    {
                        continue;
                    }
                }
                else if (last_refresh_attempt.ValueType() != JsonValueType::Null)
                {
                    continue;
                }
                if (last_refresh_error.ValueType() == JsonValueType::String)
                {
                    row.last_refresh_error_code = Utf8(last_refresh_error.GetString());
                }
                else if (last_refresh_error.ValueType() != JsonValueType::Null)
                {
                    continue;
                }
                auto const enabled = source.GetNamedValue(L"enabled", nullptr);
                if (!enabled || enabled.ValueType() != JsonValueType::Boolean
                    || !TryGetNullableUnsigned(source, L"cached_package_count", row.cached_package_count)
                    || !TryGetNullableUnsigned(source, L"fetched_at_unix_seconds", row.fetched_at_unix_seconds))
                {
                    continue;
                }
                row.enabled = enabled.GetBoolean();
                auto const has_refresh_attempt = row.last_refresh_attempt_at_unix_seconds.has_value();
                auto const has_refresh_error = !row.last_refresh_error_code.empty();
                if (row.id.empty() || row.name.empty() || !row.index_url.starts_with("https://")
                    || (row.origin != "included" && row.origin != "user-added")
                    || (row.freshness != "missing" && row.freshness != "fresh"
                        && row.freshness != "stale" && row.freshness != "clock-skew")
                    || (row.last_refresh_status != "not-checked" && row.last_refresh_status != "running"
                        && row.last_refresh_status != "succeeded" && row.last_refresh_status != "failed")
                    || (row.cached_package_count.has_value() != row.fetched_at_unix_seconds.has_value())
                    || ((row.freshness == "missing") != !row.cached_package_count.has_value())
                    || ((row.last_refresh_status == "not-checked") == has_refresh_attempt)
                    || ((row.last_refresh_status == "failed") != has_refresh_error))
                {
                    continue;
                }

                auto const origin = row.origin == "included"
                    ? Text(L"CatalogOriginIncluded")
                    : row.origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
                auto const freshness = row.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
                    : row.freshness == "stale" ? Text(L"CatalogFreshnessStale")
                    : row.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
                    : row.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
                auto const package_count = row.cached_package_count
                    ? FormatCount(Text(L"CatalogCachedPackageCount"), *row.cached_package_count)
                    : Text(L"CatalogNoCachedPackages");
                auto const refresh_status = row.last_refresh_status == "succeeded" ? Text(L"CatalogRefreshSessionSucceeded")
                    : row.last_refresh_status == "failed" ? Text(L"CatalogRefreshSessionFailed")
                    : row.last_refresh_status == "running" ? Text(L"CatalogRefreshSessionRunning")
                    : Text(L"CatalogRefreshSessionNotChecked");
                auto display = FromUtf8(row.name) + L" · " + origin + L" · " + freshness + L" · " + package_count + L" · " + refresh_status;
                if (!row.enabled)
                {
                    display = display + L" · " + Text(L"CatalogDisabledLabel");
                }
                CatalogSourcesList().Items().Append(box_value(display));

                if (row.enabled)
                {
                    ComboBoxItem source_item;
                    source_item.Content(winrt::box_value(FromUtf8(row.name)));
                    source_item.Tag(box_value(FromUtf8(row.id)));
                    CatalogSearchSourceCombo().Items().Append(source_item);
                }
                m_catalogs.emplace_back(std::move(row));
            }

            CatalogSearchSourceCombo().SelectedIndex(0);
            for (std::size_t index = 1; index < CatalogSearchSourceCombo().Items().Size(); ++index)
            {
                auto const item = CatalogSearchSourceCombo().Items().GetAt(static_cast<std::uint32_t>(index)).as<ComboBoxItem>();
                if (Utf8(unbox_value<hstring>(item.Tag())) == selected_source_id)
                {
                    CatalogSearchSourceCombo().SelectedIndex(static_cast<int>(index));
                    break;
                }
            }
            for (std::size_t index = 0; index < m_catalogs.size(); ++index)
            {
                if (m_catalogs[index].id == selected_catalog_id)
                {
                    CatalogSourcesList().SelectedIndex(static_cast<int>(index));
                    break;
                }
            }
            m_updating_catalogs = false;
            UpdateCatalogControls();
            if (m_catalogs.empty())
            {
                CatalogOperationStatusText().Text(Text(L"CatalogsEmptyStatus"));
            }
            else
            {
                CatalogOperationStatusText().Text(FormatCount(Text(L"CatalogsLoadedStatus"), m_catalogs.size()));
            }
        }
        catch (hresult_error const& error)
        {
            m_updating_catalogs = false;
            UpdateCatalogControls();
            CatalogOperationStatusText().Text(Text(L"CatalogLoadFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            m_updating_catalogs = false;
            UpdateCatalogControls();
            CatalogOperationStatusText().Text(Text(L"CatalogLoadFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    void MainWindow::UpdateCatalogControls()
    {
        auto const busy = m_catalog_operation_running || m_catalog_package_operation_running
            || m_profile_mod_operation_running || m_profile_mod_update_confirmation_open;
        auto const selected_index = CatalogSourcesList().SelectedIndex();
        auto const has_selection = selected_index >= 0 && static_cast<std::size_t>(selected_index) < m_catalogs.size();
        CatalogSourcesList().IsEnabled(!busy);
        if (!has_selection)
        {
            CatalogSourceDetailsText().Text(Text(L"CatalogNoSelectionStatus"));
            RefreshCatalogButton().IsEnabled(false);
            SetCatalogEnabledButton().IsEnabled(false);
            RemoveCustomCatalogButton().IsEnabled(false);
            AddCustomCatalogButton().IsEnabled(!busy);
            return;
        }

        auto const& catalog = m_catalogs[static_cast<std::size_t>(selected_index)];
        auto const origin = catalog.origin == "included"
            ? Text(L"CatalogOriginIncluded")
            : catalog.origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
        auto const freshness = catalog.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
            : catalog.freshness == "stale" ? Text(L"CatalogFreshnessStale")
            : catalog.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
            : catalog.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
        auto refresh_details = Text(L"CatalogRefreshSessionLabel") + L": "
            + Text(catalog.last_refresh_status == "succeeded" ? L"CatalogRefreshSessionSucceeded"
                : catalog.last_refresh_status == "failed" ? L"CatalogRefreshSessionFailed"
                : catalog.last_refresh_status == "running" ? L"CatalogRefreshSessionRunning"
                : L"CatalogRefreshSessionNotChecked");
        if (!catalog.last_refresh_error_code.empty())
        {
            refresh_details = refresh_details + L" · " + FromUtf8(catalog.last_refresh_error_code);
        }
        auto details = Text(L"CatalogSourceNameLabel") + L": " + FromUtf8(catalog.name) + L"\n"
            + Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(catalog.id) + L"\n"
            + Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(catalog.index_url) + L"\n"
            + Text(L"CatalogProvenanceLabel") + L": " + origin + L"\n"
            + Text(L"CatalogFreshnessLabel") + L": " + freshness + L"\n"
            + refresh_details + L"\n"
            + Text(L"CatalogEnabledLabel") + L": " + Text(catalog.enabled ? L"EnabledValue" : L"DisabledValue");
        if (catalog.cached_package_count)
        {
            details = details + L"\n" + FormatCount(Text(L"CatalogCachedPackageCount"), *catalog.cached_package_count);
        }
        if (catalog.fetched_at_unix_seconds)
        {
            auto const formatted = FormatUtcTimestamp(*catalog.fetched_at_unix_seconds);
            if (!formatted.empty())
            {
                details = details + L"\n" + Text(L"CatalogLastFetchedLabel") + L": " + hstring(formatted);
            }
        }
        if (catalog.last_refresh_attempt_at_unix_seconds)
        {
            auto const formatted = FormatUtcTimestamp(*catalog.last_refresh_attempt_at_unix_seconds);
            if (!formatted.empty())
            {
                details = details + L"\n" + Text(L"CatalogRefreshAttemptedLabel") + L": " + hstring(formatted);
            }
        }
        if (catalog.origin == "user-added")
        {
            details = details + L"\n" + Text(L"CatalogUntrustedNotice");
        }
        CatalogSourceDetailsText().Text(details);
        RefreshCatalogButton().IsEnabled(!busy && catalog.enabled);
        SetCatalogEnabledButton().Content(winrt::box_value(Text(catalog.enabled ? L"DisableCatalogButton" : L"EnableCatalogButton")));
        SetCatalogEnabledButton().IsEnabled(!busy);
        RemoveCustomCatalogButton().IsEnabled(!busy && catalog.origin == "user-added");
        AddCustomCatalogButton().IsEnabled(!busy);
    }

    void MainWindow::SetCatalogOperationBusy(bool busy)
    {
        m_catalog_operation_running = busy;
        SearchCatalogsButton().IsEnabled(!busy);
        CatalogSearchBox().IsEnabled(!busy);
        CatalogSearchSourceCombo().IsEnabled(!busy);
        CatalogProfileFilterCombo().IsEnabled(!busy);
        CatalogSourcesList().IsEnabled(!busy);
        CatalogProgressRing().IsActive(busy);
        CatalogProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateCatalogControls();
        UpdateCatalogReleaseControls();
    }

    void MainWindow::CatalogSourcesList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_catalogs)
        {
            UpdateCatalogControls();
        }
    }

    winrt::fire_and_forget MainWindow::AddCustomCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running)
        {
            co_return;
        }
        try
        {
            TextBox id_box;
            id_box.Header(winrt::box_value(Text(L"CatalogIdLabel")));
            id_box.PlaceholderText(Text(L"CatalogIdPlaceholder"));
            AutomationProperties::SetName(id_box, Text(L"CatalogIdLabel"));
            TextBox name_box;
            name_box.Header(winrt::box_value(Text(L"CatalogNameLabel")));
            name_box.PlaceholderText(Text(L"CatalogNamePlaceholder"));
            AutomationProperties::SetName(name_box, Text(L"CatalogNameLabel"));
            TextBox url_box;
            url_box.Header(winrt::box_value(Text(L"CatalogIndexUrlLabel")));
            url_box.PlaceholderText(Text(L"CatalogUrlPlaceholder"));
            AutomationProperties::SetName(url_box, Text(L"CatalogIndexUrlLabel"));
            TextBlock trust_notice;
            trust_notice.Text(Text(L"CatalogAddTrustNotice"));
            trust_notice.TextWrapping(TextWrapping::Wrap);
            StackPanel fields;
            fields.Spacing(10);
            fields.Children().Append(id_box);
            fields.Children().Append(name_box);
            fields.Children().Append(url_box);
            fields.Children().Append(trust_notice);

            ContentDialog form;
            form.XamlRoot(MainRoot().XamlRoot());
            form.Title(winrt::box_value(Text(L"AddCustomCatalogTitle")));
            form.Content(fields);
            form.PrimaryButtonText(Text(L"ReviewCatalogSourceButton"));
            form.CloseButtonText(Text(L"CancelButton"));
            form.DefaultButton(ContentDialogButton::Primary);
            if (co_await form.ShowAsync() != ContentDialogResult::Primary)
            {
                co_return;
            }

            auto const id = Utf8(id_box.Text());
            auto const name = Utf8(name_box.Text());
            auto const index_url = Utf8(url_box.Text());
            if (id.empty() || name.empty() || index_url.empty())
            {
                CatalogOperationStatusText().Text(Text(L"CatalogRequiredFieldsStatus"));
                co_return;
            }

            ContentDialog review;
            review.XamlRoot(MainRoot().XamlRoot());
            review.Title(winrt::box_value(Text(L"ConfirmAddCatalogTitle")));
            review.Content(winrt::box_value(Text(L"ConfirmAddCatalogDescription") + L"\n\n"
                + Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(id) + L"\n"
                + Text(L"CatalogSourceNameLabel") + L": " + FromUtf8(name) + L"\n"
                + Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(index_url)));
            review.PrimaryButtonText(Text(L"AddCatalogConfirmAction"));
            review.CloseButtonText(Text(L"CancelButton"));
            review.DefaultButton(ContentDialogButton::Close);
            if (co_await review.ShowAsync() != ContentDialogResult::Primary)
            {
                co_return;
            }

            auto command = MakeCommand(L"add-custom-catalog");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(id)));
            command.Insert(L"name", JsonValue::CreateStringValue(FromUtf8(name)));
            command.Insert(L"index_url", JsonValue::CreateStringValue(FromUtf8(index_url)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            m_core->Request(command);
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(L"CatalogAddedStatus"));
            if (m_catalog_search_has_run)
            {
                BeginCatalogSearch();
            }
        }
        catch (hresult_error const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    void MainWindow::SetCatalogEnabled_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core || m_catalog_operation_running)
        {
            return;
        }
        auto const index = CatalogSourcesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_catalogs.size())
        {
            return;
        }
        auto const selected = m_catalogs[static_cast<std::size_t>(index)];
        try
        {
            auto command = MakeCommand(L"set-catalog-enabled");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(selected.id)));
            command.Insert(L"enabled", JsonValue::CreateBooleanValue(!selected.enabled));
            m_core->Request(command);
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(selected.enabled ? L"CatalogDisabledStatus" : L"CatalogEnabledStatus"));
            if (m_catalog_search_has_run)
            {
                BeginCatalogSearch();
            }
        }
        catch (hresult_error const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    winrt::fire_and_forget MainWindow::RemoveCustomCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_operation_running)
        {
            co_return;
        }
        auto const index = CatalogSourcesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_catalogs.size())
        {
            co_return;
        }
        auto const selected = m_catalogs[static_cast<std::size_t>(index)];
        if (selected.origin != "user-added")
        {
            co_return;
        }

        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"RemoveCustomCatalogTitle")));
        confirm.Content(winrt::box_value(Text(L"RemoveCustomCatalogDescription") + L"\n\n" + FromUtf8(selected.name)
            + L"\n" + FromUtf8(selected.index_url)));
        confirm.PrimaryButtonText(Text(L"RemoveCatalogConfirmAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
        {
            co_return;
        }

        try
        {
            auto command = MakeCommand(L"remove-custom-catalog");
            command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(selected.id)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
            m_core->Request(command);
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(L"CatalogRemovedStatus"));
            if (m_catalog_search_has_run)
            {
                BeginCatalogSearch();
            }
        }
        catch (hresult_error const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogActionFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    void MainWindow::RefreshCatalog_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (m_catalog_operation_running)
        {
            return;
        }
        auto const index = CatalogSourcesList().SelectedIndex();
        if (index >= 0 && static_cast<std::size_t>(index) < m_catalogs.size())
        {
            BeginCatalogRefresh(m_catalogs[static_cast<std::size_t>(index)].id);
        }
    }

    void MainWindow::BeginCatalogRefresh(std::string catalog_id)
    {
        if (!m_core || catalog_id.empty() || m_catalog_operation_running)
        {
            return;
        }
        ++m_catalog_detail_generation;
        SetCatalogOperationBusy(true);
        CatalogOperationStatusText().Text(Text(L"CatalogRefreshingStatus"));
        RefreshCatalogAsync(std::move(catalog_id));
    }

    winrt::fire_and_forget MainWindow::RefreshCatalogAsync(std::string catalog_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"refresh-catalog");
        command.Insert(L"id", JsonValue::CreateStringValue(FromUtf8(catalog_id)));
        hstring error_message;
        std::uint64_t package_count{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const count = result.GetNamedNumber(L"package_count", -1.0);
            if (std::isfinite(count) && count >= 0.0 && std::floor(count) == count
                && count < static_cast<double>(std::numeric_limits<std::int64_t>::max()))
            {
                package_count = static_cast<std::uint64_t>(count);
                auto const catalog = result.GetNamedObject(L"catalog", nullptr);
                if (catalog)
                {
                    auto const refresh_status = TryGetString(catalog, L"last_refresh_status");
                    auto const refresh_attempt = TryGetUnsigned(catalog, L"last_refresh_attempt_at_unix_seconds");
                    auto const refresh_error = catalog.GetNamedValue(L"last_refresh_error_code", nullptr);
                    valid_result = Utf8(catalog.GetNamedString(L"id", L"")) == catalog_id
                        && refresh_status && Utf8(*refresh_status) == "succeeded"
                        && TryGetUnsigned(catalog, L"cached_package_count") == package_count
                        && refresh_attempt.has_value()
                        && refresh_error && refresh_error.ValueType() == JsonValueType::Null;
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
        SetCatalogOperationBusy(false);
        if (!error_message.empty())
        {
            RefreshCatalogs();
            CatalogOperationStatusText().Text(Text(L"CatalogRefreshFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_result)
        {
            CatalogOperationStatusText().Text(Text(L"CatalogRefreshInvalidResponseStatus"));
            co_return;
        }
        RefreshCatalogs();
        CatalogOperationStatusText().Text(FormatCount(Text(L"CatalogRefreshedStatus"), package_count));
        if (m_catalog_search_has_run)
        {
            BeginCatalogSearch();
        }
    }

    void MainWindow::SearchCatalogs_Click(IInspectable const&, RoutedEventArgs const&)
    {
        BeginCatalogSearch();
    }

    void MainWindow::BeginCatalogSearch()
    {
        if (!m_core || m_catalog_operation_running)
        {
            return;
        }
        auto const query = Utf8(CatalogSearchBox().Text());
        std::optional<std::string> source_id;
        if (auto const selected = CatalogSearchSourceCombo().SelectedItem().try_as<ComboBoxItem>())
        {
            auto const selected_id = Utf8(unbox_value<hstring>(selected.Tag()));
            if (!selected_id.empty())
            {
                source_id = selected_id;
            }
        }
        auto const selected_filter = CatalogProfileFilterCombo().SelectedItem().try_as<ComboBoxItem>();
        auto const installed_filter = selected_filter
            ? Utf8(unbox_value<hstring>(selected_filter.Tag()))
            : std::string{"all"};
        ++m_catalog_detail_generation;
        m_updating_catalog_results = true;
        CatalogResultsList().Items().Clear();
        m_catalog_results.clear();
        CatalogPackageDetailsText().Text(Text(L"CatalogSelectPackageStatus"));
        m_updating_catalog_results = false;
        SetCatalogOperationBusy(true);
        CatalogSearchStatusText().Text(Text(L"CatalogSearchingStatus"));
        SearchCatalogsAsync(query, std::move(source_id), installed_filter);
    }

    winrt::fire_and_forget MainWindow::SearchCatalogsAsync(
        std::string query,
        std::optional<std::string> source_id,
        std::string installed_filter)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"search-catalogs");
        command.Insert(L"query", JsonValue::CreateStringValue(FromUtf8(query)));
        command.Insert(L"source_id", source_id
            ? JsonValue::CreateStringValue(FromUtf8(*source_id))
            : JsonValue::CreateNullValue());
        command.Insert(L"game_id", JsonValue::CreateNullValue());
        command.Insert(L"installed_filter", JsonValue::CreateStringValue(FromUtf8(installed_filter)));
        hstring error_message;
        std::vector<CatalogPackageRow> results;
        bool truncated{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            truncated = response.GetNamedBoolean(L"truncated", false);
            auto const values = TryGetArray(response, L"results");
            if (values)
            {
                valid_result = true;
                results.reserve(values->Size());
                for (std::uint32_t index = 0; index < values->Size(); ++index)
                {
                    auto const value = values->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const hit = value.GetObject();
                    auto const package = hit.GetNamedObject(L"package", nullptr);
                    if (!package)
                    {
                        continue;
                    }
                    CatalogPackageRow row{
                        Utf8(hit.GetNamedString(L"catalog_id", L"")),
                        Utf8(hit.GetNamedString(L"catalog_name", L"")),
                        Utf8(hit.GetNamedString(L"origin", L"")),
                        Utf8(hit.GetNamedString(L"freshness", L"missing")),
                        Utf8(package.GetNamedString(L"id", L"")),
                        Utf8(package.GetNamedString(L"name", L"")),
                        Utf8(package.GetNamedString(L"author", L""))
                    };
                    if (!row.catalog_id.empty() && !row.package_id.empty() && !row.name.empty())
                    {
                        results.emplace_back(std::move(row));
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
        SetCatalogOperationBusy(false);
        m_updating_catalog_results = true;
        CatalogResultsList().Items().Clear();
        m_catalog_results.clear();
        CatalogPackageDetailsText().Text(Text(L"CatalogSelectPackageStatus"));
        m_updating_catalog_results = false;
        if (!error_message.empty())
        {
            CatalogSearchStatusText().Text(Text(L"CatalogSearchFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_result)
        {
            CatalogSearchStatusText().Text(Text(L"CatalogSearchInvalidResponseStatus"));
            co_return;
        }
        m_catalog_results = std::move(results);
        m_catalog_search_has_run = true;
        for (auto const& row : m_catalog_results)
        {
            auto const origin = row.origin == "included" ? Text(L"CatalogOriginIncluded")
                : row.origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
            auto const freshness = row.freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
                : row.freshness == "stale" ? Text(L"CatalogFreshnessStale")
                : row.freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
                : row.freshness == "missing" ? Text(L"CatalogFreshnessMissing") : Text(L"CatalogFreshnessUnknown");
            StackPanel item_content;
            item_content.Spacing(2);
            TextBlock title;
            title.Text(FromUtf8(row.name) + L" · " + Text(L"CatalogPackageIdLabel") + L": " + FromUtf8(row.package_id));
            title.TextWrapping(TextWrapping::Wrap);
            TextBlock summary;
            summary.Text(Text(L"CatalogAuthorLabel") + L": " + FromUtf8(row.author)
                + L" · " + FromUtf8(row.catalog_name) + L" · " + origin + L" · " + freshness);
            summary.TextWrapping(TextWrapping::Wrap);
            item_content.Children().Append(title);
            item_content.Children().Append(summary);
            ListViewItem item;
            item.Content(item_content);
            CatalogResultsList().Items().Append(item);
        }
        auto status = m_catalog_results.empty() ? Text(L"CatalogSearchEmptyStatus")
            : FormatCount(Text(L"CatalogSearchCompleteStatus"), m_catalog_results.size());
        if (truncated)
        {
            status = status + L" " + Text(L"CatalogResultsTruncatedStatus");
        }
        CatalogSearchStatusText().Text(status);
    }

    void MainWindow::CatalogResultsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_catalog_results || !m_core)
        {
            return;
        }
        auto const index = CatalogResultsList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_catalog_results.size())
        {
            return;
        }
        auto const& selected = m_catalog_results[static_cast<std::size_t>(index)];
        BeginCatalogPackageDetails(selected.catalog_id, selected.package_id);
    }

    void MainWindow::BeginCatalogPackageDetails(std::string catalog_id, std::string package_id)
    {
        if (!m_core || catalog_id.empty() || package_id.empty())
        {
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsUnavailableStatus"));
            return;
        }
        m_catalog_detail_id = catalog_id;
        m_catalog_detail_package_id = package_id;
        m_catalog_detail_package_name.clear();
        m_catalog_releases.clear();
        m_updating_catalog_release_selection = true;
        CatalogPackageVersionCombo().Items().Clear();
        CatalogPackageVersionCombo().SelectedIndex(-1);
        m_updating_catalog_release_selection = false;
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
        UpdateCatalogReleaseControls();
        auto const generation = ++m_catalog_detail_generation;
        CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsLoadingStatus"));
        GetCatalogPackageAsync(std::move(catalog_id), std::move(package_id), generation);
    }

    winrt::fire_and_forget MainWindow::GetCatalogPackageAsync(
        std::string catalog_id,
        std::string package_id,
        std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"get-catalog-package");
        command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(catalog_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        hstring error_message;
        JsonObject result{ nullptr };

        co_await winrt::resume_background();
        try
        {
            result = m_core->Request(command).GetObject();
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
        if (generation != m_catalog_detail_generation)
        {
            co_return;
        }
        if (!error_message.empty())
        {
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsFailedStatus") + L" " + error_message);
            m_catalog_releases.clear();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
            co_return;
        }
        try
        {
            CatalogPackageDetailsText().Text(FormatCatalogPackageDetails(result));
            auto const package = result.GetNamedObject(L"package", nullptr);
            auto const releases = package
                ? TryGetArray(package, L"releases")
                : std::optional<JsonArray>{};
            m_catalog_detail_package_name = package
                ? Utf8(package.GetNamedString(L"name", L""))
                : std::string{};
            m_catalog_releases.clear();
            m_updating_catalog_release_selection = true;
            CatalogPackageVersionCombo().Items().Clear();
            CatalogPackageVersionCombo().SelectedIndex(-1);
            if (releases)
            {
                m_catalog_releases.reserve(releases->Size());
                for (std::uint32_t index = 0; index < releases->Size(); ++index)
                {
                    auto const value = releases->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const release = value.GetObject();
                    m_catalog_releases.push_back(release);
                    CatalogPackageVersionCombo().Items().Append(
                        box_value(release.GetNamedString(L"version", L"")));
                }
            }
            m_updating_catalog_release_selection = false;
            CatalogPackageOperationStatusText().Text(m_catalog_releases.empty()
                ? Text(L"CatalogPackageNoReleasesStatus")
                : Text(L"CatalogPackageSelectReleaseStatus"));
            UpdateCatalogReleaseControls();
        }
        catch (hresult_error const& error)
        {
            m_updating_catalog_release_selection = false;
            m_catalog_releases.clear();
            CatalogPackageVersionCombo().Items().Clear();
            UpdateCatalogReleaseControls();
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsFailedStatus") + L" " + error.message());
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
        }
        catch (std::exception const& error)
        {
            m_updating_catalog_release_selection = false;
            m_catalog_releases.clear();
            CatalogPackageVersionCombo().Items().Clear();
            UpdateCatalogReleaseControls();
            CatalogPackageDetailsText().Text(Text(L"CatalogPackageDetailsFailedStatus") + L" " + to_hstring(error.what()));
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDetailsFailedStatus"));
        }
    }

    void MainWindow::CatalogPackageVersion_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (!m_updating_catalog_release_selection)
        {
            UpdateCatalogReleaseControls();
        }
    }

    void MainWindow::UpdateCatalogReleaseControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id
            && !m_profile_mods_loading && !m_profile_mod_operation_running;
        auto const selected_index = CatalogPackageVersionCombo().SelectedIndex();
        auto const has_release = selected_index >= 0
            && static_cast<std::size_t>(selected_index) < m_catalog_releases.size();
        auto const busy = m_catalog_package_operation_running || m_catalog_package_confirmation_open
            || m_catalog_operation_running || m_profile_mod_operation_running
            || m_profile_mod_update_confirmation_open;
        CatalogPackageVersionCombo().IsEnabled(!busy && !m_catalog_releases.empty());
        CatalogResultsList().IsEnabled(!m_catalog_package_operation_running && !m_profile_mod_operation_running);
        SearchCatalogsButton().IsEnabled(!m_catalog_package_operation_running && !m_catalog_operation_running
            && !m_profile_mod_operation_running && !m_profile_mod_update_confirmation_open);
        CatalogSearchBox().IsEnabled(!m_catalog_package_operation_running && !m_catalog_operation_running
            && !m_profile_mod_operation_running && !m_profile_mod_update_confirmation_open);
        CatalogSearchSourceCombo().IsEnabled(!m_catalog_package_operation_running && !m_catalog_operation_running
            && !m_profile_mod_operation_running && !m_profile_mod_update_confirmation_open);

        bool resolution_ready{};
        bool has_platform_artifact{};
        if (has_release)
        {
            auto const& release = m_catalog_releases[static_cast<std::size_t>(selected_index)];
            if (auto const preview = TryGetObject(release, L"resolution_preview"))
            {
                resolution_ready = preview.GetNamedString(L"status", L"") == L"ready";
            }
            if (auto const artifacts = TryGetArray(release, L"artifacts"))
            {
                for (std::uint32_t index = 0; index < artifacts->Size(); ++index)
                {
                    auto const value = artifacts->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        continue;
                    }
                    auto const artifact = value.GetObject();
                    if (artifact.GetNamedString(L"operating_system", L"") == L"windows"
                        && artifact.GetNamedString(L"architecture", L"") == L"x86-64")
                    {
                        has_platform_artifact = true;
                        break;
                    }
                }
            }
        }

        DownloadCatalogPackageButton().IsEnabled(
            !busy && has_release && resolution_ready && has_platform_artifact && profile_loaded);
        if (m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            return;
        }
        if (m_catalog_releases.empty())
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageNoReleasesStatus"));
        }
        else if (!has_release)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
        }
        else if (!profile_loaded)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageProfileRequiredStatus"));
        }
        else if (!resolution_ready)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackagePlanBlockedStatus"));
        }
        else if (!has_platform_artifact)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageNoArtifactStatus"));
        }
        else
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageReadyStatus"));
        }
    }

    void MainWindow::SetCatalogPackageOperationBusy(bool busy)
    {
        m_catalog_package_operation_running = busy;
        CatalogPackageProgressRing().IsActive(busy);
        CatalogPackageProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateCatalogControls();
        UpdateCatalogReleaseControls();
    }

    winrt::fire_and_forget MainWindow::DownloadCatalogPackage_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_catalog_package_operation_running || m_catalog_package_confirmation_open)
        {
            co_return;
        }
        auto const selected_index = CatalogPackageVersionCombo().SelectedIndex();
        if (selected_index < 0 || static_cast<std::size_t>(selected_index) >= m_catalog_releases.size())
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageSelectReleaseStatus"));
            co_return;
        }
        auto const profile = ActiveProfile();
        if (!profile || profile->id != m_profile_mods_profile_id || m_profile_mods_loading
            || m_profile_mod_operation_running)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageProfileRequiredStatus"));
            co_return;
        }
        auto const selected_profile_revision = m_profile_mods_revision;

        auto const release = m_catalog_releases[static_cast<std::size_t>(selected_index)];
        auto const version = release.GetNamedString(L"version", L"");
        auto const artifacts = TryGetArray(release, L"artifacts");
        bool has_platform_artifact{};
        if (artifacts)
        {
            for (std::uint32_t index = 0; index < artifacts->Size(); ++index)
            {
                auto const value = artifacts->GetAt(index);
                if (value.ValueType() != JsonValueType::Object)
                {
                    continue;
                }
                auto const artifact = value.GetObject();
                if (artifact.GetNamedString(L"operating_system", L"") == L"windows"
                    && artifact.GetNamedString(L"architecture", L"") == L"x86-64")
                {
                    has_platform_artifact = true;
                    break;
                }
            }
        }
        if (!has_platform_artifact || version.empty())
        {
            UpdateCatalogReleaseControls();
            co_return;
        }

        auto const selected_catalog_id = m_catalog_detail_id;
        auto const selected_package_id = m_catalog_detail_package_id;
        auto const selected_package_name = m_catalog_detail_package_name;
        auto const detail_generation = m_catalog_detail_generation;
        auto const profile_snapshot = *profile;
        SetCatalogPackageOperationBusy(true);
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageResolvingPlanStatus"));
        auto preview_command = MakeCommand(L"preview-catalog-package-install");
        preview_command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(selected_catalog_id)));
        preview_command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected_package_id)));
        preview_command.Insert(L"version", JsonValue::CreateStringValue(version));
        preview_command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_snapshot.id)));
        preview_command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected_profile_revision)));
        JsonObject install_preview{ nullptr };
        hstring preview_error;
        winrt::apartment_context preview_ui_thread;
        co_await winrt::resume_background();
        try
        {
            install_preview = m_core->Request(preview_command).GetObject();
        }
        catch (hresult_error const& error)
        {
            preview_error = error.message();
        }
        catch (std::exception const& error)
        {
            preview_error = to_hstring(error.what());
        }
        co_await preview_ui_thread;
        SetCatalogPackageOperationBusy(false);
        if (detail_generation != m_catalog_detail_generation)
        {
            co_return;
        }
        if (!preview_error.empty())
        {
            CatalogPackageOperationStatusText().Text(
                Text(L"CatalogPackagePlanBlockedStatus") + L" " + preview_error);
            co_return;
        }
        auto const plan_sha256 = TryGetString(install_preview, L"plan_sha256");
        auto const planned_packages = TryGetArray(install_preview, L"plan_packages");
        auto const preview_profile_id = TryGetString(install_preview, L"profile_id");
        auto const preview_catalog_id = TryGetString(install_preview, L"catalog_id");
        auto const preview_package_id = TryGetString(install_preview, L"package_id");
        auto const preview_version = TryGetString(install_preview, L"version");
        auto const preview_revision = TryGetNonnegativeInteger(install_preview, L"revision");
        auto const preview_game_files_modified = install_preview.GetNamedValue(L"game_files_modified", nullptr);
        bool valid_preview = plan_sha256 && IsSha256Hex(Utf8(*plan_sha256))
            && std::none_of(plan_sha256->begin(), plan_sha256->end(), [](wchar_t character) { return character >= L'A' && character <= L'F'; })
            && planned_packages && planned_packages->Size() > 0 && planned_packages->Size() <= 256
            && preview_profile_id && Utf8(*preview_profile_id) == profile_snapshot.id
            && preview_catalog_id && Utf8(*preview_catalog_id) == selected_catalog_id
            && preview_package_id && Utf8(*preview_package_id) == selected_package_id
            && preview_version && *preview_version == version
            && preview_revision && *preview_revision == selected_profile_revision
            && preview_game_files_modified && preview_game_files_modified.ValueType() == JsonValueType::Boolean
            && !preview_game_files_modified.GetBoolean();
        std::wstring planned_package_text;
        bool root_found{};
        if (valid_preview)
        {
            for (std::uint32_t index = 0; index < planned_packages->Size(); ++index)
            {
                auto const value = planned_packages->GetAt(index);
                if (value.ValueType() != JsonValueType::Object)
                {
                    valid_preview = false;
                    break;
                }
                auto const item = value.GetObject();
                auto const item_catalog = TryGetString(item, L"catalog_id");
                auto const item_package = TryGetString(item, L"package_id");
                auto const item_version = TryGetString(item, L"version");
                auto const action = TryGetString(item, L"action");
                auto const enabled_value = item.GetNamedValue(L"enabled", nullptr);
                auto const dependencies = TryGetArray(item, L"dependencies");
                auto const raw_previous = item.GetNamedValue(L"previous_version", nullptr);
                auto const artifact = TryGetObject(item, L"artifact");
                auto const filename = artifact ? TryGetString(artifact, L"filename") : std::optional<hstring>{};
                auto const artifact_sha = artifact ? TryGetString(artifact, L"sha256") : std::optional<hstring>{};
                auto const artifact_size = artifact ? TryGetPositiveInteger(artifact, L"size_bytes") : std::optional<std::uint64_t>{};
                std::optional<hstring> previous_version;
                if (raw_previous && raw_previous.ValueType() == JsonValueType::String)
                {
                    previous_version = raw_previous.GetString();
                }
                else if (raw_previous && raw_previous.ValueType() != JsonValueType::Null)
                {
                    valid_preview = false;
                    break;
                }
                if (!item_catalog || item_catalog->empty() || !item_package || item_package->empty()
                    || !item_version || item_version->empty() || !action
                    || (*action != L"add" && *action != L"update" && *action != L"keep")
                    || !enabled_value || enabled_value.ValueType() != JsonValueType::Boolean
                    || !dependencies || dependencies->Size() > 256
                    || !filename || filename->empty() || !artifact_sha
                    || !IsSha256Hex(Utf8(*artifact_sha)) || !artifact_size)
                {
                    valid_preview = false;
                    break;
                }
                if (Utf8(*item_package) == selected_package_id)
                {
                    root_found = Utf8(*item_version) == Utf8(version);
                }
                std::wstring dependency_text;
                for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                {
                    auto const dependency = dependencies->GetAt(dependency_index);
                    if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                    {
                        valid_preview = false;
                        break;
                    }
                    if (!dependency_text.empty())
                    {
                        dependency_text += L", ";
                    }
                    dependency_text += dependency.GetString().c_str();
                }
                if (!valid_preview)
                {
                    break;
                }
                auto const action_label = *action == L"add" ? Text(L"CatalogPackagePlanActionAdd")
                    : *action == L"update" ? Text(L"CatalogPackagePlanActionUpdate")
                    : Text(L"CatalogPackagePlanActionKeep");
                hstring previous_label;
                if (previous_version && !previous_version->empty())
                {
                    previous_label = hstring(L" · ") + Text(L"CatalogPackagePlanPreviousPrefix")
                        + L" " + *previous_version;
                }
                auto const line = hstring(L"• ") + *item_package + L" · " + *item_version
                    + L" · " + action_label + previous_label + L" · "
                    + Text(L"CatalogPackagePlanEnabledPrefix") + L" "
                    + Text(enabled_value.GetBoolean() ? L"CatalogPackagePlanEnabledYes" : L"CatalogPackagePlanEnabledNo") + L"\n"
                    + L"  " + Text(L"CatalogPackagePlanDependenciesPrefix") + L" " + dependency_text + L"\n"
                    + L"  " + *filename + L" · " + to_hstring(*artifact_size) + L" bytes · SHA-256 " + *artifact_sha + L"\n";
                planned_package_text.append(line.c_str());
            }
            valid_preview = valid_preview && root_found;
        }
        if (!valid_preview)
        {
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackagePlanBlockedStatus"));
            co_return;
        }

        std::wstring plan_text = Text(L"CatalogPackageReviewIntro").c_str();
        plan_text += L"\n\n";
        auto const package_line = Text(L"CatalogPackageReviewPackagePrefix")
            + L" " + FromUtf8(selected_package_name)
            + L" · " + FromUtf8(selected_package_id)
            + L" · " + version + L"\n"
            + Text(L"CatalogPackageReviewCatalogPrefix") + L" " + FromUtf8(selected_catalog_id)
            + L"\n\n";
        plan_text.append(package_line.c_str());
        plan_text.append(planned_package_text);
        auto const fingerprint_line = hstring(L"\n") + Text(L"CatalogPackagePlanFingerprintPrefix")
            + L" " + *plan_sha256 + L"\n";
        plan_text.append(fingerprint_line.c_str());
        auto const profile_line = hstring(L"\n") + Text(L"CatalogPackageProfilePrefix") + L" "
            + FromUtf8(profile_snapshot.name) + L"\n\n" + Text(L"CatalogPackageReviewBoundary");
        plan_text.append(profile_line.c_str());

        TextBlock review_text;
        review_text.Text(hstring(plan_text));
        review_text.TextWrapping(TextWrapping::Wrap);
        review_text.IsTextSelectionEnabled(true);
        ScrollViewer review_scroll;
        review_scroll.Content(review_text);
        review_scroll.MaxHeight(420);

        m_catalog_package_confirmation_open = true;
        UpdateCatalogReleaseControls();
        ContentDialog confirmation;
        confirmation.XamlRoot(MainRoot().XamlRoot());
        confirmation.Title(winrt::box_value(Text(L"CatalogPackageReviewTitle")));
        confirmation.Content(review_scroll);
        confirmation.PrimaryButtonText(Text(L"CatalogPackageDownloadConfirmAction"));
        confirmation.CloseButtonText(Text(L"CancelButton"));
        confirmation.DefaultButton(ContentDialogButton::Close);
        ContentDialogResult decision{ ContentDialogResult::None };
        try
        {
            decision = co_await confirmation.ShowAsync();
        }
        catch (hresult_error const& error)
        {
            m_catalog_package_confirmation_open = false;
            UpdateCatalogControls();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(
                Text(L"CatalogPackageActionFailedStatus") + L" " + error.message());
            co_return;
        }
        catch (std::exception const& error)
        {
            m_catalog_package_confirmation_open = false;
            UpdateCatalogControls();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(
                Text(L"CatalogPackageActionFailedStatus") + L" " + to_hstring(error.what()));
            co_return;
        }
        m_catalog_package_confirmation_open = false;
        if (decision != ContentDialogResult::Primary)
        {
            UpdateCatalogControls();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageCancelledStatus"));
            co_return;
        }

        auto const current_profile = ActiveProfile();
        if (!current_profile || current_profile->id != profile_snapshot.id
            || m_profile_mods_profile_id != profile_snapshot.id
            || m_profile_mods_revision != selected_profile_revision
            || m_catalog_detail_id != selected_catalog_id
            || m_catalog_detail_package_id != selected_package_id
            || m_catalog_detail_generation != detail_generation)
        {
            BeginProfileModsRefresh();
            UpdateCatalogControls();
            UpdateCatalogReleaseControls();
            CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageProfileChangedStatus"));
            co_return;
        }

        auto command = MakeCommand(L"download-catalog-package");
        command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(selected_catalog_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected_package_id)));
        command.Insert(L"version", JsonValue::CreateStringValue(version));
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(current_profile->id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(selected_profile_revision)));
        command.Insert(L"expected_plan_sha256", JsonValue::CreateStringValue(*plan_sha256));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        auto const expected_profile_id = current_profile->id;
        auto const expected_package_id = selected_package_id;
        auto const expected_version = Utf8(version);

        SetCatalogPackageOperationBusy(true);
        CatalogPackageOperationStatusText().Text(Text(L"CatalogPackageDownloadingStatus"));

        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t package_count{};
        std::uint64_t downloaded_count{};
        std::uint64_t reused_count{};
        bool valid_result{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const raw_profile_id = result.GetNamedValue(L"profile_id", nullptr);
            auto const raw_root_package_id = result.GetNamedValue(L"root_package_id", nullptr);
            auto const raw_root_version = result.GetNamedValue(L"root_version", nullptr);
            auto const raw_revision = result.GetNamedValue(L"revision", nullptr);
            auto const raw_package_count = result.GetNamedValue(L"package_count", nullptr);
            auto const raw_downloaded_count = result.GetNamedValue(L"downloaded_count", nullptr);
            auto const raw_reused_count = result.GetNamedValue(L"reused_count", nullptr);
            auto const raw_cleanup_pending = result.GetNamedValue(L"cleanup_pending", nullptr);
            auto const raw_game_files_modified = result.GetNamedValue(L"game_files_modified", nullptr);
            auto const raw_modded_launch_available = result.GetNamedValue(L"modded_launch_available", nullptr);

            auto parse_nonnegative_integer = [](JsonValue const& value, std::uint64_t& parsed)
            {
                if (value.ValueType() != JsonValueType::Number)
                {
                    return false;
                }
                auto const number = value.GetNumber();
                if (!std::isfinite(number) || number < 0.0 || std::floor(number) != number
                    || number >= static_cast<double>(std::numeric_limits<std::int64_t>::max()))
                {
                    return false;
                }
                parsed = static_cast<std::uint64_t>(number);
                return true;
            };

            std::uint64_t response_revision{};
            std::uint64_t response_package_count{};
            std::uint64_t response_downloaded_count{};
            std::uint64_t response_reused_count{};
            bool const valid_counts = raw_revision && parse_nonnegative_integer(raw_revision, response_revision)
                && raw_package_count && parse_nonnegative_integer(raw_package_count, response_package_count)
                && raw_downloaded_count && parse_nonnegative_integer(raw_downloaded_count, response_downloaded_count)
                && raw_reused_count && parse_nonnegative_integer(raw_reused_count, response_reused_count)
                && response_revision >= selected_profile_revision
                && response_package_count > 0
                && response_downloaded_count <= response_package_count
                && response_reused_count == response_package_count - response_downloaded_count;
            bool const valid_flags = raw_cleanup_pending && raw_cleanup_pending.ValueType() == JsonValueType::Boolean
                && raw_game_files_modified && raw_game_files_modified.ValueType() == JsonValueType::Boolean
                && !raw_game_files_modified.GetBoolean()
                && raw_modded_launch_available && raw_modded_launch_available.ValueType() == JsonValueType::Boolean
                && !raw_modded_launch_available.GetBoolean();
            valid_result = raw_profile_id && raw_profile_id.ValueType() == JsonValueType::String
                && Utf8(raw_profile_id.GetString()) == expected_profile_id
                && raw_root_package_id && raw_root_package_id.ValueType() == JsonValueType::String
                && Utf8(raw_root_package_id.GetString()) == expected_package_id
                && raw_root_version && raw_root_version.ValueType() == JsonValueType::String
                && Utf8(raw_root_version.GetString()) == expected_version
                && valid_counts && valid_flags;
            if (!valid_result)
            {
                error_message = Text(L"CatalogPackageInvalidResponseStatus");
            }
            else
            {
                package_count = response_package_count;
                downloaded_count = response_downloaded_count;
                reused_count = response_reused_count;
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
        SetCatalogPackageOperationBusy(false);
        hstring completion_status;
        if (!error_message.empty())
        {
            completion_status = Text(L"CatalogPackageActionFailedStatus") + L" " + error_message;
        }
        else
        {
            completion_status =
                Text(L"CatalogPackageAddedStatus") + L" " + to_hstring(package_count)
                + L" · " + Text(L"CatalogPackageDownloadedCount") + L" " + to_hstring(downloaded_count)
                + L" · " + Text(L"CatalogPackageReusedCount") + L" " + to_hstring(reused_count);
            RefreshProfiles();
            BeginProfileModsRefresh();
        }
        UpdateCatalogReleaseControls();
        CatalogPackageOperationStatusText().Text(completion_status);
    }

    hstring MainWindow::FormatCatalogPackageDetails(JsonObject const& result) const
    {
        auto const package = result.GetNamedObject(L"package", nullptr);
        if (!package)
        {
            return Text(L"CatalogPackageDetailsUnavailableStatus");
        }

        std::wstring details;
        auto append = [&details](hstring const& line)
        {
            if (!details.empty())
            {
                details += L"\n";
            }
            details += line.c_str();
        };
        auto freshness_text = [this](std::string const& freshness)
        {
            if (freshness == "fresh") return Text(L"CatalogFreshnessFresh");
            if (freshness == "stale") return Text(L"CatalogFreshnessStale");
            if (freshness == "clock-skew") return Text(L"CatalogFreshnessClockSkew");
            if (freshness == "missing") return Text(L"CatalogFreshnessMissing");
            return Text(L"CatalogFreshnessUnknown");
        };
        auto const origin = Utf8(result.GetNamedString(L"origin", L""));
        auto const catalog_id = Utf8(result.GetNamedString(L"catalog_id", L""));
        auto origin_text = origin == "included" ? Text(L"CatalogOriginIncluded")
            : origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
        append(Text(L"CatalogPackageNameLabel") + L": " + package.GetNamedString(L"name", L""));
        append(Text(L"CatalogPackageIdLabel") + L": " + package.GetNamedString(L"id", L""));
        append(Text(L"CatalogAuthorLabel") + L": " + package.GetNamedString(L"author", L""));
        append(Text(L"CatalogSourceLabel") + L": " + result.GetNamedString(L"catalog_name", L""));
        append(Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(catalog_id));
        auto const source = std::find_if(m_catalogs.begin(), m_catalogs.end(), [&catalog_id](auto const& candidate)
        {
            return candidate.id == catalog_id;
        });
        if (source != m_catalogs.end())
        {
            append(Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(source->index_url));
        }
        append(Text(L"CatalogProvenanceLabel") + L": " + origin_text);
        append(Text(L"CatalogFreshnessLabel") + L": " + freshness_text(Utf8(result.GetNamedString(L"freshness", L"missing"))));
        if (origin == "user-added")
        {
            append(Text(L"CatalogUntrustedNotice"));
        }
        append(L"");
        append(Text(L"CatalogDescriptionLabel") + L":");
        append(package.GetNamedString(L"description", L""));
        auto const readme = package.GetNamedValue(L"readme_url", nullptr);
        if (readme && readme.ValueType() == JsonValueType::String)
        {
            append(Text(L"CatalogReadmeLabel") + L": " + readme.GetString());
        }

        auto append_string_array = [&append](JsonObject const& object, wchar_t const* name, hstring const& label)
        {
            auto const values = TryGetArray(object, name);
            if (!values || values->Size() == 0)
            {
                return;
            }
            std::wstring joined;
            for (std::uint32_t index = 0; index < values->Size(); ++index)
            {
                auto const value = values->GetAt(index);
                if (value.ValueType() != JsonValueType::String)
                {
                    continue;
                }
                if (!joined.empty())
                {
                    joined += L", ";
                }
                joined += value.GetString().c_str();
            }
            if (!joined.empty())
            {
                append(label + L": " + hstring(joined));
            }
        };

        append(Text(L"CatalogReleasesHeading"));
        auto const releases = TryGetArray(package, L"releases");
        if (releases)
        {
            for (std::uint32_t release_index = 0; release_index < releases->Size(); ++release_index)
            {
                auto const release_value = releases->GetAt(release_index);
                if (release_value.ValueType() != JsonValueType::Object)
                {
                    continue;
                }
                auto const release = release_value.GetObject();
                append(Text(L"CatalogVersionLabel") + L" " + release.GetNamedString(L"version", L""));
                auto const notes = release.GetNamedString(L"release_notes", L"");
                if (!notes.empty())
                {
                    append(Text(L"CatalogReleaseNotesLabel") + L":");
                    append(notes);
                }

                if (auto const preview = TryGetObject(release, L"resolution_preview"))
                {
                    auto const status = preview.GetNamedString(L"status", L"not-evaluated");
                    auto const status_label = status == L"ready" ? Text(L"CatalogResolutionReady")
                        : status == L"blocked" ? Text(L"CatalogResolutionBlocked")
                        : Text(L"CatalogResolutionNotEvaluated");
                    append(Text(L"CatalogResolutionPreviewLabel") + L": " + status_label);
                    auto const planned_packages = TryGetArray(preview, L"packages");
                    if (planned_packages)
                    {
                        for (std::uint32_t index = 0; index < planned_packages->Size(); ++index)
                        {
                            auto const planned_value = planned_packages->GetAt(index);
                            if (planned_value.ValueType() != JsonValueType::Object)
                            {
                                continue;
                            }
                            auto const planned = planned_value.GetObject();
                            auto const freshness = planned.GetNamedString(L"catalog_freshness", L"unknown");
                            auto const freshness_label = freshness == L"fresh" ? Text(L"CatalogCacheFresh")
                                : freshness == L"stale" ? Text(L"CatalogCacheStale")
                                : freshness == L"clock-skew" ? Text(L"CatalogCacheClockSkew")
                                : freshness == L"missing" ? Text(L"CatalogCacheMissing")
                                : Text(L"CatalogCacheUnknown");
                            append(hstring(L"• ") + planned.GetNamedString(L"package_id", L"")
                                + L" · " + planned.GetNamedString(L"version", L"")
                                + L" · " + planned.GetNamedString(L"catalog_id", L"")
                                + L" · " + Text(L"CatalogResolutionCacheState") + L" " + freshness_label);
                        }
                    }
                    auto const error_code = preview.GetNamedString(L"error_code", L"");
                    auto const package_id = preview.GetNamedString(L"package_id", L"");
                    auto const conflicting_package_id = preview.GetNamedString(L"conflicting_package_id", L"");
                    if (error_code == L"catalog-invalid")
                    {
                        append(Text(L"CatalogResolutionErrorCatalogInvalid"));
                    }
                    else if (error_code == L"catalog-unavailable")
                    {
                        append(Text(L"CatalogResolutionErrorCatalogUnavailable"));
                    }
                    else if (error_code == L"package-not-found" || error_code == L"version-not-found")
                    {
                        append(Text(L"CatalogResolutionErrorPackageUnavailable"));
                    }
                    else if (error_code == L"dependency-missing")
                    {
                        append(Text(L"CatalogResolutionErrorDependencyMissing") + L" " + package_id);
                    }
                    else if (error_code == L"dependency-version-unavailable")
                    {
                        append(Text(L"CatalogResolutionErrorDependencyVersion") + L" " + package_id);
                    }
                    else if (error_code == L"dependency-source-ambiguous")
                    {
                        append(Text(L"CatalogResolutionErrorAmbiguousSource") + L" " + package_id);
                    }
                    else if (error_code == L"package-conflict")
                    {
                        append(Text(L"CatalogResolutionErrorConflict") + L" " + package_id + L" · " + conflicting_package_id);
                    }
                    else if (error_code == L"dependency-cycle")
                    {
                        append(Text(L"CatalogResolutionErrorCycle") + L" " + package_id);
                    }
                    else if (error_code == L"search-limit")
                    {
                        append(Text(L"CatalogResolutionErrorSearchLimit"));
                    }
                    else if (error_code == L"preview-limit")
                    {
                        append(Text(L"CatalogResolutionErrorPreviewLimit"));
                    }
                    append(Text(L"CatalogResolutionScopeNotice"));
                }

                auto const dependencies = TryGetArray(release, L"dependencies");
                if (dependencies && dependencies->Size() > 0)
                {
                    append(Text(L"CatalogDependenciesLabel") + L":");
                    for (std::uint32_t index = 0; index < dependencies->Size(); ++index)
                    {
                        auto const value = dependencies->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            continue;
                        }
                        auto const dependency = value.GetObject();
                        append(hstring(L"• ") + dependency.GetNamedString(L"package_id", L"") + L" "
                            + dependency.GetNamedString(L"version_requirement", L""));
                    }
                }

                auto const conflicts = TryGetArray(release, L"conflicts");
                if (conflicts && conflicts->Size() > 0)
                {
                    append(Text(L"CatalogConflictsLabel") + L":");
                    for (std::uint32_t index = 0; index < conflicts->Size(); ++index)
                    {
                        auto const value = conflicts->GetAt(index);
                        if (value.ValueType() == JsonValueType::String)
                        {
                            append(hstring(L"• ") + value.GetString());
                        }
                    }
                }

                auto const targets = TryGetArray(release, L"targets");
                if (targets && targets->Size() > 0)
                {
                    append(Text(L"CatalogTargetsLabel") + L":");
                    for (std::uint32_t index = 0; index < targets->Size(); ++index)
                    {
                        auto const value = targets->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            continue;
                        }
                        auto const target = value.GetObject();
                        auto const game_id = target.GetNamedString(L"game_id", L"");
                        auto const os = target.GetNamedString(L"operating_system", L"");
                        auto const architecture = target.GetNamedString(L"architecture", L"");
                        append(hstring(L"• ") + Text(L"CatalogGameTargetLabel") + L": " + game_id + L" · " + os + L" · " + architecture);
                        append_string_array(target, L"game_builds", Text(L"CatalogGameBuildsLabel"));
                        append_string_array(target, L"runtimes", Text(L"CatalogRuntimesLabel"));
                    }
                }

                auto const artifacts = TryGetArray(release, L"artifacts");
                if (artifacts && artifacts->Size() > 0)
                {
                    append(Text(L"CatalogArtifactsLabel") + L":");
                    for (std::uint32_t index = 0; index < artifacts->Size(); ++index)
                    {
                        auto const value = artifacts->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            continue;
                        }
                        auto const artifact = value.GetObject();
                        append(hstring(L"• ") + artifact.GetNamedString(L"filename", L""));
                        append(hstring(L"  ") + Text(L"CatalogArtifactPlatformLabel") + L": "
                            + artifact.GetNamedString(L"operating_system", L"") + L" · "
                            + artifact.GetNamedString(L"architecture", L""));
                        append(hstring(L"  ") + Text(L"CatalogArtifactSizeLabel") + L": "
                            + to_hstring(artifact.GetNamedNumber(L"size_bytes", 0)));
                        append(hstring(L"  ") + Text(L"CatalogArtifactHashLabel") + L": "
                            + artifact.GetNamedString(L"sha256", L""));
                        append(hstring(L"  ") + Text(L"CatalogArtifactUrlLabel") + L": "
                            + artifact.GetNamedString(L"download_url", L""));
                    }
                }
                if (release_index + 1 < releases->Size())
                {
                    append(L"");
                }
            }
        }
        return hstring(details);
    }

    void MainWindow::RefreshProfiles()
    {
        if (!m_core)
        {
            ProfilesList().Visibility(Visibility::Collapsed);
            ProfilesSearchBox().Visibility(Visibility::Collapsed);
            ProfilesNoSearchResultsText().Visibility(Visibility::Collapsed);
            ProfilesEmptyText().Text(Text(L"CoreUnavailableStatus"));
            ProfilesEmptyText().Visibility(Visibility::Visible);
            EnableProfileActions(false);
            UpdateProfileFolderSyncControls();
            return;
        }
        try
        {
            auto const previous_selection = SelectedProfile();
            auto const previous_profile_id = previous_selection ? previous_selection->id : std::string{};
            m_updating_profiles = true;
            auto const profiles = m_core->Request(MakeCommand(L"list-profiles")).GetArray();
            std::vector<ProfileRow> rows;
            rows.reserve(profiles.Size());
            bool valid_response = true;
            for (auto const& value : profiles)
            {
                if (value.ValueType() != JsonValueType::Object)
                {
                    valid_response = false;
                    break;
                }
                auto const profile = value.GetObject();
                auto const id = TryGetString(profile, L"id");
                auto const name = TryGetString(profile, L"name");
                auto const target_value = TryGetObject(profile, L"target");
                auto const target_kind = target_value ? TryGetString(target_value, L"kind") : std::optional<hstring>{};
                std::optional<hstring> target_id;
                if (target_value && target_kind)
                {
                    if (*target_kind == L"installation")
                    {
                        target_id = TryGetString(target_value, L"installation_id");
                    }
                    else if (*target_kind == L"game")
                    {
                        target_id = TryGetString(target_value, L"game_id");
                    }
                }
                auto const target_display_name = TryGetString(profile, L"target_display_name");
                auto const revision = TryGetPositiveInteger(profile, L"revision");
                auto const installed_count = TryGetNonnegativeInteger(profile, L"installed_package_count");
                auto const enabled_count = TryGetNonnegativeInteger(profile, L"enabled_package_count");
                auto const active = profile.GetNamedValue(L"is_active", nullptr);
                if (!id || id->empty() || !name || name->empty() || !revision || !installed_count
                    || !enabled_count || *enabled_count > *installed_count
                    || !target_kind
                    || (*target_kind != L"unassigned" && *target_kind != L"installation" && *target_kind != L"game")
                    || ((*target_kind == L"installation" || *target_kind == L"game")
                        && (!target_id || target_id->empty()))
                    || !active || active.ValueType() != JsonValueType::Boolean)
                {
                    valid_response = false;
                    break;
                }
                rows.push_back(ProfileRow{
                    Utf8(*id),
                    Utf8(*name),
                    Utf8(*target_kind),
                    target_id ? std::optional<std::string>{Utf8(*target_id)} : std::nullopt,
                    target_display_name ? std::optional<std::string>{Utf8(*target_display_name)} : std::nullopt,
                    *revision,
                    *installed_count,
                    *enabled_count,
                    active.GetBoolean()
                });
            }
            if (!valid_response)
            {
                m_updating_profiles = false;
                if (m_profiles.empty())
                {
                    ProfilesList().Visibility(Visibility::Collapsed);
                    ProfilesSearchBox().Visibility(Visibility::Collapsed);
                    ProfilesNoSearchResultsText().Visibility(Visibility::Collapsed);
                    ProfilesEmptyText().Text(Text(L"ProfileListInvalidResponseStatus"));
                    ProfilesEmptyText().Visibility(Visibility::Visible);
                }
                UpdateProfileFolderSyncControls();
                SetStatus(Text(L"ProfileListInvalidResponseStatus"));
                return;
            }

            m_profiles = std::move(rows);
            ProfilesList().Items().Clear();
            for (auto const& row : m_profiles)
            {
                StackPanel item_content;
                item_content.Spacing(3);

                TextBlock title;
                title.Text(FromUtf8(row.name));
                title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                title.TextWrapping(TextWrapping::Wrap);

                TextBlock details;
                details.Text(Text(L"ProfileRevisionLabel") + L" " + to_hstring(row.revision)
                    + L" · " + Text(L"ProfileInstalledPackageCountLabel") + L" "
                    + to_hstring(row.installed_package_count)
                    + L" · " + Text(L"ProfileEnabledPackageCountLabel") + L" "
                    + to_hstring(row.enabled_package_count)
                    + L" · " + ProfileTargetLabel(row)
                    + L" · " + Text(row.active ? L"ActiveProfileLabel" : L"InactiveProfileLabel"));
                details.TextWrapping(TextWrapping::Wrap);
                item_content.Children().Append(title);
                item_content.Children().Append(details);

                ListViewItem item;
                item.Content(item_content);
                ProfilesList().Items().Append(item);
            }
            auto const has_profiles = !m_profiles.empty();
            ProfilesList().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
            ProfilesSearchBox().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
            ProfilesEmptyText().Text(Text(L"NoProfilesStatus"));
            ProfilesEmptyText().Visibility(has_profiles ? Visibility::Collapsed : Visibility::Visible);
            if (m_profiles.empty())
            {
                ActiveProfileSummary().Text(Text(L"NoActiveProfileStatus"));
                SetStatus(Text(L"NoProfilesStatus"));
            }
            else
            {
                auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
                {
                    return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
                });
                auto const previous = previous_profile_id.empty()
                    ? m_profiles.end()
                    : std::find_if(m_profiles.begin(), m_profiles.end(), [&previous_profile_id](auto const& profile)
                    {
                        return profile.id == previous_profile_id;
                    });
                if (active != m_profiles.end())
                {
                    ActiveProfileSummary().Text(Text(L"ActiveProfilePrefix") + L" " + FromUtf8(active->name));
                }
                else
                {
                    ActiveProfileSummary().Text(Text(L"NoActiveProfileStatus"));
                }
                if (previous != m_profiles.end())
                {
                    ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), previous)));
                }
                else if (active != m_profiles.end())
                {
                    ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), active)));
                }
                SetStatus(Text(L"ProfileCountPrefix") + L" " + to_hstring(m_profiles.size()));
            }
            m_updating_profiles = false;
            ApplyProfilesFilter();
            UpdateProfileFolderSyncControls();
            RefreshOnboarding();
        }
        catch (hresult_error const& error)
        {
            m_updating_profiles = false;
            UpdateProfileFolderSyncControls();
            ReportFailure(error);
        }
    }

    void MainWindow::ProfilesSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        ApplyProfilesFilter();
    }

    void MainWindow::ApplyProfilesFilter()
    {
        if (!ProfilesSearchBox() || !ProfilesList() || !ProfilesNoSearchResultsText())
        {
            return;
        }

        auto const query = SearchKey(ProfilesSearchBox().Text());
        std::size_t visible_count{};
        auto const item_count = std::min<std::size_t>(m_profiles.size(), ProfilesList().Items().Size());
        for (std::size_t index = 0; index < item_count; ++index)
        {
            auto searchable = std::wstring(FromUtf8(m_profiles[index].name));
            std::transform(searchable.begin(), searchable.end(), searchable.begin(), [](wchar_t value)
            {
                return static_cast<wchar_t>(std::towlower(value));
            });
            auto const matches = query.empty() || searchable.find(query) != std::wstring::npos;
            auto const item = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ListViewItem>();
            if (item)
            {
                item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
                visible_count += matches ? 1u : 0u;
            }
        }

        auto const no_matches = !query.empty() && !m_profiles.empty() && visible_count == 0;
        ProfilesNoSearchResultsText().Visibility(no_matches ? Visibility::Visible : Visibility::Collapsed);
        auto const selected_index = ProfilesList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < item_count)
        {
            auto const selected = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(selected_index)).try_as<ListViewItem>();
            if (selected && selected.Visibility() == Visibility::Collapsed)
            {
                m_updating_profiles = true;
                ProfilesList().SelectedIndex(-1);
                m_updating_profiles = false;
                EnableProfileActions(false);
                return;
            }
            if (selected)
            {
                EnableProfileActions(true);
            }
            else
            {
                EnableProfileActions(false);
            }
            return;
        }

        if (query.empty())
        {
            auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
            {
                return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
            });
            if (active != m_profiles.end())
            {
                m_updating_profiles = true;
                ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), active)));
                m_updating_profiles = false;
                EnableProfileActions(true);
                return;
            }
        }
        EnableProfileActions(false);
    }

    std::optional<MainWindow::ProfileRow> MainWindow::ActiveProfile() const
    {
        auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
        {
            return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
        });
        if (active == m_profiles.end())
        {
            return std::nullopt;
        }
        return *active;
    }

    std::optional<MainWindow::ProfileRow> MainWindow::SelectedProfile()
    {
        auto const index = ProfilesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profiles.size())
        {
            return std::nullopt;
        }
        return m_profiles[static_cast<std::size_t>(index)];
    }

    bool MainWindow::ProfileTargetMatchesSelectedInstallation(ProfileRow const& profile) const
    {
        auto const selected = std::find_if(m_game_installations.begin(), m_game_installations.end(), [](auto const& row)
        {
            return row.selected;
        });
        if (selected == m_game_installations.end())
        {
            return profile.target_kind == "unassigned";
        }
        if (selected->identity_status == "game-validated" && selected->game_id)
        {
            return profile.target_kind == "game" && profile.target_id == selected->game_id;
        }
        return profile.target_kind == "installation"
            && profile.target_id == std::optional<std::string>{selected->id};
    }

    hstring MainWindow::ProfileTargetLabel(ProfileRow const& profile) const
    {
        if (profile.target_kind == "unassigned")
        {
            return Text(L"ProfileTargetUnassigned");
        }
        if (profile.target_kind == "installation")
        {
            auto const label = profile.target_display_name
                ? FromUtf8(*profile.target_display_name)
                : FromUtf8(profile.target_id.value_or(std::string{}));
            return Text(L"ProfileTargetInstallationPrefix") + L" " + label;
        }
        auto const label = profile.target_display_name
            ? FromUtf8(*profile.target_display_name)
            : FromUtf8(profile.target_id.value_or(std::string{}));
        return Text(L"ProfileTargetGamePrefix") + L" " + label;
    }

    void MainWindow::ClearProfileFolderSyncConflict()
    {
        m_profile_folder_sync_conflict.reset();
        ProfileFolderSyncConflictText().Text(hstring{});
        ProfileFolderSyncConflictText().Visibility(Visibility::Collapsed);
        ProfileFolderSyncResolutionPanel().Visibility(Visibility::Collapsed);
        UpdateProfileFolderSyncControls();
    }

    void MainWindow::UpdateProfileFolderSyncControls()
    {
        auto const active_profile = ActiveProfile();
        auto const selected_profile = SelectedProfile();
        auto const busy = m_profile_folder_sync_running || m_profile_mod_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_package_operation_running
            || m_catalog_package_confirmation_open;
        auto const conflict_exists = m_profile_folder_sync_conflict.has_value();
        auto const manager_available = m_core != nullptr;
        auto const conflict_matches_active = m_profile_folder_sync_conflict
            && active_profile && m_profile_folder_sync_conflict->profile_id == active_profile->id;
        SyncProfileFolderButton().IsEnabled(manager_available && active_profile.has_value() && !busy && !conflict_exists);
        UseLocalProfileCopyButton().IsEnabled(conflict_matches_active && !busy);
        UseSharedProfileCopyButton().IsEnabled(conflict_matches_active && !busy
            && m_profile_folder_sync_conflict->shared_revision.has_value()
            && m_profile_folder_sync_conflict->shared_copy.has_value());
        if (conflict_exists && !conflict_matches_active)
        {
            auto const pending_profile = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& row)
            {
                return row.id == m_profile_folder_sync_conflict->profile_id;
            });
            auto const profile_name = pending_profile == m_profiles.end()
                ? FromUtf8(m_profile_folder_sync_conflict->profile_id)
                : FromUtf8(pending_profile->name);
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncConflictOtherProfileStatus") + L" " + profile_name);
        }
        ProfileFolderSyncProgressRing().IsActive(busy);
        ProfileFolderSyncProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        ProfilesList().IsEnabled(!busy);
        CreateProfileButton().IsEnabled(manager_available && !busy);
        ImportProfileButton().IsEnabled(manager_available && !busy && !conflict_matches_active);
        EnableProfileActions(manager_available && !busy && selected_profile.has_value());
        DeleteProfileButton().IsEnabled(manager_available && !busy && selected_profile.has_value()
            && (!m_profile_folder_sync_conflict || m_profile_folder_sync_conflict->profile_id != selected_profile->id));
        RestoreProfileButton().IsEnabled(manager_available && !busy && selected_profile.has_value()
            && (!m_profile_folder_sync_conflict || m_profile_folder_sync_conflict->profile_id != selected_profile->id));

        auto const selected_installation = std::find_if(m_game_installations.begin(), m_game_installations.end(), [](auto const& row)
        {
            return row.selected && row.present;
        });
        bool target_changes{};
        bool can_unassign{};
        if (selected_profile)
        {
            can_unassign = selected_profile->target_kind != "unassigned";
            if (selected_installation != m_game_installations.end())
            {
                auto const game_target = selected_installation->identity_status == "game-validated"
                    && selected_installation->game_id.has_value();
                auto const target_kind = game_target ? std::string{"game"} : std::string{"installation"};
                auto const target_id = game_target ? *selected_installation->game_id : selected_installation->id;
                ChangeProfileTargetButton().Content(winrt::box_value(Text(game_target
                    ? L"ProfileAssignToSelectedGameButton"
                    : L"ProfileAssignToSelectedInstallationButton")));
                target_changes = selected_profile->target_kind != target_kind
                    || selected_profile->target_id != std::optional<std::string>{target_id};
            }
            else
            {
                ChangeProfileTargetButton().Content(winrt::box_value(Text(L"ProfileAssignToSelectedInstallationButton")));
            }
        }
        ChangeProfileTargetButton().IsEnabled(manager_available && !busy && selected_profile.has_value()
            && selected_installation != m_game_installations.end() && target_changes);
        MoveProfileToUnassignedButton().IsEnabled(manager_available && !busy && can_unassign);
    }

    void MainWindow::BeginProfileFolderSync(
        std::string profile_id,
        std::string folder_path,
        std::optional<std::string> resolution)
    {
        if (!m_core || m_profile_folder_sync_running || profile_id.empty() || folder_path.empty())
        {
            return;
        }
        if (!resolution)
        {
            ClearProfileFolderSyncConflict();
        }
        auto const profile = std::find_if(m_profiles.begin(), m_profiles.end(), [&profile_id](auto const& row)
        {
            return row.id == profile_id;
        });
        if (profile == m_profiles.end())
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            return;
        }
        m_profile_folder_sync_running = true;
        ProfileFolderSyncStatusText().Text(Text(resolution ? L"ProfileFolderSyncResolvingStatus" : L"ProfileFolderSyncRunningStatus"));
        UpdateProfileFolderSyncControls();
        ProfileFolderSyncAsync(std::move(profile_id), std::move(folder_path), std::move(resolution), profile->revision);
    }

    winrt::fire_and_forget MainWindow::ProfileFolderSyncAsync(
        std::string profile_id,
        std::string folder_path,
        std::optional<std::string> resolution,
        std::uint64_t local_revision)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(resolution ? L"resolve-profile-folder-sync" : L"sync-profile-folder");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"folder_path", JsonValue::CreateStringValue(FromUtf8(folder_path)));
        if (resolution)
        {
            JsonObject choice;
            choice.Insert(L"type", JsonValue::CreateStringValue(FromUtf8(*resolution)));
            command.Insert(L"resolution", choice);
        }

        hstring error_message;
        std::string outcome;
        std::optional<std::uint64_t> shared_revision;
        std::optional<std::uint64_t> pulled_local_revision;
        std::string local_copy;
        std::optional<std::string> shared_copy;
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile_id = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const sync = result.GetNamedObject(L"sync", nullptr);
            if (returned_profile_id == profile_id && sync)
            {
                outcome = Utf8(sync.GetNamedString(L"status", L""));
                shared_revision = TryGetUnsigned(sync, L"shared_revision");
                pulled_local_revision = TryGetUnsigned(sync, L"local_revision");
                auto const shared_revision_value = sync.GetNamedValue(L"shared_revision", nullptr);
                auto const shared_revision_valid = shared_revision_value
                    && (shared_revision_value.ValueType() == JsonValueType::Null
                        || (shared_revision_value.ValueType() == JsonValueType::Number && shared_revision.has_value()));
                if (outcome == "conflict")
                {
                    local_copy = Utf8(sync.GetNamedString(L"local_copy", L""));
                    auto const shared_copy_value = sync.GetNamedValue(L"shared_copy", nullptr);
                    auto const shared_copy_valid = shared_copy_value
                        && (shared_copy_value.ValueType() == JsonValueType::Null
                            || shared_copy_value.ValueType() == JsonValueType::String);
                    if (shared_copy_value && shared_copy_value.ValueType() == JsonValueType::String)
                    {
                        auto path = Utf8(shared_copy_value.GetString());
                        if (!path.empty()) shared_copy = std::move(path);
                    }
                    valid_result = shared_revision_valid && shared_copy_valid && !local_copy.empty();
                }
                else
                {
                    valid_result = shared_revision_valid && shared_revision.has_value()
                        && (outcome == "published" || outcome == "pulled" || outcome == "unchanged");
                    if (outcome == "pulled") valid_result = valid_result && pulled_local_revision.has_value();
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
        m_profile_folder_sync_running = false;
        if (!error_message.empty())
        {
            ProfileFolderSyncStatusText().Text(
                Text(resolution ? L"ProfileFolderSyncResolveFailedStatus" : L"ProfileFolderSyncFailedStatus")
                + L" " + error_message);
            UpdateProfileFolderSyncControls();
            co_return;
        }
        if (!valid_result)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncInvalidResponseStatus"));
            UpdateProfileFolderSyncControls();
            co_return;
        }

        RefreshProfiles();
        if (outcome == "conflict")
        {
            m_profile_folder_sync_conflict = ProfileFolderSyncConflict{
                profile_id,
                folder_path,
                local_revision,
                shared_revision,
                local_copy,
                shared_copy
            };
            auto const shared_revision_text = shared_revision
                ? to_hstring(*shared_revision) : Text(L"ProfileFolderSyncNoSharedRevisionValue");
            auto const shared_copy_text = shared_copy
                ? FromUtf8(*shared_copy) : Text(L"ProfileFolderSyncSharedCopyUnavailableValue");
            auto const shared_resolution_note = shared_revision
                ? hstring{} : Text(L"ProfileFolderSyncSharedResolutionUnavailableValue");
            auto conflict_details =
                Text(L"ProfileFolderSyncConflictDescription") + L"\n"
                + Text(L"ProfileFolderSyncProfileLabel") + L": " + FromUtf8(profile_id) + L"\n"
                + Text(L"ProfileFolderSyncFolderLabel") + L": " + FromUtf8(folder_path) + L"\n"
                + Text(L"ProfileFolderSyncLocalRevisionLabel") + L": " + to_hstring(local_revision) + L"\n"
                + Text(L"ProfileFolderSyncSharedRevisionLabel") + L": " + shared_revision_text + L"\n"
                + Text(L"ProfileFolderSyncLocalCopyLabel") + L":\n" + FromUtf8(local_copy) + L"\n"
                + Text(L"ProfileFolderSyncSharedCopyLabel") + L":\n" + shared_copy_text;
            if (!shared_resolution_note.empty())
            {
                conflict_details = conflict_details + L"\n" + shared_resolution_note;
            }
            ProfileFolderSyncConflictText().Text(conflict_details);
            ProfileFolderSyncConflictText().Visibility(Visibility::Visible);
            ProfileFolderSyncResolutionPanel().Visibility(Visibility::Visible);
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncConflictStatus"));
        }
        else
        {
            ClearProfileFolderSyncConflict();
            auto status = Text(L"ProfileFolderSyncInvalidResponseStatus");
            if (outcome == "published")
            {
                status = resolution == std::optional<std::string>{"use-local"}
                    ? Text(L"ProfileFolderSyncLocalPublishedStatus")
                    : resolution == std::optional<std::string>{"use-shared"}
                        ? Text(L"ProfileFolderSyncSharedAppliedStatus")
                        : Text(L"ProfileFolderSyncPublishedStatus");
                if (shared_revision) status = status + L" " + to_hstring(*shared_revision);
            }
            else if (outcome == "pulled" && shared_revision && pulled_local_revision)
            {
                status = Text(L"ProfileFolderSyncPulledStatus") + L" " + to_hstring(*shared_revision)
                    + L" · " + Text(L"ProfileFolderSyncLocalRevisionLabel") + L" " + to_hstring(*pulled_local_revision);
            }
            else if (outcome == "unchanged" && shared_revision)
            {
                status = Text(L"ProfileFolderSyncUnchangedStatus") + L" " + to_hstring(*shared_revision);
            }
            ProfileFolderSyncStatusText().Text(status);
        }
        UpdateProfileFolderSyncControls();
    }

    void MainWindow::SyncProfileFolder_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core || m_profile_folder_sync_running)
        {
            return;
        }
        auto const profile = ActiveProfile();
        if (!profile)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            return;
        }
        try
        {
            auto const selected_folder = ShowPickFolder(Text(L"ProfileFolderSyncPickerTitle"));
            if (!selected_folder)
            {
                return;
            }
            BeginProfileFolderSync(profile->id, Utf8(*selected_folder), std::nullopt);
        }
        catch (hresult_error const& error)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncFailedStatus") + L" " + error.message());
        }
    }

    winrt::fire_and_forget MainWindow::ResolveProfileFolderSync_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_profile_folder_sync_running || !m_profile_folder_sync_conflict)
        {
            co_return;
        }
        auto const conflict = *m_profile_folder_sync_conflict;
        auto const active_profile = ActiveProfile();
        if (!active_profile || active_profile->id != conflict.profile_id)
        {
            ProfileFolderSyncStatusText().Text(Text(L"ProfileFolderSyncProfileUnavailableStatus"));
            co_return;
        }
        auto const resolution = Utf8(unbox_value<hstring>(sender.as<Button>().Tag()));
        if (resolution != "use-local" && (resolution != "use-shared"
            || !conflict.shared_revision || !conflict.shared_copy))
        {
            co_return;
        }

        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        auto const use_local = resolution == "use-local";
        confirm.Title(winrt::box_value(Text(use_local ? L"ProfileFolderSyncUseLocalTitle" : L"ProfileFolderSyncUseSharedTitle")));
        confirm.Content(winrt::box_value(Text(use_local ? L"ProfileFolderSyncUseLocalDescription" : L"ProfileFolderSyncUseSharedDescription")
            + L"\n\n" + Text(L"ProfileFolderSyncFolderLabel") + L": " + FromUtf8(conflict.folder_path)));
        confirm.PrimaryButtonText(Text(use_local ? L"UseLocalProfileCopyButton.Content" : L"UseSharedProfileCopyButton.Content"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
        {
            co_return;
        }
        auto const latest_profile = ActiveProfile();
        if (!latest_profile || latest_profile->id != conflict.profile_id
            || !m_profile_folder_sync_conflict
            || m_profile_folder_sync_conflict->folder_path != conflict.folder_path)
        {
            co_return;
        }
        BeginProfileFolderSync(conflict.profile_id, conflict.folder_path, resolution);
    }

    void MainWindow::BeginProfileModsRefresh()
    {
        if (!m_core)
        {
            ProfileModsStatusText().Text(Text(L"CoreUnavailableStatus"));
            UpdateProfileModControls();
            return;
        }
        auto const profile = ActiveProfile();
        if (!profile)
        {
            ProfileModsContextText().Text(Text(L"NoActiveProfileStatus"));
            ++m_profile_mod_generation;
            m_profile_mods.clear();
            m_profile_mods_profile_id.clear();
            m_profile_mods_revision = 0;
            m_profile_mod_refresh_notice = {};
            m_updating_profile_mods = true;
            ProfileModsList().Items().Clear();
            m_updating_profile_mods = false;
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            ProfileModsStatusText().Text(Text(L"ProfileModsNoActiveProfileStatus"));
            ConfigurationProfileContextText().Text(Text(L"ConfigurationNoActiveProfileStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationProfileChangedStatus"));
            }
            RebuildConfigurationList();
            m_profile_mods_loading = false;
            UpdateProfileModControls();
            return;
        }

        ProfileModsContextText().Text(Text(L"ActiveProfilePrefix") + L" " + FromUtf8(profile->name)
            + L" · " + Text(L"ProfileRevisionLabel") + L" " + to_hstring(profile->revision));

        auto const generation = ++m_profile_mod_generation;
        m_profile_mods_loading = true;
        UpdateProfileModControls();
        ProfileModsStatusText().Text(Text(L"ProfileModsLoadingStatus"));
        RefreshProfileModsAsync(profile->id, generation);
    }

    void MainWindow::ManageProfilesFromMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RequestNavigationToPage(L"profiles");
    }

    winrt::fire_and_forget MainWindow::RefreshProfileModsAsync(std::string profile_id, std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"list-profile-mods");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        hstring error_message;
        std::vector<ProfileModRow> rows;
        std::map<std::string, std::string> profile_update_plan_sha256;
        std::uint64_t revision{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile_id = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const raw_revision = result.GetNamedNumber(L"revision", -1.0);
            auto const mods = TryGetArray(result, L"mods");
            if (returned_profile_id == profile_id && std::isfinite(raw_revision) && raw_revision >= 0.0
                && std::floor(raw_revision) == raw_revision
                && raw_revision < static_cast<double>(std::numeric_limits<std::int64_t>::max()) && mods)
            {
                revision = static_cast<std::uint64_t>(raw_revision);
                rows.reserve(mods->Size());
                bool valid_rows = true;
                for (std::uint32_t index = 0; index < mods->Size(); ++index)
                {
                    auto const value = mods->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        valid_rows = false;
                        break;
                    }
                    auto const mod = value.GetObject();
                    ProfileModRow row;
                    row.package_id = Utf8(mod.GetNamedString(L"package_id", L""));
                    row.version = Utf8(mod.GetNamedString(L"version", L""));
                    auto const enabled_value = mod.GetNamedValue(L"enabled", nullptr);
                    auto const source_value = mod.GetNamedObject(L"source", nullptr);
                    auto const dependencies = TryGetArray(mod, L"dependencies");
                    auto const config_override_value = mod.GetNamedValue(L"has_config_override", nullptr);
                    auto const config_json_value = mod.GetNamedValue(L"config_json", nullptr);
                    if (row.package_id.empty() || row.version.empty() || !enabled_value
                        || enabled_value.ValueType() != JsonValueType::Boolean || !source_value || !dependencies
                        || !config_override_value || config_override_value.ValueType() != JsonValueType::Boolean
                        || !config_json_value || config_json_value.ValueType() != JsonValueType::String)
                    {
                        valid_rows = false;
                        break;
                    }
                    row.enabled = enabled_value.GetBoolean();
                    row.has_config_override = config_override_value.GetBoolean();
                    row.config_json = Utf8(config_json_value.GetString());
                    JsonValue parsed_config{ nullptr };
                    if (row.config_json.size() > MaxProfileConfigBytes
                        || !JsonValue::TryParse(config_json_value.GetString(), parsed_config))
                    {
                        valid_rows = false;
                        break;
                    }

                    auto const kind = Utf8(source_value.GetNamedString(L"kind", L""));
                    std::optional<std::string> source_catalog_id;
                    if (kind == "local")
                    {
                        auto const filename = Utf8(source_value.GetNamedString(L"original_filename", L""));
                        auto const sha256 = Utf8(source_value.GetNamedString(L"sha256", L""));
                        if (filename.empty() || !IsSha256Hex(sha256))
                        {
                            valid_rows = false;
                            break;
                        }
                        row.source = "local\n" + filename + "\n" + sha256;
                    }
                    else if (kind == "catalog")
                    {
                        auto const catalog_id = Utf8(source_value.GetNamedString(L"catalog_id", L""));
                        if (catalog_id.empty())
                        {
                            valid_rows = false;
                            break;
                        }
                        source_catalog_id = catalog_id;
                        row.source = "catalog\n" + catalog_id;
                    }
                    else
                    {
                        valid_rows = false;
                        break;
                    }

                    for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                    {
                        auto const dependency = dependencies->GetAt(dependency_index);
                        if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                        {
                            valid_rows = false;
                            break;
                        }
                        if (!row.dependencies.empty()) row.dependencies += ", ";
                        row.dependencies += Utf8(dependency.GetString());
                    }
                    if (!valid_rows) break;

                    auto const read_optional_string = [&mod, &valid_rows](wchar_t const* name) -> std::optional<std::string>
                    {
                        auto const value = mod.GetNamedValue(name, nullptr);
                        if (!value)
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        if (value.ValueType() == JsonValueType::Null)
                        {
                            return std::nullopt;
                        }
                        if (value.ValueType() != JsonValueType::String || value.GetString().empty())
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        return Utf8(value.GetString());
                    };
                    row.pinned_version = read_optional_string(L"pinned_version");
                    row.ignored_version = read_optional_string(L"ignored_version");
                    if (!valid_rows) break;

                    auto const raw_candidate = mod.GetNamedValue(L"update_candidate", nullptr);
                    if (!raw_candidate)
                    {
                        valid_rows = false;
                        break;
                    }
                    if (!source_catalog_id)
                    {
                        if (raw_candidate.ValueType() != JsonValueType::Null)
                        {
                            valid_rows = false;
                            break;
                        }
                    }
                    else
                    {
                        if (raw_candidate.ValueType() != JsonValueType::Object)
                        {
                            valid_rows = false;
                            break;
                        }
                        auto const candidate_json = raw_candidate.GetObject();
                        ProfileModUpdateCandidate candidate;
                        auto const candidate_catalog_id = TryGetString(candidate_json, L"catalog_id");
                        auto const candidate_package_id = TryGetString(candidate_json, L"package_id");
                        auto const current_version = TryGetString(candidate_json, L"current_version");
                        auto const candidate_status = TryGetString(candidate_json, L"status");
                        auto const cache_freshness = TryGetString(candidate_json, L"cache_freshness");
                        auto const dependency_count_value = candidate_json.GetNamedValue(L"dependency_count", nullptr);
                        auto const artifact_value = candidate_json.GetNamedValue(L"artifact", nullptr);
                        auto const release_notes_value = candidate_json.GetNamedValue(L"release_notes", nullptr);
                        auto const freshness_is_valid = cache_freshness
                            && (*cache_freshness == L"fresh" || *cache_freshness == L"stale"
                                || *cache_freshness == L"clock-skew" || *cache_freshness == L"missing");
                        auto const status_is_valid = candidate_status
                            && (*candidate_status == L"available" || *candidate_status == L"up-to-date"
                                || *candidate_status == L"ignored" || *candidate_status == L"pinned"
                                || *candidate_status == L"blocked" || *candidate_status == L"metadata-unavailable");
                        if (!candidate_catalog_id || Utf8(*candidate_catalog_id) != *source_catalog_id
                            || !candidate_package_id || Utf8(*candidate_package_id) != row.package_id
                            || !current_version || Utf8(*current_version) != row.version
                            || !status_is_valid || !freshness_is_valid)
                        {
                            valid_rows = false;
                            break;
                        }
                        candidate.catalog_id = Utf8(*candidate_catalog_id);
                        candidate.package_id = Utf8(*candidate_package_id);
                        candidate.current_version = Utf8(*current_version);
                        candidate.status = Utf8(*candidate_status);
                        candidate.cache_freshness = Utf8(*cache_freshness);

                        auto const read_candidate_string = [&valid_rows](JsonObject const& object, wchar_t const* field)
                            -> std::optional<std::string>
                        {
                            auto const value = object.GetNamedValue(field, nullptr);
                            if (!value || value.ValueType() == JsonValueType::Null)
                            {
                                return std::nullopt;
                            }
                            if (value.ValueType() != JsonValueType::String || value.GetString().empty())
                            {
                                valid_rows = false;
                                return std::nullopt;
                            }
                            return Utf8(value.GetString());
                        };
                        auto const candidate_version = read_candidate_string(candidate_json, L"candidate_version");
                        (void)read_candidate_string(candidate_json, L"ignored_version");
                        auto const plan_sha256 = read_candidate_string(candidate_json, L"plan_sha256");
                        if (!valid_rows) break;
                        candidate.candidate_version = candidate_version;
                        candidate.reason_code = read_candidate_string(candidate_json, L"reason_code").value_or("");
                        if (!valid_rows) break;
                        static std::set<std::string> const valid_reason_codes{
                            "source-not-configured", "source-disabled", "catalog-refresh-required",
                            "invalid-installed-version", "invalid-pinned-version", "pinned-version-unavailable",
                            "platform-target-unavailable", "artifact-unavailable", "dependency-plan-blocked"
                        };
                        if (!candidate.reason_code.empty() && !valid_reason_codes.contains(candidate.reason_code))
                        {
                            valid_rows = false;
                            break;
                        }
                        if (release_notes_value && release_notes_value.ValueType() == JsonValueType::String)
                        {
                            candidate.release_notes = Utf8(release_notes_value.GetString());
                        }

                        if (dependency_count_value)
                        {
                            if (dependency_count_value.ValueType() != JsonValueType::Number)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const count = TryGetNonnegativeInteger(candidate_json, L"dependency_count");
                            if (!count)
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.dependency_count = *count;
                        }
                        if (artifact_value && artifact_value.ValueType() != JsonValueType::Null)
                        {
                            if (artifact_value.ValueType() != JsonValueType::Object)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const artifact_json = artifact_value.GetObject();
                            auto const filename = TryGetString(artifact_json, L"filename");
                            auto const size_bytes = TryGetPositiveInteger(artifact_json, L"size_bytes");
                            auto const sha256 = TryGetString(artifact_json, L"sha256");
                            if (!filename || filename->empty() || !size_bytes || !sha256 || !IsSha256Hex(Utf8(*sha256)))
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.artifact = ProfileModUpdateArtifact{
                                Utf8(*filename), *size_bytes, Utf8(*sha256)
                            };
                        }
                        if (release_notes_value && release_notes_value.ValueType() != JsonValueType::Null
                            && release_notes_value.ValueType() != JsonValueType::String)
                        {
                            valid_rows = false;
                            break;
                        }
                        if (candidate.status == "available"
                            && (!candidate.candidate_version || !candidate.dependency_count
                                || !candidate.artifact || !plan_sha256 || !IsSha256Hex(*plan_sha256)))
                        {
                            valid_rows = false;
                            break;
                        }
                        if (candidate.status == "available")
                        {
                            profile_update_plan_sha256.emplace(row.package_id, *plan_sha256);
                        }
                        if (candidate.status == "ignored" && !candidate.candidate_version)
                        {
                            valid_rows = false;
                            break;
                        }
                        row.update_candidate = std::move(candidate);
                    }

                    auto const raw_order_value = mod.GetNamedValue(L"load_order_index", nullptr);
                    if (!raw_order_value)
                    {
                        valid_rows = false;
                        break;
                    }
                    if (raw_order_value.ValueType() == JsonValueType::Number)
                    {
                        auto const raw_order = raw_order_value.GetNumber();
                        if (std::isfinite(raw_order) && raw_order >= 0.0
                            && std::floor(raw_order) == raw_order
                            && raw_order < static_cast<double>(std::numeric_limits<std::int64_t>::max()))
                        {
                            row.load_order_index = static_cast<std::uint64_t>(raw_order);
                        }
                        else
                        {
                            valid_rows = false;
                            break;
                        }
                    }
                    else if (raw_order_value.ValueType() != JsonValueType::Null)
                    {
                        valid_rows = false;
                        break;
                    }
                    rows.emplace_back(std::move(row));
                }
                valid_result = valid_rows;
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
        if (generation != m_profile_mod_generation)
        {
            co_return;
        }
        m_profile_mods_loading = false;
        if (!error_message.empty())
        {
            m_profile_mods.clear();
            m_profile_mods_profile_id.clear();
            m_updating_profile_mods = true;
            ProfileModsList().Items().Clear();
            m_updating_profile_mods = false;
            auto status = Text(L"ProfileModsLoadFailedStatus") + L" " + error_message;
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }
        if (!valid_result)
        {
            m_profile_mods.clear();
            m_profile_mods_profile_id.clear();
            m_updating_profile_mods = true;
            ProfileModsList().Items().Clear();
            m_updating_profile_mods = false;
            auto status = Text(L"ProfileModsInvalidResponseStatus");
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }

        auto const previous_revision = m_profile_mods_revision;
        auto const previous_profile_id = m_profile_mods_profile_id;
        m_profile_mods = std::move(rows);
        m_profile_mods_profile_id = std::move(profile_id);
        m_profile_mods_revision = revision;
        if (m_configuration_dirty
            && (m_configuration_profile_id != m_profile_mods_profile_id
                || m_configuration_revision != m_profile_mods_revision
                || (previous_revision != 0 && previous_revision != revision && previous_profile_id != m_profile_mods_profile_id)))
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
        }
        m_updating_profile_mods = true;
        ProfileModsList().Items().Clear();
        for (auto const& mod : m_profile_mods)
        {
            auto source_kind = mod.source.substr(0, mod.source.find('\n'));
            auto source = source_kind == "local" ? Text(L"ProfileModSourceLocal")
                : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");
            auto display = FromUtf8(mod.package_id) + L" · " + FromUtf8(mod.version)
                + L" · " + Text(mod.enabled ? L"ProfileModEnabledInProfile" : L"ProfileModDisabledInProfile")
                + L" · " + source;
            if (mod.load_order_index)
            {
                display = display + L" · " + Text(L"ProfileModLoadOrderLabel") + L" " + to_hstring(*mod.load_order_index + 1);
            }

            StackPanel item_content;
            item_content.Spacing(4);
            TextBlock title;
            title.Text(display);
            title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            title.TextWrapping(TextWrapping::Wrap);
            item_content.Children().Append(title);

            TextBlock update_status;
            update_status.Text(mod.update_candidate
                ? FormatProfileModUpdateStatus(*mod.update_candidate)
                : Text(L"ProfileModLocalUpdateUnavailableStatus"));
            update_status.TextWrapping(TextWrapping::Wrap);
            item_content.Children().Append(update_status);

            if (mod.update_candidate && mod.update_candidate->status == "available"
                && mod.update_candidate->candidate_version)
            {
                Button update_button;
                update_button.Content(winrt::box_value(Text(L"ProfileModUpdateButton")));
                update_button.Tag(box_value(FromUtf8(mod.package_id)));
                AutomationProperties::SetName(update_button,
                    Text(L"ProfileModUpdateButtonAutomationName") + L" " + FromUtf8(mod.package_id)
                    + L" " + FromUtf8(*mod.update_candidate->candidate_version));
                update_button.HorizontalAlignment(HorizontalAlignment::Left);
                update_button.Click({ this, &MainWindow::ProfileModUpdate_Click });
                item_content.Children().Append(update_button);
            }

            ListViewItem item;
            item.Content(item_content);
            if (auto const plan = profile_update_plan_sha256.find(mod.package_id);
                plan != profile_update_plan_sha256.end())
            {
                item.Tag(box_value(FromUtf8(plan->second)));
            }
            ProfileModsList().Items().Append(item);
        }
        m_updating_profile_mods = false;
        ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
        ApplyProfileModsFilter();
        auto status = m_profile_mods.empty()
            ? Text(L"ProfileModsEmptyStatus")
            : Text(L"ProfileModsLoadedStatus") + L" " + to_hstring(m_profile_mods.size());
        if (!m_profile_mod_refresh_notice.empty())
        {
            status = m_profile_mod_refresh_notice + L"\n" + status;
            m_profile_mod_refresh_notice = {};
        }
        ProfileModsStatusText().Text(status);
        auto const active_profile = ActiveProfile();
        ConfigurationProfileContextText().Text(active_profile
            ? Text(L"ConfigurationActiveProfilePrefix") + L" " + FromUtf8(active_profile->name)
            : Text(L"ConfigurationNoActiveProfileStatus"));
        RebuildConfigurationList();
        UpdateProfileModControls();
    }

    void MainWindow::UpdateProfileModControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_profile_mod_update_confirmation_open || m_catalog_operation_running
            || m_catalog_package_operation_running || m_catalog_package_confirmation_open;
        auto const selection_index = ProfileModsList().SelectedIndex();
        auto const has_selection = profile_loaded && selection_index >= 0
            && static_cast<std::size_t>(selection_index) < m_profile_mods.size();
        auto const available_update_count = std::count_if(m_profile_mods.begin(), m_profile_mods.end(), [](auto const& mod)
        {
            return mod.update_candidate && mod.update_candidate->status == "available";
        });
        ImportLocalPackageButton().IsEnabled(profile_loaded && !busy);
        RefreshProfileModsButton().IsEnabled(profile.has_value() && !busy);
        UpdateAllProfileModsButton().IsEnabled(profile_loaded && available_update_count > 0 && !busy);
        ProfileModsList().IsEnabled(profile_loaded && !busy);
        ProfilesList().IsEnabled(!m_profile_mod_operation_running
            && !m_profile_mod_update_confirmation_open && !m_profile_folder_sync_running);
        ProfileModVersionBox().IsEnabled(profile_loaded && has_selection && !busy);
        ToggleProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        PinProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ClearProfileModPinButton().IsEnabled(profile_loaded && has_selection && !busy);
        IgnoreProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ClearProfileModIgnoreButton().IsEnabled(profile_loaded && has_selection && !busy);
        RemoveProfileModButton().IsEnabled(profile_loaded && has_selection && !busy);
        ProfileModsProgressRing().IsActive(busy);
        ProfileModsProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
        UpdateConfigurationControls();
        UpdateCatalogReleaseControls();
        UpdateCatalogControls();
        UpdateProfileFolderSyncControls();
    }

    hstring MainWindow::FormatProfileModUpdateStatus(ProfileModUpdateCandidate const& candidate) const
    {
        auto const status = candidate.status == "available" ? Text(L"ProfileModUpdateAvailableLabel")
            : candidate.status == "up-to-date" ? Text(L"ProfileModUpdateUpToDateLabel")
            : candidate.status == "ignored" ? Text(L"ProfileModUpdateIgnoredLabel")
            : candidate.status == "pinned" ? Text(L"ProfileModUpdatePinnedLabel")
            : candidate.status == "blocked" ? Text(L"ProfileModUpdateBlockedLabel")
            : candidate.status == "metadata-unavailable" ? Text(L"ProfileModUpdateMetadataUnavailableLabel")
            : Text(L"ProfileModUpdateUnknownLabel");
        auto const freshness = candidate.cache_freshness == "fresh" ? Text(L"CatalogFreshnessFresh")
            : candidate.cache_freshness == "stale" ? Text(L"CatalogFreshnessStale")
            : candidate.cache_freshness == "clock-skew" ? Text(L"CatalogFreshnessClockSkew")
            : candidate.cache_freshness == "missing" ? Text(L"CatalogFreshnessMissing")
            : Text(L"CatalogFreshnessUnknown");
        auto details = status + L" · " + Text(L"ProfileModUpdateCacheLabel") + L": " + freshness;
        if (candidate.candidate_version)
        {
            details = details + L" · " + Text(L"ProfileModUpdateCandidateVersionLabel") + L" "
                + FromUtf8(*candidate.candidate_version);
        }
        if (candidate.dependency_count)
        {
            details = details + L" · " + Text(L"ProfileModUpdateDependenciesLabel") + L" "
                + to_hstring(*candidate.dependency_count);
        }
        if (candidate.artifact)
        {
            details = details + L" · " + FromUtf8(candidate.artifact->filename)
                + L" · " + Text(L"CatalogArtifactSizeLabel") + L" "
                + to_hstring(candidate.artifact->size_bytes);
        }
        if (!candidate.reason_code.empty())
        {
            auto const reason = candidate.reason_code == "source-not-configured"
                ? Text(L"ProfileModUpdateReasonSourceNotConfigured")
                : candidate.reason_code == "source-disabled" ? Text(L"ProfileModUpdateReasonSourceDisabled")
                : candidate.reason_code == "catalog-refresh-required" ? Text(L"ProfileModUpdateReasonRefreshRequired")
                : candidate.reason_code == "invalid-installed-version" ? Text(L"ProfileModUpdateReasonInvalidInstalledVersion")
                : candidate.reason_code == "invalid-pinned-version" ? Text(L"ProfileModUpdateReasonInvalidPinnedVersion")
                : candidate.reason_code == "pinned-version-unavailable" ? Text(L"ProfileModUpdateReasonPinnedUnavailable")
                : candidate.reason_code == "platform-target-unavailable" ? Text(L"ProfileModUpdateReasonPlatformUnavailable")
                : candidate.reason_code == "artifact-unavailable" ? Text(L"ProfileModUpdateReasonArtifactUnavailable")
                : Text(L"ProfileModUpdateReasonDependencyBlocked");
            details = details + L"\n" + reason;
        }
        return details;
    }

    void MainWindow::SetProfileModOperationBusy(bool busy)
    {
        m_profile_mod_operation_running = busy;
        UpdateProfileModControls();
    }

    void MainWindow::RebuildConfigurationList()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        m_updating_configuration_list = true;
        ConfigurationModsList().Items().Clear();
        int selected_index = -1;
        if (profile_loaded)
        {
            for (std::size_t index = 0; index < m_profile_mods.size(); ++index)
            {
                auto const& mod = m_profile_mods[index];
                auto display = FromUtf8(mod.package_id) + L" · " + FromUtf8(mod.version) + L" · "
                    + Text(mod.has_config_override ? L"ConfigurationOverrideSavedLabel" : L"ConfigurationDefaultLabel");
                ConfigurationModsList().Items().Append(box_value(display));
                if (!m_configuration_package_id.empty() && mod.package_id == m_configuration_package_id)
                {
                    selected_index = static_cast<int>(index);
                }
            }
            if (selected_index < 0 && !m_configuration_dirty && !m_configuration_stale && !m_profile_mods.empty())
            {
                selected_index = 0;
            }
        }
        if (selected_index >= 0)
        {
            ConfigurationModsList().SelectedIndex(selected_index);
        }
        else
        {
            ConfigurationModsList().SelectedIndex(-1);
        }
        m_updating_configuration_list = false;

        if (!profile_loaded)
        {
            if (!m_configuration_dirty && !m_configuration_stale)
            {
                m_configuration_package_id.clear();
                m_configuration_profile_id.clear();
                m_configuration_baseline_json.clear();
                m_configuration_revision = 0;
                m_configuration_has_override = false;
                m_configuration_size_valid = true;
                m_updating_configuration_editor = true;
                ConfigurationJsonEditor().Text(hstring{});
                m_updating_configuration_editor = false;
                ConfigurationSelectionStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
            }
            UpdateConfigurationControls();
            return;
        }

        if (m_configuration_dirty || m_configuration_stale)
        {
            if (m_configuration_profile_id != profile->id
                || (m_configuration_dirty && m_configuration_revision != m_profile_mods_revision))
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
            }
        }
        else if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < m_profile_mods.size())
        {
            LoadProfileConfiguration(m_profile_mods[static_cast<std::size_t>(selected_index)]);
        }
        else
        {
            m_configuration_package_id.clear();
            m_configuration_profile_id = profile->id;
            m_configuration_baseline_json.clear();
            m_configuration_revision = m_profile_mods_revision;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            ConfigurationSelectionStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationNoPackagesStatus"));
        }
        UpdateConfigurationControls();
    }

    void MainWindow::LoadProfileConfiguration(ProfileModRow const& mod)
    {
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id)
        {
            return;
        }
        m_configuration_package_id = mod.package_id;
        m_configuration_profile_id = profile->id;
        m_configuration_revision = m_profile_mods_revision;
        m_configuration_baseline_json = mod.config_json;
        m_configuration_has_override = mod.has_config_override;
        m_configuration_size_valid = mod.config_json.size() <= MaxProfileConfigBytes;
        m_configuration_dirty = false;
        m_configuration_stale = false;
        m_updating_configuration_editor = true;
        ConfigurationJsonEditor().Text(FromUtf8(mod.config_json));
        m_updating_configuration_editor = false;
        ConfigurationSelectionStatusText().Text(Text(L"ConfigurationSelectedPackagePrefix") + L" "
            + FromUtf8(mod.package_id) + L" · "
            + Text(mod.has_config_override ? L"ConfigurationOverrideSavedLabel" : L"ConfigurationDefaultLabel"));
        ConfigurationEditorStatusText().Text(Text(mod.has_config_override
            ? L"ConfigurationOverrideStatus" : L"ConfigurationDefaultStatus"));
        UpdateConfigurationControls();
    }

    void MainWindow::SelectConfigurationPackage(std::string const& package_id)
    {
        auto const found = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&package_id](auto const& mod)
        {
            return mod.package_id == package_id;
        });
        if (found == m_profile_mods.end())
        {
            m_configuration_package_id.clear();
            m_configuration_profile_id.clear();
            m_configuration_baseline_json.clear();
            m_configuration_revision = 0;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_configuration_dirty = false;
            m_configuration_stale = false;
            m_updating_configuration_list = true;
            ConfigurationModsList().SelectedIndex(-1);
            m_updating_configuration_list = false;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            ConfigurationSelectionStatusText().Text(Text(L"ConfigurationPackageNotInProfileStatus"));
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationPackageNotInProfileStatus"));
            UpdateConfigurationControls();
            return;
        }
        auto const index = static_cast<int>(std::distance(m_profile_mods.begin(), found));
        m_updating_configuration_list = true;
        ConfigurationModsList().SelectedIndex(index);
        m_updating_configuration_list = false;
        LoadProfileConfiguration(*found);
    }

    winrt::fire_and_forget MainWindow::EditConfigFields_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || !EditConfigFields().IsEnabled() || !ValidateConfigurationEditor()) co_return;
        auto const draft = ConfigurationJsonEditor().Text();
        auto const package = m_configuration_package_id;
        auto const profile = m_configuration_profile_id;
        try
        {
            auto command = MakeCommand(L"config-fields");
            command.Insert(L"config_json", JsonValue::CreateStringValue(draft));
            auto const fields = m_core->Request(command).GetObject().GetNamedArray(L"fields");
            StackPanel rows;
            rows.Spacing(8);
            for (std::uint32_t i = 0; i < fields.Size(); ++i)
            {
                auto const field = fields.GetObjectAt(i);
                auto const name = field.GetNamedString(L"name");
                auto const value = field.GetNamedString(L"value");
                if (field.GetNamedString(L"kind") == L"boolean")
                {
                    ToggleSwitch toggle;
                    toggle.Header(box_value(name));
                    toggle.IsOn(value == L"true");
                    rows.Children().Append(toggle);
                }
                else
                {
                    TextBox input;
                    input.Header(box_value(name));
                    input.Text(value);
                    rows.Children().Append(input);
                }
            }
            ScrollViewer scroll;
            scroll.Content(rows);
            scroll.MaxHeight(420);
            ContentDialog dialog;
            dialog.XamlRoot(MainRoot().XamlRoot());
            dialog.Title(EditConfigFields().Content());
            dialog.Content(scroll);
            dialog.PrimaryButtonText(Text(L"ConfigApplyFields"));
            dialog.CloseButtonText(Text(L"CancelButton"));
            while ((co_await dialog.ShowAsync()) == ContentDialogResult::Primary)
            {
                if (draft != ConfigurationJsonEditor().Text() || package != m_configuration_package_id
                    || profile != m_configuration_profile_id || !EditConfigFields().IsEnabled()) co_return;
                JsonArray values;
                for (auto const& row : rows.Children())
                {
                    if (auto toggle = row.try_as<ToggleSwitch>())
                        values.Append(JsonValue::CreateStringValue(toggle.IsOn() ? L"true" : L"false"));
                    else
                        values.Append(JsonValue::CreateStringValue(row.as<TextBox>().Text()));
                }
                command.Insert(L"values", values);
                try
                {
                    auto const result = m_core->Request(command).GetObject();
                    ConfigurationJsonEditor().Text(result.GetNamedString(L"config_json"));
                    co_return;
                }
                catch (...)
                {
                    dialog.Title(winrt::box_value(Text(L"ConfigFieldsError")));
                }
            }
        }
        catch (...)
        {
            ConfigurationEditorStatusText().Text(Text(L"ConfigFieldsError"));
        }
    }

    bool MainWindow::ValidateConfigurationEditor()
    {
        if (m_configuration_package_id.empty())
        {
            return false;
        }
        try
        {
            auto const text = ConfigurationJsonEditor().Text();
            auto const json = Utf8(text);
            if (json.size() > MaxProfileConfigBytes)
            {
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationTooLargeStatus"));
                return false;
            }
            JsonValue parsed{ nullptr };
            if (!JsonValue::TryParse(text, parsed))
            {
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidJsonStatus"));
                return false;
            }
            return true;
        }
        catch (hresult_error const& error)
        {
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidJsonStatus") + L" " + error.message());
            return false;
        }
    }

    void MainWindow::UpdateConfigurationControls()
    {
        auto const profile = ActiveProfile();
        auto const profile_loaded = profile && m_profile_mods_profile_id == profile->id;
        auto const index = ConfigurationModsList().SelectedIndex();
        auto const has_selection = profile_loaded && index >= 0
            && static_cast<std::size_t>(index) < m_profile_mods.size()
            && m_profile_mods[static_cast<std::size_t>(index)].package_id == m_configuration_package_id
            && m_configuration_profile_id == profile->id;
        auto const busy = m_profile_mods_loading || m_profile_mod_operation_running
            || m_configuration_operation_running || m_configuration_transition_running;
        auto const stale = m_configuration_stale || (has_selection && m_configuration_revision != m_profile_mods_revision);
        ConfigurationModsList().IsEnabled(profile_loaded && !busy);
        ConfigurationJsonEditor().IsEnabled(has_selection && !m_configuration_operation_running && !m_profile_mod_operation_running);
        EditConfigFields().IsEnabled(has_selection && !stale && !busy);
        SaveProfileConfigButton().IsEnabled(has_selection && m_configuration_dirty && m_configuration_size_valid && !stale && !busy);
        ClearProfileConfigButton().IsEnabled(has_selection && m_configuration_has_override && !stale && !busy);
        ReloadProfileConfigButton().IsEnabled(profile.has_value()
            && (has_selection || m_configuration_dirty || m_configuration_stale) && !busy);
        ConfigurationProgressRing().IsActive(busy);
        ConfigurationProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
    }

    void MainWindow::ConfigurationModsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_configuration_list || m_configuration_transition_running)
        {
            return;
        }
        auto const index = ConfigurationModsList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profile_mods.size())
        {
            UpdateConfigurationControls();
            return;
        }
        auto const target = m_profile_mods[static_cast<std::size_t>(index)].package_id;
        if (m_configuration_dirty && target != m_configuration_package_id)
        {
            auto const old = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [this](auto const& mod)
            {
                return mod.package_id == m_configuration_package_id;
            });
            m_updating_configuration_list = true;
            ConfigurationModsList().SelectedIndex(old == m_profile_mods.end()
                ? -1 : static_cast<int>(std::distance(m_profile_mods.begin(), old)));
            m_updating_configuration_list = false;
            ResolveUnsavedConfigurationSelectionAsync(target);
            return;
        }
        LoadProfileConfiguration(m_profile_mods[static_cast<std::size_t>(index)]);
    }

    void MainWindow::ConfigurationJsonEditor_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        if (m_updating_configuration_editor || m_configuration_package_id.empty())
        {
            return;
        }
        try
        {
            auto const current_json = Utf8(ConfigurationJsonEditor().Text());
            m_configuration_dirty = current_json != m_configuration_baseline_json;
            m_configuration_size_valid = current_json.size() <= MaxProfileConfigBytes;
        }
        catch (hresult_error const&)
        {
            m_configuration_dirty = true;
            m_configuration_size_valid = false;
        }
        if (m_configuration_stale)
        {
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
        }
        else if (m_configuration_dirty)
        {
            ConfigurationEditorStatusText().Text(Text(m_configuration_size_valid
                ? L"ConfigurationUnsavedStatus" : L"ConfigurationTooLargeStatus"));
        }
        else
        {
            ConfigurationEditorStatusText().Text(Text(m_configuration_has_override
                ? L"ConfigurationOverrideStatus" : L"ConfigurationDefaultStatus"));
        }
        UpdateConfigurationControls();
    }

    winrt::Windows::Foundation::IAsyncOperation<bool> MainWindow::PersistProfileConfigurationAsync(bool clear_override)
    {
        if (!m_core || m_configuration_package_id.empty() || m_configuration_profile_id.empty())
        {
            co_return false;
        }
        auto const active_profile = ActiveProfile();
        if (!active_profile || active_profile->id != m_configuration_profile_id
            || m_configuration_revision != m_profile_mods_revision)
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
            UpdateConfigurationControls();
            co_return false;
        }
        auto const profile_id = m_configuration_profile_id;
        auto const package_id = m_configuration_package_id;
        auto const expected_revision = m_configuration_revision;
        auto config_json = std::string{};
        if (!clear_override)
        {
            if (!ValidateConfigurationEditor())
            {
                UpdateConfigurationControls();
                co_return false;
            }
            config_json = Utf8(ConfigurationJsonEditor().Text());
        }

        auto command = MakeCommand(clear_override ? L"clear-profile-mod-config" : L"set-profile-mod-config");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(package_id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
        if (!clear_override)
        {
            command.Insert(L"config_json", JsonValue::CreateStringValue(FromUtf8(config_json)));
        }

        m_configuration_operation_running = true;
        SetProfileModOperationBusy(true);
        ConfigurationEditorStatusText().Text(Text(L"ConfigurationSavingStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        bool valid_result{};
        std::uint64_t new_revision{};
        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const returned_package = Utf8(result.GetNamedString(L"package_id", L""));
            auto const raw_revision = result.GetNamedNumber(L"revision", -1.0);
            auto const has_override = result.GetNamedValue(L"has_config_override", nullptr);
            auto const next_revision = expected_revision == std::numeric_limits<std::uint64_t>::max()
                ? expected_revision : expected_revision + 1;
            valid_result = returned_profile == profile_id && returned_package == package_id
                && has_override && has_override.ValueType() == JsonValueType::Boolean
                && has_override.GetBoolean() == !clear_override
                && std::isfinite(raw_revision) && raw_revision >= 0.0
                && std::floor(raw_revision) == raw_revision
                && raw_revision < static_cast<double>(std::numeric_limits<std::int64_t>::max())
                && (raw_revision == static_cast<double>(expected_revision)
                    || (expected_revision != std::numeric_limits<std::uint64_t>::max()
                        && raw_revision == static_cast<double>(next_revision)));
            if (valid_result)
            {
                new_revision = static_cast<std::uint64_t>(raw_revision);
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
        m_configuration_operation_running = false;
        SetProfileModOperationBusy(false);
        if (!error_message.empty())
        {
            std::wstring lower(error_message.c_str());
            std::transform(lower.begin(), lower.end(), lower.begin(), [](wchar_t ch) { return static_cast<wchar_t>(std::towlower(ch)); });
            auto const stale = lower.find(L"revision") != std::wstring::npos || lower.find(L"stale") != std::wstring::npos;
            m_configuration_stale = stale;
            ConfigurationEditorStatusText().Text((stale ? Text(L"ConfigurationStaleDraftStatus") : Text(L"ConfigurationSaveFailedStatus"))
                + L" " + error_message);
            if (stale)
            {
                m_profile_mod_refresh_notice = Text(L"ConfigurationStaleDraftStatus");
                RefreshProfiles();
                BeginProfileModsRefresh();
            }
            UpdateConfigurationControls();
            co_return false;
        }
        if (!valid_result)
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationInvalidResponseStatus"));
            m_profile_mod_refresh_notice = Text(L"ConfigurationInvalidResponseStatus");
            BeginProfileModsRefresh();
            UpdateConfigurationControls();
            co_return false;
        }

        m_profile_mods_revision = new_revision;
        m_configuration_revision = new_revision;
        m_configuration_has_override = !clear_override;
        m_configuration_baseline_json = clear_override ? "{}" : config_json;
        m_configuration_size_valid = true;
        m_configuration_stale = false;
        m_configuration_dirty = false;
        for (auto& profile : m_profiles)
        {
            if (profile.id == profile_id)
            {
                profile.revision = new_revision;
                break;
            }
        }
        auto const mod = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&package_id](auto const& row)
        {
            return row.package_id == package_id;
        });
        if (mod != m_profile_mods.end())
        {
            mod->has_config_override = !clear_override;
            mod->config_json = m_configuration_baseline_json;
        }
        if (clear_override)
        {
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(L"{}");
            m_updating_configuration_editor = false;
        }
        m_updating_configuration_list = true;
        auto const selected_index = ConfigurationModsList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < ConfigurationModsList().Items().Size())
        {
            auto display = FromUtf8(package_id) + L" · " + FromUtf8(mod == m_profile_mods.end() ? std::string{} : mod->version)
                + L" · " + Text(clear_override ? L"ConfigurationDefaultLabel" : L"ConfigurationOverrideSavedLabel");
            ConfigurationModsList().Items().SetAt(static_cast<std::uint32_t>(selected_index), box_value(display));
        }
        m_updating_configuration_list = false;
        ConfigurationSelectionStatusText().Text(Text(L"ConfigurationSelectedPackagePrefix") + L" " + FromUtf8(package_id)
            + L" · " + Text(clear_override ? L"ConfigurationDefaultLabel" : L"ConfigurationOverrideSavedLabel"));
        ConfigurationEditorStatusText().Text(Text(clear_override ? L"ConfigurationClearedStatus" : L"ConfigurationSavedStatus"));
        UpdateConfigurationControls();
        co_return true;
    }

    winrt::fire_and_forget MainWindow::SaveProfileConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_configuration_dirty || m_configuration_stale || !ValidateConfigurationEditor())
        {
            UpdateConfigurationControls();
            co_return;
        }
        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"ConfigurationSaveConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"ConfigurationSaveConfirmDescription") + L"\n\n" + FromUtf8(m_configuration_package_id)));
        confirm.PrimaryButtonText(Text(L"ConfigurationSaveAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() == ContentDialogResult::Primary)
        {
            co_await PersistProfileConfigurationAsync(false);
        }
    }

    winrt::fire_and_forget MainWindow::ClearProfileConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_configuration_has_override || m_configuration_stale || m_configuration_package_id.empty())
        {
            co_return;
        }
        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"ConfigurationClearConfirmTitle")));
        confirm.Content(winrt::box_value(Text(m_configuration_dirty
            ? L"ConfigurationClearConfirmWithDraftDescription" : L"ConfigurationClearConfirmDescription")
            + L"\n\n" + FromUtf8(m_configuration_package_id)));
        confirm.PrimaryButtonText(Text(L"ConfigurationClearAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() == ContentDialogResult::Primary)
        {
            co_await PersistProfileConfigurationAsync(true);
        }
    }

    winrt::fire_and_forget MainWindow::ReloadProfileConfig_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_configuration_dirty && !m_configuration_stale)
        {
            BeginProfileModsRefresh();
            co_return;
        }
        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"ConfigurationReloadConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"ConfigurationReloadConfirmDescription")));
        confirm.PrimaryButtonText(Text(L"ConfigurationReloadAction"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
        {
            co_return;
        }
        m_configuration_dirty = false;
        m_configuration_stale = false;
        BeginProfileModsRefresh();
    }

    winrt::fire_and_forget MainWindow::ResolveUnsavedConfigurationSelectionAsync(std::string target_package_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_configuration_transition_running)
        {
            co_return;
        }
        m_configuration_transition_running = true;
        UpdateConfigurationControls();
        ContentDialog dialog;
        dialog.XamlRoot(MainRoot().XamlRoot());
        dialog.Title(winrt::box_value(Text(L"ConfigurationUnsavedTitle")));
        dialog.Content(winrt::box_value(Text(m_configuration_stale
            ? L"ConfigurationUnsavedStaleDescription" : L"ConfigurationUnsavedDescription")));
        if (!m_configuration_stale)
        {
            dialog.PrimaryButtonText(Text(L"ConfigurationSaveAction"));
        }
        dialog.SecondaryButtonText(Text(L"ConfigurationDiscardAction"));
        dialog.CloseButtonText(Text(L"ConfigurationKeepEditingAction"));
        dialog.DefaultButton(ContentDialogButton::Close);
        auto const result = co_await dialog.ShowAsync();
        bool proceed{};
        if (result == ContentDialogResult::Primary)
        {
            proceed = co_await PersistProfileConfigurationAsync(false);
        }
        else if (result == ContentDialogResult::Secondary)
        {
            m_configuration_dirty = false;
            m_configuration_stale = false;
            SelectConfigurationPackage(target_package_id);
            proceed = true;
        }
        m_configuration_transition_running = false;
        UpdateConfigurationControls();
        if (proceed && result == ContentDialogResult::Primary)
        {
            SelectConfigurationPackage(target_package_id);
        }
    }

    winrt::fire_and_forget MainWindow::ResolveUnsavedConfigurationNavigationAsync(hstring target_page)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (m_configuration_transition_running)
        {
            co_return;
        }
        m_configuration_transition_running = true;
        UpdateConfigurationControls();
        ContentDialog dialog;
        dialog.XamlRoot(MainRoot().XamlRoot());
        dialog.Title(winrt::box_value(Text(L"ConfigurationUnsavedTitle")));
        dialog.Content(winrt::box_value(Text(m_configuration_stale
            ? L"ConfigurationUnsavedStaleDescription" : L"ConfigurationUnsavedDescription")));
        if (!m_configuration_stale)
        {
            dialog.PrimaryButtonText(Text(L"ConfigurationSaveAction"));
        }
        dialog.SecondaryButtonText(Text(L"ConfigurationDiscardAction"));
        dialog.CloseButtonText(Text(L"ConfigurationKeepEditingAction"));
        dialog.DefaultButton(ContentDialogButton::Close);
        auto const result = co_await dialog.ShowAsync();
        bool proceed{};
        if (result == ContentDialogResult::Primary)
        {
            proceed = co_await PersistProfileConfigurationAsync(false);
        }
        else if (result == ContentDialogResult::Secondary)
        {
            m_configuration_dirty = false;
            m_configuration_stale = false;
            m_configuration_profile_id.clear();
            m_configuration_package_id.clear();
            m_configuration_baseline_json.clear();
            m_configuration_revision = 0;
            m_configuration_has_override = false;
            m_configuration_size_valid = true;
            m_updating_configuration_editor = true;
            ConfigurationJsonEditor().Text(hstring{});
            m_updating_configuration_editor = false;
            proceed = true;
        }
        m_configuration_transition_running = false;
        UpdateConfigurationControls();
        if (proceed)
        {
            if (target_page == L"__close__")
            {
                m_allow_app_close = true;
                Close();
            }
            else
            {
                NavigateToPage(target_page);
            }
        }
    }

    void MainWindow::ProfileModsList_SelectionChanged(IInspectable const&, SelectionChangedEventArgs const&)
    {
        if (m_updating_profile_mods)
        {
            return;
        }
        auto const index = ProfileModsList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profile_mods.size())
        {
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            UpdateProfileModControls();
            return;
        }
        auto const& mod = m_profile_mods[static_cast<std::size_t>(index)];
        auto const source_kind = mod.source.substr(0, mod.source.find('\n'));
        auto const source_label = source_kind == "local" ? Text(L"ProfileModSourceLocal")
            : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");
        auto source_detail = mod.source.substr(mod.source.find('\n') == std::string::npos ? mod.source.size() : mod.source.find('\n') + 1);
        auto details = Text(L"ProfileModPackageIdLabel") + L": " + FromUtf8(mod.package_id) + L"\n"
            + Text(L"ProfileModVersionLabel") + L": " + FromUtf8(mod.version) + L"\n"
            + Text(L"ProfileModStateLabel") + L": " + Text(mod.enabled ? L"ProfileModEnabledInProfile" : L"ProfileModDisabledInProfile") + L"\n"
            + Text(L"ProfileModSourceLabel") + L": " + source_label;
        if (!source_detail.empty()) details = details + L" · " + FromUtf8(source_detail);
        details = details + L"\n" + Text(L"ProfileModDependenciesLabel") + L": "
            + (mod.dependencies.empty() ? Text(L"ProfileModNoDependencies") : FromUtf8(mod.dependencies)) + L"\n"
            + Text(L"ProfileModPinnedVersionLabel") + L": "
            + (mod.pinned_version ? FromUtf8(*mod.pinned_version) : Text(L"ProfileModNotSet")) + L"\n"
            + Text(L"ProfileModIgnoredVersionLabel") + L": "
            + (mod.ignored_version ? FromUtf8(*mod.ignored_version) : Text(L"ProfileModNotSet")) + L"\n"
            + Text(L"ProfileModLoadOrderLabel") + L": "
            + (mod.load_order_index ? to_hstring(*mod.load_order_index + 1) : Text(L"ProfileModOrderUnavailable"));
        details = details + L"\n" + Text(L"ProfileModUpdateLabel") + L": "
            + (mod.update_candidate
                ? FormatProfileModUpdateStatus(*mod.update_candidate)
                : Text(L"ProfileModLocalUpdateUnavailableStatus"));
        ProfileModDetailsText().Text(details);
        ToggleProfileModButton().Content(winrt::box_value(Text(mod.enabled ? L"DisableProfileModButton" : L"EnableProfileModButton")));
        ProfileModVersionBox().Text(FromUtf8(mod.version));
        UpdateProfileModControls();
    }

    void MainWindow::ProfileModsSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        ApplyProfileModsFilter();
    }

    void MainWindow::ApplyProfileModsFilter()
    {
        if (!ProfileModsSearchBox() || !ProfileModsList() || !ProfileModsNoSearchResultsText())
        {
            return;
        }

        auto const query = SearchKey(ProfileModsSearchBox().Text());
        std::size_t visible_count{};
        auto const item_count = std::min<std::size_t>(m_profile_mods.size(), ProfileModsList().Items().Size());
        for (std::size_t index = 0; index < item_count; ++index)
        {
            auto const& mod = m_profile_mods[index];
            std::wstring searchable = std::wstring(FromUtf8(mod.package_id)) + L"\n"
                + std::wstring(FromUtf8(mod.version)) + L"\n" + std::wstring(FromUtf8(mod.source));
            std::transform(searchable.begin(), searchable.end(), searchable.begin(), [](wchar_t value)
            {
                return static_cast<wchar_t>(std::towlower(value));
            });
            auto const matches = query.empty() || searchable.find(query) != std::wstring::npos;
            auto const item = ProfileModsList().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ListViewItem>();
            if (item)
            {
                item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
                visible_count += matches ? 1u : 0u;
            }
        }

        auto const no_matches = !query.empty() && !m_profile_mods.empty() && visible_count == 0;
        ProfileModsNoSearchResultsText().Visibility(no_matches ? Visibility::Visible : Visibility::Collapsed);
        auto const selected_index = ProfileModsList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < item_count)
        {
            auto const selected = ProfileModsList().Items().GetAt(static_cast<std::uint32_t>(selected_index)).try_as<ListViewItem>();
            if (selected && selected.Visibility() == Visibility::Collapsed)
            {
                m_updating_profile_mods = true;
                ProfileModsList().SelectedIndex(-1);
                m_updating_profile_mods = false;
                ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            }
        }
        UpdateProfileModControls();
    }

    void MainWindow::RefreshProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        m_profile_mod_refresh_notice = {};
        BeginProfileModsRefresh();
    }

    winrt::fire_and_forget MainWindow::ImportLocalPackage_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running)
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
            auto const selected_path = ShowOpenZipFile(Text(L"ChooseLocalPackageTitle"), Text(L"ZipArchiveFileType"));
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
            summary.Text(Text(L"LocalPackageFileLabel") + L": " + FromUtf8(preview.file_name) + L"\n"
                + Text(L"LocalPackageArchiveBytesLabel") + L": " + to_hstring(preview.archive_bytes) + L"\n"
                + Text(L"LocalPackageUncompressedBytesLabel") + L": " + to_hstring(preview.uncompressed_bytes) + L"\n"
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
                    + L" · " + to_hstring(entry.bytes) + L" " + Text(L"LocalPackageBytesSuffix")));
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
            review_dialog.XamlRoot(MainRoot().XamlRoot());
            review_dialog.Title(winrt::box_value(Text(L"LocalPackageReviewTitle")));
            review_dialog.Content(review_scroll);
            review_dialog.PrimaryButtonText(Text(L"LocalPackageImportConfirmAction"));
            review_dialog.CloseButtonText(Text(L"CancelButton"));
            review_dialog.DefaultButton(ContentDialogButton::Close);
            if (co_await review_dialog.ShowAsync() != ContentDialogResult::Primary)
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
                    auto const stale = normalized_error.find(L"revision") != std::wstring::npos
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

    winrt::fire_and_forget MainWindow::ProfileModAction_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running)
        {
            co_return;
        }
        auto const index = ProfileModsList().SelectedIndex();
        auto const profile = ActiveProfile();
        if (!profile || m_profile_mods_profile_id != profile->id || index < 0
            || static_cast<std::size_t>(index) >= m_profile_mods.size())
        {
            co_return;
        }
        auto const selected = m_profile_mods[static_cast<std::size_t>(index)];
        auto const action = unbox_value<hstring>(sender.as<Button>().Tag());
        auto const action_name = Utf8(action);
        auto const version_value = ProfileModVersionBox().Text();
        auto command = MakeCommand(L"set-profile-mod-enabled");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
        command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected.package_id)));
        command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
        hstring success_status;
        if (action_name == "toggle")
        {
            command.Insert(L"enabled", JsonValue::CreateBooleanValue(!selected.enabled));
            success_status = Text(selected.enabled ? L"ProfileModDisabledStatus" : L"ProfileModEnabledStatus");
        }
        else if (action_name == "pin" || action_name == "clear-pin" || action_name == "ignore" || action_name == "clear-ignore")
        {
            bool const pin = action_name == "pin" || action_name == "clear-pin";
            auto const type = pin ? L"set-profile-mod-pin" : L"set-profile-mod-ignore";
            command = MakeCommand(type);
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected.package_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
            if (action_name == "clear-pin" || action_name == "clear-ignore")
            {
                command.Insert(L"version", JsonValue::CreateNullValue());
                success_status = Text(pin ? L"ProfileModPinClearedStatus" : L"ProfileModIgnoreClearedStatus");
            }
            else
            {
                auto selected_version = version_value;
                if (selected_version.empty()) selected_version = FromUtf8(selected.version);
                command.Insert(L"version", JsonValue::CreateStringValue(selected_version));
                success_status = Text(pin ? L"ProfileModPinnedStatus" : L"ProfileModIgnoredStatus");
            }
        }
        else if (action_name == "remove")
        {
            ContentDialog confirm;
            confirm.XamlRoot(MainRoot().XamlRoot());
            confirm.Title(winrt::box_value(Text(L"RemoveProfileModTitle")));
            confirm.Content(winrt::box_value(Text(L"RemoveProfileModDescription") + L"\n\n" + FromUtf8(selected.package_id)
                + L" · " + FromUtf8(selected.version)));
            confirm.PrimaryButtonText(Text(L"RemoveProfileModConfirmAction"));
            confirm.CloseButtonText(Text(L"CancelButton"));
            confirm.DefaultButton(ContentDialogButton::Close);
            if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
            {
                co_return;
            }
            command = MakeCommand(L"remove-profile-mod");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile->id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(selected.package_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(m_profile_mods_revision)));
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

    void MainWindow::ProfileModUpdate_Click(IInspectable const& sender, RoutedEventArgs const&)
    {
        auto const button = sender.as<Button>();
        auto const package_id = Utf8(unbox_value<hstring>(button.Tag()));
        if (package_id.empty())
        {
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateUnavailableStatus"));
            return;
        }
        ReviewProfileModUpdatesAsync({ package_id });
    }

    void MainWindow::UpdateAllProfileMods_Click(IInspectable const&, RoutedEventArgs const&)
    {
        ReviewProfileModUpdatesAsync({});
    }

    winrt::fire_and_forget MainWindow::ReviewProfileModUpdatesAsync(std::vector<std::string> package_ids)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_profile_mods_loading || m_profile_mod_operation_running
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
        auto const expected_revision = m_profile_mods_revision;
        std::vector<ProfileModUpdateCandidate> candidates;
        if (package_ids.empty())
        {
            for (auto const& mod : m_profile_mods)
            {
                if (mod.update_candidate && mod.update_candidate->status == "available")
                {
                    candidates.push_back(*mod.update_candidate);
                }
            }
        }
        else
        {
            for (auto const& package_id : package_ids)
            {
                auto const found = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&package_id](auto const& mod)
                {
                    return mod.package_id == package_id;
                });
                if (found == m_profile_mods.end() || !found->update_candidate
                    || found->update_candidate->status != "available"
                    || !found->update_candidate->candidate_version)
                {
                    ProfileModsStatusText().Text(Text(L"ProfileModUpdateUnavailableStatus"));
                    co_return;
                }
                candidates.push_back(*found->update_candidate);
            }
        }
        if (candidates.empty())
        {
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateNoneAvailableStatus"));
            co_return;
        }
        SetProfileModOperationBusy(true);
        ProfileModsStatusText().Text(Text(L"ProfileModUpdatePreviewingStatus"));
        RunProfileModUpdatesAsync(std::move(candidates), profile->id, expected_revision);
    }

    winrt::fire_and_forget MainWindow::RunProfileModUpdatesAsync(
        std::vector<ProfileModUpdateCandidate> candidates,
        std::string profile_id,
        std::uint64_t expected_revision)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto current_revision = expected_revision;
        std::size_t completed_count{};
        std::size_t total_plan_package_count{};
        bool cleanup_pending{};
        bool invalid_response{};
        bool candidate_changed{};
        std::string failed_package_id;
        hstring error_message;
        std::vector<ReviewedProfileModUpdate> reviewed_updates;

        auto const current_profile = ActiveProfile();
        if (!current_profile || current_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id || m_profile_mods_revision != expected_revision)
        {
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateProfileChangedStatus");
            SetProfileModOperationBusy(false);
            BeginProfileModsRefresh();
            co_return;
        }

        JsonArray update_requests;
        for (auto const& candidate : candidates)
        {
            auto const row = std::find_if(m_profile_mods.begin(), m_profile_mods.end(), [&candidate](auto const& mod)
            {
                return mod.package_id == candidate.package_id;
            });
            if (row == m_profile_mods.end() || !row->update_candidate
                || row->update_candidate->catalog_id != candidate.catalog_id
                || row->update_candidate->current_version != candidate.current_version
                || row->update_candidate->status != candidate.status
                || row->update_candidate->cache_freshness != candidate.cache_freshness
                || row->update_candidate->candidate_version != candidate.candidate_version
                || row->update_candidate->dependency_count != candidate.dependency_count
                || row->update_candidate->artifact.has_value() != candidate.artifact.has_value()
                || (row->update_candidate->artifact && candidate.artifact
                    && (row->update_candidate->artifact->filename != candidate.artifact->filename
                        || row->update_candidate->artifact->size_bytes != candidate.artifact->size_bytes
                        || row->update_candidate->artifact->sha256 != candidate.artifact->sha256))
                || !candidate.candidate_version)
            {
                candidate_changed = true;
                failed_package_id = candidate.package_id;
                break;
            }
            auto const row_index = static_cast<std::size_t>(row - m_profile_mods.begin());
            if (row_index >= ProfileModsList().Items().Size())
            {
                invalid_response = true;
                failed_package_id = candidate.package_id;
                break;
            }
            auto const item = ProfileModsList().Items().GetAt(static_cast<std::uint32_t>(row_index)).try_as<ListViewItem>();
            if (!item || !item.Tag())
            {
                invalid_response = true;
                failed_package_id = candidate.package_id;
                break;
            }
            hstring plan_sha256;
            try
            {
                plan_sha256 = unbox_value<hstring>(item.Tag());
            }
            catch (hresult_error const&)
            {
                invalid_response = true;
                failed_package_id = candidate.package_id;
                break;
            }
            auto const expected_plan_sha256 = Utf8(plan_sha256);
            if (!IsSha256Hex(expected_plan_sha256))
            {
                invalid_response = true;
                failed_package_id = candidate.package_id;
                break;
            }

            JsonObject update;
            update.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(candidate.catalog_id)));
            update.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(candidate.package_id)));
            update.Insert(L"current_version", JsonValue::CreateStringValue(FromUtf8(candidate.current_version)));
            update.Insert(L"candidate_version", JsonValue::CreateStringValue(FromUtf8(*candidate.candidate_version)));
            update.Insert(L"expected_plan_sha256", JsonValue::CreateStringValue(plan_sha256));
            update_requests.Append(update);
        }

        if (candidate_changed || invalid_response)
        {
            SetProfileModOperationBusy(false);
            if (candidate_changed)
            {
                m_profile_mod_refresh_notice = Text(L"ProfileModUpdateCandidateChangedStatus");
            }
            else
            {
                m_profile_mod_refresh_notice = Text(L"ProfileModUpdateInvalidPreviewStatus");
            }
            BeginProfileModsRefresh();
            co_return;
        }

        ProfileModsStatusText().Text(Text(L"ProfileModUpdatePreviewingStatus"));
        JsonObject preview;
        try
        {
            auto command = MakeCommand(L"preview-profile-mod-updates");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(expected_revision)));
            command.Insert(L"updates", update_requests);
            co_await winrt::resume_background();
            preview = m_core->Request(command).GetObject();

            auto const returned_profile = TryGetString(preview, L"profile_id");
            auto const returned_revision = TryGetNonnegativeInteger(preview, L"revision");
            auto const updates = TryGetArray(preview, L"updates");
            if (!returned_profile || Utf8(*returned_profile) != profile_id
                || !returned_revision || *returned_revision != expected_revision
                || !updates || updates->Size() != candidates.size())
            {
                invalid_response = true;
            }
            else
            {
                std::map<std::string, std::string> planned_versions;
                reviewed_updates.reserve(candidates.size());
                for (std::uint32_t index = 0; index < updates->Size(); ++index)
                {
                    auto const candidate_index = static_cast<std::size_t>(index);
                    auto const value = updates->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        invalid_response = true;
                        break;
                    }
                    auto const update = value.GetObject();
                    auto const& source_candidate = candidates[candidate_index];
                    auto const preview_catalog_id = TryGetString(update, L"catalog_id");
                    auto const preview_package_id = TryGetString(update, L"package_id");
                    auto const current_version = TryGetString(update, L"current_version");
                    auto const candidate_version = TryGetString(update, L"candidate_version");
                    auto const status = TryGetString(update, L"status");
                    auto const plan_packages = TryGetArray(update, L"plan_packages");
                    if (!preview_catalog_id || Utf8(*preview_catalog_id) != source_candidate.catalog_id
                        || !preview_package_id || Utf8(*preview_package_id) != source_candidate.package_id
                        || !current_version || Utf8(*current_version) != source_candidate.current_version
                        || !candidate_version || !source_candidate.candidate_version
                        || Utf8(*candidate_version) != *source_candidate.candidate_version
                        || !status || !plan_packages)
                    {
                        invalid_response = true;
                        failed_package_id = source_candidate.package_id;
                        break;
                    }

                    ReviewedProfileModUpdate reviewed;
                    reviewed.catalog_id = Utf8(*preview_catalog_id);
                    reviewed.package_id = Utf8(*preview_package_id);
                    reviewed.current_version = Utf8(*current_version);
                    reviewed.candidate_version = Utf8(*candidate_version);
                    reviewed.status = Utf8(*status);
                    if (reviewed.status == "included-in-update-plan")
                    {
                        auto const reason_code = TryGetString(update, L"reason_code");
                        if (!reason_code || *reason_code != L"dependency-included" || plan_packages->Size() != 0)
                        {
                            invalid_response = true;
                            failed_package_id = reviewed.package_id;
                            break;
                        }
                        reviewed.reason_code = Utf8(*reason_code);
                        auto const included = planned_versions.find(reviewed.package_id);
                        if (included == planned_versions.end() || included->second != reviewed.candidate_version)
                        {
                            invalid_response = true;
                            failed_package_id = reviewed.package_id;
                            break;
                        }
                        reviewed_updates.emplace_back(std::move(reviewed));
                        continue;
                    }
                    if (reviewed.status != "available")
                    {
                        candidate_changed = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }

                    auto const plan_sha256 = TryGetString(update, L"plan_sha256");
                    auto const dependency_count = TryGetNonnegativeInteger(update, L"dependency_count");
                    auto const root_artifact_json = TryGetObject(update, L"artifact");
                    auto const root_filename = root_artifact_json
                        ? TryGetString(root_artifact_json, L"filename") : std::optional<hstring>{};
                    auto const root_size = root_artifact_json
                        ? TryGetPositiveInteger(root_artifact_json, L"size_bytes") : std::optional<std::uint64_t>{};
                    auto const root_sha256 = root_artifact_json
                        ? TryGetString(root_artifact_json, L"sha256") : std::optional<hstring>{};
                    if (!plan_sha256 || !IsSha256Hex(Utf8(*plan_sha256)) || !dependency_count
                        || plan_packages->Size() == 0 || *dependency_count != plan_packages->Size() - 1
                        || !root_filename || !root_size || !root_sha256
                        || !IsSha256Hex(Utf8(*root_sha256)) || !source_candidate.artifact
                        || Utf8(*root_filename) != source_candidate.artifact->filename
                        || *root_size != source_candidate.artifact->size_bytes
                        || Utf8(*root_sha256) != source_candidate.artifact->sha256)
                    {
                        invalid_response = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }
                    reviewed.plan_sha256 = Utf8(*plan_sha256);
                    std::set<std::string> planned_ids;
                    bool root_present{};
                    for (std::uint32_t package_index = 0; package_index < plan_packages->Size(); ++package_index)
                    {
                        auto const package_value = plan_packages->GetAt(package_index);
                        if (package_value.ValueType() != JsonValueType::Object)
                        {
                            invalid_response = true;
                            break;
                        }
                        auto const package_json = package_value.GetObject();
                        auto const catalog_id = TryGetString(package_json, L"catalog_id");
                        auto const package_id = TryGetString(package_json, L"package_id");
                        auto const package_version = TryGetString(package_json, L"version");
                        auto const action = TryGetString(package_json, L"action");
                        auto const previous_version_value = package_json.GetNamedValue(L"previous_version", nullptr);
                        auto const dependencies = TryGetArray(package_json, L"dependencies");
                        auto const enabled = package_json.GetNamedValue(L"enabled", nullptr);
                        auto const artifact_json = TryGetObject(package_json, L"artifact");
                        auto const filename = artifact_json
                            ? TryGetString(artifact_json, L"filename") : std::optional<hstring>{};
                        auto const size_bytes = artifact_json
                            ? TryGetPositiveInteger(artifact_json, L"size_bytes") : std::optional<std::uint64_t>{};
                        auto const sha256 = artifact_json
                            ? TryGetString(artifact_json, L"sha256") : std::optional<hstring>{};
                        if (!catalog_id || catalog_id->empty() || !package_id || package_id->empty() || !package_version
                            || package_version->empty() || !action
                            || (*action != L"add" && *action != L"update" && *action != L"keep")
                            || !previous_version_value || !dependencies || !enabled
                            || enabled.ValueType() != JsonValueType::Boolean
                            || !filename || filename->empty() || !size_bytes || !sha256
                            || !IsSha256Hex(Utf8(*sha256)) || !planned_ids.insert(Utf8(*package_id)).second)
                        {
                            invalid_response = true;
                            break;
                        }
                        std::optional<std::string> previous_version;
                        if (previous_version_value.ValueType() == JsonValueType::String)
                        {
                            if (previous_version_value.GetString().empty())
                            {
                                invalid_response = true;
                                break;
                            }
                            previous_version = Utf8(previous_version_value.GetString());
                        }
                        else if (previous_version_value.ValueType() != JsonValueType::Null)
                        {
                            invalid_response = true;
                            break;
                        }
                        auto const action_text = Utf8(*action);
                        if ((action_text == "add" && previous_version)
                            || (action_text != "add" && !previous_version)
                            || (action_text == "keep" && *previous_version != Utf8(*package_version)))
                        {
                            invalid_response = true;
                            break;
                        }

                        ReviewedProfileModPlanPackage package;
                        package.catalog_id = Utf8(*catalog_id);
                        package.package_id = Utf8(*package_id);
                        package.version = Utf8(*package_version);
                        package.action = action_text;
                        package.previous_version = std::move(previous_version);
                        package.enabled = enabled.GetBoolean();
                        package.artifact = ReviewedProfileModArtifact{
                            Utf8(*filename), *size_bytes, Utf8(*sha256)
                        };
                        for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                        {
                            auto const dependency = dependencies->GetAt(dependency_index);
                            if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                            {
                                invalid_response = true;
                                break;
                            }
                            package.dependencies.emplace_back(Utf8(dependency.GetString()));
                        }
                        if (invalid_response) break;
                        if (package.package_id == reviewed.package_id)
                        {
                            root_present = package.action == "update"
                                && package.previous_version.has_value()
                                && package.version == reviewed.candidate_version
                                && package.catalog_id == reviewed.catalog_id
                                && package.artifact.filename == Utf8(*root_filename)
                                && package.artifact.size_bytes == *root_size
                                && package.artifact.sha256 == Utf8(*root_sha256);
                        }
                        planned_versions[package.package_id] = package.version;
                        reviewed.plan_packages.emplace_back(std::move(package));
                    }
                    if (invalid_response || !root_present)
                    {
                        invalid_response = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }
                    total_plan_package_count += reviewed.plan_packages.size();
                    if (total_plan_package_count > 4096)
                    {
                        invalid_response = true;
                        failed_package_id = reviewed.package_id;
                        break;
                    }
                    reviewed_updates.emplace_back(std::move(reviewed));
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
        if (!error_message.empty() || invalid_response || candidate_changed)
        {
            SetProfileModOperationBusy(false);
            auto status = invalid_response
                ? Text(L"ProfileModUpdateInvalidPreviewStatus")
                : candidate_changed ? Text(L"ProfileModUpdateCandidateChangedStatus")
                    : Text(L"ProfileModUpdatePreviewFailedStatus");
            if (!error_message.empty()) status = status + L" " + error_message;
            m_profile_mod_refresh_notice = status;
            BeginProfileModsRefresh();
            co_return;
        }
        if (reviewed_updates.size() != candidates.size())
        {
            SetProfileModOperationBusy(false);
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateInvalidPreviewStatus");
            BeginProfileModsRefresh();
            co_return;
        }

        auto const latest_profile = ActiveProfile();
        if (!latest_profile || latest_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id || m_profile_mods_revision != expected_revision)
        {
            SetProfileModOperationBusy(false);
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateProfileChangedStatus");
            BeginProfileModsRefresh();
            co_return;
        }

        std::wstring review = Text(L"ProfileModUpdateReviewIntro").c_str();
        review += L"\n\n";
        for (auto const& update : reviewed_updates)
        {
            auto const title = FromUtf8(update.package_id) + L" · "
                + FromUtf8(update.current_version) + L" → " + FromUtf8(update.candidate_version)
                + L"\n" + Text(L"CatalogPackageReviewCatalogPrefix") + L" "
                + FromUtf8(update.catalog_id) + L"\n";
            review.append(title.c_str());
            if (update.status == "included-in-update-plan")
            {
                auto const included = Text(L"ProfileModUpdateIncludedInPlanStatus") + L"\n\n";
                review.append(included.c_str());
                continue;
            }
            auto const fingerprint = Text(L"ProfileModUpdatePlanFingerprintLabel") + L": "
                + FromUtf8(update.plan_sha256) + L"\n"
                + Text(L"ProfileModUpdateResolvedPlanLabel") + L"\n";
            review.append(fingerprint.c_str());
            for (auto const& package : update.plan_packages)
            {
                auto const action_label = package.action == "add" ? Text(L"ProfileModUpdatePlanActionAdd")
                    : package.action == "update" ? Text(L"ProfileModUpdatePlanActionUpdate")
                    : Text(L"ProfileModUpdatePlanActionKeep");
                auto const previous = package.previous_version
                    ? FromUtf8(*package.previous_version) : Text(L"ProfileModUpdatePlanNewPackage");
                auto const enabled_label = Text(package.enabled
                    ? L"ProfileModUpdatePlanCurrentlyEnabled" : L"ProfileModUpdatePlanCurrentlyDisabled");
                auto const package_line = hstring(L"• ") + action_label + L" · " + FromUtf8(package.package_id)
                    + L" · " + Text(L"ProfileModUpdateCandidateVersionLabel") + L" " + FromUtf8(package.version)
                    + L" · " + Text(L"ProfileModUpdatePlanPreviousVersion") + L" " + previous
                    + L" · " + enabled_label + L"\n"
                    + hstring(L"  ") + FromUtf8(package.artifact.filename) + L" · "
                    + Text(L"CatalogArtifactSizeLabel") + L" " + to_hstring(package.artifact.size_bytes)
                    + L" · " + Text(L"CatalogArtifactHashLabel") + L" " + FromUtf8(package.artifact.sha256) + L"\n";
                review.append(package_line.c_str());
                if (!package.dependencies.empty())
                {
                    auto dependency_line = hstring(L"  ") + Text(L"ProfileModUpdatePlanDependenciesPrefix") + L": ";
                    for (std::size_t dependency_index = 0; dependency_index < package.dependencies.size(); ++dependency_index)
                    {
                        if (dependency_index != 0) dependency_line = dependency_line + L", ";
                        dependency_line = dependency_line + FromUtf8(package.dependencies[dependency_index]);
                    }
                    dependency_line = dependency_line + L"\n";
                    review.append(dependency_line.c_str());
                }
            }
            review += L"\n";
        }
        auto const boundary = Text(L"ProfileModUpdateReviewBoundary");
        review.append(boundary.c_str());

        TextBlock review_text;
        review_text.Text(hstring(review));
        review_text.TextWrapping(TextWrapping::Wrap);
        review_text.IsTextSelectionEnabled(true);
        ScrollViewer review_scroll;
        review_scroll.Content(review_text);
        review_scroll.MaxHeight(520);

        m_profile_mod_update_confirmation_open = true;
        UpdateProfileModControls();
        ContentDialog confirmation;
        confirmation.XamlRoot(MainRoot().XamlRoot());
        confirmation.Title(winrt::box_value(Text(candidates.size() == 1
            ? L"ProfileModUpdateReviewTitle" : L"ProfileModUpdateAllReviewTitle")));
        confirmation.Content(review_scroll);
        confirmation.PrimaryButtonText(Text(L"ProfileModUpdateConfirmAction"));
        confirmation.CloseButtonText(Text(L"CancelButton"));
        confirmation.DefaultButton(ContentDialogButton::Close);
        ContentDialogResult decision{ ContentDialogResult::None };
        try
        {
            decision = co_await confirmation.ShowAsync();
        }
        catch (hresult_error const& error)
        {
            m_profile_mod_update_confirmation_open = false;
            SetProfileModOperationBusy(false);
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateReviewFailedStatus") + L" " + error.message());
            co_return;
        }
        catch (std::exception const& error)
        {
            m_profile_mod_update_confirmation_open = false;
            SetProfileModOperationBusy(false);
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateReviewFailedStatus") + L" " + to_hstring(error.what()));
            co_return;
        }
        m_profile_mod_update_confirmation_open = false;
        UpdateProfileModControls();
        if (decision != ContentDialogResult::Primary)
        {
            SetProfileModOperationBusy(false);
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateCancelledStatus"));
            co_return;
        }

        auto const confirmed_profile = ActiveProfile();
        if (!confirmed_profile || confirmed_profile->id != profile_id
            || m_profile_mods_profile_id != profile_id || m_profile_mods_revision != expected_revision)
        {
            SetProfileModOperationBusy(false);
            m_profile_mod_refresh_notice = Text(L"ProfileModUpdateProfileChangedStatus");
            BeginProfileModsRefresh();
            co_return;
        }

        for (std::size_t index = 0; index < reviewed_updates.size(); ++index)
        {
            auto const& update = reviewed_updates[index];
            failed_package_id = update.package_id;
            co_await ui_thread;
            ProfileModsStatusText().Text(Text(L"ProfileModUpdateProgressStatus") + L" "
                + to_hstring(index + 1) + L" / " + to_hstring(reviewed_updates.size()) + L" · "
                + FromUtf8(update.package_id) + L" · " + FromUtf8(update.candidate_version));
            if (update.status == "included-in-update-plan")
            {
                ++completed_count;
                continue;
            }
            co_await winrt::resume_background();
            auto command = MakeCommand(L"download-catalog-package");
            command.Insert(L"catalog_id", JsonValue::CreateStringValue(FromUtf8(update.catalog_id)));
            command.Insert(L"package_id", JsonValue::CreateStringValue(FromUtf8(update.package_id)));
            command.Insert(L"version", JsonValue::CreateStringValue(FromUtf8(update.candidate_version)));
            command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
            command.Insert(L"expected_revision", JsonValue::CreateNumberValue(static_cast<double>(current_revision)));
            command.Insert(L"expected_plan_sha256", JsonValue::CreateStringValue(FromUtf8(update.plan_sha256)));
            command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));

            try
            {
                auto const result = m_core->Request(command).GetObject();
                auto const parsed = TryParseCatalogPackageDownloadResult(
                    result, profile_id, update.package_id, update.candidate_version, current_revision);
                if (!parsed)
                {
                    invalid_response = true;
                    break;
                }
                current_revision = parsed->revision;
                cleanup_pending = cleanup_pending || parsed->cleanup_pending;
                ++completed_count;
            }
            catch (hresult_error const& error)
            {
                error_message = error.message();
                break;
            }
            catch (std::exception const& error)
            {
                error_message = to_hstring(error.what());
                break;
            }
        }

        co_await ui_thread;
        m_profile_mod_update_confirmation_open = false;
        SetProfileModOperationBusy(false);
        hstring completion_status;
        if (!error_message.empty() || invalid_response || candidate_changed)
        {
            completion_status = completed_count == 0
                ? Text(L"ProfileModUpdateFailedStatus")
                : Text(L"ProfileModUpdatePartialFailureStatus") + L" "
                    + to_hstring(completed_count) + L" / " + to_hstring(reviewed_updates.size());
            completion_status = completion_status + L" " + Text(L"ProfileModUpdateFailedAtLabel")
                + L" " + FromUtf8(failed_package_id);
            if (invalid_response)
            {
                completion_status = completion_status + L" · " + Text(L"ProfileModUpdateInvalidResponseStatus");
            }
            else if (candidate_changed)
            {
                completion_status = completion_status + L" · " + Text(L"ProfileModUpdateCandidateChangedStatus");
            }
            else if (!error_message.empty())
            {
                completion_status = completion_status + L" · " + error_message;
            }
            completion_status = completion_status + L"\n" + Text(L"ProfileModUpdatePartialBoundary");
        }
        else
        {
            completion_status = Text(L"ProfileModUpdateCompletedStatus") + L" "
                + to_hstring(completed_count) + L" / " + to_hstring(reviewed_updates.size())
                + L"\n" + Text(L"ProfileModUpdateBoundary");
        }
        if (cleanup_pending)
        {
            completion_status = completion_status + L"\n" + Text(L"CatalogPackageCleanupPendingStatus");
        }
        m_profile_mod_refresh_notice = completion_status;
        RefreshProfiles();
        BeginProfileModsRefresh();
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
            auto const is_stale = stale.find(L"revision") != std::wstring::npos || stale.find(L"stale") != std::wstring::npos;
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
        }
        m_profile_mod_refresh_notice = result_status;
        RefreshProfiles();
        BeginProfileModsRefresh();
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
        UpdateProfileFolderSyncControls();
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

    winrt::Windows::Foundation::IAsyncOperation<JsonObject> MainWindow::ProfileFileRequest(JsonObject command)
    {
        [[maybe_unused]] auto lifetime = get_strong();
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
                    auto const has_conflict = preview.GetNamedValue(L"existing_revision").ValueType() != JsonValueType::Null;
                    auto const import_target = preview.GetNamedObject(L"target");
                    auto const source_target = preview.GetNamedObject(L"source_target");
                    auto target_label = [this](JsonObject const& value, hstring const& display_name)
                    {
                        auto const kind = value.GetNamedString(L"kind", L"unassigned");
                        if (kind == L"unassigned") return Text(L"ProfileTargetUnassigned");
                        return Text(kind == L"game" ? L"ProfileTargetGamePrefix" : L"ProfileTargetInstallationPrefix")
                            + L" " + display_name;
                    };
                    auto const destination_scope = target_label(
                        import_target,
                        preview.GetNamedString(L"target_display_name", L""));
                    auto const source_scope = target_label(
                        source_target,
                        preview.GetNamedString(L"source_target_display_name", L""));
                    auto const scope_changed = preview.GetNamedBoolean(L"scope_changed", false);
                    ContentDialog dialog;
                    dialog.XamlRoot(MainRoot().XamlRoot());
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
                    archive_preview.Text(bundle ? Text(L"BundleReview") + L"\n"
                        + FormatCount(Text(L"BundleBytes"), TryGetUnsigned(preview, L"total_bytes").value_or(0))
                        + L"\n" + preview.GetNamedArray(L"packages").Stringify()
                        + L"\n" + preview.GetNamedString(L"archive_json") : FromUtf8(archive_json));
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
                            continue;
                        }
                        resolution.Insert(L"type", JsonValue::CreateStringValue(L"replace-existing"));
                        resolution.Insert(L"expected_revision", preview.GetNamedValue(L"existing_revision"));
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
                        co_await ProfileFileRequest(command);
                        SetStatus(Text(L"ProfileImportedStatus"));
                        RefreshProfiles();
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
                auto read_active_installation = [this]() -> std::optional<GameInstallationRow>
                {
                    auto const response = m_core->Request(MakeCommand(L"list-game-installations")).GetObject();
                    std::vector<GameInstallationRow> rows;
                    if (!ParseGameInstallations(response, rows))
                    {
                        throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheCurrentInstallationSelectionCouldNotBeVerified"));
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
                        throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedInstallationIsNoLongerPresent"));
                    }
                    return *active;
                };

                auto const unassign = action == L"unassign-scope";
                auto const initial_target = unassign
                    ? std::optional<GameInstallationRow>{}
                    : read_active_installation();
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
                confirmation.XamlRoot(MainRoot().XamlRoot());
                confirmation.Title(winrt::box_value(Text(L"ProfileTargetChangeConfirmTitle")));
                confirmation.Content(winrt::box_value(Text(L"ProfileTargetChangeConfirmDescription") + L"\n\n"
                    + FromUtf8(selected->name) + L"\n"
                    + Text(L"ProfileTargetCurrentLabel") + L": " + ProfileTargetLabel(*selected) + L"\n"
                    + Text(L"ProfileTargetDestinationLabel") + L": " + destination_label));
                confirmation.PrimaryButtonText(Text(L"ProfileTargetChangeConfirmAction"));
                confirmation.CloseButtonText(Text(L"CancelButton"));
                confirmation.DefaultButton(ContentDialogButton::Close);
                if (co_await confirmation.ShowAsync() != ContentDialogResult::Primary)
                {
                    co_return;
                }

                auto const latest_target = unassign
                    ? std::optional<GameInstallationRow>{}
                    : read_active_installation();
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
                m_core->Request(command);
                SetStatus(Text(L"ProfileTargetChangedStatus"));
                RefreshProfiles();
                co_return;
            }

            if (!selected)
            {
                SetStatus(Text(L"SelectProfileFirstStatus"));
                co_return;
            }

            if (action == L"export-bundle")
            {
                auto const id = FromUtf8(selected->id);
                auto const data = co_await ProfileFileRequest(StringCommand(L"export-profile", L"profile_id", id));
                auto const mods = JsonObject::Parse(data.GetNamedString(L"archive_json"))
                    .GetNamedObject(L"profile").GetNamedObject(L"mods");
                ListView choices;
                choices.SelectionMode(ListViewSelectionMode::Multiple);
                choices.MaxHeight(320);
                for (auto const& entry : mods)
                {
                    if (entry.Value().GetObject().GetNamedObject(L"source").GetNamedString(L"kind") == L"local")
                    {
                        choices.Items().Append(box_value(entry.Key()));
                    }
                }
                ContentDialog review;
                review.XamlRoot(MainRoot().XamlRoot());
                review.Title(box_value(Text(L"BundleChoose")));
                review.Content(choices);
                review.PrimaryButtonText(Text(L"ExportProfileButton.Content"));
                review.CloseButtonText(Text(L"CancelButton"));
                if (co_await review.ShowAsync() != ContentDialogResult::Primary) co_return;
                auto const destination = ShowSaveJsonFile(Text(L"ExportProfileDialogTitle"),
                    Text(L"BundleType"), L"Waypoint.zip", true);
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
                co_await ProfileFileRequest(command);
                SetStatus(Text(L"ProfileExportedStatus"));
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

    void MainWindow::ManageProfiles_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RootNavigation().SelectedItem(ProfilesNavigationItem());
    }

    void MainWindow::RunSetupCommand(hstring const& type, wchar_t const* success_resource_key)
    {
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            return;
        }
        try
        {
            m_core->Request(MakeCommand(type));
            SetStatus(Text(success_resource_key));
            RefreshOnboarding();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
            RefreshOnboarding();
        }
    }

    void MainWindow::BeginSetup_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RunSetupCommand(L"begin-or-resume-onboarding", L"SetupResumedStatus");
    }

    void MainWindow::AdvanceSetup_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RunSetupCommand(L"advance-onboarding", L"SetupAdvancedStatus");
    }

    void MainWindow::ChooseSetupInstallation_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            return;
        }
        auto const item = SetupGamePicker().SelectedItem().try_as<ComboBoxItem>();
        if (!item || !item.Tag())
        {
            SetStatus(Text(L"SetupChooseInstallationFirstStatus"));
            return;
        }
        auto const installation_id = unbox_value<hstring>(item.Tag());
        if (installation_id.empty())
        {
            SetStatus(Text(L"SetupChooseInstallationFirstStatus"));
            return;
        }
        try
        {
            auto command = MakeCommand(L"choose-onboarding-installation");
            command.Insert(L"installation_id", JsonValue::CreateStringValue(installation_id));
            m_core->Request(command);
            SetStatus(Text(L"SetupInstallationSelectedStatus"));
            RefreshOnboarding();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
            RefreshOnboarding();
        }
    }

    void MainWindow::ChooseSetupProfile_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            return;
        }
        auto const item = SetupProfilePicker().SelectedItem().try_as<ComboBoxItem>();
        if (!item || !item.Tag())
        {
            SetStatus(Text(L"SetupChooseProfileFirstStatus"));
            return;
        }
        auto const profile_id = unbox_value<hstring>(item.Tag());
        if (profile_id.empty())
        {
            SetStatus(Text(L"SetupChooseProfileFirstStatus"));
            return;
        }
        try
        {
            auto command = MakeCommand(L"choose-onboarding-profile");
            command.Insert(L"profile_id", JsonValue::CreateStringValue(profile_id));
            m_core->Request(command);
            SetStatus(Text(L"SetupProfileSelectedStatus"));
            RefreshOnboarding();
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
            RefreshOnboarding();
        }
    }

    void MainWindow::ConfirmSetupReview_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RunSetupCommand(L"mark-setup-reviewed", L"SetupReviewedStatus");
    }

    void MainWindow::SkipSetup_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RunSetupCommand(L"skip-onboarding", L"SetupSkippedStatus");
    }

    winrt::fire_and_forget MainWindow::ResetSetup_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            co_return;
        }

        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"SetupResetTitle")));
        confirm.Content(winrt::box_value(Text(L"SetupResetDescription")));
        confirm.PrimaryButtonText(Text(L"SetupResetActionLabel"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
        {
            co_return;
        }
        RunSetupCommand(L"reset-onboarding", L"SetupResetStatus");
    }

    void MainWindow::RefreshOnboarding()
    {
        if (!m_core)
        {
            return;
        }
        try
        {
            auto const onboarding = m_core->Request(MakeCommand(L"get-onboarding")).GetObject();
            auto const status = onboarding.GetNamedString(L"status", L"not-started");
            auto const step = onboarding.GetNamedString(L"step", L"welcome");
            auto const selected_installation_id = TryGetString(onboarding, L"selected_installation_id").value_or(L"");
            auto const selected_profile = TryGetString(onboarding, L"selected_profile").value_or(L"");
            auto const review_value = onboarding.GetNamedValue(L"setup_reviewed", nullptr);
            auto const setup_reviewed = review_value && review_value.ValueType() == JsonValueType::Boolean
                && review_value.GetBoolean();
            auto status_text = status == L"in-progress" ? Text(L"SetupStatusInProgress")
                : status == L"skipped" ? Text(L"SetupStatusSkipped")
                : status == L"complete" ? Text(L"SetupStatusComplete")
                : Text(L"SetupStatusNotStarted");
            auto step_text = step == L"game-selection" ? Text(L"SetupStepGameSelection")
                : step == L"compatibility" ? Text(L"SetupStepCompatibility")
                : step == L"profile-selection" ? Text(L"SetupStepProfileSelection")
                : step == L"review" ? Text(L"SetupStepReview")
                : step == L"ready" ? Text(L"SetupStepReady")
                : Text(L"SetupStepWelcome");
            SetupStatusText().Text(status_text + L" · " + step_text);
            auto const description_key = step == L"game-selection" ? L"SetupStepGameDescription"
                : step == L"compatibility" ? L"SetupStepCompatibilityDescription"
                : step == L"profile-selection" ? L"SetupStepProfileDescription"
                : step == L"review" ? L"SetupStepReviewDescription"
                : step == L"ready" ? L"SetupStepReadyDescription"
                : L"SetupStepWelcomeDescription";
            SetupStepDescription().Text(Text(description_key));

            auto const active = status == L"in-progress";
            SetupGameSelectionPanel().Visibility(active && step == L"game-selection"
                ? Visibility::Visible : Visibility::Collapsed);
            SetupProfileSelectionPanel().Visibility(active && step == L"profile-selection"
                ? Visibility::Visible : Visibility::Collapsed);
            SetupReviewPanel().Visibility(active && step == L"review"
                ? Visibility::Visible : Visibility::Collapsed);

            SetupGamePicker().Items().Clear();
            ComboBoxItem game_placeholder;
            game_placeholder.Content(winrt::box_value(Text(L"SetupGamePlaceholder")));
            game_placeholder.Tag(box_value(hstring{}));
            SetupGamePicker().Items().Append(game_placeholder);
            std::set<std::string> seen_installations;
            std::int32_t selected_installation_index{};
            for (auto const& installation : m_game_installations)
            {
                if (!installation.present || !seen_installations.emplace(installation.id).second)
                {
                    continue;
                }
                ComboBoxItem game_item;
                game_item.Content(winrt::box_value(FromUtf8(installation.display_name)));
                game_item.Tag(box_value(FromUtf8(installation.id)));
                SetupGamePicker().Items().Append(game_item);
                if (selected_installation_id == FromUtf8(installation.id))
                {
                    selected_installation_index = static_cast<std::int32_t>(SetupGamePicker().Items().Size() - 1);
                }
            }
            SetupGamePicker().SelectedIndex(selected_installation_index);
            SetupNoPresentGameText().Visibility(SetupGamePicker().Items().Size() <= 1
                ? Visibility::Visible : Visibility::Collapsed);
            ChooseSetupGameButton().IsEnabled(active && SetupGamePicker().Items().Size() > 1);

            SetupProfilePicker().Items().Clear();
            ComboBoxItem profile_placeholder;
            profile_placeholder.Content(winrt::box_value(Text(L"SetupProfilePlaceholder")));
            profile_placeholder.Tag(box_value(hstring{}));
            SetupProfilePicker().Items().Append(profile_placeholder);
            std::int32_t selected_profile_index{};
            bool selected_profile_matches_target{};
            auto const selected_setup_installation = std::find_if(
                m_game_installations.begin(), m_game_installations.end(), [&](auto const& installation)
                {
                    return installation.id == Utf8(selected_installation_id) && installation.present;
                });
            std::string expected_target_kind = selected_installation_id.empty()
                ? "unassigned" : "installation";
            std::optional<std::string> expected_target_id;
            if (selected_setup_installation != m_game_installations.end())
            {
                if (selected_setup_installation->identity_status == "game-validated"
                    && selected_setup_installation->game_id)
                {
                    expected_target_kind = "game";
                    expected_target_id = selected_setup_installation->game_id;
                }
                else
                {
                    expected_target_kind = "installation";
                    expected_target_id = selected_setup_installation->id;
                }
            }
            else if (!selected_installation_id.empty())
            {
                expected_target_id = Utf8(selected_installation_id);
            }
            for (auto const& profile : m_profiles)
            {
                auto const matches_target = profile.target_kind == expected_target_kind
                    && (expected_target_kind == "unassigned" || profile.target_id == expected_target_id);
                if (!matches_target)
                {
                    continue;
                }
                ComboBoxItem profile_item;
                profile_item.Content(winrt::box_value(FromUtf8(profile.name) + L" · " + ProfileTargetLabel(profile)));
                profile_item.Tag(box_value(FromUtf8(profile.id)));
                SetupProfilePicker().Items().Append(profile_item);
                if (selected_profile == FromUtf8(profile.id))
                {
                    selected_profile_index = static_cast<std::int32_t>(SetupProfilePicker().Items().Size() - 1);
                    selected_profile_matches_target = true;
                }
            }
            SetupProfilePicker().SelectedIndex(selected_profile_index);
            ChooseSetupProfileButton().IsEnabled(active && selected_profile_matches_target);
            SetupManageProfilesButton().Visibility(active && step == L"profile-selection"
                ? Visibility::Visible : Visibility::Collapsed);
            ConfirmSetupReviewButton().Visibility(setup_reviewed
                ? Visibility::Collapsed : Visibility::Visible);
            ConfirmSetupReviewButton().IsEnabled(active && step == L"review");
            SetupReviewConfirmedText().Visibility(setup_reviewed
                ? Visibility::Visible : Visibility::Collapsed);

            StartSetupButton().IsEnabled(status != L"complete");
            SkipSetupButton().IsEnabled(status != L"complete");
            AdvanceSetupButton().Content(winrt::box_value(step == L"ready" ? Text(L"SetupFinishButton") : Text(L"ContinueButton")));
            auto can_advance = active && (step == L"welcome" || step == L"compatibility" || step == L"ready"
                || (step == L"profile-selection" && selected_profile_matches_target)
                || (step == L"review" && setup_reviewed));
            if (active && step == L"game-selection")
            {
                can_advance = !selected_installation_id.empty() && SetupGamePicker().Items().Size() > 1;
            }
            AdvanceSetupButton().IsEnabled(can_advance);
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    void MainWindow::RefreshActivity_Click(IInspectable const&, RoutedEventArgs const&)
    {
        RefreshActivity();
    }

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
        if (m_pending_package_operations.empty())
        {
            PackageRecoveryStatusText().Text(Text(L"PackageRecoveryEmptyStatus"));
            co_return;
        }
        PackageRecoveryStatusText().Text(Text(L"PackageRecoveryPendingCountStatus") + L" "
            + to_hstring(m_pending_package_operations.size()));

        for (auto const& operation : m_pending_package_operations)
        {
            auto const title_text = operation.package_id && operation.version
                ? FromUtf8(*operation.package_id) + L" · " + FromUtf8(*operation.version)
                : FromUtf8(operation.operation_id);
            Border card;
            card.Padding(Thickness{ 12, 12, 12, 12 });
            card.CornerRadius(CornerRadius{ 8, 8, 8, 8 });
            card.BorderThickness(Thickness{ 1, 1, 1, 1 });
            card.Margin(Thickness{ 0, 6, 0, 6 });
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
            summary.Text(reason.empty() ? Text(L"PackageRecoveryVerifiedOperationStatus") : reason);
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
                restore.Click([this, id](IInspectable const&, RoutedEventArgs const&) {
                    PackageRecoveryActionAsync(id, true);
                });
                actions.Children().Append(restore);
            }
            else if (operation.kind == "incomplete-staging")
            {
                Button discard;
                discard.Content(winrt::box_value(Text(L"PackageRecoveryDiscardAction")));
                auto const id = operation.operation_id;
                discard.Click([this, id](IInspectable const&, RoutedEventArgs const&) {
                    PackageRecoveryActionAsync(id, false);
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
            if (total_file_count > count)
            {
                confirmation << Text(L"PackageRecoveryFilePreviewCountStatus").c_str() << L" "
                    << count << L" / " << total_file_count << L"\n";
            }
        }

        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(restore ? L"PackageRecoveryConfirmRestoreTitle" : L"PackageRecoveryConfirmDiscardTitle")));
        confirm.Content(box_value(confirmation.str()));
        confirm.PrimaryButtonText(Text(restore ? L"PackageRecoveryRestoreAction" : L"PackageRecoveryDiscardAction"));
        confirm.CloseButtonText(Text(L"CancelAction"));
        confirm.DefaultButton(ContentDialogButton::Close);
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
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

    void MainWindow::SetSettingsControls(JsonObject const& settings)
    {
        auto const appearance = settings.GetNamedString(L"appearance", L"system");
        auto const appearance_index = appearance == L"light" ? 1 : appearance == L"dark" ? 2 : 0;
        AppearanceCombo().SelectedIndex(appearance_index);
        auto const channel = settings.GetNamedString(L"update_channel", L"stable");
        UpdateChannelCombo().SelectedIndex(channel == L"nightly" ? 1 : 0);
        CheckForUpdatesToggle().IsOn(settings.GetNamedBoolean(L"check_for_updates_on_start", true));
        DownloadUpdatesAutomaticallyToggle().IsEnabled(CheckForUpdatesToggle().IsOn());
        m_download_updates_automatically = CheckForUpdatesToggle().IsOn() && settings.GetNamedBoolean(L"download_updates_automatically", false);
        DownloadUpdatesAutomaticallyToggle().IsOn(m_download_updates_automatically);
        auto const locale = settings.GetNamedString(L"locale", L"system");
        auto const rtl = locale == L"system" ? SystemLanguageIsRightToLeft() : IsRightToLeftLanguage(locale.c_str());
        RootNavigation().FlowDirection(rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight);
        MainRoot().FlowDirection(rtl ? FlowDirection::RightToLeft : FlowDirection::LeftToRight);
        auto const theme = appearance == L"light" ? ElementTheme::Light : appearance == L"dark" ? ElementTheme::Dark : ElementTheme::Default;
        RootNavigation().RequestedTheme(theme);
        MainRoot().RequestedTheme(theme);
        SetNavigationShortcutControls(settings);
    }

    void MainWindow::SetNavigationShortcutControls(JsonObject const& settings)
    {
        m_updating_navigation_shortcuts = true;
        auto const shortcuts = settings.GetNamedObject(L"shortcuts", JsonObject());
        auto const controls = std::array{
            std::pair{ L"open-library", LibraryShortcutCombo() },
            std::pair{ L"open-profiles", ProfilesShortcutCombo() },
            std::pair{ L"open-mods", ModsShortcutCombo() },
            std::pair{ L"open-configuration", ConfigurationShortcutCombo() },
            std::pair{ L"open-activity", ActivityShortcutCombo() },
            std::pair{ L"open-settings", SettingsShortcutCombo() },
        };
        for (auto const& [action, combo] : controls)
        {
            std::uint32_t selected{};
            auto const value = shortcuts.GetNamedValue(action, nullptr);
            if (value && value.ValueType() == JsonValueType::Object)
            {
                auto const key = value.GetObject().GetNamedString(L"key", L"");
                if (key.size() == 1 && key[0] >= L'1' && key[0] <= L'9')
                {
                    selected = static_cast<std::uint32_t>(key[0] - L'0');
                }
            }
            combo.SelectedIndex(selected);
        }
        m_updating_navigation_shortcuts = false;
        ConfigureNavigationAccelerators(settings);
        UpdateNavigationShortcutConflict();
    }

    JsonObject MainWindow::NavigationShortcutsFromControls(JsonObject const& settings)
    {
        auto shortcuts = settings.GetNamedObject(L"shortcuts", JsonObject());
        auto const controls = std::array{
            std::pair{ L"open-library", LibraryShortcutCombo() },
            std::pair{ L"open-profiles", ProfilesShortcutCombo() },
            std::pair{ L"open-mods", ModsShortcutCombo() },
            std::pair{ L"open-configuration", ConfigurationShortcutCombo() },
            std::pair{ L"open-activity", ActivityShortcutCombo() },
            std::pair{ L"open-settings", SettingsShortcutCombo() },
        };
        for (auto const& [action, combo] : controls)
        {
            auto const selected = combo.SelectedIndex();
            if (selected == 0 || selected > 9)
            {
                shortcuts.Remove(action);
                continue;
            }
            auto const existing = shortcuts.GetNamedValue(action, nullptr);
            auto shortcut = existing && existing.ValueType() == JsonValueType::Object
                ? existing.GetObject()
                : JsonObject();
            if (!shortcut.HasKey(L"modifiers"))
            {
                JsonArray modifiers;
                modifiers.Append(JsonValue::CreateStringValue(L"control"));
                modifiers.Append(JsonValue::CreateStringValue(L"alt"));
                shortcut.Insert(L"modifiers", modifiers);
            }
            shortcut.Insert(L"key", JsonValue::CreateStringValue(to_hstring(selected)));
            shortcuts.Insert(action, shortcut);
        }
        return shortcuts;
    }

    void MainWindow::UpdateNavigationShortcutConflict()
    {
        if (!m_core)
        {
            NavigationShortcutStatusText().Text({});
            return;
        }
        try
        {
            auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
            auto shortcuts = NavigationShortcutsFromControls(settings);
            if (auto const conflict = FindNavigationShortcutConflict(shortcuts))
            {
                NavigationShortcutStatusText().Text(Text(L"ShortcutConflictStatus"));
            }
            else
            {
                NavigationShortcutStatusText().Text({});
            }
        }
        catch (hresult_error const& error)
        {
            NavigationShortcutStatusText().Text(Text(L"OperationFailedPrefix") + L" " + error.message());
        }
    }

    void MainWindow::ConfigureNavigationAccelerators(JsonObject const& settings)
    {
        auto const accelerators = RootNavigation().KeyboardAccelerators();
        accelerators.Clear();
        auto const shortcuts = settings.GetNamedObject(L"shortcuts", JsonObject());
        for (auto const& [action, page] : NavigationShortcutActions)
        {
            auto const value = shortcuts.GetNamedValue(action, nullptr);
            if (!value || value.ValueType() != JsonValueType::Object)
            {
                continue;
            }
            auto const shortcut = value.GetObject();
            auto const key = shortcut.GetNamedString(L"key", L"");
            if (key.size() != 1 || key[0] < L'1' || key[0] > L'9')
            {
                continue;
            }

            auto modifiers = Windows::System::VirtualKeyModifiers::None;
            bool has_modifier{};
            auto const modifier_value = shortcut.GetNamedValue(L"modifiers", nullptr);
            if (modifier_value && modifier_value.ValueType() == JsonValueType::Array)
            {
                auto const values = modifier_value.GetArray();
                for (std::uint32_t index = 0; index < values.Size(); ++index)
                {
                    if (values.GetAt(index).ValueType() != JsonValueType::String)
                    {
                        continue;
                    }
                    auto const name = values.GetStringAt(index);
                    if (name == L"control")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Control;
                        has_modifier = true;
                    }
                    else if (name == L"alt")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Menu;
                        has_modifier = true;
                    }
                    else if (name == L"shift")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Shift;
                        has_modifier = true;
                    }
                    else if (name == L"super")
                    {
                        modifiers = modifiers | Windows::System::VirtualKeyModifiers::Windows;
                        has_modifier = true;
                    }
                }
            }
            if (!has_modifier)
            {
                continue;
            }

            Microsoft::UI::Xaml::Input::KeyboardAccelerator accelerator;
            auto const digit = static_cast<int>(key[0] - L'0');
            accelerator.Key(static_cast<Windows::System::VirtualKey>(
                static_cast<int>(Windows::System::VirtualKey::Number0) + digit));
            accelerator.Modifiers(modifiers);
            auto const weak = get_weak();
            auto const target_page = hstring(page);
            accelerator.Invoked([weak, target_page](
                Microsoft::UI::Xaml::Input::KeyboardAccelerator const&,
                Microsoft::UI::Xaml::Input::KeyboardAcceleratorInvokedEventArgs const& args)
            {
                if (auto self = weak.get())
                {
                    self->RequestNavigationToPage(target_page);
                    args.Handled(true);
                }
            });
            accelerators.Append(accelerator);
        }
    }

    void MainWindow::NavigationShortcut_SelectionChanged(
        IInspectable const&,
        SelectionChangedEventArgs const&)
    {
        if (!m_updating_navigation_shortcuts)
        {
            UpdateNavigationShortcutConflict();
        }
    }

    void MainWindow::RefreshSettings()
    {
        if (!m_core)
        {
            return;
        }
        try
        {
            SetSettingsControls(m_core->Request(MakeCommand(L"get-settings")).GetObject());
            if (CheckForUpdatesToggle().IsOn())
            {
                if (!m_startup_update_check_started)
                {
                    m_startup_update_check_started = true;
                    BeginAppUpdateCheck(true);
                }
            }
            else
            {
                AppUpdateStatusText().Text(Text(L"AppUpdateNoStartupCheckStatus"));
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
    }

    bool MainWindow::SaveSettingsFromControls()
    {
        if (!m_core)
        {
            SetStatus(Text(L"CoreUnavailableStatus"));
            return false;
        }
        try
        {
            auto const settings = m_core->Request(MakeCommand(L"get-settings")).GetObject();
            auto const appearance_item = AppearanceCombo().SelectedItem().as<ComboBoxItem>();
            settings.SetNamedValue(L"appearance", JsonValue::CreateStringValue(unbox_value<hstring>(appearance_item.Tag())));
            auto const channel_item = UpdateChannelCombo().SelectedItem().as<ComboBoxItem>();
            settings.SetNamedValue(L"update_channel", JsonValue::CreateStringValue(unbox_value<hstring>(channel_item.Tag())));
            settings.SetNamedValue(L"check_for_updates_on_start", JsonValue::CreateBooleanValue(CheckForUpdatesToggle().IsOn()));
            settings.SetNamedValue(L"download_updates_automatically", JsonValue::CreateBooleanValue(DownloadUpdatesAutomaticallyToggle().IsOn()));
            auto const shortcuts = NavigationShortcutsFromControls(settings);
            if (FindNavigationShortcutConflict(shortcuts))
            {
                NavigationShortcutStatusText().Text(Text(L"ShortcutConflictStatus"));
                SetStatus(Text(L"ShortcutConflictStatus"));
                return false;
            }
            settings.SetNamedValue(L"shortcuts", shortcuts);
            auto command = MakeCommand(L"save-settings");
            command.Insert(L"settings", settings);
            m_core->Request(command);
            SetSettingsControls(settings);
            SetStatus(Text(L"SettingsSavedStatus"));
            return true;
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
            return false;
        }
    }

    void MainWindow::SetAppUpdateBusy(bool busy)
    {
        m_app_update_operation_running = busy;
        CheckForUpdatesButton().IsEnabled(!busy);
        StageAppUpdateButton().IsEnabled(!busy && m_availableAppUpdate.has_value());
        AppUpdateProgressRing().IsActive(busy);
        AppUpdateProgressRing().Visibility(busy ? Visibility::Visible : Visibility::Collapsed);
    }

    void MainWindow::BeginAppUpdateCheck(bool allowAutomaticStaging)
    {
        if (!m_core)
        {
            AppUpdateStatusText().Text(Text(L"CoreUnavailableStatus"));
            return;
        }
        if (m_app_update_operation_running)
        {
            return;
        }
        m_availableAppUpdate.reset();
        SetAppUpdateBusy(true);
        StageAppUpdateButton().IsEnabled(false);
        AppUpdateStatusText().Text(Text(L"AppUpdateCheckingStatus"));
        AppUpdateDetailsText().Visibility(Visibility::Collapsed);
        CheckAppUpdateAsync(allowAutomaticStaging);
    }

    void MainWindow::BeginAppUpdateStage(std::string expected_tag, bool automatic)
    {
        if (!m_core || expected_tag.empty() || m_app_update_operation_running)
        {
            return;
        }
        SetAppUpdateBusy(true);
        AppUpdateStatusText().Text(Text(automatic ? L"AppUpdateAutoStagingStatus" : L"AppUpdateStagingStatus"));
        StageAppUpdateAsync(expected_tag, automatic);
    }

    winrt::fire_and_forget MainWindow::CheckAppUpdateAsync(bool allowAutomaticStaging)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"check-app-update");
        auto const channel_item = UpdateChannelCombo().SelectedItem().as<ComboBoxItem>();
        auto const expected_channel = Utf8(unbox_value<hstring>(channel_item.Tag()));
        bool update_available{};
        bool up_to_date{};
        bool malformed_response{};
        AvailableAppUpdate update;
        hstring error_message;

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const status = TryGetString(response, L"status");
            if (!status)
            {
                malformed_response = true;
            }
            else if (*status == L"up-to-date")
            {
                auto const channel = TryGetString(response, L"channel");
                up_to_date = channel && Utf8(*channel) == expected_channel
                    && (expected_channel == "stable" || expected_channel == "nightly");
                malformed_response = !up_to_date;
            }
            else if (*status == L"update-available")
            {
                auto const update_json = TryGetObject(response, L"update");
                std::optional<hstring> tag;
                std::optional<hstring> channel;
                std::optional<hstring> release_notes;
                std::optional<hstring> published_at;
                std::optional<hstring> source;
                JsonValue raw_version{ nullptr };
                JsonObject asset{ nullptr };
                if (update_json)
                {
                    tag = TryGetString(update_json, L"tag");
                    channel = TryGetString(update_json, L"channel");
                    release_notes = TryGetString(update_json, L"release_notes");
                    published_at = TryGetString(update_json, L"published_at");
                    source = TryGetString(update_json, L"source");
                    raw_version = update_json.GetNamedValue(L"version", nullptr);
                    asset = TryGetObject(update_json, L"asset");
                }
                std::optional<hstring> asset_name;
                std::optional<hstring> download_url;
                std::optional<std::uint64_t> size;
                std::optional<hstring> sha256;
                std::optional<hstring> signature_status;
                if (asset)
                {
                    asset_name = TryGetString(asset, L"name");
                    download_url = TryGetString(asset, L"download_url");
                    size = TryGetPositiveInteger(asset, L"size_bytes");
                    sha256 = TryGetString(asset, L"sha256");
                    signature_status = TryGetString(asset, L"signature_status");
                }
                auto const version_is_string = raw_version && raw_version.ValueType() == JsonValueType::String;
                auto const version_is_null = raw_version && raw_version.ValueType() == JsonValueType::Null;
                auto const version_text = version_is_string
                    ? raw_version.GetString()
                    : hstring{};
                auto const channel_is_valid = channel && Utf8(*channel) == expected_channel
                    && (expected_channel == "stable" || expected_channel == "nightly");
                auto const version_matches_channel = channel_is_valid
                    && ((*channel == L"stable" && version_is_string && !version_text.empty()
                            && version_text.size() <= 64
                            && std::none_of(version_text.begin(), version_text.end(), [](wchar_t character) { return std::iswcntrl(character); }))
                        || (*channel == L"nightly" && version_is_null));
                std::wstring tag_text = tag ? std::wstring(tag->c_str(), tag->size()) : std::wstring{};
                std::wstring download_url_text = download_url
                    ? std::wstring(download_url->c_str(), download_url->size())
                    : std::wstring{};
                auto const valid_tag = tag && !tag->empty() && tag->size() <= 64
                    && std::none_of(tag_text.begin(), tag_text.end(), [](wchar_t character) { return std::iswcntrl(character); })
                    && tag_text.find(L'/') == std::wstring::npos
                    && tag_text.find(L'\\') == std::wstring::npos
                    && ((expected_channel == "stable" && tag_text[0] == L'v')
                        || (expected_channel == "nightly" && std::wstring_view(tag_text).rfind(L"nightly-", 0) == 0));
                constexpr std::uint64_t MaxUpdateAssetBytes = 2ULL * 1024ULL * 1024ULL * 1024ULL;
                auto const valid_response = update_json
                    && valid_tag
                    && channel_is_valid
                    && version_matches_channel
                    && release_notes && release_notes->size() <= 512U * 1024U
                    && published_at && !published_at->empty() && published_at->size() <= 128
                    && source && *source == L"GitHub Releases"
                    && asset_name && *asset_name == L"Waypoint-windows-x86_64.zip"
                    && download_url && IsTrustedGithubReleaseUrl(std::wstring_view(download_url_text))
                    && size && *size <= MaxUpdateAssetBytes
                    && sha256 && IsSha256Hex(Utf8(*sha256))
                    && std::none_of(sha256->begin(), sha256->end(), [](wchar_t character) { return character >= L'A' && character <= L'F'; })
                    && signature_status && *signature_status == L"unsigned";
                if (valid_response)
                {
                    update.tag = Utf8(*tag);
                    update.version = version_is_string ? Utf8(version_text) : std::string{};
                    update.published_at = Utf8(*published_at);
                    update.release_notes = Utf8(*release_notes);
                    update.source = Utf8(*source);
                    update.asset_name = Utf8(*asset_name);
                    update.size_bytes = std::to_string(*size);
                    update.expected_sha256 = Utf8(*sha256);
                    update_available = true;
                }
                else
                {
                    malformed_response = true;
                }
            }
            else
            {
                malformed_response = true;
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
        SetAppUpdateBusy(false);
        if (malformed_response)
        {
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckFailedStatus") + L" " + Text(L"AppUpdateMalformedResponseError"));
            co_return;
        }
        if (!error_message.empty())
        {
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckFailedStatus") + L" " + error_message);
            co_return;
        }
        if (up_to_date)
        {
            m_availableAppUpdate.reset();
            StageAppUpdateButton().IsEnabled(false);
            AppUpdateDetailsText().Text(L"");
            AppUpdateDetailsText().Visibility(Visibility::Collapsed);
            AppUpdateStatusText().Text(Text(L"AppUpdateUpToDateStatus"));
            co_return;
        }
        if (update_available)
        {
            ShowAvailableAppUpdate(update);
            if (allowAutomaticStaging && m_download_updates_automatically && DownloadUpdatesAutomaticallyToggle().IsOn())
            {
                BeginAppUpdateStage(update.tag, true);
            }
            co_return;
        }

        m_availableAppUpdate.reset();
        StageAppUpdateButton().IsEnabled(false);
        AppUpdateDetailsText().Text(L"");
        AppUpdateDetailsText().Visibility(Visibility::Collapsed);
        AppUpdateStatusText().Text(Text(L"AppUpdateUnavailableStatus"));
    }

    void MainWindow::ShowAvailableAppUpdate(AvailableAppUpdate const& update)
    {
        m_availableAppUpdate = update;
        auto const visible_version = update.version.empty() ? update.tag : update.version;
        AppUpdateStatusText().Text(Text(L"AppUpdateAvailableStatus") + L" " + FromUtf8(visible_version));

        auto details = Text(L"AppUpdateTagLabel") + L": " + FromUtf8(update.tag) + L"\n";
        if (!update.version.empty())
        {
            details = details + Text(L"AppUpdateVersionLabel") + L": " + FromUtf8(update.version) + L"\n";
        }
        auto const source = update.source == "GitHub Releases"
            ? Text(L"AppUpdateSourceGitHubReleases")
            : FromUtf8(update.source);
        details = details
            + Text(L"AppUpdateSourceLabel") + L": " + source + L"\n"
            + Text(L"AppUpdatePublishedLabel") + L": " + FromUtf8(update.published_at) + L"\n"
            + Text(L"AppUpdateAssetLabel") + L": " + FromUtf8(update.asset_name) + L"\n"
            + Text(L"AppUpdateSizeLabel") + L": " + FromUtf8(update.size_bytes) + L"\n"
            + Text(L"AppUpdateExpectedHashLabel") + L": " + FromUtf8(update.expected_sha256) + L"\n"
            + Text(L"AppUpdateSignatureLabel") + L": " + Text(L"AppUpdateSignatureUnsigned");
        if (!update.release_notes.empty())
        {
            details = details + L"\n\n" + Text(L"AppUpdateReleaseNotesLabel") + L":\n" + FromUtf8(update.release_notes);
        }
        AppUpdateDetailsText().Text(details);
        AppUpdateDetailsText().Visibility(Visibility::Visible);
        StageAppUpdateButton().IsEnabled(!m_app_update_operation_running);
    }

    void MainWindow::CheckForUpdates_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!SaveSettingsFromControls())
        {
            return;
        }
        BeginAppUpdateCheck();
    }

    winrt::fire_and_forget MainWindow::StageAppUpdate_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_availableAppUpdate || m_app_update_operation_running)
        {
            co_return;
        }
        if (!SaveSettingsFromControls())
        {
            co_return;
        }

        ContentDialog confirm;
        confirm.XamlRoot(MainRoot().XamlRoot());
        confirm.Title(winrt::box_value(Text(L"AppUpdateConfirmTitle")));
        confirm.Content(winrt::box_value(Text(L"AppUpdateConfirmDescription") + L"\n\n" + Text(L"AppUpdateTagLabel")
            + L": " + FromUtf8(m_availableAppUpdate->tag)));
        confirm.PrimaryButtonText(Text(L"AppUpdateConfirmStage"));
        confirm.CloseButtonText(Text(L"CancelButton"));
        confirm.DefaultButton(ContentDialogButton::Close);
        auto const expected_tag = m_availableAppUpdate->tag;
        if (co_await confirm.ShowAsync() != ContentDialogResult::Primary)
        {
            co_return;
        }
        BeginAppUpdateStage(expected_tag, false);
    }

    winrt::fire_and_forget MainWindow::StageAppUpdateAsync(std::string expected_tag, bool automatic)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto const selected_update = m_availableAppUpdate;
        auto command = MakeCommand(L"stage-app-update");
        command.Insert(L"expected_tag", JsonValue::CreateStringValue(FromUtf8(expected_tag)));
        std::uint64_t expected_size{};
        if (!selected_update || selected_update->tag != expected_tag
            || !IsSha256Hex(selected_update->expected_sha256))
        {
            SetAppUpdateBusy(false);
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckAgainStatus"));
            co_return;
        }
        try
        {
            expected_size = std::stoull(selected_update->size_bytes);
        }
        catch (std::exception const&)
        {
            SetAppUpdateBusy(false);
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckAgainStatus"));
            co_return;
        }
        if (expected_size == 0 || expected_size > 2'147'483'648ULL)
        {
            SetAppUpdateBusy(false);
            AppUpdateStatusText().Text(Text(L"AppUpdateCheckAgainStatus"));
            co_return;
        }
        command.Insert(L"expected_sha256", JsonValue::CreateStringValue(FromUtf8(selected_update->expected_sha256)));
        command.Insert(L"expected_size", JsonValue::CreateNumberValue(static_cast<double>(expected_size)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        hstring error_message;
        std::string staged_path;
        std::string verified_hash;
        std::string integrity_status;
        std::string tag;
        std::string platform_target;
        std::string size_bytes;
        bool malformed_response{};

        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_path = TryGetString(response, L"path");
            auto const raw_hash = TryGetString(response, L"sha256");
            auto const raw_integrity = TryGetString(response, L"integrity_status");
            auto const raw_tag = TryGetString(response, L"tag");
            auto const raw_platform_target = TryGetString(response, L"platform_target");
            auto const raw_signature = TryGetString(response, L"signature_status");
            auto const size = TryGetPositiveInteger(response, L"size_bytes");
            if (selected_update && selected_update->tag == expected_tag
                && raw_path && !raw_path->empty()
                && raw_hash && IsSha256Hex(Utf8(*raw_hash))
                && Utf8(*raw_hash) == selected_update->expected_sha256
                && raw_integrity && *raw_integrity == L"sha256-verified"
                && raw_tag && Utf8(*raw_tag) == expected_tag
                && raw_platform_target && *raw_platform_target == L"windows-x86_64"
                && raw_signature && *raw_signature == L"unsigned"
                && size && std::to_string(*size) == selected_update->size_bytes)
            {
                staged_path = Utf8(*raw_path);
                verified_hash = Utf8(*raw_hash);
                integrity_status = Utf8(*raw_integrity);
                tag = Utf8(*raw_tag);
                platform_target = Utf8(*raw_platform_target);
                size_bytes = std::to_string(*size);
            }
            else
            {
                malformed_response = true;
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
        SetAppUpdateBusy(false);
        if (malformed_response)
        {
            auto const failure_status = automatic ? L"AppUpdateAutoStageFailedStatus" : L"AppUpdateStageFailedStatus";
            AppUpdateStatusText().Text(Text(failure_status) + L" " + Text(L"AppUpdateMalformedResponseError"));
            co_return;
        }
        if (!error_message.empty())
        {
            auto const failure_status = automatic ? L"AppUpdateAutoStageFailedStatus" : L"AppUpdateStageFailedStatus";
            AppUpdateStatusText().Text(Text(failure_status) + L" " + error_message);
            co_return;
        }
        if (staged_path.empty() || verified_hash.empty() || tag.empty())
        {
            AppUpdateStatusText().Text(Text(L"AppUpdateUnavailableStatus"));
            co_return;
        }

        m_availableAppUpdate.reset();
        StageAppUpdateButton().IsEnabled(false);
        auto details = Text(L"AppUpdateTagLabel") + L": " + FromUtf8(tag) + L"\n"
            + Text(L"AppUpdatePlatformLabel") + L": " + FromUtf8(platform_target) + L"\n"
            + Text(L"AppUpdateStagedPathLabel") + L": " + FromUtf8(staged_path) + L"\n"
            + Text(L"AppUpdateSizeLabel") + L": " + FromUtf8(size_bytes) + L"\n"
            + Text(L"AppUpdateVerifiedHashLabel") + L": " + FromUtf8(verified_hash) + L"\n"
            + Text(L"AppUpdateSignatureLabel") + L": " + Text(L"AppUpdateSignatureUnsigned");
        if (!integrity_status.empty())
        {
            auto const integrity = integrity_status == "sha256-verified"
                ? Text(L"AppUpdateIntegritySha256Verified")
                : FromUtf8(integrity_status);
            details = details + L"\n" + Text(L"AppUpdateIntegrityLabel") + L": " + integrity;
        }
        AppUpdateDetailsText().Text(details);
        AppUpdateDetailsText().Visibility(Visibility::Visible);
        AppUpdateStatusText().Text(Text(automatic ? L"AppUpdateAutoStagedStatus" : L"AppUpdateStagedStatus"));
    }

    void MainWindow::SaveSettings_Click(IInspectable const&, RoutedEventArgs const&)
    {
        SaveSettingsFromControls();
    }
}
