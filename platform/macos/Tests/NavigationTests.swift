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
        #expect(DesktopSection.profiles.title == "Presets")
        let deployed = waypointString("deploy.status_deployed_count", "12")
        #expect(!deployed.contains("%") && deployed.contains("12"))
        let conflict = waypointString("mods.subtitle_conflicts_with", "mod.a")
        #expect(!conflict.contains("%") && conflict.contains("mod.a"))
        let storage = waypointString("settings.storage_scan_summary", "4", "12 MB")
        #expect(!storage.contains("%") && storage.contains("4") && storage.contains("12 MB"))
        let prunedSkipped = waypointString("settings.storage_pruned_skipped_referenced", "2")
        #expect(!prunedSkipped.contains("%") && prunedSkipped.contains("2"))
        let prunedModified = waypointString("settings.storage_pruned_skipped_modified", "1")
        #expect(!prunedModified.contains("%") && prunedModified.contains("1"))
        let prunedPending = waypointString("settings.storage_pruned_pending_recovery", "3")
        #expect(!prunedPending.contains("%") && prunedPending.contains("3"))
        let bulkCycle = waypointString("mods.bulk_skipped_dependency_cycle", "1", "mod.a")
        #expect(!bulkCycle.contains("%") && bulkCycle.contains("1") && bulkCycle.contains("mod.a"))
        let bulkDependent = waypointString("mods.bulk_skipped_required_by_dependent", "2", "mod.b")
        #expect(!bulkDependent.contains("%") && bulkDependent.contains("2") && bulkDependent.contains("mod.b"))
        #expect(executionEnvironmentDisplayName("incompatible-arch") == "Incompatible Architecture")
        #expect(executionEnvironmentDisplayName("windows-emulation") == "Windows Emulation")
        #expect(executionEnvironmentDisplayName("macos-rosetta") == "Rosetta 2")
        #expect(executionEnvironmentDisplayName("steam-proton") == "Proton")
    }

    @Test func deploymentStatusAndLaunchPlanParsersValidatePayloads() throws {
        let committedPayload: [String: Any] = [
            "installation_id": "inst-1",
            "has_deployment": true,
            "operation_id": "deploy-42",
            "profile_id": "default",
            "phase": "committed",
            "deployed_file_count": 12,
            "backup_count": 2,
            "game_files_modified": true,
            "modded_launch_available": true,
        ]
        let committed = try CoreBridge.parseDeploymentStatus(from: committedPayload, expectedInstallationID: "inst-1")
        #expect(committed.isCommitted)
        #expect(!committed.isInterrupted)
        #expect(committed.deployedFileCount == 12)
        #expect(committed.backupCount == 2)

        let interruptedPayload: [String: Any] = [
            "installation_id": "inst-1",
            "has_deployment": true,
            "operation_id": "deploy-43",
            "profile_id": "default",
            "phase": "deploying",
            "deployed_file_count": 3,
            "backup_count": 1,
            "game_files_modified": true,
            "modded_launch_available": true,
        ]
        let interrupted = try CoreBridge.parseDeploymentStatus(from: interruptedPayload, expectedInstallationID: "inst-1")
        #expect(interrupted.isInterrupted)
        #expect(!interrupted.isCommitted)

        let launchPayload: [String: Any] = [
            "installation_id": "inst-1",
            "launch_options": [
                "custom_args": "-console",
                "proton_dll_override": "winhttp.dll",
            ],
            "parsed_env": ["WINEDLLOVERRIDES": "winhttp=n,b"],
            "parsed_prefix": [String](),
            "parsed_args": ["-console"],
            "proton_detected": true,
            "suggested_dll_override": "winhttp.dll",
            "effective_dll_override": "winhttp.dll",
            "execution_environment": "steam-proton",
            "steam_launch_options_preview": "WINEDLLOVERRIDES=\"winhttp=n,b\" %command% -console",
            "standard_launch_uri": "steam://rungameid/12345",
            "modded_launch_available": true,
            "notes": ["Doorstop detected."],
        ]
        let plan = try CoreBridge.parseLaunchPlan(from: launchPayload, expectedInstallationID: "inst-1")
        #expect(plan.protonDetected)
        #expect(plan.suggestedDLLOverride == "winhttp.dll")
        #expect(plan.steamLaunchOptionsPreview == "WINEDLLOVERRIDES=\"winhttp=n,b\" %command% -console")
        #expect(plan.launchOptions.customArgs == "-console")
    }

    @Test func thunderstoreCatalogAndOptionalChecksumParsersValidatePayloads() throws {
        let sourcePayload: [String: Any] = [
            "id": "thunderstore-lethal-company",
            "name": "Lethal Company (Thunderstore)",
            "index_url": "https://thunderstore.io/c/lethal-company/api/v1/package/",
            "origin": "user-added",
            "format": "thunderstore-v1",
            "enabled": true,
            "cached_package_count": 500,
            "fetched_at_unix_seconds": 1_700_000_000,
            "freshness": "fresh",
            "last_refresh_status": "succeeded",
            "last_refresh_attempt_at_unix_seconds": 1_700_000_000,
            "last_refresh_error_code": NSNull(),
        ]
        let summary = try CoreBridge.catalogSummary(from: sourcePayload)
        #expect(summary.format == .thunderstoreV1)
        #expect(summary.cachedPackageCount == 500)

        let presetPayload: [String: Any] = [
            "id": "thunderstore-lethal-company",
            "name": "Lethal Company (Thunderstore)",
            "community_slug": "lethal-company",
            "game_id": "lethal-company",
            "index_url": "https://thunderstore.io/c/lethal-company/api/v1/package/",
            "catalog_format": "thunderstore-v1",
            "already_added": false,
        ]
        let preset = try CoreBridge.catalogPresetSummary(from: presetPayload)
        #expect(preset.catalogFormat == .thunderstoreV1)
        #expect(!preset.alreadyAdded)

        let detailPayload: [String: Any] = [
            "catalog_id": "thunderstore-lethal-company",
            "catalog_name": "Lethal Company (Thunderstore)",
            "origin": "user-added",
            "format": "thunderstore-v1",
            "freshness": "fresh",
            "package": [
                "id": "bepinex-bepinexpack",
                "name": "BepInExPack",
                "author": "BepInEx",
                "description": "BepInEx framework pack.",
                "categories": ["Tools", "Libraries"],
                "is_deprecated": false,
                "downloads": 42_000,
                "rating_score": 120,
                "icon_url": "https://example.com/icon.png",
                "package_url": "https://thunderstore.io/c/lethal-company/p/BepInEx/BepInExPack/",
                "releases": [[
                    "version": "5.4.21",
                    "release_notes": "Stable release",
                    "dependencies": [[String: Any]](),
                    "conflicts": [String](),
                    "targets": [[
                        "game_id": "lethal-company",
                        "game_builds": [String](),
                        "runtimes": [String](),
                        "operating_system": "any",
                        "architecture": "any",
                    ]],
                    "artifacts": [[
                        "filename": "BepInEx-BepInExPack-5.4.21.zip",
                        "download_url": "https://thunderstore.io/package/download/BepInEx/BepInExPack/5.4.21/",
                        "size_bytes": 4_096,
                        "sha256": NSNull(),
                        "checksum_status": "computed-on-download",
                        "operating_system": "any",
                        "architecture": "any",
                    ]],
                ]],
            ],
        ]
        let detail = try CoreBridge.catalogPackageDetail(from: detailPayload)
        #expect(detail.format == .thunderstoreV1)
        #expect(detail.package.downloads == 42_000)
        #expect(detail.package.categories == ["Tools", "Libraries"])
        let release = try #require(detail.package.releases.first)
        #expect(release.artifacts.first?.sha256 == nil)
        #expect(release.artifacts.first?.checksumStatus == "computed-on-download")
        #expect(release.hasArtifactForCurrentMacBuild)
    }

    @Test func profileConfigFileParserHandlesInstallationSourceAndSyncStatus() throws {
        let row: [String: Any] = [
            "relative_path": "BepInEx/config/sample.cfg",
            "format": "cfg",
            "raw_text": "[Audio]\nMasterVolume = 0.8\n",
            "has_override": true,
            "config_source": "installation",
            "synced_with_installation": true,
            "entries": [[
                "section": "Audio",
                "key": "MasterVolume",
                "value": "0.8",
                "default_value": "1.0",
                "description": "Volume",
                "value_kind": "float",
                "acceptable_values": [String](),
                "min_value": 0.0,
                "max_value": 1.0,
            ]],
        ]
        let parsed = try CoreBridge.parseProfileConfigFile(from: row)
        #expect(parsed.configSource == .installation)
        #expect(parsed.syncedWithInstallation == true)
        #expect(parsed.entries.count == 1)
    }

    @Test func formattedByteCountAndSizeLocalizationsAvoidLiteralBytesSuffix() {
        let expectedMegabytes = ByteCountFormatter.string(fromByteCount: 14_300_000, countStyle: .file)
        #expect(formattedByteCount(14_300_000) == expectedMegabytes)
        #expect(formattedByteCount(UInt64.max) == ByteCountFormatter.string(fromByteCount: Int64.max, countStyle: .file))

        let artifactDetail = waypointString("catalog.artifact_detail", "mod.zip", "14.3 MB", "mac-os", "aarch64")
        #expect(!artifactDetail.contains("%"))
        #expect(artifactDetail.contains("mod.zip"))
        #expect(artifactDetail.contains("14.3 MB"))
        #expect(!artifactDetail.localizedCaseInsensitiveContains("bytes"))

        let planArtifact = waypointString("catalog.install_plan_artifact", "mod.zip", "14.3 MB", "sha256")
        #expect(!planArtifact.contains("%"))
        #expect(planArtifact.contains("mod.zip"))
        #expect(planArtifact.contains("14.3 MB"))
        #expect(!planArtifact.localizedCaseInsensitiveContains("bytes"))

        let recoveryFiles = waypointString("recovery.file_count", "12", "14.3 MB")
        #expect(!recoveryFiles.contains("%"))
        #expect(recoveryFiles.contains("12"))
        #expect(recoveryFiles.contains("14.3 MB"))
        #expect(!recoveryFiles.localizedCaseInsensitiveContains("bytes"))

        #expect(waypointString("catalog.technical_details") == "Technical Details")
        #expect(waypointString("action.copy") == "Copy")
        #expect(waypointString("action.copied") == "Copied")
        let sourceHash = waypointString("mods.source_sha256", "abcdef")
        #expect(!sourceHash.contains("%") && sourceHash.contains("abcdef"))
    }

    @Test func activityEntriesResolveLocalizedTitlesAcrossNewEvents() {
        let codes = [
            "installation_deployment_committed",
            "installation_vanilla_restored",
            "installation_launch_options_saved",
            "profile_mods_bulk_removed",
            "staged_update_recovered",
            "unused_packages_pruned",
        ]
        let fallbackTitle = waypointString("activity.event.unknown")
        for code in codes {
            let entry = ActivityEntry(
                id: code,
                timestampUnixMillis: 1_700_000_000_000,
                code: code,
                component: "package",
                level: "info"
            )
            #expect(!entry.title.hasPrefix("activity.event."))
            #expect(entry.title != fallbackTitle)
        }
        let unknown = ActivityEntry(
            id: "unknown",
            timestampUnixMillis: 1_700_000_000_000,
            code: "unrecognized_future_code",
            component: "manager",
            level: "info"
        )
        #expect(unknown.title == fallbackTitle)
    }

    @MainActor
    @Observable
    final class Selection {
        var current: DesktopSection? = .library
    }
}
