#pragma once
#include <winrt/Windows.ApplicationModel.DataTransfer.h>
#include <winrt/Windows.Storage.h>
#include <winrt/Microsoft.UI.Text.h>
#include <winrt/Microsoft.Windows.ApplicationModel.Resources.h>
#include "MainWindow.xaml.h"
#include "NativeFileDialogs.h"
#include <chrono>
#include <array>
#include <atomic>
#include <cmath>
#include <ctime>
#include <map>
#include <set>
#include <cwctype>
#include <iomanip>
#include <limits>
#include <sstream>
#include <utility>
#include <winrt/Microsoft.UI.Windowing.h>
#include <winrt/Microsoft.UI.Xaml.Automation.h>
#include <winrt/Microsoft.UI.Xaml.Media.h>
#include <winrt/Windows.System.h>

using namespace winrt;
using namespace winrt::Windows::Data::Json;
using namespace winrt::Windows::Foundation;
using namespace winrt::Microsoft::UI::Xaml;
using namespace winrt::Microsoft::UI::Xaml::Automation;
using namespace winrt::Microsoft::UI::Xaml::Controls;
using namespace winrt::Microsoft::Windows::ApplicationModel::Resources;

namespace waypoint_window_support
{
    struct BoolGuard
    {
        bool& flag;
        bool previous;

        explicit BoolGuard(bool& target) noexcept
            : flag(target), previous(target)
        {
            flag = true;
        }

        BoolGuard(BoolGuard const&) = delete;
        BoolGuard& operator=(BoolGuard const&) = delete;

        ~BoolGuard() noexcept
        {
            flag = previous;
        }
    };

    inline std::wstring SearchKey(hstring const& input)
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

    inline hstring NormalizeLineEndingsToLf(std::wstring_view text)
    {
        std::wstring normalized;
        normalized.reserve(text.size());
        for (std::size_t index = 0; index < text.size(); ++index)
        {
            if (text[index] == L'\r')
            {
                normalized.push_back(L'\n');
                if (index + 1U < text.size() && text[index + 1U] == L'\n')
                {
                    ++index;
                }
            }
            else
            {
                normalized.push_back(text[index]);
            }
        }
        return hstring(normalized);
    }

    inline constexpr std::array<std::pair<wchar_t const*, wchar_t const*>, 6> NavigationShortcutActions{{
        { L"open-library", L"library" },
        { L"open-profiles", L"profiles" },
        { L"open-mods", L"mods" },
        { L"open-configuration", L"configuration" },
        { L"open-activity", L"activity" },
        { L"open-settings", L"settings" },
    }};

    inline std::optional<std::pair<std::wstring, std::wstring>> FindNavigationShortcutConflict(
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

    inline JsonObject StringCommand(hstring const& type, wchar_t const* key, hstring const& value)
    {
        JsonObject command;
        command.Insert(L"type", JsonValue::CreateStringValue(type));
        command.Insert(key, JsonValue::CreateStringValue(value));
        return command;
    }

    inline std::string Utf8(hstring const& value)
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

    inline hstring FromUtf8(std::string_view value)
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

    inline std::optional<JsonArray> TryGetArray(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Array)
        {
            return std::nullopt;
        }
        return value.GetArray();
    }

