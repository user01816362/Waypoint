#pragma once
#include "App.g.h"

namespace winrt::WaypointWindows::implementation
{
    struct App : AppT<App>
    {
        App();
        void OnLaunched(Microsoft::UI::Xaml::LaunchActivatedEventArgs const& args);

    private:
        Microsoft::UI::Xaml::Window m_window{ nullptr };
    };
}

namespace winrt::WaypointWindows::factory_implementation
{
    struct App : AppT<App, implementation::App> {};
}
