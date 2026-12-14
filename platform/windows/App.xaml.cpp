#include "pch.h"
#include "App.xaml.h"
#include <cstdio>
#include "MainWindow.xaml.h"

namespace winrt::WaypointWindows::implementation
{
    App::App()
    {
        InitializeComponent();
    }

    void App::OnLaunched(Microsoft::UI::Xaml::LaunchActivatedEventArgs const&)
    {
        try
        {
            m_window = winrt::make<MainWindow>();
            m_window.Activate();
        }
        catch (winrt::hresult_error const& error)
        {
            std::fwprintf(stderr, L"Waypoint startup failed (0x%08X) %ls\n",
                static_cast<unsigned int>(error.code().value), error.message().c_str());
            std::fflush(stderr);
            throw;
        }
    }
}
