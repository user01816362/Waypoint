import SwiftUI

@main
struct WaypointMacApp: App {
    @State private var model = ShellModel()

    var body: some Scene {
        WindowGroup {
            ContentView(model: model)
                .preferredColorScheme(model.appearance.colorScheme)
        }
        .defaultSize(width: 1180, height: 760)

        Settings {
            SettingsScreen(model: model)
                .frame(minWidth: 480, minHeight: 420)
        }
    }
}
