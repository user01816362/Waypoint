import AppKit
import SwiftUI

@MainActor
private enum UnsavedAlertGuard {
    static var isPresenting = false
}

@MainActor
private func presentUnsavedConfigurationAlert(
    for window: NSWindow?,
    model: ShellModel,
    completion: @escaping @MainActor (Bool) -> Void
) {
    guard !UnsavedAlertGuard.isPresenting else {
        completion(false)
        return
    }
    UnsavedAlertGuard.isPresenting = true

    let canSave = model.configFileDraftIsDirty
        && !model.jsonConfigurationDraftIsDirty
        && model.pendingSaveConfigFileHandler != nil
    let alert = NSAlert()
    alert.alertStyle = .warning
    alert.messageText = waypointString("configuration.unsaved_file_title")
    alert.informativeText = waypointString("configuration.unsaved_window_message")

    if canSave {
        alert.addButton(withTitle: waypointString("action.save"))
        let discardButton = alert.addButton(withTitle: waypointString("configuration.discard_changes"))
        discardButton.hasDestructiveAction = true
        alert.addButton(withTitle: waypointString("action.cancel"))
    } else {
        alert.addButton(withTitle: waypointString("action.cancel"))
        let discardButton = alert.addButton(withTitle: waypointString("configuration.discard_changes"))
        discardButton.hasDestructiveAction = true
    }

    let finish: @MainActor (Bool) -> Void = { shouldProceed in
        UnsavedAlertGuard.isPresenting = false
        completion(shouldProceed)
    }

    let handleResponse: @MainActor (NSApplication.ModalResponse) -> Void = { response in
        if canSave {
            switch response {
            case .alertFirstButtonReturn:
                if let saveHandler = model.pendingSaveConfigFileHandler {
                    Task { @MainActor in
                        let saved = await saveHandler()
                        finish(saved)
                    }
                } else {
                    finish(false)
                }
            case .alertSecondButtonReturn:
                model.pendingDiscardConfigFileHandler?()
                model.pendingDiscardJSONDraftHandler?()
                model.configFileDraftIsDirty = false
                model.jsonConfigurationDraftIsDirty = false
                finish(true)
            default:
                finish(false)
            }
        } else {
            switch response {
            case .alertSecondButtonReturn:
                model.pendingDiscardConfigFileHandler?()
                model.pendingDiscardJSONDraftHandler?()
                model.configFileDraftIsDirty = false
                model.jsonConfigurationDraftIsDirty = false
                finish(true)
            default:
                finish(false)
            }
        }
    }

    if var target = window {
        while let sheet = target.attachedSheet {
            target = sheet
        }
        alert.beginSheetModal(for: target) { response in
            Task { @MainActor in
                handleResponse(response)
            }
        }
    } else {
        Task { @MainActor in
            handleResponse(alert.runModal())
        }
    }
}

@MainActor
private final class WaypointAppDelegate: NSObject, NSApplicationDelegate {
    weak var model: ShellModel?
    private var allowTerminationOnce = false

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if allowTerminationOnce {
            allowTerminationOnce = false
            return .terminateNow
        }
        guard let model, model.configurationDraftIsDirty else {
            return .terminateNow
        }
        guard !UnsavedAlertGuard.isPresenting else {
            return .terminateCancel
        }
        let targetWindow = sender.keyWindow ?? sender.mainWindow ?? sender.windows.first(where: \.isVisible)
        presentUnsavedConfigurationAlert(for: targetWindow, model: model) { [weak self] shouldTerminate in
            if shouldTerminate {
                self?.allowTerminationOnce = true
            }
            sender.reply(toApplicationShouldTerminate: shouldTerminate)
        }
        return .terminateLater
    }
}

@MainActor
private final class WindowCloseDelegateProxy: NSObject, NSWindowDelegate {
    weak var model: ShellModel?
    nonisolated(unsafe) weak var originalDelegate: (any NSWindowDelegate)?
    private var allowCloseOnce = false

