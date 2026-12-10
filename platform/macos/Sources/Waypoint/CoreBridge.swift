import Foundation
import Observation
import SwiftUI
import WaypointCore

struct ProfileSummary: Identifiable, Equatable {
    let id: String
    let name: String
    let revision: UInt64
    let installedCount: Int
    let enabledCount: Int
    let isActive: Bool
}

struct ProfileImportReview: Identifiable {
    let id: String
    let name: String
    let existingRevision: UInt64?
    let archiveJSON: String
}

struct ProfileHistoryRecord: Identifiable {
    var id: UInt64 { revision }
    let revision: UInt64
    let deleted: Bool
}

enum AppearancePreference: String, CaseIterable, Identifiable {
    case system
    case light
    case dark

    var id: String { rawValue }

    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

private final class CoreBridge {
    private let handle: OpaquePointer

    init() throws {
        let appSupport = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        let dataDirectory = appSupport.appendingPathComponent("Waypoint", isDirectory: true)
        try FileManager.default.createDirectory(
            at: dataDirectory,
            withIntermediateDirectories: true
        )
        let bytes = Array(dataDirectory.path.utf8)
        guard let created = bytes.withUnsafeBufferPointer({ buffer in
            waypoint_core_create(buffer.baseAddress, buffer.count)
        }) else {
            throw CoreBridgeError.unavailable
        }
        guard waypoint_core_abi_version() == 1 else {
            waypoint_core_destroy(created)
            throw CoreBridgeError.versionMismatch
        }
        handle = created
    }

    deinit {
        waypoint_core_destroy(handle)
    }

    func request(_ command: [String: Any]) throws -> Any {
        let request: [String: Any] = [
            "schema_version": 1,
            "request_id": UUID().uuidString,
            "command": command,
        ]
        guard JSONSerialization.isValidJSONObject(request) else {
            throw CoreBridgeError.invalidResponse
        }
        let data = try JSONSerialization.data(withJSONObject: request)
        let buffer = data.withUnsafeBytes { bytes in
            waypoint_core_dispatch(
                handle,
                bytes.bindMemory(to: UInt8.self).baseAddress,
                bytes.count
            )
        }
        defer { waypoint_core_buffer_free(buffer) }
        guard let responseBytes = buffer.data, buffer.length > 0 else {
            throw CoreBridgeError.invalidResponse
        }
        let responseData = Data(bytes: responseBytes, count: buffer.length)
        guard
            let response = try JSONSerialization.jsonObject(with: responseData) as? [String: Any],
            let succeeded = response["success"] as? Bool
        else {
            throw CoreBridgeError.invalidResponse
        }
        if succeeded, let result = response["result"] {
            return result
        }
        let error = response["error"] as? [String: Any]
        throw CoreBridgeError.requestFailed(error?["message"] as? String ?? waypointString("error.request_failed"))
    }
}

private enum CoreBridgeError: LocalizedError {
    case unavailable
    case versionMismatch
    case invalidResponse
    case requestFailed(String)

    var errorDescription: String? {
        switch self {
        case .unavailable: waypointString("error.manager_unavailable")
        case .versionMismatch: waypointString("error.version_mismatch")
        case .invalidResponse: waypointString("error.invalid_response")
        case .requestFailed(let message): message
        }
    }
}

@MainActor
@Observable
final class ShellModel {
    private let bridge: CoreBridge?

    var profiles: [ProfileSummary] = []
    var importReview: ProfileImportReview?
    var historyReview: [ProfileHistoryRecord] = []
    var historyProfile: ProfileSummary?
    var appearance: AppearancePreference = .system
    var updateChannel = "stable"
    var uiScalePercent = 100.0
    var locale = "system"
    var checkForUpdates = true
    var downloadUpdates = false
    var highContrast = false
    var reducedMotion = false
    var statusMessage = ""
    var selectedFolder: String?
    var runtimeVerifiedCellCount = 0
    var onboardingStep = "welcome"
    var onboardingStatus = "not-started"
    var diagnosticPreview: String?

    init() {
        do {
            bridge = try CoreBridge()
            refresh()
        } catch {
            bridge = nil
            statusMessage = error.localizedDescription
        }
    }

