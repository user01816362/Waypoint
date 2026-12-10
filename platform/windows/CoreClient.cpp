#include "pch.h"
#include "CoreClient.h"

#include <waypoint_core.h>

using namespace winrt;
using namespace winrt::Windows::Data::Json;

namespace
{
    std::wstring ExecutableDirectory()
    {
        std::vector<wchar_t> buffer(512);
        for (;;)
        {
            auto const count = GetModuleFileNameW(nullptr, buffer.data(), static_cast<DWORD>(buffer.size()));
            if (count == 0)
            {
                throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"Cannot determine the Waypoint application directory.");
            }
            if (count < static_cast<DWORD>(buffer.size()))
            {
                return std::filesystem::path(std::wstring(buffer.data(), count)).parent_path().wstring();
            }
            if (buffer.size() >= 32768)
            {
                throw hresult_error(E_FAIL, L"The Waypoint application path is too long.");
            }
            buffer.resize(std::min<std::size_t>(buffer.size() * 2, 32768));
        }
    }

    std::wstring LocalDataDirectory()
    {
        PWSTR raw_path{};
        auto const result = SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_CREATE, nullptr, &raw_path);
        if (FAILED(result) || raw_path == nullptr)
        {
            throw hresult_error(FAILED(result) ? result : E_FAIL, L"Cannot locate the current user's local data directory.");
        }
        std::filesystem::path path(raw_path);
        CoTaskMemFree(raw_path);
        return (path / L"Waypoint").wstring();
    }

    std::string ToUtf8(std::wstring_view value)
    {
        if (value.empty())
        {
            return {};
        }
        auto const required = WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), nullptr, 0, nullptr, nullptr);
        if (required <= 0)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"Cannot encode the Waypoint data path.");
        }
        std::string result(static_cast<std::size_t>(required), '\0');
        auto const written = WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), result.data(), required, nullptr, nullptr);
        if (written != required)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"Cannot encode the Waypoint data path.");
        }
        return result;
    }

    hstring ToHString(std::string_view value)
    {
        if (value.empty())
        {
            return {};
        }
        auto const required = MultiByteToWideChar(
            CP_UTF8, MB_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), nullptr, 0);
        if (required <= 0)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"The manager returned invalid UTF-8 data.");
        }
        std::wstring result(static_cast<std::size_t>(required), L'\0');
        auto const written = MultiByteToWideChar(
            CP_UTF8, MB_ERR_INVALID_CHARS, value.data(), static_cast<int>(value.size()), result.data(), required);
        if (written != required)
        {
            throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"The manager returned invalid UTF-8 data.");
        }
        return hstring(result);
    }

    struct BufferReleaser
    {
        WaypointByteBuffer buffer{};
        void(__cdecl* release)(WaypointByteBuffer){};
        ~BufferReleaser()
        {
            if (release != nullptr)
            {
                release(buffer);
            }
        }
    };

    std::atomic_uint64_t next_request_id{ 1 };
}

CoreClient::CoreClient()
{
    auto const library_path = std::filesystem::path(ExecutableDirectory()) / L"waypoint_desktop_ffi.dll";
    m_library = LoadLibraryExW(
        library_path.c_str(), nullptr, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    if (m_library == nullptr)
    {
        auto const error = GetLastError();
        throw hresult_error(
            HRESULT_FROM_WIN32(error),
            L"The Waypoint Rust core library is missing beside the application executable.");
    }

    try
    {
        m_abi_version = reinterpret_cast<AbiVersionFunction>(GetProcAddress(m_library, "waypoint_core_abi_version"));
        auto const create = reinterpret_cast<CreateFunction>(GetProcAddress(m_library, "waypoint_core_create"));
        m_destroy = reinterpret_cast<DestroyFunction>(GetProcAddress(m_library, "waypoint_core_destroy"));
        m_dispatch = reinterpret_cast<DispatchFunction>(GetProcAddress(m_library, "waypoint_core_dispatch"));
        m_buffer_free = reinterpret_cast<BufferFreeFunction>(GetProcAddress(m_library, "waypoint_core_buffer_free"));
        if (m_abi_version == nullptr || create == nullptr || m_destroy == nullptr ||
            m_dispatch == nullptr || m_buffer_free == nullptr)
        {
            throw hresult_error(E_FAIL, L"The Waypoint Rust core library does not expose the required ABI.");
        }
        if (m_abi_version() != 1)
        {
            throw hresult_error(E_FAIL, L"The Waypoint Rust core library uses an incompatible ABI version.");
        }

        auto const data_directory = ToUtf8(LocalDataDirectory());
        m_handle = create(reinterpret_cast<std::uint8_t const*>(data_directory.data()), data_directory.size());
        if (m_handle == nullptr)
        {
            throw hresult_error(E_FAIL, L"The Waypoint Rust core could not initialize its local data store.");
        }
    }
    catch (...)
    {
        if (m_handle != nullptr && m_destroy != nullptr)
        {
            m_destroy(m_handle);
            m_handle = nullptr;
        }
        FreeLibrary(m_library);
        m_library = nullptr;
        throw;
    }
}

CoreClient::~CoreClient()
{
    if (m_handle != nullptr && m_destroy != nullptr)
    {
        m_destroy(m_handle);
    }
    if (m_library != nullptr)
    {
        FreeLibrary(m_library);
    }
}

IJsonValue CoreClient::Request(JsonObject const& command) const
{
    if (m_handle == nullptr || m_dispatch == nullptr || m_buffer_free == nullptr)
    {
        throw hresult_error(E_FAIL, L"The Waypoint Rust core is not available.");
    }

    auto const request_id = L"windows-" + to_hstring(next_request_id.fetch_add(1, std::memory_order_relaxed));
    JsonObject request;
    request.Insert(L"schema_version", JsonValue::CreateNumberValue(1));
    request.Insert(L"request_id", JsonValue::CreateStringValue(request_id));
    request.Insert(L"command", command);
    auto const request_json = ToUtf8(request.Stringify().c_str());
    if (request_json.size() > 16 * 1024 * 1024)
    {
        throw hresult_error(E_FAIL, L"The manager request exceeds the supported size.");
    }
    auto const response_buffer = m_dispatch(
        m_handle, reinterpret_cast<std::uint8_t const*>(request_json.data()), request_json.size());
    BufferReleaser release{ response_buffer, m_buffer_free };
    if (response_buffer.data == nullptr || response_buffer.length == 0 || response_buffer.length > 16 * 1024 * 1024)
    {
        throw hresult_error(E_FAIL, L"The Waypoint Rust core returned an invalid response buffer.");
    }

    auto const response_text = ToHString(std::string_view(
        reinterpret_cast<char const*>(response_buffer.data), response_buffer.length));
    JsonObject response{ nullptr };
    if (!JsonObject::TryParse(response_text, response))
    {
        throw hresult_error(E_FAIL, L"The Waypoint Rust core returned invalid JSON.");
    }
    if (!response.GetNamedBoolean(L"success", false))
    {
        auto const error = response.GetNamedObject(L"error", nullptr);
        auto const message = error ? error.GetNamedString(L"message", L"The manager request failed.") : L"The manager request failed.";
        throw hresult_error(E_FAIL, message);
    }
    return response.GetNamedValue(L"result", JsonValue::CreateNullValue());
}