    override nonisolated func responds(to aSelector: Selector!) -> Bool {
        if aSelector == #selector(NSWindowDelegate.windowShouldClose(_:)) {
            return true
        }
        return super.responds(to: aSelector) || (originalDelegate?.responds(to: aSelector) ?? false)
    }

    override nonisolated func forwardingTarget(for aSelector: Selector!) -> Any? {
        if aSelector == #selector(NSWindowDelegate.windowShouldClose(_:)) {
            return nil
        }
        if let originalDelegate, originalDelegate.responds(to: aSelector) {
            return originalDelegate
        }
        return super.forwardingTarget(for: aSelector)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if allowCloseOnce {
            allowCloseOnce = false
            return originalDelegate?.windowShouldClose?(sender) ?? true
        }
        guard let model, model.configurationDraftIsDirty else {
            return originalDelegate?.windowShouldClose?(sender) ?? true
        }
        guard !UnsavedAlertGuard.isPresenting else {
            return false
        }
        presentUnsavedConfigurationAlert(for: sender, model: model) { [weak self, weak sender] shouldClose in
            guard let self, let sender, shouldClose else { return }
            self.allowCloseOnce = true
            sender.performClose(nil)
        }
        return false
    }
}

@MainActor
private final class WindowObservingNSView: NSView {
    var onWindowAvailable: ((NSWindow) -> Void)?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let window {
            onWindowAvailable?(window)
        }
    }
}

private struct WindowCloseGuardView: NSViewRepresentable {
    let model: ShellModel

    @MainActor
    final class Coordinator {
        let proxy = WindowCloseDelegateProxy()

        func attach(to window: NSWindow) {
            if window.delegate !== proxy {
                proxy.originalDelegate = window.delegate
                window.delegate = proxy
            }
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeNSView(context: Context) -> WindowObservingNSView {
        let view = WindowObservingNSView()
        let coordinator = context.coordinator
        coordinator.proxy.model = model
        view.onWindowAvailable = { [weak coordinator] window in
            coordinator?.attach(to: window)
        }
        return view
    }

    func updateNSView(_ nsView: WindowObservingNSView, context: Context) {
        let coordinator = context.coordinator
        coordinator.proxy.model = model
        nsView.onWindowAvailable = { [weak coordinator] window in
            coordinator?.attach(to: window)
        }
        if let window = nsView.window {
            coordinator.attach(to: window)
        }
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
                .background {
                    WindowCloseGuardView(model: model)
                }
                .onAppear {
                    appDelegate.model = model
                }
        }
        .defaultSize(width: 1080, height: 720)
        .commands {
            NavigationCommands(selection: $selection, model: model)
            CommandGroup(replacing: .appSettings) {
                Button(waypointString("navigation.settings")) {
                    if model.configFileDraftIsDirty {
                        model.pendingSettingsTabAfterNavigation = .general
                        model.pendingNavigationRequest = .settings
                    } else {
                        model.selectedSettingsTab = .general
                        selection = .settings
                    }
                }
                .keyboardShortcut(",", modifiers: .command)
                .disabled(model.jsonConfigurationDraftIsDirty)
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
            let target: DesktopSection
            let tab: SettingsTab?
            switch action {
            case .library:
                target = .library
                tab = nil
            case .profiles:
                target = .profiles
                tab = nil
            case .mods:
                target = .mods
                tab = nil
            case .configuration:
                target = .configuration
                tab = nil
            case .activity:
                target = .settings
                tab = .diagnostics
            case .settings:
                target = .settings
                tab = .general
            }
            if model.configFileDraftIsDirty {
                model.pendingSettingsTabAfterNavigation = tab
                model.pendingNavigationRequest = target
            } else {
                if let tab {
                    model.selectedSettingsTab = tab
                }
                selection = target
            }
        }
        if let shortcut = model.shortcuts[action.id],
           let key = shortcut.key.first {
            Button(action.title, action: performNavigation)
                .keyboardShortcut(
                    KeyEquivalent(key),
                    modifiers: navigationShortcutModifiers(shortcut.modifiers)
                )
                .disabled(model.jsonConfigurationDraftIsDirty)
        } else {
            Button(action.title, action: performNavigation)
                .disabled(model.jsonConfigurationDraftIsDirty)
        }
    }
}
