import Observation
import AppKit
import SwiftUI
import Testing
@testable import Waypoint

@MainActor
struct NavigationTests {
    @Test func switchingSectionsKeepsTheWindowUsable() async throws {
        _ = NSApplication.shared
        let model = ShellModel(checkAtStartup: false)
        _ = try #require(model.bridge)
        let selection = Selection()
        let view = ContentView(model: model, selection: Binding(
            get: { selection.current },
            set: { selection.current = $0 }
        ))
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1080, height: 720),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        defer { window.close() }
        for section in DesktopSection.allCases.reversed() {
            selection.current = section
            await Task.yield()
            host.layoutSubtreeIfNeeded()
            #expect(host.bounds.width > 0)
            #expect(host.bounds.height > 0)
            #expect(!section.title.hasPrefix("navigation."))
            #expect(selection.current == section)
        }
    }

    @Observable private final class Selection {
        var current: DesktopSection? = .library
    }
}