    func refresh() {
        do {
            if let overview = try bridge?.request(["type": "get-overview"]) as? [String: Any] {
                runtimeVerifiedCellCount = overview["runtime_verified_cells"] as? Int ?? 0
            }
            if let onboarding = try bridge?.request(["type": "get-onboarding"]) as? [String: Any] {
                onboardingStep = onboarding["step"] as? String ?? "welcome"
                onboardingStatus = onboarding["status"] as? String ?? "not-started"
            }
            if let rows = try bridge?.request(["type": "list-profiles"]) as? [[String: Any]] {
                profiles = rows.compactMap { row in
                    guard let id = row["id"] as? String,
                          let name = row["name"] as? String else { return nil }
                    return ProfileSummary(
                        id: id,
                        name: name,
                        revision: row["revision"] as? UInt64 ?? 0,
                        installedCount: row["installed_package_count"] as? Int ?? 0,
                        enabledCount: row["enabled_package_count"] as? Int ?? 0,
                        isActive: row["is_active"] as? Bool ?? false
                    )
                }
            }
            if let settings = try bridge?.request(["type": "get-settings"]) as? [String: Any] {
                appearance = AppearancePreference(rawValue: settings["appearance"] as? String ?? "system") ?? .system
                updateChannel = settings["update_channel"] as? String ?? "stable"
                uiScalePercent = Double(settings["ui_scale_percent"] as? Int ?? 100)
                locale = settings["locale"] as? String ?? "system"
                checkForUpdates = settings["check_for_updates_on_start"] as? Bool ?? true
                downloadUpdates = settings["download_updates_automatically"] as? Bool ?? false
                highContrast = settings["high_contrast"] as? Bool ?? false
                reducedMotion = settings["reduced_motion"] as? Bool ?? false
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func createProfile(name: String) {
        perform(["type": "create-profile", "name": name], success: waypointString("status.profile_created"))
    }

    func selectProfile(_ profile: ProfileSummary) {
        perform(["type": "select-profile", "profile_id": profile.id], success: waypointString("status.active_profile_changed"))
    }

    func cloneProfile(_ profile: ProfileSummary, name: String) {
        perform(["type": "clone-profile", "source_id": profile.id, "name": name], success: waypointString("status.profile_duplicated"))
    }

    func renameProfile(_ profile: ProfileSummary, name: String) {
        perform([
            "type": "rename-profile",
            "profile_id": profile.id,
            "name": name,
            "expected_revision": profile.revision,
        ], success: waypointString("status.profile_renamed"))
    }

    func deleteProfile(_ profile: ProfileSummary) {
        perform([
            "type": "delete-profile",
            "profile_id": profile.id,
            "expected_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("status.profile_deleted"))
    }

    func exportProfile(_ profile: ProfileSummary) -> Data? {
        do {
            guard let result = try bridge?.request([
                "type": "export-profile",
                "profile_id": profile.id,
            ]) as? [String: Any],
            let archiveJSON = result["archive_json"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            statusMessage = waypointString("status.profile_export_ready")
            return Data(archiveJSON.utf8)
        } catch {
            statusMessage = error.localizedDescription
            return nil
        }
    }

    func previewImport(_ url: URL) {
        let hasAccess = url.startAccessingSecurityScopedResource()
        defer { if hasAccess { url.stopAccessingSecurityScopedResource() } }
        do {
            let archiveJSON = try String(contentsOf: url, encoding: .utf8)
            guard let result = try bridge?.request([
                "type": "preview-profile-import",
                "archive_json": archiveJSON,
            ]) as? [String: Any],
            let id = result["profile_id"] as? String,
            let name = result["name"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            importReview = ProfileImportReview(
                id: id,
                name: name,
                existingRevision: result["existing_revision"] as? UInt64,
                archiveJSON: archiveJSON
            )
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func commitImport(_ review: ProfileImportReview, resolution: [String: Any]) {
        var command = resolution
        command["archive_json"] = review.archiveJSON
        command["type"] = "commit-profile-import"
        perform(command, success: waypointString("status.profile_import_completed"))
        importReview = nil
    }

    func loadHistory(for profile: ProfileSummary) {
        do {
            let result = try bridge?.request([
                "type": "list-profile-history",
                "profile_id": profile.id,
            ]) as? [[String: Any]] ?? []
            historyReview = result.compactMap { row in
                guard let revision = row["revision"] as? UInt64 else { return nil }
                return ProfileHistoryRecord(revision: revision, deleted: row["deleted"] as? Bool ?? false)
            }
            historyProfile = profile
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func restoreProfile(_ profile: ProfileSummary, revision: UInt64) {
        perform([
            "type": "restore-profile",
            "profile_id": profile.id,
            "source_revision": revision,
            "expected_current_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("status.profile_restored", String(revision)))
        historyProfile = nil
    }

    func saveSettings() {
        let settings: [String: Any] = [
            "schema_version": 1,
            "appearance": appearance.rawValue,
            "ui_scale_percent": Int(uiScalePercent),
            "locale": locale,
            "high_contrast": highContrast,
            "reduced_motion": reducedMotion,
            "update_channel": updateChannel,
            "check_for_updates_on_start": checkForUpdates,
            "download_updates_automatically": downloadUpdates,
            "shortcuts": [:],
        ]
        perform(["type": "save-settings", "settings": settings], success: waypointString("status.settings_saved"))
    }

    func beginOrResumeOnboarding() {
        perform(["type": "begin-or-resume-onboarding"], success: waypointString("status.setup_resumed"))
    }

    func skipOnboarding() {
        perform(["type": "skip-onboarding"], success: waypointString("status.setup_paused"))
    }

    func resetOnboarding() {
        perform(["type": "reset-onboarding"], success: waypointString("status.setup_reset"))
    }

    func advanceOnboarding() {
        perform(["type": "advance-onboarding"], success: waypointString("status.setup_step_saved"))
    }

    func markSetupReviewed() {
        perform(["type": "mark-setup-reviewed"], success: waypointString("status.setup_review_recorded"))
    }

    func previewDiagnostics() {
        do {
            let result = try bridge?.request(["type": "preview-diagnostics"]) ?? [:]
            let data = try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys])
            diagnosticPreview = String(decoding: data, as: UTF8.self)
            statusMessage = waypointString("status.diagnostics_preview_ready")
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    private func perform(_ command: [String: Any], success: String) {
        do {
            _ = try bridge?.request(command)
            statusMessage = success
            refresh()
        } catch {
            statusMessage = error.localizedDescription
        }
    }
}
