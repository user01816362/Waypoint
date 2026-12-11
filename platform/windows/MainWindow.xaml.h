#pragma once
#include "MainWindow.g.h"
#include "CoreClient.h"
#include <winrt/Microsoft.Windows.ApplicationModel.Resources.h>

namespace winrt::WaypointWindows::implementation
{
    struct MainWindow : MainWindowT<MainWindow>
    {
        MainWindow();

        void NavigationView_SelectionChanged(
            Microsoft::UI::Xaml::Controls::NavigationView const& sender,
            Microsoft::UI::Xaml::Controls::NavigationViewSelectionChangedEventArgs const& args);
        void ProfilesList_SelectionChanged(
            IInspectable const& sender,
            Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const& args);
        void ProfileAction_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        void ManageProfiles_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget RefreshDiagnostics_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveDiagnostics_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);
        winrt::fire_and_forget SaveSettings_Click(IInspectable const& sender, Microsoft::UI::Xaml::RoutedEventArgs const& args);

    private:
        struct ProfileRow
        {
            std::string id;
            std::string name;
            std::uint64_t revision{};
            bool active{};
        };

        winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader m_resources{ nullptr };
        std::unique_ptr<CoreClient> m_core;
        std::vector<ProfileRow> m_profiles;
        std::optional<std::string> m_diagnosticPreview;
        bool m_updating_profiles{};

        winrt::hstring Text(wchar_t const* key) const;
        void SetStatus(winrt::hstring const& value);
        void ShowPage(winrt::hstring const& page);
        void RefreshLibrary();
        void RefreshProfiles();
        void EnableProfileActions(bool enabled);
        void RefreshSettings();
        winrt::fire_and_forget HandleProfileAction(winrt::hstring action);
        winrt::Windows::Data::Json::JsonObject MakeCommand(winrt::hstring const& type) const;
        void SetSettingsAppearance(winrt::Windows::Data::Json::JsonObject const& settings);
        void ReportFailure(winrt::hresult_error const& error);
    };
}

namespace winrt::WaypointWindows::factory_implementation
{
    struct MainWindow : MainWindowT<MainWindow, implementation::MainWindow> {};
}
