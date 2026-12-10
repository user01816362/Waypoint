#pragma once
#include <waypoint_core.h>

namespace winrt::Windows::Data::Json
{
    struct JsonObject;
    struct IJsonValue;
}

class CoreClient final
{
public:
    CoreClient();
    ~CoreClient();

    CoreClient(CoreClient const&) = delete;
    CoreClient& operator=(CoreClient const&) = delete;

    winrt::Windows::Data::Json::IJsonValue Request(
        winrt::Windows::Data::Json::JsonObject const& command) const;

private:
    using AbiVersionFunction = std::uint32_t(__cdecl*)();
    using CreateFunction = WaypointCoreOpaque* (__cdecl*)(std::uint8_t const*, std::size_t);
    using DestroyFunction = void(__cdecl*)(WaypointCoreOpaque*);
    using DispatchFunction = WaypointByteBuffer(__cdecl*)(
        WaypointCoreOpaque*, std::uint8_t const*, std::size_t);
    using BufferFreeFunction = void(__cdecl*)(WaypointByteBuffer);

    HMODULE m_library{};
    WaypointCoreOpaque* m_handle{};
    AbiVersionFunction m_abi_version{};
    DestroyFunction m_destroy{};
    DispatchFunction m_dispatch{};
    BufferFreeFunction m_buffer_free{};
};