    inline JsonObject TryGetObject(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::Object)
        {
            return nullptr;
        }
        return value.GetObject();
    }

    inline JsonObject CloneOrEmptyObject(JsonObject const& object, wchar_t const* name)
    {
        auto const existing = TryGetObject(object, name);
        if (!existing)
        {
            return JsonObject{};
        }
        JsonObject copy{ nullptr };
        if (JsonObject::TryParse(existing.Stringify(), copy) && copy)
        {
            return copy;
        }
        return JsonObject{};
    }

    inline winrt::Microsoft::UI::Xaml::Style LookupStyle(wchar_t const* key)
    {
        if (auto const app = winrt::Microsoft::UI::Xaml::Application::Current())
        {
            if (auto const value = app.Resources().TryLookup(winrt::box_value(key)))
            {
                return value.try_as<winrt::Microsoft::UI::Xaml::Style>();
            }
        }
        return nullptr;
    }

    inline winrt::Microsoft::UI::Xaml::Media::Brush LookupBrushInDictionary(
        winrt::Microsoft::UI::Xaml::ResourceDictionary const& dictionary,
        winrt::Microsoft::UI::Xaml::ElementTheme theme,
        winrt::Windows::Foundation::IInspectable const& key)
    {
        if (!dictionary)
        {
            return nullptr;
        }
        auto try_theme_dictionary = [&](wchar_t const* theme_name) -> winrt::Microsoft::UI::Xaml::Media::Brush
        {
            if (auto const themes = dictionary.ThemeDictionaries())
            {
                if (auto const theme_obj = themes.TryLookup(winrt::box_value(theme_name)))
                {
                    if (auto const theme_dict = theme_obj.try_as<winrt::Microsoft::UI::Xaml::ResourceDictionary>())
                    {
                        if (auto const value = theme_dict.TryLookup(key))
                        {
                            if (auto const brush = value.try_as<winrt::Microsoft::UI::Xaml::Media::Brush>())
                            {
                                return brush;
                            }
                        }
                    }
                }
            }
            return nullptr;
        };

        if (theme == winrt::Microsoft::UI::Xaml::ElementTheme::Light)
        {
            if (auto const brush = try_theme_dictionary(L"Light"))
            {
                return brush;
            }
        }
        else if (theme == winrt::Microsoft::UI::Xaml::ElementTheme::Dark)
        {
            if (auto const brush = try_theme_dictionary(L"Dark"))
            {
                return brush;
            }
            if (auto const brush = try_theme_dictionary(L"Default"))
            {
                return brush;
            }
        }

        if (auto const merged = dictionary.MergedDictionaries())
        {
            for (std::uint32_t index = merged.Size(); index > 0U; --index)
            {
                if (auto const brush = LookupBrushInDictionary(merged.GetAt(index - 1U), theme, key))
                {
                    return brush;
                }
            }
        }
        return nullptr;
    }

    inline winrt::Microsoft::UI::Xaml::Media::Brush LookupBrush(
        wchar_t const* key,
        winrt::Microsoft::UI::Xaml::ElementTheme theme = winrt::Microsoft::UI::Xaml::ElementTheme::Default)
    {
        if (auto const app = winrt::Microsoft::UI::Xaml::Application::Current())
        {
            auto const resources = app.Resources();
            if (!resources)
            {
                return nullptr;
            }
            auto resolved_theme = theme;
            if (resolved_theme == winrt::Microsoft::UI::Xaml::ElementTheme::Default)
            {
                resolved_theme = app.RequestedTheme() == winrt::Microsoft::UI::Xaml::ApplicationTheme::Dark
                    ? winrt::Microsoft::UI::Xaml::ElementTheme::Dark
                    : winrt::Microsoft::UI::Xaml::ElementTheme::Light;
            }
            auto const boxed_key = winrt::box_value(key);
            if (auto const brush = LookupBrushInDictionary(resources, resolved_theme, boxed_key))
            {
                return brush;
            }
            if (auto const value = resources.TryLookup(boxed_key))
            {
                return value.try_as<winrt::Microsoft::UI::Xaml::Media::Brush>();
            }
        }
        return nullptr;
    }

    inline hstring FormatByteSize(std::uint64_t bytes)
    {
        constexpr double kib = 1024.0;
        constexpr double mib = 1024.0 * 1024.0;
        constexpr double gib = 1024.0 * 1024.0 * 1024.0;
        if (bytes < 1024ULL)
        {
            return to_hstring(bytes) + L" B";
        }
        std::wostringstream stream;
        stream << std::fixed << std::setprecision(1);
        auto const value = static_cast<double>(bytes);
        if (value < mib)
        {
            stream << (value / kib) << L" KB";
        }
        else if (value < gib)
        {
            stream << (value / mib) << L" MB";
        }
        else
        {
            stream << (value / gib) << L" GB";
        }
        return hstring(stream.str());
    }

    inline constexpr wchar_t const* CurrentCatalogArchitecture() noexcept
    {
#if defined(_M_ARM64)
        return L"aarch64";
#else
        return L"x86-64";
#endif
    }

    inline bool IsCompatibleCatalogPlatform(hstring const& operating_system, hstring const& architecture) noexcept
    {
        bool const os_ok = operating_system == L"windows" || operating_system == L"any";
        bool const arch_ok = architecture == CurrentCatalogArchitecture() || architecture == L"any";
        return os_ok && arch_ok;
    }

    inline constexpr wchar_t const* CurrentUpdatePlatformTarget() noexcept
    {
#if defined(_M_ARM64)
        return L"windows-arm64";
#else
        return L"windows-x86_64";
#endif
    }

    inline constexpr wchar_t const* CurrentUpdateAssetName() noexcept
    {
#if defined(_M_ARM64)
        return L"Waypoint-windows-arm64.zip";
#else
        return L"Waypoint-windows-x86_64.zip";
#endif
    }

    inline std::optional<hstring> TryGetString(JsonObject const& object, wchar_t const* name)
    {
        auto const value = object.GetNamedValue(name, nullptr);
        if (!value || value.ValueType() != JsonValueType::String)
        {
            return std::nullopt;
        }
        return value.GetString();
    }

    inline std::optional<std::uint64_t> TryGetUnsigned(JsonObject const& object, wchar_t const* name)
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

    inline bool TryGetNullableUnsigned(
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

    inline hstring FormatCount(hstring const& format, std::uint64_t count)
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

    inline std::optional<std::uint64_t> TryGetPositiveInteger(JsonObject const& object, wchar_t const* name)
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

    inline std::optional<std::uint64_t> TryGetNonnegativeInteger(JsonObject const& object, wchar_t const* name)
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
        std::optional<std::string> sha256;
        std::string checksum_status;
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

    inline std::optional<CatalogPackageDownloadResult> TryParseCatalogPackageDownloadResult(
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
            || !modded_launch_available || modded_launch_available.ValueType() != JsonValueType::Boolean)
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

    inline bool IsSha256Hex(std::string_view value)
    {
        return value.size() == 64
            && std::all_of(value.begin(), value.end(), [](unsigned char ch)
            {
                return (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');
            });
    }

    inline bool IsTrustedGithubReleaseUrl(std::wstring_view value)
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

    inline constexpr std::uint32_t LocalPackagePreviewEntryLimit = 200;
    inline constexpr std::size_t MaxProfileConfigBytes = 1024U * 1024U;

    inline std::wstring FormatUtcTimestamp(std::uint64_t seconds)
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

    struct UniqueWin32Handle
    {
        HANDLE handle{ INVALID_HANDLE_VALUE };

        UniqueWin32Handle() noexcept = default;
        explicit UniqueWin32Handle(HANDLE value) noexcept
            : handle(value)
        {
        }

        UniqueWin32Handle(UniqueWin32Handle const&) = delete;
        UniqueWin32Handle& operator=(UniqueWin32Handle const&) = delete;

        UniqueWin32Handle(UniqueWin32Handle&& other) noexcept
            : handle(std::exchange(other.handle, INVALID_HANDLE_VALUE))
        {
        }

        UniqueWin32Handle& operator=(UniqueWin32Handle&& other) noexcept
        {
            if (this != &other)
            {
                reset();
                handle = std::exchange(other.handle, INVALID_HANDLE_VALUE);
            }
            return *this;
        }

        ~UniqueWin32Handle() noexcept
        {
            reset();
        }

        [[nodiscard]] bool valid() const noexcept
        {
            return handle != INVALID_HANDLE_VALUE && handle != nullptr;
        }

        void reset() noexcept
        {
            if (valid())
            {
                CloseHandle(handle);
                handle = INVALID_HANDLE_VALUE;
            }
        }
    };

    inline std::atomic_uint64_t NextTempFileNonce{ 1U };

    [[nodiscard]] inline bool IsNameSurrogateReparsePoint(HANDLE handle) noexcept
    {
        FILE_ATTRIBUTE_TAG_INFO tag_info{};
        if (!GetFileInformationByHandleEx(
                handle,
                FileAttributeTagInfo,
                &tag_info,
                static_cast<DWORD>(sizeof(tag_info))))
        {
            return true;
        }
        if ((tag_info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) == 0U)
        {
            return false;
        }
        return tag_info.ReparseTag == 0U
            || IsReparseTagNameSurrogate(tag_info.ReparseTag) != 0U;
    }

    inline std::string ReadTextFile(hstring const& path)
    {
        constexpr std::uint64_t maximum_size = 8ULL * 1024ULL * 1024ULL;
        if (path.empty())
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeOpened"));
        }

        UniqueWin32Handle file(CreateFileW(
            path.c_str(),
            GENERIC_READ,
            FILE_SHARE_READ,
            nullptr,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_SEQUENTIAL_SCAN | FILE_FLAG_OPEN_REPARSE_POINT,
            nullptr));
        if (!file.valid())
        {
            DWORD const last_error = GetLastError();
            throw hresult_error(
                HRESULT_FROM_WIN32(last_error),
                winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeOpened"));
        }

        BY_HANDLE_FILE_INFORMATION info{};
        if (!GetFileInformationByHandle(file.handle, &info)
            || GetFileType(file.handle) != FILE_TYPE_DISK
            || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0U)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeReadOrIs"));
        }

        if ((info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0U)
        {
            if (IsNameSurrogateReparsePoint(file.handle))
            {
                throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeReadOrIs"));
            }

            file.reset();
            file = UniqueWin32Handle(CreateFileW(
                path.c_str(),
                GENERIC_READ,
                FILE_SHARE_READ,
                nullptr,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_SEQUENTIAL_SCAN,
                nullptr));
            if (!file.valid())
            {
                DWORD const last_error = GetLastError();
                throw hresult_error(
                    HRESULT_FROM_WIN32(last_error),
                    winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeOpened"));
            }

            info = {};
            if (!GetFileInformationByHandle(file.handle, &info)
                || GetFileType(file.handle) != FILE_TYPE_DISK
                || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0U
                || ((info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0U
                    && IsNameSurrogateReparsePoint(file.handle)))
            {
                throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeReadOrIs"));
            }
        }

        std::uint64_t const file_size =
            (static_cast<std::uint64_t>(info.nFileSizeHigh) << 32U)
            | static_cast<std::uint64_t>(info.nFileSizeLow);
        if (file_size > maximum_size)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeReadOrIs"));
        }

        std::string bytes;
        bytes.reserve(static_cast<std::size_t>(file_size));
        std::vector<char> buffer(64U * 1024U);
        for (;;)
        {
            DWORD read_now{};
            if (!ReadFile(
                    file.handle,
                    buffer.data(),
                    static_cast<DWORD>(buffer.size()),
                    &read_now,
                    nullptr))
            {
                DWORD const last_error = GetLastError();
                throw hresult_error(
                    HRESULT_FROM_WIN32(last_error),
                    winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeRead"));
            }
            if (read_now == 0U)
            {
                break;
            }
            if (bytes.size() > static_cast<std::size_t>(maximum_size) - static_cast<std::size_t>(read_now))
            {
                throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedProfileFileCouldNotBeReadOrIs"));
            }
            bytes.append(buffer.data(), static_cast<std::size_t>(read_now));
        }
        return bytes;
    }

    inline void WriteTextFile(hstring const& path, std::string_view contents)
    {
        constexpr std::size_t maximum_size = 15U * 1024U * 1024U;
        if (contents.size() > maximum_size)
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheExportedDataExceedsTheSupportedFileSize"));
        }
        if (path.empty())
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
        }

        {
            UniqueWin32Handle existing_dest(CreateFileW(
                path.c_str(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                nullptr,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                nullptr));
            if (existing_dest.valid())
            {
                BY_HANDLE_FILE_INFORMATION dest_info{};
                if (!GetFileInformationByHandle(existing_dest.handle, &dest_info)
                    || GetFileType(existing_dest.handle) != FILE_TYPE_DISK
                    || (dest_info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0U
                    || ((dest_info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0U
                        && IsNameSurrogateReparsePoint(existing_dest.handle)))
                {
                    throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
                }
            }
            else
            {
                DWORD const dest_error = GetLastError();
                if (dest_error != ERROR_FILE_NOT_FOUND)
                {
                    throw hresult_error(
                        HRESULT_FROM_WIN32(dest_error),
                        winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
                }
            }
        }

        std::filesystem::path const dest_path(path.c_str());
        std::filesystem::path const parent_dir = dest_path.parent_path();
        std::wstring const base_name = dest_path.filename().wstring();
        if (base_name.empty() || base_name == L"." || base_name == L"..")
        {
            throw hresult_error(E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
        }

        DWORD const pid = GetCurrentProcessId();
        std::uint64_t const tick = GetTickCount64() & 0xFFFFULL;
        std::wstring temp_path_str;
        UniqueWin32Handle temp_file;
        DWORD create_error = ERROR_FILE_EXISTS;
        for (std::uint32_t attempt = 0U; attempt < 64U; ++attempt)
        {
            std::uint64_t const seq = NextTempFileNonce.fetch_add(1U, std::memory_order_relaxed);
            std::wstring const candidate_name = L".waypoint-" + std::to_wstring(pid)
                + L"-" + std::to_wstring(tick)
                + L"-" + std::to_wstring(seq) + L".tmp";
            std::filesystem::path const candidate_path = parent_dir.empty()
                ? std::filesystem::path(candidate_name)
                : (parent_dir / candidate_name);
            temp_path_str = candidate_path.wstring();

            UniqueWin32Handle candidate(CreateFileW(
                temp_path_str.c_str(),
                GENERIC_WRITE,
                0U,
                nullptr,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
                nullptr));
            if (candidate.valid())
            {
                temp_file = std::move(candidate);
                create_error = ERROR_SUCCESS;
                break;
            }
            create_error = GetLastError();
            if (create_error != ERROR_FILE_EXISTS && create_error != ERROR_ALREADY_EXISTS)
            {
                break;
            }
        }
        if (!temp_file.valid())
        {
            throw hresult_error(
                HRESULT_FROM_WIN32(create_error),
                winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
        }

        struct TempFileCleanupGuard
        {
            UniqueWin32Handle& handle;
            std::wstring const& temp_path;
            bool committed{};

            TempFileCleanupGuard(UniqueWin32Handle& target_handle, std::wstring const& target_path) noexcept
                : handle(target_handle), temp_path(target_path)
            {
            }

            TempFileCleanupGuard(TempFileCleanupGuard const&) = delete;
            TempFileCleanupGuard& operator=(TempFileCleanupGuard const&) = delete;

            ~TempFileCleanupGuard() noexcept
            {
                if (!committed)
                {
                    handle.reset();
                    if (!temp_path.empty())
                    {
                        DeleteFileW(temp_path.c_str());
                    }
                }
            }
        };
        TempFileCleanupGuard cleanup(temp_file, temp_path_str);

        std::size_t total_written{};
        while (total_written < contents.size())
        {
            std::size_t const remaining = contents.size() - total_written;
            DWORD const chunk = static_cast<DWORD>(std::min<std::size_t>(remaining, 1024U * 1024U));
            DWORD written_now{};
            if (!WriteFile(
                    temp_file.handle,
                    contents.data() + total_written,
                    chunk,
                    &written_now,
                    nullptr)
                || written_now == 0U)
            {
                DWORD const last_error = GetLastError();
                throw hresult_error(
                    last_error != ERROR_SUCCESS ? HRESULT_FROM_WIN32(last_error) : E_FAIL,
                    winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeWritten"));
            }
            total_written += static_cast<std::size_t>(written_now);
        }

        if (!FlushFileBuffers(temp_file.handle))
        {
            DWORD const last_error = GetLastError();
            throw hresult_error(
                HRESULT_FROM_WIN32(last_error),
                winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeSavedCompletely"));
        }
        if (!CloseHandle(std::exchange(temp_file.handle, INVALID_HANDLE_VALUE)))
        {
            DWORD const last_error = GetLastError();
            throw hresult_error(
                HRESULT_FROM_WIN32(last_error),
                winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeSavedCompletely"));
        }
        if (!MoveFileExW(
                temp_path_str.c_str(),
                path.c_str(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
        {
            DWORD const last_error = GetLastError();
            throw hresult_error(
                HRESULT_FROM_WIN32(last_error),
                winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeSavedCompletely"));
        }
        cleanup.committed = true;
    }

    inline std::string ProfileIdForImport(std::uint64_t value)
    {
        return "imported-" + std::to_string(value);
    }

    inline bool IsRightToLeftLanguage(std::wstring_view locale)
    {
        auto const separator = locale.find_first_of(L"-_");
        auto const language = locale.substr(0, separator);
        return language == L"ar" || language == L"he" || language == L"fa" || language == L"ur";
    }

    inline bool SystemLanguageIsRightToLeft()
    {
        auto const language_id = GetUserDefaultUILanguage();
        auto const primary = PRIMARYLANGID(language_id);
        return primary == LANG_ARABIC || primary == LANG_HEBREW || primary == LANG_PERSIAN || primary == LANG_URDU;
    }
}
