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

    @Test func appearancePreferenceMapsToExpectedNSAppearance() {
        #expect(AppearancePreference.system.nsAppearance == nil)
        #expect(AppearancePreference.light.nsAppearance?.name == .aqua)
        #expect(AppearancePreference.dark.nsAppearance?.name == .darkAqua)
    }

    @Test func importScopeRemappedLocalizationFormatsBothArguments() {
        let formatted = waypointString("profile.import_scope_remapped", "A", "B")
        #expect(!formatted.contains("%@"))
        #expect(formatted.contains("A"))
        #expect(formatted.contains("B"))
    }

    @Test func desktopSectionsExcludeActivityAndIncludeGameScopedWorkspaces() {
        #expect(DesktopSection.allCases == [.library, .mods, .profiles, .configuration, .settings])
        #expect(!DesktopSection.allCases.contains(where: { $0.rawValue == "activity" }))
        #expect(DesktopSection.mods.isGameScoped)
        #expect(DesktopSection.profiles.isGameScoped)
        #expect(DesktopSection.configuration.isGameScoped)
        #expect(!DesktopSection.library.isGameScoped)
        #expect(!DesktopSection.settings.isGameScoped)
        #expect(NavigationShortcutAction.allCases.contains(.activity))
    }

    @Test func configFileEntryCompositeKeyMatchesRustFormat() {
        let sectioned = ProfileConfigFileEntry(
            section: "Audio",
            key: "MasterVolume",
            value: "0.8",
            defaultValue: "1.0",
            description: "Volume",
            valueKind: .float,
            acceptableValues: [],
            minValue: 0.0,
            maxValue: 1.0
        )
        #expect(sectioned.compositeKey == "Audio::MasterVolume")

        let unsectioned = ProfileConfigFileEntry(
            section: "",
            key: "Debug",
            value: "false",
            defaultValue: nil,
            description: "",
            valueKind: .boolean,
            acceptableValues: [],
            minValue: nil,
            maxValue: nil
        )
        #expect(unsectioned.compositeKey == "Debug")
    }

    @Test func runtimeInspectionParsesAndFormatsUniversalAndRosetta() throws {
        let payload: [String: Any] = [
            "installation_id": "inst-1",
            "present": true,
            "inspection": [
                "executable_format": "macho-universal",
                "architectures": ["arm64", "x86_64"],
                "primary_executable": "Game.app/Contents/MacOS/Game",
                "engine": "unity-mono",
                "runtime": "mono",
                "execution_environment": "native",
                "detected_loaders": ["bepinex", "unity-doorstop"],
                "evidence": ["executable format: macho-universal (arm64, x86_64)"],
            ],
        ]
        let parsed = try CoreBridge.parseRuntimeInspectionResponse(from: payload, expectedInstallationID: "inst-1")
        #expect(parsed.inspection.engineDisplayName == "Unity (Mono)")
        #expect(parsed.inspection.formattedArchitectures.contains("arm64"))
        #expect(parsed.inspection.formattedArchitectures.contains("x86_64"))
        #expect(parsed.inspection.formattedLoaders == "BepInEx, Doorstop")
    }

    @Test func profileHealthAndCascadePreviewParsersValidatePayloads() throws {
        let healthPayload: [String: Any] = [
            "profile_id": "default",
            "revision": 4,
            "status": "warning",
            "error_count": 0,
            "warning_count": 1,
            "file_conflict_count": 0,
            "missing_dependency_count": 0,
            "disabled_dependency_count": 1,
            "update_available_count": 0,
            "issues": [[
                "severity": "warning",
                "code": "disabled-dependency",
                "package_id": "mod.b",
                "related_packages": ["mod.a"],
                "detail": "One or more required dependencies are currently disabled.",
                "fixable_action": "enable-dependencies",
            ]],
        ]
        let health = try CoreBridge.parseProfileHealthReport(from: healthPayload, expectedProfileID: "default")
        #expect(health.status == .warning)
        #expect(health.issues.count == 1)
        #expect(health.issues.first?.fixableAction == "enable-dependencies")

        let togglePayload: [String: Any] = [
            "profile_id": "default",
            "revision": 4,
            "package_id": "mod.b",
            "target_enabled": true,
            "already_in_state": false,
            "dependencies_to_enable": ["mod.a"],
            "missing_dependencies": [String](),
            "dependants_to_disable": [String](),
        ]
        let preview = try CoreBridge.parseModTogglePreview(from: togglePayload)
        #expect(preview.requiresCascadeConfirmation)
        #expect(preview.dependenciesToEnable == ["mod.a"])
    }

    @Test func shareCodePreviewParserHandlesCollisionAndScope() throws {
        let payload: [String: Any] = [
            "profile_id": "preset-1",
            "name": "Co-op",
            "profile_name": "Co-op",
            "mod_count": 5,
            "enabled_count": 4,
            "existing_revision": 2,
            "collision": true,
            "source_target": ["kind": "unassigned"],
            "source_target_display_name": NSNull(),
            "target": ["kind": "installation", "installation_id": "inst-1"],
            "target_display_name": "Sample Game",
            "scope_changed": true,
        ]
        let parsed = try CoreBridge.parseProfileCodePreview(from: payload, code: "WPT1-ABC")
        #expect(parsed.collision)
        #expect(parsed.existingRevision == 2)
        #expect(parsed.scopeChanged)
        #expect(parsed.enabledCount == 4)
        #expect(parsed.modCount == 5)
    }

    @Test func newLocalizationKeysResolveCleanly() {
        let health = waypointString("mods.health_warnings", "3")
        #expect(!health.contains("%1$@") && health.contains("3"))
        let preset = waypointString("library.preset_pill", "Default", "6", "8")
        #expect(!preset.contains("%") && preset.contains("Default") && preset.contains("6") && preset.contains("8"))
        let cascade = waypointString("mods.cascade_enable_message", "mod.b", "mod.a")
        #expect(!cascade.contains("%") && cascade.contains("mod.b") && cascade.contains("mod.a"))
    }

    @MainActor
    @Observable
    final class Selection {
        var current: DesktopSection? = .library
    }
}
