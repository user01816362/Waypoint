import AppKit
import SwiftUI

@MainActor
private final class WaypointAppDelegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

@main
struct WaypointMacApp: App {
    @NSApplicationDelegateAdaptor private var appDelegate: WaypointAppDelegate
    @State private var model = ShellModel()
    @State private var selection: DesktopSection? = .library

    var body: some Scene {
        Window("Waypoint", id: "main") {
            ContentView(model: model, selection: $selection)
                .modifier(AppearanceSyncModifier(model: model))
        }
        .defaultSize(width: 1080, height: 720)
        .commands {
            NavigationCommands(selection: $selection, model: model)
            CommandGroup(replacing: .appSettings) {
                Button(waypointString("navigation.settings")) {
                    selection = .settings
                }
                .keyboardShortcut(",", modifiers: .command)
                .disabled(model.configurationDraftIsDirty)
            }
        }
    }
}

private struct AppearanceSyncModifier: ViewModifier {
    let model: ShellModel

    func body(content: Content) -> some View {
        content
            .onAppear {
                model.appearance.applyToApplication()
            }
            .onChange(of: model.appearance) { _, newValue in
                newValue.applyToApplication()
            }
    }
}

private struct NavigationCommands: Commands {
    @Binding var selection: DesktopSection?
    let model: ShellModel

    var body: some Commands {
        CommandMenu(waypointString("navigation.menu_title")) {
            ForEach(NavigationShortcutAction.allCases) { action in
                navigationCommand(action)
            }
        }
    }

    @ViewBuilder
    private func navigationCommand(_ action: NavigationShortcutAction) -> some View {
        let performNavigation: () -> Void = {
            switch action {
            case .library: selection = .library
            case .profiles: selection = .profiles
            case .mods: selection = .mods
            case .configuration: selection = .configuration
            case .activity:
                model.selectedSettingsTab = .diagnostics
                selection = .settings
            case .settings:
                selection = .settings
            }
        }
        if let shortcut = model.shortcuts[action.id],
           let key = shortcut.key.first {
            Button(action.title, action: performNavigation)
                .keyboardShortcut(
                    KeyEquivalent(key),
                    modifiers: navigationShortcutModifiers(shortcut.modifiers)
                )
                .disabled(model.configurationDraftIsDirty)
        } else {
            Button(action.title, action: performNavigation)
                .disabled(model.configurationDraftIsDirty)
        }
    }
}
