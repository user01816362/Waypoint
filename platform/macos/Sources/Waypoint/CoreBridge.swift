import Foundation
import AppKit
import Observation
import SwiftUI
import WaypointCore

private let maximumProfileArchiveBytes = 8 * 1024 * 1024

enum ProfileTarget: Equatable, Sendable {
    case unassigned
    case installation(String)
    case game(String)

    init?(jsonValue: Any?) {
        guard let value = jsonValue as? [String: Any],
              let kind = value["kind"] as? String else { return nil }
        switch kind {
        case "unassigned": self = .unassigned
        case "installation":
            guard let id = value["installation_id"] as? String, !id.isEmpty else { return nil }
            self = .installation(id)
        case "game":
            guard let id = value["game_id"] as? String, !id.isEmpty else { return nil }
            self = .game(id)
        default: return nil
        }
    }

    var requestValue: [String: String] {
        switch self {
        case .unassigned: return ["kind": "unassigned"]
        case .installation(let id): return ["kind": "installation", "installation_id": id]
        case .game(let id): return ["kind": "game", "game_id": id]
        }
    }
}

struct ProfileSummary: Identifiable, Equatable {
    let id: String
    let name: String
    let target: ProfileTarget
    let targetDisplayName: String?
    let revision: UInt64
    let installedCount: Int
    let enabledCount: Int
    let isActive: Bool
}

struct GameInstallation: Identifiable, Equatable, Sendable {
    let id: String
    let gameID: String?
    let displayName: String
    let path: String
    let source: String
    let providerProductID: String?
    let providerBuildID: String?
    let identityStatus: String
    let identityEvidence: [String]
    let isSelected: Bool
    let present: Bool
    let standardLaunchAvailable: Bool
    let standardLaunchUnavailableReason: String?
    let moddedLaunchAvailable: Bool
    let compatibilityStatus: String
}

struct GameDiscoveryResult: Sendable {
    let installations: [GameInstallation]
    let discoveredCount: Int
    let totalInstallations: Int
    let providerWarningCount: Int
}

struct StandardLaunchRoute: Sendable {
    let installationID: String
    let uri: URL
}

private enum GameLibraryTaskResult: Sendable {
    case loaded([GameInstallation])
    case discovered(GameDiscoveryResult)
    case added([GameInstallation])
    case selected([GameInstallation])
    case removed([GameInstallation])
    case failure(String)
}

private final class GameFolderAccess: @unchecked Sendable {
    let url: URL
    private let shouldStopAccessing: Bool

    init(url: URL) {
        self.url = url
        shouldStopAccessing = url.startAccessingSecurityScopedResource()
    }

    deinit {
        if shouldStopAccessing {
            url.stopAccessingSecurityScopedResource()
        }
    }
}

private enum GameFolderTaskResult: Sendable {
    case success([GameInstallation])
    case failure(String)
}

private enum StandardLaunchTaskResult: Sendable {
    case route(StandardLaunchRoute)
    case failure(String)
}

private enum StandardLaunchRecordResult: Sendable {
    case recorded
    case failure(String)
}

struct ProfileImportReview: Identifiable {
    let id: String
    let name: String
    let existingRevision: UInt64?
    let sourceTarget: ProfileTarget
    let sourceTargetDisplayName: String?
    let target: ProfileTarget
    let targetDisplayName: String?
    let scopeChanged: Bool
    let archiveJSON: String
    var bundleURL: URL?
    var bundleHash: String?
    var bundleContents: String?
}

struct ProfileHistoryRecord: Identifiable {
    var id: UInt64 { revision }
    let revision: UInt64
    let deleted: Bool
}

enum ProfileFolderSyncResolution: String, Equatable, Sendable {
    case useLocal = "use-local"
    case useShared = "use-shared"
}

enum ProfileFolderSyncOutcome: Sendable {
    case published(sharedRevision: UInt64)
    case pulled(sharedRevision: UInt64, localRevision: UInt64)
    case unchanged(sharedRevision: UInt64)
    case conflict(sharedRevision: UInt64?, localCopy: String, sharedCopy: String?)
}

fileprivate final class ProfileSyncFolderAccess: @unchecked Sendable {
    let url: URL
    private let shouldStopAccessing: Bool

    init(url: URL) {
        self.url = url
        shouldStopAccessing = url.startAccessingSecurityScopedResource()
    }

    deinit {
        if shouldStopAccessing {
            url.stopAccessingSecurityScopedResource()
        }
    }
}

struct ProfileFolderSyncReview: Identifiable, Sendable {
    let id = UUID()
    let profileID: String
    let profileName: String
    let folderPath: String
    let sharedRevision: UInt64?
    let localCopyPath: String
    let sharedCopyPath: String?
    fileprivate let folderAccess: ProfileSyncFolderAccess
}

private enum ProfileFolderSyncTaskResult: Sendable {
    case success(ProfileFolderSyncOutcome, ProfileSyncFolderAccess?)
    case failure(String)
}

struct AppUpdateAsset: Sendable {
    let name: String
    let downloadURL: String
    let sizeBytes: UInt64
    let sha256: String
    let signatureStatus: String
}

struct AvailableAppUpdate: Identifiable, Sendable {
    var id: String { tag }
    let tag: String
    let version: String?
    let channel: String
    let releaseNotes: String
    let publishedAt: String?
    let source: String
    let asset: AppUpdateAsset
}

struct StagedAppUpdate: Sendable {
    let tag: String
    let path: String
    let sizeBytes: UInt64
    let sha256: String
    let integrityStatus: String
    let signatureStatus: String
}

enum AppUpdateCheckResult: Sendable {
    case upToDate(channel: String)
    case available(AvailableAppUpdate)
}

private let maximumUpdateAssetBytes: UInt64 = 2 * 1024 * 1024 * 1024

private enum AppUpdateTaskResult: Sendable {
    case checked(AppUpdateCheckResult)
    case staged(StagedAppUpdate)
    case failure(String)
}

enum CatalogProfileFilter: String, CaseIterable, Identifiable, Sendable {
    case all = "all"
    case activeProfile = "installed"
    case notInActiveProfile = "available"

    var id: String { rawValue }
}

struct CatalogSummary: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let indexURL: String
    let origin: String
    let enabled: Bool
    let cachedPackageCount: Int?
    let fetchedAtUnixSeconds: UInt64?
    let freshness: String
    let lastRefreshStatus: String
    let lastRefreshAttemptAtUnixSeconds: UInt64?
    let lastRefreshErrorCode: String?
}

struct CatalogFilterOption: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
}

struct CatalogDependency: Sendable {
    let packageID: String
    let versionRequirement: String
}

struct CatalogTarget: Sendable {
    let gameID: String
    let gameBuilds: [String]
    let runtimes: [String]
    let operatingSystem: String
    let architecture: String
}

struct CatalogArtifact: Sendable {
    let filename: String
    let downloadURL: String
    let sizeBytes: UInt64
    let sha256: String
    let operatingSystem: String
    let architecture: String
}

struct CatalogRelease: Identifiable, Sendable {
    var id: String { version }
    let version: String
    let releaseNotes: String
    let dependencies: [CatalogDependency]
    let conflicts: [String]
    let targets: [CatalogTarget]
    let artifacts: [CatalogArtifact]
    let resolutionPreview: CatalogResolutionPreview?

    var hasArtifactForCurrentMacBuild: Bool {
        #if arch(arm64)
        artifacts.contains { $0.operatingSystem == "mac-os" && $0.architecture == "aarch64" }
        #elseif arch(x86_64)
        artifacts.contains { $0.operatingSystem == "mac-os" && $0.architecture == "x86-64" }
        #else
        false
        #endif
    }
}

struct CatalogResolutionPreview: Sendable {
    let status: String
    let errorCode: String?
    let packageID: String?
    let conflictingPackageID: String?
    let packages: [String]
}

struct ShortcutPreference: Equatable, Sendable {
    let key: String
    let modifiers: [String]
}

struct CatalogPackage: Identifiable, Sendable {
    var id: String { packageID }
    let packageID: String
    let name: String
    let author: String
    let description: String
    let readmeURL: String?
    let releases: [CatalogRelease]
}

struct CatalogSearchPackage: Identifiable, Sendable {
    var id: String { packageID }
    let packageID: String
    let name: String
    let author: String
    let description: String
}

struct CatalogSearchHit: Identifiable, Sendable {
    var id: String { "\(catalogID)/\(package.packageID)" }
    let catalogID: String
    let catalogName: String
    let origin: String
    let freshness: String
    let package: CatalogSearchPackage
}

struct CatalogSearchPage: Sendable {
    let results: [CatalogSearchHit]
    let truncated: Bool
}

struct CatalogPackageDetail: Identifiable, Sendable {
    var id: String { "\(catalogID)/\(package.packageID)" }
    let catalogID: String
    let catalogName: String
    let origin: String
    let freshness: String
    let package: CatalogPackage
}

struct CatalogRefreshResult: Sendable {
    let catalog: CatalogSummary
    let packageCount: Int
}

struct CatalogPackageDownloadReceipt: Sendable {
    let revision: UInt64
    let packageCount: Int
    let downloadedCount: Int
    let reusedCount: Int
    let cleanupPending: Bool
}

struct CatalogPackageInstallPreview: Equatable, Sendable {
    let catalogID: String
    let packageID: String
    let version: String
    let profileID: String
    let revision: UInt64
    let planSHA256: String
    let packages: [ProfileModUpdatePlanPackage]
}

struct CatalogPackageInstallReview: Identifiable, Equatable, Sendable {
    let id: UUID
    let catalogID: String
    let packageID: String
    let packageName: String
    let version: String
    let profileID: String
    let profileName: String
    let revision: UInt64
    let planSHA256: String
    let packages: [ProfileModUpdatePlanPackage]
}

enum ProfileModUpdatePlanAction: String, Equatable, Sendable {
    case add
    case update
    case keep
}

struct ProfileModUpdatePlanPackage: Identifiable, Equatable, Sendable {
    var id: String { packageID }
    let catalogID: String
    let packageID: String
    let version: String
    let action: ProfileModUpdatePlanAction
    let previousVersion: String?
    let enabled: Bool
    let dependencies: [String]
    let artifact: ProfileModUpdateArtifact
}

enum ProfileModUpdatePreviewStatus: String, Equatable, Sendable {
    case available
    case includedInUpdatePlan = "included-in-update-plan"
}

struct ProfileModUpdatePreview: Identifiable, Equatable, Sendable {
    var id: String { packageID }
    let status: ProfileModUpdatePreviewStatus
    let catalogID: String
    let packageID: String
    let currentVersion: String
    let previousVersion: String?
    let candidateVersion: String
    let cacheFreshness: String
    let expectedPlanSHA256: String
    let planSHA256: String?
    let planPackages: [ProfileModUpdatePlanPackage]
}

struct ProfileModUpdateReview: Identifiable, Equatable, Sendable {
    let id: UUID
    let profileID: String
    let profileName: String
    let revision: UInt64
    let isBatch: Bool
    let updates: [ProfileModUpdatePreview]
}

private enum CatalogMutationResult: Sendable {
    case source(CatalogSummary)
    case removed(String)
    case refreshed(CatalogRefreshResult)
    case failure(String)
}

private enum CatalogListResult: Sendable {
    case success([CatalogSummary])
    case failure(String)
}

private enum CatalogSearchResult: Sendable {
    case success(CatalogSearchPage)
    case failure(String)
}

private enum CatalogPackageResult: Sendable {
    case success(CatalogPackageDetail)
    case failure(String)
}

private enum CatalogPackageDownloadTaskResult: Sendable {
    case success(CatalogPackageDownloadReceipt)
    case failure(String)
}

private enum CatalogPackageInstallPreviewResult: Sendable {
    case success(CatalogPackageInstallPreview)
    case failure(String)
}

struct LocalPackageArchiveEntry: Identifiable, Sendable {
    var id: String { relativePath }
    let relativePath: String
    let uncompressedBytes: UInt64
    let isDirectory: Bool
}

struct LocalPackageArchiveReview: Sendable {
    let suggestions: [String: String]
    let reviewID: String
    let fileName: String
    let archiveSHA256: String
    let archiveBytes: UInt64
    let uncompressedBytes: UInt64
    let entries: [LocalPackageArchiveEntry]
}

struct LocalPackageReview: Identifiable, Sendable {
    var id: String { review.reviewID }
    let review: LocalPackageArchiveReview
    let archiveURL: URL
    let profileID: String
    let profileName: String
    var expectedRevision: UInt64
}

struct LocalPackageImportResult: Sendable {
    let profileID: String
    let revision: UInt64
    let packageID: String
    let version: String
    let enabled: Bool
    let sourceSHA256: String
    let reusedExisting: Bool
    let cleanupPending: Bool
}

struct ProfileModSource: Sendable {
    let kind: String
    let catalogID: String?
    let sha256: String?
    let originalFilename: String?
}

enum ProfileModUpdateStatus: String, Equatable, Sendable {
    case available
    case upToDate = "up-to-date"
    case ignored
    case pinned
    case blocked
    case metadataUnavailable = "metadata-unavailable"
}

enum ProfileModUpdateReasonCode: String, Equatable, Sendable {
    case sourceNotConfigured = "source-not-configured"
    case sourceDisabled = "source-disabled"
    case catalogRefreshRequired = "catalog-refresh-required"
    case invalidInstalledVersion = "invalid-installed-version"
    case invalidPinnedVersion = "invalid-pinned-version"
    case pinnedVersionUnavailable = "pinned-version-unavailable"
    case platformTargetUnavailable = "platform-target-unavailable"
    case artifactUnavailable = "artifact-unavailable"
    case dependencyPlanBlocked = "dependency-plan-blocked"
    case unknown

    var localizedDescription: String {
        let key: String
        switch self {
        case .sourceNotConfigured: key = "mods.update_reason_source_not_configured"
        case .sourceDisabled: key = "mods.update_reason_source_disabled"
        case .catalogRefreshRequired: key = "mods.update_reason_catalog_refresh_required"
        case .invalidInstalledVersion: key = "mods.update_reason_invalid_installed_version"
        case .invalidPinnedVersion: key = "mods.update_reason_invalid_pinned_version"
        case .pinnedVersionUnavailable: key = "mods.update_reason_pinned_version_unavailable"
        case .platformTargetUnavailable: key = "mods.update_reason_platform_target_unavailable"
        case .artifactUnavailable: key = "mods.update_reason_artifact_unavailable"
        case .dependencyPlanBlocked: key = "mods.update_reason_dependency_plan_blocked"
        case .unknown: key = "mods.update_reason_unknown"
        }
        return waypointString(key)
    }
}

struct ProfileModUpdateArtifact: Equatable, Sendable {
    let filename: String
    let sizeBytes: UInt64
    let sha256: String
}

struct ProfileModUpdateCandidate: Equatable, Sendable {
    let status: ProfileModUpdateStatus
    let catalogID: String
    let packageID: String
    let currentVersion: String
    let candidateVersion: String?
    let cacheFreshness: String
    let dependencyCount: Int?
    let artifact: ProfileModUpdateArtifact?
    let reasonCode: ProfileModUpdateReasonCode?
    let planSHA256: String?
}

struct ProfileModSummary: Identifiable, Sendable {
    var id: String { packageID }
    let packageID: String
    let version: String
    let enabled: Bool
    let source: ProfileModSource
    let dependencies: [String]
    let pinnedVersion: String?
    let ignoredVersion: String?
    let updateCandidate: ProfileModUpdateCandidate?
    let loadOrderIndex: UInt64?
    let hasConfigurationOverride: Bool
    let configurationJSON: String
}

struct ProfileModsSnapshot: Sendable {
    let profileID: String
    let revision: UInt64
    let mods: [ProfileModSummary]
}

struct ProfileModRemovalResult: Sendable {
    let packageID: String
    let cleanupStatus: String
}

enum ProfileModMutationCommand: Sendable {
    case setEnabled(profileID: String, packageID: String, enabled: Bool, revision: UInt64)
    case setPin(profileID: String, packageID: String, version: String?, revision: UInt64)
    case setIgnore(profileID: String, packageID: String, version: String?, revision: UInt64)
    case remove(profileID: String, packageID: String, revision: UInt64)
}

private enum LocalPackageReviewTaskResult: Sendable {
    case success(LocalPackageArchiveReview)
    case failure(String)
}

private enum ProfileModsTaskResult: Sendable {
    case success(ProfileModsSnapshot)
    case failure(String)
}

private enum ProfileUpdateStepTaskResult: Sendable {
    case downloaded(CatalogPackageDownloadReceipt)
    case failure(String)
}

private enum ProfileModUpdatePreviewTaskResult: Sendable {
    case success(ProfileModUpdateReview)
    case failure(String)
}

private enum ProfileModMutationTaskResult: Sendable {
    case updated
    case removed(ProfileModRemovalResult)
    case failure(String)
}

private enum ProfileConfigSaveTaskResult: Sendable {
    case saved
    case failure(String)
}

private enum LocalPackageImportTaskResult: Sendable {
    case success(LocalPackageImportResult)
    case failure(String)
}

struct ActivityEntry: Identifiable {
    let id: String
    let timestampUnixMillis: UInt64
    let code: String
    let component: String
    let level: String

    var date: Date {
        Date(timeIntervalSince1970: Double(timestampUnixMillis) / 1_000)
    }

    var title: String {
        let key: String
        switch code {
        case "profile_created": key = "activity.event.profile_created"
        case "profile_selected": key = "activity.event.profile_selected"
        case "profile_cloned": key = "activity.event.profile_cloned"
        case "profile_renamed": key = "activity.event.profile_renamed"
        case "profile_deleted": key = "activity.event.profile_deleted"
        case "profile_restored": key = "activity.event.profile_restored"
        case "profile_exported": key = "activity.event.profile_exported"
        case "profile_imported": key = "activity.event.profile_imported"
        case "profile_folder_sync_checked": key = "activity.event.profile_folder_sync_checked"
        case "profile_folder_sync_resolved": key = "activity.event.profile_folder_sync_resolved"
        case "app_update_checked": key = "activity.event.app_update_checked"
        case "app_update_staged": key = "activity.event.app_update_staged"
        case "app_update_operation_failed": key = "activity.event.app_update_operation_failed"
        case "package_staging_discarded": key = "activity.event.package_staging_discarded"
        case "package_uninstall_restored": key = "activity.event.package_uninstall_restored"
        case "settings_saved": key = "activity.event.settings_saved"
        case "setup_resumed": key = "activity.event.setup_resumed"
        case "setup_advanced": key = "activity.event.setup_advanced"
        case "setup_skipped": key = "activity.event.setup_skipped"
        case "setup_reset": key = "activity.event.setup_reset"
        case "setup_installation_selected": key = "activity.event.setup_installation_selected"
        case "setup_profile_selected": key = "activity.event.setup_profile_selected"
        case "setup_reviewed": key = "activity.event.setup_reviewed"
        case "manager_request_failed": key = "activity.event.manager_request_failed"
        default: key = "activity.event.unknown"
        }
        return waypointString(key)
    }

    var componentLabel: String {
        let key: String
        switch component {
        case "catalog": key = "activity.component.catalog"
        case "package": key = "activity.component.package"
        case "profile": key = "activity.component.profile"
        case "loader": key = "activity.component.loader"
        case "payload": key = "activity.component.game_integration"
        case "update": key = "activity.component.update"
        case "recovery": key = "activity.component.recovery"
        default: key = "activity.component.manager"
        }
        return waypointString(key)
    }

    var levelLabel: String {
        let key: String
        switch level {
        case "warning": key = "activity.level.warning"
        case "error": key = "activity.level.error"
        default: key = "activity.level.information"
        }
        return waypointString(key)
    }
}

struct PackageRecoveryOperation: Identifiable, Sendable {
    let id: String
    let kind: String
    let packageID: String?
    let version: String?
    let affectedFiles: [String]
    let totalFileCount: Int
    let affectedFilesTruncated: Bool
    let totalFileBytes: UInt64
    let canRestore: Bool
    let reasonCode: String?

    static func parse(_ row: [String: Any]) -> PackageRecoveryOperation? {
        guard let id = row["operation_id"] as? String,
              let kind = row["kind"] as? String,
              let files = row["affected_files"] as? [String],
              let canRestore = row["can_restore"] as? Bool else { return nil }
        return PackageRecoveryOperation(
            id: id,
            kind: kind,
            packageID: row["package_id"] as? String,
            version: row["version"] as? String,
            affectedFiles: files,
            totalFileCount: (row["total_file_count"] as? NSNumber)?.intValue ?? files.count,
            affectedFilesTruncated: row["affected_files_truncated"] as? Bool ?? false,
            totalFileBytes: (row["total_file_bytes"] as? NSNumber)?.uint64Value ?? 0,
            canRestore: canRestore,
            reasonCode: row["reason_code"] as? String
        )
    }

    var packageLabel: String {
        guard let packageID, let version else { return id }
        return "\(packageID) · \(version)"
    }

    var reasonDescription: String? {
        guard let reasonCode else { return nil }
        let key: String
        switch reasonCode {
        case "ownership-record-missing": key = "recovery.reason.ownership_record_missing"
        case "destination-exists": key = "recovery.reason.destination_exists"
        case "ownership-verification-failed": key = "recovery.reason.ownership_verification_failed"
        case "incomplete-staging": key = "recovery.reason.incomplete_staging"
        case "verification-required": key = "recovery.reason.verification_required"
        default: key = "recovery.reason.unavailable"
        }
        return waypointString(key)
    }
}

private enum PackageRecoveryTaskResult: Sendable {
    case listed([PackageRecoveryOperation])
    case completed
    case failed(String)
}

private enum PackageRecoveryPreviewResult: Sendable {
    case previewed(PackageRecoveryOperation)
    case failed(String)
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

private final class CoreBridge: @unchecked Sendable {
    private let handle: OpaquePointer
    private let updateStagingDirectory: URL

    init() throws {
        guard waypoint_core_abi_version() == 6 else {
            throw CoreBridgeError.versionMismatch
        }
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
        updateStagingDirectory = dataDirectory
            .resolvingSymlinksInPath()
            .appendingPathComponent("updates", isDirectory: true)
            .standardizedFileURL
        handle = created
    }

    deinit {
        waypoint_core_destroy(handle)
    }

    func request(_ command: [String: Any]) throws -> Any {
        let request: [String: Any] = [
            "schema_version": 6,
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

    func listGameInstallations() throws -> [GameInstallation] {
        let result = try request(["type": "list-game-installations"])
        guard let payload = result as? [String: Any],
              let rows = payload["installations"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        return try rows.map(Self.gameInstallation(from:))
    }

    func discoverGames() throws -> GameDiscoveryResult {
        let result = try request(["type": "discover-games"])
        guard let payload = result as? [String: Any],
              let rows = payload["installations"] as? [[String: Any]],
              let total = (payload["total_installations"] as? NSNumber)?.intValue,
              total >= rows.count,
              payload["game_files_modified"] as? Bool == false,
              payload["modded_launch_available"] as? Bool == false else {
            throw CoreBridgeError.invalidResponse
        }
        let discoveredCount = rows.count
        let installations = try listGameInstallations()
        guard installations.count == total else {
            throw CoreBridgeError.invalidResponse
        }
        return GameDiscoveryResult(
            installations: installations,
            discoveredCount: discoveredCount,
            totalInstallations: total,
            providerWarningCount: (payload["provider_warnings"] as? [String])?.count ?? 0
        )
    }

    func addGameInstallation(path: String) throws -> GameInstallation {
        let result = try request(["type": "add-game-installation", "path": path])
        return try Self.gameInstallation(from: result)
    }

    func selectGameInstallation(id: String) throws {
        let result = try request(["type": "select-game-installation", "installation_id": id])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == id,
              payload["selected"] as? Bool == true else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func removeGameInstallation(id: String) throws {
        let result = try request([
            "type": "remove-game-installation",
            "installation_id": id,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == id,
              payload["removed"] as? Bool == true,
              payload["game_files_modified"] as? Bool == false else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func standardLaunchRoute(installationID: String) throws -> StandardLaunchRoute {
        let result = try request([
            "type": "get-standard-launch-uri",
            "installation_id": installationID,
        ])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == installationID,
              let providerProductID = payload["provider_product_id"] as? String,
              !providerProductID.isEmpty,
              providerProductID.allSatisfy(\.isNumber),
              let uriString = payload["uri"] as? String,
              let uri = URL(string: uriString),
              uriString == "steam://rungameid/\(providerProductID)",
              payload["handoff_only"] as? Bool == true,
              payload["game_process_tracked"] as? Bool == false,
              payload["modded_launch_available"] as? Bool == false else {
            throw CoreBridgeError.invalidResponse
        }
        return StandardLaunchRoute(installationID: installationID, uri: uri)
    }

    func recordStandardLaunchHandoff(installationID: String, handedOff: Bool) throws {
        let result = try request([
            "type": "record-standard-launch-handoff",
            "installation_id": installationID,
            "handed_off": handedOff,
        ])
        guard let payload = result as? [String: Any],
              payload["recorded"] as? Bool == true else {
            throw CoreBridgeError.invalidResponse
        }
    }

    private static func gameInstallation(from value: Any) throws -> GameInstallation {
        guard let row = value as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        guard let rawReason = row["standard_launch_unavailable_reason"] else {
            throw CoreBridgeError.invalidResponse
        }
        let standardLaunchUnavailableReason = rawReason as? String
        guard rawReason is NSNull || standardLaunchUnavailableReason != nil else {
            throw CoreBridgeError.invalidResponse
        }
        let rawProductID = row["provider_product_id"]
        guard let rawProductID else {
            throw CoreBridgeError.invalidResponse
        }
        let providerProductID = rawProductID as? String
        guard rawProductID is NSNull || providerProductID.map({ !$0.isEmpty && $0.count <= 256 }) == true else {
            throw CoreBridgeError.invalidResponse
        }
        guard let rawProviderBuildID = row["provider_build_id"] else {
            throw CoreBridgeError.invalidResponse
        }
        let providerBuildID = rawProviderBuildID as? String
        guard rawProviderBuildID is NSNull || providerBuildID.map({
            !$0.isEmpty
                && $0.utf8.count <= 256
                && !$0.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
        }) == true else {
            throw CoreBridgeError.invalidResponse
        }
        let identityStatus = row["identity_status"] as? String
        let validUnavailableReason = standardLaunchUnavailableReason.map {
            ["installation-missing", "launcher-route-unavailable", "multiple-steam-installations"]
                .contains($0)
        } ?? true
        let expectedEvidence: Set<String> = [
            "provider-product-id",
            "provider-display-name",
            "user-selected-folder",
            "game-adapter-match",
        ]
        guard let rawGameID = row["game_id"] else {
            throw CoreBridgeError.invalidResponse
        }
        let gameID = rawGameID as? String
        guard rawGameID is NSNull || gameID.map(Self.isValidGameID) == true else {
            throw CoreBridgeError.invalidResponse
        }
        guard
              let id = row["id"] as? String,
              let displayName = row["display_name"] as? String,
              let path = row["path"] as? String,
              let source = row["source"] as? String,
              let identityStatus,
              let evidence = row["identity_evidence"] as? [String],
              let isSelected = row["is_selected"] as? Bool,
              let present = row["present"] as? Bool,
              let standardLaunchAvailable = row["standard_launch_available"] as? Bool,
              let moddedLaunchAvailable = row["modded_launch_available"] as? Bool,
              let compatibilityStatus = row["compatibility_status"] as? String,
              Self.isValidSourceID(source),
              NSString(string: path).isAbsolutePath,
              !id.isEmpty,
              !displayName.isEmpty,
              !path.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              ["provider-reported", "game-validated", "unidentified"].contains(identityStatus),
              !evidence.isEmpty,
              evidence.allSatisfy(expectedEvidence.contains),
              Set(evidence).count == evidence.count,
              moddedLaunchAvailable == false,
              compatibilityStatus == "unsupported",
              standardLaunchAvailable == (standardLaunchUnavailableReason == nil),
              validUnavailableReason,
              Self.validIdentity(
                source: source,
                identityStatus: identityStatus,
                gameID: gameID,
                productID: providerProductID,
                buildID: providerBuildID,
                evidence: evidence
              ),
              providerBuildID == nil || source != "manual",
              !isSelected || present,
              present || standardLaunchUnavailableReason == "installation-missing",
              !present || source != "manual" || standardLaunchUnavailableReason == "launcher-route-unavailable",
              !present || source != "steam" || standardLaunchAvailable
                || standardLaunchUnavailableReason == "multiple-steam-installations",
              !standardLaunchAvailable || (present && source == "steam" && providerProductID != nil) else {
            throw CoreBridgeError.invalidResponse
        }
        return GameInstallation(
            id: id,
            gameID: gameID,
            displayName: displayName,
            path: path,
            source: source,
            providerProductID: providerProductID,
            providerBuildID: providerBuildID,
            identityStatus: identityStatus,
            identityEvidence: evidence,
            isSelected: isSelected,
            present: present,
            standardLaunchAvailable: standardLaunchAvailable,
            standardLaunchUnavailableReason: standardLaunchUnavailableReason,
            moddedLaunchAvailable: moddedLaunchAvailable,
            compatibilityStatus: compatibilityStatus
        )
    }

    private static func isValidGameID(_ value: String) -> Bool {
        guard let first = value.utf8.first else { return false }
        return value.utf8.count <= 80
            && ((97...122).contains(first) || (48...57).contains(first))
            && value.utf8.allSatisfy { (97...122).contains($0) || (48...57).contains($0) || [45, 46, 95].contains($0) }
    }

    private static func isValidSourceID(_ value: String) -> Bool {
        guard let first = value.utf8.first else { return false }
        return value.utf8.count <= 64
            && ((97...122).contains(first) || (48...57).contains(first))
            && value.utf8.allSatisfy { (97...122).contains($0) || (48...57).contains($0) || [45, 46, 95].contains($0) }
    }

    private static func validIdentity(
        source: String,
        identityStatus: String,
        gameID: String?,
        productID: String?,
        buildID: String?,
        evidence: [String]
    ) -> Bool {
        let actual = Set(evidence)
        let providerEvidence: Set<String> = ["provider-product-id", "provider-display-name"]
        let manualEvidence: Set<String> = ["user-selected-folder"]
        let adapterEvidence: Set<String> = ["game-adapter-match"]
        if source == "manual" {
            switch identityStatus {
            case "unidentified":
                return gameID == nil && productID == nil && buildID == nil && actual == manualEvidence
            case "game-validated":
                return gameID != nil && productID == nil && buildID == nil && actual == manualEvidence.union(adapterEvidence)
            default:
                return false
            }
        }
        let validProductID = productID.map {
            !$0.isEmpty && $0.utf8.count <= 256
                && $0.utf8.allSatisfy { (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || [45, 46, 95].contains($0) }
        } == true
        let numericProductID = productID.map { !$0.isEmpty && $0.utf8.allSatisfy { (48...57).contains($0) } } == true
        guard validProductID, source != "steam" || numericProductID else { return false }
        switch identityStatus {
        case "provider-reported":
            return gameID == nil && actual == providerEvidence
        case "game-validated":
            return gameID != nil && actual == providerEvidence.union(adapterEvidence)
        default:
            return false
        }
    }

    func syncProfileFolder(profileID: String, folderPath: String) throws -> ProfileFolderSyncOutcome {
        let result = try request([
            "type": "sync-profile-folder",
            "profile_id": profileID,
            "folder_path": folderPath,
        ])
        return try Self.profileFolderSyncOutcome(from: result)
    }

    func resolveProfileFolderSync(
        profileID: String,
        folderPath: String,
        resolution: ProfileFolderSyncResolution
    ) throws -> ProfileFolderSyncOutcome {
        let result = try request([
            "type": "resolve-profile-folder-sync",
            "profile_id": profileID,
            "folder_path": folderPath,
            "resolution": ["type": resolution.rawValue],
        ])
        return try Self.profileFolderSyncOutcome(from: result)
    }

    func checkAppUpdate() throws -> AppUpdateCheckResult {
        let result = try request(["type": "check-app-update"])
        return try Self.appUpdateCheckResult(from: result)
    }

    func stageAppUpdate(for update: AvailableAppUpdate) throws -> StagedAppUpdate {
        guard let platformTarget = Self.expectedUpdatePlatformTarget else {
            throw CoreBridgeError.invalidResponse
        }
        let result = try request([
            "type": "stage-app-update",
            "expected_tag": update.tag,
            "expected_sha256": update.asset.sha256,
            "expected_size": update.asset.sizeBytes,
            "confirmed": true,
        ])
        guard let staged = result as? [String: Any],
              let tag = staged["tag"] as? String,
              tag == update.tag,
              staged["platform_target"] as? String == platformTarget,
              let path = staged["path"] as? String,
              let sizeNumber = staged["size_bytes"] as? NSNumber,
              sizeNumber.int64Value > 0,
              let sha256 = staged["sha256"] as? String,
              Self.isSHA256(sha256),
              let integrityStatus = staged["integrity_status"] as? String,
              integrityStatus == "sha256-verified",
              let signatureStatus = staged["signature_status"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        let sizeBytes = sizeNumber.uint64Value
        let expectedFilename = "waypoint-update-\(platformTarget)-\(tag).zip"
        let stagedURL = URL(fileURLWithPath: path).standardizedFileURL
        let stagedDirectory = stagedURL.deletingLastPathComponent()
            .resolvingSymlinksInPath()
            .standardizedFileURL
        let expectedDirectory = updateStagingDirectory
            .resolvingSymlinksInPath()
            .standardizedFileURL
        guard signatureStatus == "unsigned",
              sizeBytes <= maximumUpdateAssetBytes,
              sizeBytes == update.asset.sizeBytes,
              sha256 == update.asset.sha256,
              stagedURL.isFileURL,
              stagedURL.path.hasPrefix("/"),
              stagedURL.lastPathComponent == expectedFilename,
              stagedDirectory == expectedDirectory else {
            throw CoreBridgeError.invalidResponse
        }
        return StagedAppUpdate(
            tag: tag,
            path: path,
            sizeBytes: sizeBytes,
            sha256: sha256,
            integrityStatus: integrityStatus,
            signatureStatus: signatureStatus
        )
    }

    private static var expectedUpdatePlatformTarget: String? {
        #if arch(arm64)
        "macos-arm64"
        #else
        nil
        #endif
    }

    private static var expectedUpdateAssetName: String? {
        expectedUpdatePlatformTarget.map { "Waypoint-\($0).zip" }
    }

    func listCatalogs() throws -> [CatalogSummary] {
        let result = try request(["type": "list-catalogs"])
        guard let payload = result as? [String: Any],
              let catalogs = payload["catalogs"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        return try catalogs.map(Self.catalogSummary(from:))
    }

    func addCustomCatalog(id: String, name: String, indexURL: String) throws -> CatalogSummary {
        let result = try request([
            "type": "add-custom-catalog",
            "id": id,
            "name": name,
            "index_url": indexURL,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let catalog = payload["catalog"] else {
            throw CoreBridgeError.invalidResponse
        }
        return try Self.catalogSummary(from: catalog)
    }

    func setCatalogEnabled(id: String, enabled: Bool) throws -> CatalogSummary {
        let result = try request([
            "type": "set-catalog-enabled",
            "id": id,
            "enabled": enabled,
        ])
        guard let payload = result as? [String: Any],
              let catalog = payload["catalog"] else {
            throw CoreBridgeError.invalidResponse
        }
        return try Self.catalogSummary(from: catalog)
    }

    func removeCustomCatalog(id: String) throws -> String {
        let result = try request([
            "type": "remove-custom-catalog",
            "id": id,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let removedID = payload["removed_catalog_id"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        return removedID
    }

    func refreshCatalog(id: String) throws -> CatalogRefreshResult {
        let result = try request(["type": "refresh-catalog", "id": id])
        guard let payload = result as? [String: Any],
              let catalog = payload["catalog"],
              let packageCount = (payload["package_count"] as? NSNumber)?.intValue,
              packageCount >= 0 else {
            throw CoreBridgeError.invalidResponse
        }
        let summary = try Self.catalogSummary(from: catalog)
        guard summary.id == id,
              summary.lastRefreshStatus == "succeeded",
              summary.cachedPackageCount == packageCount,
              summary.lastRefreshErrorCode == nil else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogRefreshResult(
            catalog: summary,
            packageCount: packageCount
        )
    }

    func searchCatalogs(
        query: String,
        sourceID: String?,
        installedFilter: CatalogProfileFilter
    ) throws -> CatalogSearchPage {
        let sourceValue: Any = sourceID.map { $0 as Any } ?? NSNull()
        let result = try request([
            "type": "search-catalogs",
            "query": query,
            "source_id": sourceValue,
            "game_id": NSNull(),
            "installed_filter": installedFilter.rawValue,
        ])
        return try Self.catalogSearchPage(from: result)
    }

    func getCatalogPackage(catalogID: String, packageID: String) throws -> CatalogPackageDetail {
        let result = try request([
            "type": "get-catalog-package",
            "catalog_id": catalogID,
            "package_id": packageID,
        ])
        return try Self.catalogPackageDetail(from: result)
    }

    func previewCatalogPackageInstall(
        catalogID: String,
        packageID: String,
        version: String,
        profileID: String,
        expectedRevision: UInt64
    ) throws -> CatalogPackageInstallPreview {
        let result = try request([
            "type": "preview-catalog-package-install",
            "catalog_id": catalogID,
            "package_id": packageID,
            "version": version,
            "profile_id": profileID,
            "expected_revision": expectedRevision,
        ])
        guard let payload = result as? [String: Any],
              payload["catalog_id"] as? String == catalogID,
              payload["package_id"] as? String == packageID,
              payload["version"] as? String == version,
              payload["profile_id"] as? String == profileID,
              Self.nonnegativeUInt64(payload["revision"]) == expectedRevision,
              payload["game_files_modified"] as? Bool == false,
              let planSHA256 = payload["plan_sha256"] as? String,
              Self.isSHA256(planSHA256),
              let rawPackages = payload["plan_packages"] as? [[String: Any]],
              !rawPackages.isEmpty,
              rawPackages.count <= 256 else {
            throw CoreBridgeError.invalidResponse
        }
        let packages = try rawPackages.map { try Self.profileModUpdatePlanPackage(from: $0) }
        guard Set(packages.map(\.packageID)).count == packages.count,
              let root = packages.first(where: { $0.packageID == packageID }),
              root.version == version else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogPackageInstallPreview(
            catalogID: catalogID,
            packageID: packageID,
            version: version,
            profileID: profileID,
            revision: expectedRevision,
            planSHA256: planSHA256,
            packages: packages
        )
    }

    func downloadCatalogPackage(
        catalogID: String,
        packageID: String,
        version: String,
        profileID: String,
        expectedRevision: UInt64,
        expectedPlanSHA256: String
    ) throws -> CatalogPackageDownloadReceipt {
        if !Self.isSHA256(expectedPlanSHA256) {
            throw CoreBridgeError.invalidResponse
        }
        let command: [String: Any] = [
            "type": "download-catalog-package",
            "catalog_id": catalogID,
            "package_id": packageID,
            "version": version,
            "profile_id": profileID,
            "expected_revision": expectedRevision,
            "expected_plan_sha256": expectedPlanSHA256,
            "confirmed": true,
        ]
        let result = try request(command)
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              payload["root_package_id"] as? String == packageID,
              payload["root_version"] as? String == version,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let packageCount = Self.nonnegativeInt(payload["package_count"]),
              packageCount > 0,
              let downloadedCount = Self.nonnegativeInt(payload["downloaded_count"]),
              let reusedCount = Self.nonnegativeInt(payload["reused_count"]),
              let cleanupPending = payload["cleanup_pending"] as? Bool,
              payload["game_files_modified"] as? Bool == false,
              payload["modded_launch_available"] as? Bool == false else {
            throw CoreBridgeError.invalidResponse
        }
        let (reportedPackageCount, countOverflow) = downloadedCount.addingReportingOverflow(reusedCount)
        guard !countOverflow, reportedPackageCount == packageCount else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogPackageDownloadReceipt(
            revision: revision,
            packageCount: packageCount,
            downloadedCount: downloadedCount,
            reusedCount: reusedCount,
            cleanupPending: cleanupPending
        )
    }

    func reviewLocalPackage(archivePath: String) throws -> LocalPackageArchiveReview {
        let result = try request([
            "type": "review-local-package",
            "archive_path": archivePath,
        ])
        guard let review = result as? [String: Any],
              let reviewID = review["review_id"] as? String,
              let fileName = review["file_name"] as? String,
              let archiveSHA256 = review["archive_sha256"] as? String,
              Self.isSHA256(archiveSHA256),
              let archiveBytes = Self.nonnegativeUInt64(review["archive_bytes"]),
              let uncompressedBytes = Self.nonnegativeUInt64(review["uncompressed_bytes"]),
              let entries = review["entries"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let parsedEntries = try entries.map { entry -> LocalPackageArchiveEntry in
            guard let relativePath = entry["relative_path"] as? String,
                  !relativePath.isEmpty,
                  let size = Self.nonnegativeUInt64(entry["uncompressed_bytes"]),
                  let isDirectory = entry["is_directory"] as? Bool else {
                throw CoreBridgeError.invalidResponse
            }
            return LocalPackageArchiveEntry(
                relativePath: relativePath,
                uncompressedBytes: size,
                isDirectory: isDirectory
            )
        }
        guard Set(parsedEntries.map(\.relativePath)).count == parsedEntries.count else {
            throw CoreBridgeError.invalidResponse
        }
        return LocalPackageArchiveReview(
            suggestions: review["suggestions"] as? [String: String] ?? [:],
            reviewID: reviewID,
            fileName: fileName,
            archiveSHA256: archiveSHA256,
            archiveBytes: archiveBytes,
            uncompressedBytes: uncompressedBytes,
            entries: parsedEntries
        )
    }

    func cancelLocalPackageReview(reviewID: String) throws {
        let result = try request([
            "type": "cancel-local-package-review",
            "review_id": reviewID,
        ])
        guard let payload = result as? [String: Any],
              payload["review_id"] as? String == reviewID,
              payload["cancelled"] as? Bool != nil else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func importLocalPackage(
        reviewID: String,
        profileID: String,
        expectedRevision: UInt64,
        packageID: String,
        version: String
    ) throws -> LocalPackageImportResult {
        let result = try request([
            "type": "import-local-package",
            "review_id": reviewID,
            "profile_id": profileID,
            "expected_revision": expectedRevision,
            "package_id": packageID,
            "version": version,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let resultProfileID = payload["profile_id"] as? String,
              let revision = (payload["revision"] as? NSNumber)?.uint64Value,
              let resultPackageID = payload["package_id"] as? String,
              let resultVersion = payload["version"] as? String,
              let enabled = payload["enabled"] as? Bool,
              !enabled,
              let sourceSHA256 = payload["source_sha256"] as? String,
              Self.isSHA256(sourceSHA256),
              let reusedExisting = payload["reused_existing"] as? Bool,
              let cleanupPending = payload["cleanup_pending"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        guard resultProfileID == profileID,
              resultPackageID == packageID,
              resultVersion == version else {
            throw CoreBridgeError.invalidResponse
        }
        return LocalPackageImportResult(
            profileID: resultProfileID,
            revision: revision,
            packageID: resultPackageID,
            version: resultVersion,
            enabled: enabled,
            sourceSHA256: sourceSHA256,
            reusedExisting: reusedExisting,
            cleanupPending: cleanupPending
        )
    }

    func listProfileMods(profileID: String) throws -> ProfileModsSnapshot {
        let result = try request(["type": "list-profile-mods", "profile_id": profileID])
        guard let payload = result as? [String: Any],
              let resultProfileID = payload["profile_id"] as? String,
              let revision = (payload["revision"] as? NSNumber)?.uint64Value,
              let mods = payload["mods"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let parsedMods = try mods.map { mod -> ProfileModSummary in
            guard let packageID = mod["package_id"] as? String,
                  let version = mod["version"] as? String,
                  let enabled = mod["enabled"] as? Bool,
                  let sourceValue = mod["source"] as? [String: Any],
                  let kind = sourceValue["kind"] as? String,
                  let dependencies = mod["dependencies"] as? [String],
                  let pinValue = mod["pinned_version"],
                  let ignoreValue = mod["ignored_version"],
                  let rawOrder = mod["load_order_index"],
                  let hasConfigurationOverride = mod["has_config_override"] as? Bool,
                  let configurationJSON = mod["config_json"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            let source: ProfileModSource
            switch kind {
            case "local":
                guard let sha256 = sourceValue["sha256"] as? String,
                      Self.isSHA256(sha256),
                      let originalFilename = sourceValue["original_filename"] as? String else {
                    throw CoreBridgeError.invalidResponse
                }
                source = ProfileModSource(
                    kind: kind,
                    catalogID: nil,
                    sha256: sha256,
                    originalFilename: originalFilename
                )
            case "catalog":
                guard let catalogID = sourceValue["catalog_id"] as? String else {
                    throw CoreBridgeError.invalidResponse
                }
                source = ProfileModSource(
                    kind: kind,
                    catalogID: catalogID,
                    sha256: nil,
                    originalFilename: nil
                )
            default:
                throw CoreBridgeError.invalidResponse
            }
            let pinnedVersion = try Self.optionalString(pinValue)
            let ignoredVersion = try Self.optionalString(ignoreValue)
            guard let rawUpdateCandidate = mod["update_candidate"] else {
                throw CoreBridgeError.invalidResponse
            }
            let updateCandidate = try Self.profileModUpdateCandidate(
                from: rawUpdateCandidate,
                source: source,
                packageID: packageID,
                currentVersion: version
            )
            let loadOrderIndex = rawOrder is NSNull ? nil : Self.nonnegativeUInt64(rawOrder)
            guard rawOrder is NSNull || loadOrderIndex != nil else {
                throw CoreBridgeError.invalidResponse
            }
            return ProfileModSummary(
                packageID: packageID,
                version: version,
                enabled: enabled,
                source: source,
                dependencies: dependencies,
                pinnedVersion: pinnedVersion,
                ignoredVersion: ignoredVersion,
                updateCandidate: updateCandidate,
                loadOrderIndex: loadOrderIndex,
                hasConfigurationOverride: hasConfigurationOverride,
                configurationJSON: configurationJSON
            )
        }
        guard Set(parsedMods.map(\.packageID)).count == parsedMods.count else {
            throw CoreBridgeError.invalidResponse
        }
        guard resultProfileID == profileID else { throw CoreBridgeError.invalidResponse }
        return ProfileModsSnapshot(profileID: resultProfileID, revision: revision, mods: parsedMods)
    }

    func previewProfileModUpdates(
        profileID: String,
        profileName: String,
        expectedRevision: UInt64,
        candidates: [ProfileModUpdateCandidate],
        isBatch: Bool
    ) throws -> ProfileModUpdateReview {
        guard !candidates.isEmpty,
              candidates.count <= 4_096,
              Set(candidates.map(\.packageID)).count == candidates.count,
              candidates.allSatisfy({
                  $0.status == .available
                      && $0.candidateVersion != nil
                      && $0.planSHA256.map(Self.isSHA256) == true
              }) else {
            throw CoreBridgeError.invalidResponse
        }
        let updates: [[String: Any]] = try candidates.map { candidate in
            guard let candidateVersion = candidate.candidateVersion,
                  let planSHA256 = candidate.planSHA256 else {
                throw CoreBridgeError.invalidResponse
            }
            return [
                "catalog_id": candidate.catalogID,
                "package_id": candidate.packageID,
                "current_version": candidate.currentVersion,
                "candidate_version": candidateVersion,
                "expected_plan_sha256": planSHA256,
            ]
        }
        let result = try request([
            "type": "preview-profile-mod-updates",
            "profile_id": profileID,
            "expected_revision": expectedRevision,
            "updates": updates,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              revision == expectedRevision,
              let rows = payload["updates"] as? [[String: Any]],
              rows.count == candidates.count else {
            throw CoreBridgeError.invalidResponse
        }
        let preview = try zip(candidates, rows).map { candidate, row in
            try Self.profileModUpdatePreview(from: row, requested: candidate)
        }
        guard Set(preview.map(\.packageID)).count == preview.count else {
            throw CoreBridgeError.invalidResponse
        }
        var planCoveredVersions: [String: String] = [:]
        for update in preview {
            switch update.status {
            case .available:
                for package in update.planPackages {
                    planCoveredVersions[package.packageID] = package.version
                }
            case .includedInUpdatePlan:
                guard planCoveredVersions[update.packageID] == update.candidateVersion else {
                    throw CoreBridgeError.invalidResponse
                }
            }
        }
        return ProfileModUpdateReview(
            id: UUID(),
            profileID: profileID,
            profileName: profileName,
            revision: revision,
            isBatch: isBatch,
            updates: preview
        )
    }

    private static func profileModUpdatePreview(
        from row: [String: Any],
        requested: ProfileModUpdateCandidate
    ) throws -> ProfileModUpdatePreview {
        guard let statusRaw = row["status"] as? String,
              let status = ProfileModUpdatePreviewStatus(rawValue: statusRaw),
              let requestedCandidateVersion = requested.candidateVersion,
              let catalogID = row["catalog_id"] as? String,
              catalogID == requested.catalogID,
              let packageID = row["package_id"] as? String,
              packageID == requested.packageID,
              let reportedCurrentVersion = row["current_version"] as? String,
              reportedCurrentVersion == requested.currentVersion,
              let candidateVersion = row["candidate_version"] as? String,
              candidateVersion == requestedCandidateVersion,
              let requestedPlanSHA256 = requested.planSHA256 else {
            throw CoreBridgeError.invalidResponse
        }
        let cacheFreshness: String
        if let rawFreshness = row["cache_freshness"] {
            guard let freshness = rawFreshness as? String,
                  freshness == requested.cacheFreshness else {
                throw CoreBridgeError.invalidResponse
            }
            cacheFreshness = freshness
        } else {
            cacheFreshness = requested.cacheFreshness
        }
        guard let rawPlanPackages = row["plan_packages"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let planPackages = try rawPlanPackages.map { try Self.profileModUpdatePlanPackage(from: $0) }
        guard Set(planPackages.map(\.packageID)).count == planPackages.count else {
            throw CoreBridgeError.invalidResponse
        }

        let planSHA256: String?
        switch status {
        case .available:
            guard let digest = row["plan_sha256"] as? String,
                  Self.isSHA256(digest),
                  !planPackages.isEmpty,
                  let requestedArtifact = requested.artifact,
                  let rootPackage = planPackages.first(where: { $0.packageID == packageID }),
                  rootPackage.action == .update,
                  let previousVersion = rootPackage.previousVersion,
                  !previousVersion.isEmpty,
                  rootPackage.version == candidateVersion,
                  rootPackage.artifact == requestedArtifact else {
                throw CoreBridgeError.invalidResponse
            }
            planSHA256 = digest
        case .includedInUpdatePlan:
            guard planPackages.isEmpty else {
                throw CoreBridgeError.invalidResponse
            }
            planSHA256 = nil
        }

        return ProfileModUpdatePreview(
            status: status,
            catalogID: catalogID,
            packageID: packageID,
            currentVersion: requested.currentVersion,
            previousVersion: planPackages.first(where: { $0.packageID == packageID })?.previousVersion,
            candidateVersion: candidateVersion,
            cacheFreshness: cacheFreshness,
            expectedPlanSHA256: requestedPlanSHA256,
            planSHA256: planSHA256,
            planPackages: planPackages
        )
    }

    private static func profileModUpdatePlanPackage(
        from row: [String: Any]
    ) throws -> ProfileModUpdatePlanPackage {
        guard let catalogID = row["catalog_id"] as? String,
              !catalogID.isEmpty,
              let packageID = row["package_id"] as? String,
              !packageID.isEmpty,
              let version = row["version"] as? String,
              !version.isEmpty,
              let actionRaw = row["action"] as? String,
              let action = ProfileModUpdatePlanAction(rawValue: actionRaw),
              let rawPreviousVersion = row["previous_version"],
              let enabled = row["enabled"] as? Bool,
              let rawArtifact = row["artifact"] else {
            throw CoreBridgeError.invalidResponse
        }
        let previousVersion = try Self.optionalString(rawPreviousVersion)
        switch action {
        case .add:
            guard previousVersion == nil else { throw CoreBridgeError.invalidResponse }
        case .update:
            guard let previousVersion, previousVersion != version else {
                throw CoreBridgeError.invalidResponse
            }
        case .keep:
            guard previousVersion == version else { throw CoreBridgeError.invalidResponse }
        }
        let dependencies: [String]
        if let rawDependencies = row["dependencies"] {
            guard let parsed = rawDependencies as? [String] else {
                throw CoreBridgeError.invalidResponse
            }
            dependencies = parsed
        } else {
            dependencies = []
        }
        let artifact = try Self.profileModUpdateArtifact(from: rawArtifact)
        guard artifact.sizeBytes > 0 else { throw CoreBridgeError.invalidResponse }
        return ProfileModUpdatePlanPackage(
            catalogID: catalogID,
            packageID: packageID,
            version: version,
            action: action,
            previousVersion: previousVersion,
            enabled: enabled,
            dependencies: dependencies,
            artifact: artifact
        )
    }

    private static func profileModUpdateArtifact(from value: Any) throws -> ProfileModUpdateArtifact {
        guard let artifactValue = value as? [String: Any],
              let filename = artifactValue["filename"] as? String,
              !filename.isEmpty,
              let sizeBytes = Self.nonnegativeUInt64(artifactValue["size_bytes"]),
              let sha256 = artifactValue["sha256"] as? String,
              Self.isSHA256(sha256) else {
            throw CoreBridgeError.invalidResponse
        }
        return ProfileModUpdateArtifact(filename: filename, sizeBytes: sizeBytes, sha256: sha256)
    }

    private static func profileModUpdateCandidate(
        from value: Any,
        source: ProfileModSource,
        packageID: String,
        currentVersion: String
    ) throws -> ProfileModUpdateCandidate? {
        if value is NSNull {
            guard source.kind == "local" else { throw CoreBridgeError.invalidResponse }
            return nil
        }
        guard source.kind == "catalog",
              let candidate = value as? [String: Any],
              let statusRaw = candidate["status"] as? String,
              let status = ProfileModUpdateStatus(rawValue: statusRaw),
              let catalogID = candidate["catalog_id"] as? String,
              catalogID == source.catalogID,
              let candidatePackageID = candidate["package_id"] as? String,
              candidatePackageID == packageID,
              let reportedCurrentVersion = candidate["current_version"] as? String,
              reportedCurrentVersion == currentVersion,
              let cacheFreshness = candidate["cache_freshness"] as? String,
              ["fresh", "stale", "clock-skew", "missing"].contains(cacheFreshness) else {
            throw CoreBridgeError.invalidResponse
        }

        let candidateVersion: String?
        if let rawCandidateVersion = candidate["candidate_version"] {
            candidateVersion = try Self.optionalString(rawCandidateVersion)
        } else {
            candidateVersion = nil
        }
        let dependencyCount: Int?
        if let rawDependencyCount = candidate["dependency_count"] {
            guard let number = rawDependencyCount as? NSNumber,
                  number.int64Value >= 0,
                  number.int64Value <= Int64(Int.max) else {
                throw CoreBridgeError.invalidResponse
            }
            dependencyCount = number.intValue
        } else {
            dependencyCount = nil
        }

        let artifact: ProfileModUpdateArtifact?
        if let rawArtifact = candidate["artifact"], !(rawArtifact is NSNull) {
            artifact = try Self.profileModUpdateArtifact(from: rawArtifact)
        } else {
            artifact = nil
        }
        let reasonCode: ProfileModUpdateReasonCode?
        if let rawReasonCode = candidate["reason_code"], !(rawReasonCode is NSNull) {
            guard let rawReasonCode = rawReasonCode as? String else {
                throw CoreBridgeError.invalidResponse
            }
            reasonCode = ProfileModUpdateReasonCode(rawValue: rawReasonCode) ?? .unknown
        } else {
            reasonCode = nil
        }

        let planSHA256: String?
        if let rawPlanSHA256 = candidate["plan_sha256"], !(rawPlanSHA256 is NSNull) {
            guard let value = rawPlanSHA256 as? String, Self.isSHA256(value) else {
                throw CoreBridgeError.invalidResponse
            }
            planSHA256 = value
        } else {
            planSHA256 = nil
        }

        if status == .available {
            guard let candidateVersion,
                  !candidateVersion.isEmpty,
                  candidateVersion != currentVersion,
                  dependencyCount != nil,
                  let artifact,
                  artifact.sizeBytes > 0,
                  Self.isSHA256(artifact.sha256),
                  planSHA256 != nil else {
                throw CoreBridgeError.invalidResponse
            }
        }
        return ProfileModUpdateCandidate(
            status: status,
            catalogID: catalogID,
            packageID: candidatePackageID,
            currentVersion: reportedCurrentVersion,
            candidateVersion: candidateVersion,
            cacheFreshness: cacheFreshness,
            dependencyCount: dependencyCount,
            artifact: artifact,
            reasonCode: reasonCode,
            planSHA256: planSHA256
        )
    }

    func mutateProfileMod(_ command: ProfileModMutationCommand) throws -> ProfileModRemovalResult? {
        let requestValue: [String: Any]
        let removingProfileID: String?
        let removingPackageID: String?
        switch command {
        case let .setEnabled(profileID, packageID, enabled, revision):
            requestValue = [
                "type": "set-profile-mod-enabled",
                "profile_id": profileID,
                "package_id": packageID,
                "enabled": enabled,
                "expected_revision": revision,
            ]
            removingProfileID = nil
            removingPackageID = nil
        case let .setPin(profileID, packageID, version, revision):
            requestValue = [
                "type": "set-profile-mod-pin",
                "profile_id": profileID,
                "package_id": packageID,
                "version": version.map { $0 as Any } ?? NSNull(),
                "expected_revision": revision,
            ]
            removingProfileID = nil
            removingPackageID = nil
        case let .setIgnore(profileID, packageID, version, revision):
            requestValue = [
                "type": "set-profile-mod-ignore",
                "profile_id": profileID,
                "package_id": packageID,
                "version": version.map { $0 as Any } ?? NSNull(),
                "expected_revision": revision,
            ]
            removingProfileID = nil
            removingPackageID = nil
        case let .remove(profileID, packageID, revision):
            requestValue = [
                "type": "remove-profile-mod",
                "profile_id": profileID,
                "package_id": packageID,
                "expected_revision": revision,
                "confirmed": true,
            ]
            removingProfileID = profileID
            removingPackageID = packageID
        }
        let result = try request(requestValue)
        guard let removingProfileID, let removingPackageID else { return nil }
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == removingProfileID,
              Self.nonnegativeUInt64(payload["revision"]) != nil,
              payload["package_id"] as? String == removingPackageID,
              payload["removed"] as? Bool == true,
              let cleanupStatus = payload["store_cleanup_status"] as? String,
              let recoveryOperation = payload["recovery_operation"],
              recoveryOperation is NSNull else {
            throw CoreBridgeError.invalidResponse
        }
        guard cleanupStatus == "retained-profile-history" || cleanupStatus == "not-local" else {
            throw CoreBridgeError.invalidResponse
        }
        return ProfileModRemovalResult(packageID: removingPackageID, cleanupStatus: cleanupStatus)
    }

    func setProfileModConfiguration(
        profileID: String,
        packageID: String,
        configurationJSON: String?,
        expectedRevision: UInt64
    ) throws {
        let command: [String: Any]
        if let configurationJSON {
            command = [
                "type": "set-profile-mod-config",
                "profile_id": profileID,
                "package_id": packageID,
                "config_json": configurationJSON,
                "expected_revision": expectedRevision,
            ]
        } else {
            command = [
                "type": "clear-profile-mod-config",
                "profile_id": profileID,
                "package_id": packageID,
                "expected_revision": expectedRevision,
            ]
        }
        let result = try request(command)
        guard let payload = result as? [String: Any],
              let revision = Self.nonnegativeUInt64(payload["revision"]) else {
            throw CoreBridgeError.invalidResponse
        }
        let nextRevision = expectedRevision.addingReportingOverflow(1)
        let revisionMatches = revision == expectedRevision
            || (!nextRevision.overflow && revision == nextRevision.partialValue)
        guard payload["profile_id"] as? String == profileID,
              payload["package_id"] as? String == packageID,
              revisionMatches,
              let hasConfigurationOverride = payload["has_config_override"] as? Bool,
              hasConfigurationOverride == (configurationJSON != nil) else {
            throw CoreBridgeError.invalidResponse
        }
    }

    private static func profileFolderSyncOutcome(from value: Any) throws -> ProfileFolderSyncOutcome {
        guard let result = value as? [String: Any],
              let sync = result["sync"] as? [String: Any],
              let status = sync["status"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        let sharedRevision = (sync["shared_revision"] as? NSNumber)?.uint64Value
        switch status {
        case "published":
            guard let sharedRevision else { throw CoreBridgeError.invalidResponse }
            return .published(sharedRevision: sharedRevision)
        case "pulled":
            guard let sharedRevision,
                  let localRevision = (sync["local_revision"] as? NSNumber)?.uint64Value else {
                throw CoreBridgeError.invalidResponse
            }
            return .pulled(sharedRevision: sharedRevision, localRevision: localRevision)
        case "unchanged":
            guard let sharedRevision else { throw CoreBridgeError.invalidResponse }
            return .unchanged(sharedRevision: sharedRevision)
        case "conflict":
            guard let localCopy = sync["local_copy"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return .conflict(
                sharedRevision: sharedRevision,
                localCopy: localCopy,
                sharedCopy: sync["shared_copy"] as? String
            )
        default:
            throw CoreBridgeError.invalidResponse
        }
    }

    private static func appUpdateCheckResult(from value: Any) throws -> AppUpdateCheckResult {
        guard let result = value as? [String: Any],
              let status = result["status"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        switch status {
        case "up-to-date":
            guard let channel = result["channel"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            guard channel == "stable" || channel == "nightly" else {
                throw CoreBridgeError.invalidResponse
            }
            return .upToDate(channel: channel)
        case "update-available":
            guard let update = result["update"] as? [String: Any],
                  let tag = update["tag"] as? String,
                  let channel = update["channel"] as? String,
                  let releaseNotes = update["release_notes"] as? String,
                  let source = update["source"] as? String,
                  let asset = update["asset"] as? [String: Any],
                  let assetName = asset["name"] as? String,
                  let downloadURL = asset["download_url"] as? String,
                  let sizeNumber = asset["size_bytes"] as? NSNumber,
                  sizeNumber.int64Value > 0,
                  let sha256 = asset["sha256"] as? String,
                  let signatureStatus = asset["signature_status"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            let version = try optionalString(update["version"])
            let publishedAt = try optionalString(update["published_at"])
            let sizeBytes = sizeNumber.uint64Value
            guard (channel == "stable" || channel == "nightly"),
                  !tag.isEmpty,
                  tag.utf8.count <= 64,
                  !tag.contains("/"),
                  !tag.contains("\\"),
                  tag.rangeOfCharacter(from: .controlCharacters) == nil,
                  source == "GitHub Releases",
                  releaseNotes.utf8.count <= 512 * 1024,
                  publishedAt?.isEmpty == false,
                  (publishedAt?.utf8.count ?? 0) <= 128,
                  signatureStatus == "unsigned",
                  Self.isSHA256(sha256),
                  sha256 == sha256.lowercased(),
                  sizeBytes <= maximumUpdateAssetBytes,
                  let expectedAssetName = Self.expectedUpdateAssetName,
                  assetName == expectedAssetName,
                  Self.isTrustedUpdateURL(downloadURL),
                  Self.isValidUpdateVersion(version, channel: channel) else {
                throw CoreBridgeError.invalidResponse
            }
            return .available(AvailableAppUpdate(
                tag: tag,
                version: version,
                channel: channel,
                releaseNotes: releaseNotes,
                publishedAt: publishedAt,
                source: waypointString("settings.update_source_github_releases"),
                asset: AppUpdateAsset(
                    name: assetName,
                    downloadURL: downloadURL,
                    sizeBytes: sizeBytes,
                    sha256: sha256,
                    signatureStatus: signatureStatus
                )
            ))
        default:
            throw CoreBridgeError.invalidResponse
        }
    }

    private static func isTrustedUpdateURL(_ value: String) -> Bool {
        guard let components = URLComponents(string: value) else { return false }
        return components.scheme == "https"
            && components.host?.lowercased() == "github.com"
            && components.user == nil
            && components.password == nil
            && components.fragment == nil
    }

    private static func isValidUpdateVersion(_ version: String?, channel: String) -> Bool {
        switch channel {
        case "stable":
            guard let version else { return false }
            return !version.isEmpty
                && version.utf8.count <= 64
                && version.rangeOfCharacter(from: .controlCharacters) == nil
        case "nightly":
            return version == nil
        default:
            return false
        }
    }

    private static func optionalString(_ value: Any?) throws -> String? {
        guard let value else { throw CoreBridgeError.invalidResponse }
        if value is NSNull { return nil }
        guard let string = value as? String else { throw CoreBridgeError.invalidResponse }
        return string
    }

    private static func nonnegativeUInt64(_ value: Any?) -> UInt64? {
        guard let number = value as? NSNumber, number.int64Value >= 0 else { return nil }
        return number.uint64Value
    }

    private static func nonnegativeInt(_ value: Any?) -> Int? {
        guard let number = value as? NSNumber,
              number.int64Value >= 0,
              number.int64Value <= Int64(Int.max) else {
            return nil
        }
        return number.intValue
    }

    private static func isSHA256(_ value: String) -> Bool {
        value.utf8.count == 64
            && value.utf8.allSatisfy { byte in
                (48...57).contains(byte) || (65...70).contains(byte) || (97...102).contains(byte)
            }
    }

    private static func catalogSummary(from value: Any) throws -> CatalogSummary {
        guard let catalog = value as? [String: Any],
              let id = catalog["id"] as? String,
              let name = catalog["name"] as? String,
              let indexURL = catalog["index_url"] as? String,
              let origin = catalog["origin"] as? String,
              let enabled = catalog["enabled"] as? Bool,
              let rawPackageCount = catalog["cached_package_count"],
              let rawFetchedAt = catalog["fetched_at_unix_seconds"],
              let freshness = catalog["freshness"] as? String,
              let lastRefreshStatus = catalog["last_refresh_status"] as? String,
              let rawLastRefreshAttempt = catalog["last_refresh_attempt_at_unix_seconds"],
              let rawLastRefreshError = catalog["last_refresh_error_code"] else {
            throw CoreBridgeError.invalidResponse
        }
        let cachedPackageCount: Int?
        if rawPackageCount is NSNull {
            cachedPackageCount = nil
        } else if let value = rawPackageCount as? NSNumber,
                  value.int64Value >= 0,
                  value.doubleValue.rounded(.towardZero) == value.doubleValue {
            cachedPackageCount = value.intValue
        } else {
            throw CoreBridgeError.invalidResponse
        }
        let fetchedAtUnixSeconds: UInt64?
        if rawFetchedAt is NSNull {
            fetchedAtUnixSeconds = nil
        } else if let value = rawFetchedAt as? NSNumber,
                  value.int64Value >= 0,
                  value.doubleValue.rounded(.towardZero) == value.doubleValue {
            fetchedAtUnixSeconds = value.uint64Value
        } else {
            throw CoreBridgeError.invalidResponse
        }
        let lastRefreshAttemptAtUnixSeconds: UInt64?
        if rawLastRefreshAttempt is NSNull {
            lastRefreshAttemptAtUnixSeconds = nil
        } else if let value = rawLastRefreshAttempt as? NSNumber,
                  value.int64Value >= 0,
                  value.doubleValue.rounded(.towardZero) == value.doubleValue {
            lastRefreshAttemptAtUnixSeconds = value.uint64Value
        } else {
            throw CoreBridgeError.invalidResponse
        }
        let lastRefreshErrorCode: String?
        if rawLastRefreshError is NSNull {
            lastRefreshErrorCode = nil
        } else if let value = rawLastRefreshError as? String, !value.isEmpty {
            lastRefreshErrorCode = value
        } else {
            throw CoreBridgeError.invalidResponse
        }
        guard !id.isEmpty,
              !name.isEmpty,
              indexURL.hasPrefix("https://"),
              (cachedPackageCount == nil) == (fetchedAtUnixSeconds == nil),
              ["included", "user-added"].contains(origin),
              ["missing", "fresh", "stale", "clock-skew"].contains(freshness),
              (freshness == "missing") == (cachedPackageCount == nil),
              ["not-checked", "running", "succeeded", "failed"].contains(lastRefreshStatus),
              (lastRefreshStatus == "not-checked") == (lastRefreshAttemptAtUnixSeconds == nil),
              (lastRefreshStatus == "failed") == (lastRefreshErrorCode != nil) else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogSummary(
            id: id,
            name: name,
            indexURL: indexURL,
            origin: origin,
            enabled: enabled,
            cachedPackageCount: cachedPackageCount,
            fetchedAtUnixSeconds: fetchedAtUnixSeconds,
            freshness: freshness,
            lastRefreshStatus: lastRefreshStatus,
            lastRefreshAttemptAtUnixSeconds: lastRefreshAttemptAtUnixSeconds,
            lastRefreshErrorCode: lastRefreshErrorCode
        )
    }

    private static func catalogSearchPage(from value: Any) throws -> CatalogSearchPage {
        guard let payload = value as? [String: Any],
              let results = payload["results"] as? [[String: Any]],
              let truncated = payload["truncated"] as? Bool,
              results.count <= 200 else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogSearchPage(results: try results.map(catalogSearchHit(from:)), truncated: truncated)
    }

    private static func catalogSearchHit(from value: [String: Any]) throws -> CatalogSearchHit {
        guard let catalogID = value["catalog_id"] as? String,
              let catalogName = value["catalog_name"] as? String,
              let origin = value["origin"] as? String,
              let freshness = value["freshness"] as? String,
              let package = value["package"] as? [String: Any],
              let packageID = package["id"] as? String,
              let packageName = package["name"] as? String,
              let author = package["author"] as? String,
              let description = package["description"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogSearchHit(
            catalogID: catalogID,
            catalogName: catalogName,
            origin: origin,
            freshness: freshness,
            package: CatalogSearchPackage(
                packageID: packageID,
                name: packageName,
                author: author,
                description: description
            )
        )
    }

    private static func catalogPackageDetail(from value: Any) throws -> CatalogPackageDetail {
        guard let detail = value as? [String: Any],
              let catalogID = detail["catalog_id"] as? String,
              let catalogName = detail["catalog_name"] as? String,
              let origin = detail["origin"] as? String,
              let freshness = detail["freshness"] as? String,
              let packageValue = detail["package"] else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogPackageDetail(
            catalogID: catalogID,
            catalogName: catalogName,
            origin: origin,
            freshness: freshness,
            package: try Self.catalogPackage(from: packageValue)
        )
    }

    private static func catalogPackage(from value: Any) throws -> CatalogPackage {
        guard let package = value as? [String: Any],
              let id = package["id"] as? String,
              let name = package["name"] as? String,
              let author = package["author"] as? String,
              let description = package["description"] as? String,
              let releases = package["releases"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogPackage(
            packageID: id,
            name: name,
            author: author,
            description: description,
            readmeURL: package["readme_url"] as? String,
            releases: try releases.map(catalogRelease(from:))
        )
    }

    private static func catalogRelease(from value: [String: Any]) throws -> CatalogRelease {
        guard let version = value["version"] as? String,
              let releaseNotes = value["release_notes"] as? String,
              let dependencies = value["dependencies"] as? [[String: Any]],
              let conflicts = value["conflicts"] as? [String],
              let targets = value["targets"] as? [[String: Any]],
              let artifacts = value["artifacts"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let parsedDependencies = try dependencies.map { dependency -> CatalogDependency in
            guard let packageID = dependency["package_id"] as? String,
                  let versionRequirement = dependency["version_requirement"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return CatalogDependency(packageID: packageID, versionRequirement: versionRequirement)
        }
        let parsedTargets = try targets.map { target -> CatalogTarget in
            guard let gameID = target["game_id"] as? String,
                  let gameBuilds = target["game_builds"] as? [String],
                  let runtimes = target["runtimes"] as? [String],
                  let operatingSystem = target["operating_system"] as? String,
                  let architecture = target["architecture"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return CatalogTarget(
                gameID: gameID,
                gameBuilds: gameBuilds,
                runtimes: runtimes,
                operatingSystem: operatingSystem,
                architecture: architecture
            )
        }
        let parsedArtifacts = try artifacts.map { artifact -> CatalogArtifact in
            guard let filename = artifact["filename"] as? String,
                  let downloadURL = artifact["download_url"] as? String,
                  let sizeNumber = artifact["size_bytes"] as? NSNumber,
                  sizeNumber.int64Value >= 0,
                  let sha256 = artifact["sha256"] as? String,
                  let operatingSystem = artifact["operating_system"] as? String,
                  let architecture = artifact["architecture"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return CatalogArtifact(
                filename: filename,
                downloadURL: downloadURL,
                sizeBytes: sizeNumber.uint64Value,
                sha256: sha256,
                operatingSystem: operatingSystem,
                architecture: architecture
            )
        }
        let resolutionPreview = (value["resolution_preview"] as? [String: Any]).map { preview in
            CatalogResolutionPreview(
                status: preview["status"] as? String ?? "not-evaluated",
                errorCode: preview["error_code"] as? String,
                packageID: preview["package_id"] as? String,
                conflictingPackageID: preview["conflicting_package_id"] as? String,
                packages: (preview["packages"] as? [[String: Any]] ?? []).compactMap { package in
                    guard let packageID = package["package_id"] as? String,
                          let catalogID = package["catalog_id"] as? String,
                          let version = package["version"] as? String else {
                        return nil
                    }
                    let freshness = package["catalog_freshness"] as? String ?? "unknown"
                    return waypointString(
                        "catalog.resolution_source_detail",
                        packageID,
                        version,
                        catalogID,
                        waypointString("catalog.cache_freshness.\(freshness)")
                    )
                }
            )
        }
        return CatalogRelease(
            version: version,
            releaseNotes: releaseNotes,
            dependencies: parsedDependencies,
            conflicts: conflicts,
            targets: parsedTargets,
            artifacts: parsedArtifacts,
            resolutionPreview: resolutionPreview
        )
    }
}

private enum CoreBridgeError: LocalizedError, Sendable {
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
    func editFields(_ draft: String, values: [String]? = nil) throws -> [String: Any] {
        guard let bridge else { throw CoreBridgeError.unavailable }
        var command: [String: Any] = ["type": "config-fields", "config_json": draft]
        if let values { command["values"] = values }
        guard let result = try bridge.request(command) as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        return result
    }

    private var didLoadSavedSettings = false
    private var savedDownloadUpdates = false

    var profiles: [ProfileSummary] = []
    var gameInstallations: [GameInstallation] = []
    var gameInstallationsIsLoading = false
    var gameLibraryIsOperating = false
    var gameLibraryStatusMessage = ""
    var gameLibraryErrorMessage: String?
    var importReview: ProfileImportReview?
    var historyReview: [ProfileHistoryRecord] = []
    var appearance: AppearancePreference = .system
    var updateChannel = "stable"
    var locale = "system"
    var checkForUpdates = true
    var downloadUpdates = false
    var shortcuts: [String: ShortcutPreference] = [:]
    var statusMessage = ""
    var runtimeVerifiedCellCount = 0
    var moddedLaunchAvailable = false
    var diagnosticPreview: String?
    var recentActivity: [ActivityEntry] = []
    var packageRecoveryOperations: [PackageRecoveryOperation] = []
    var packageRecoveryIsLoading = false
    var packageRecoveryIsRunning = false
    var packageRecoveryStatusMessage = ""
    var packageRecoveryErrorMessage: String?
    var profileMods: [ProfileModSummary] = []
    var profileModsProfileID: String?
    var profileModsRevision: UInt64?
    var profileModsIsLoading = false
    var profileModMutationIsRunning = false
    var profileUpdatePreviewIsRunning = false
    var profileUpdateIsRunning = false
    var profileModUpdateReview: ProfileModUpdateReview?
    var profileUpdateStatusMessage = ""
    var profileUpdateErrorMessage: String?
    var profileUpdateCurrentPackageID: String?
    var profileUpdateProfileID: String?
    var configurationDraftIsDirty = false
    var profileModsStatusMessage = ""
    var profileModsErrorMessage: String?
    var profileModsOperationErrorMessage: String?
    var localPackageReview: LocalPackageReview?
    var localPackageReviewIsRunning = false
    var localPackageImportIsRunning = false
    var localPackageStatusMessage = ""
    var localPackageErrorMessage: String?
    var profileFolderSyncStatus = ""
    var profileFolderSyncIsRunning = false
    var profileFolderSyncFolderPath = ""
    var profileFolderSyncReview: ProfileFolderSyncReview?
    var appUpdateCheckInProgress = false
    var appUpdateStageInProgress = false
    var appUpdateStatusMessage = ""
    var appUpdateErrorMessage: String?
    var availableAppUpdate: AvailableAppUpdate?
    var appUpdateFoundByManualCheck = false
    var stagedAppUpdate: StagedAppUpdate?
    var catalogs: [CatalogSummary] = []
    var enabledCatalogOptions: [CatalogFilterOption] = []
    var catalogSearchQuery = ""
    var catalogSourceFilterID = ""
    var catalogInstalledFilter: CatalogProfileFilter = .all
    var catalogSearchResults: [CatalogSearchHit] = []
    var catalogHasSearched = false
    var catalogSearchHasError = false
    var catalogResultsTruncated = false
    var catalogListIsLoading = false
    var catalogSearchIsLoading = false
    var catalogMutationIsRunning = false
    var catalogOperationMessage = ""
    var catalogErrorMessage: String?
    var selectedCatalogPackage: CatalogPackageDetail?
    var catalogPackageIsLoading = false
    var catalogPackageDetailsLoaded = false
    var catalogPackageErrorMessage: String?
    var catalogPackageDownloadIsRunning = false
    var catalogPackageDownloadStatusMessage = ""
    var catalogPackageDownloadErrorMessage: String?
    var catalogPackageInstallReview: CatalogPackageInstallReview?
    private var didLoadCatalogs = false
    private var profileModsLoadRequestID: UUID?
    private var profileModsLoadProfileID: String?

    var activeProfile: ProfileSummary? {
        let target = selectedProfileTarget
        return profiles.first { $0.isActive && $0.target == target }
    }

    var selectedProfileTarget: ProfileTarget {
        guard let installation = gameInstallations.first(where: \.isSelected),
              installation.present else { return .unassigned }
        return profileTarget(for: installation)
    }

    func profileTarget(for installation: GameInstallation) -> ProfileTarget {
        if installation.identityStatus == "game-validated",
           let gameID = installation.gameID,
           !gameID.isEmpty {
            return .game(gameID)
        }
        return .installation(installation.id)
    }

    func profileScopeLabel(_ target: ProfileTarget, displayName: String? = nil) -> String {
        switch target {
        case .unassigned:
            return waypointString("profile.scope_unassigned")
        case .installation(let id):
            let name = displayName
                ?? gameInstallations.first(where: { $0.id == id })?.displayName
                ?? id
            return waypointString("profile.scope_installation_named", name)
        case .game(let id):
            return waypointString("profile.scope_game_named", displayName ?? id)
        }
    }

    var availableProfileModUpdates: [ProfileModSummary] {
        guard profileModsProfileID == activeProfile?.id else { return [] }
        return profileMods.filter { $0.updateCandidate?.status == .available }
    }

    var canStartProfileModUpdates: Bool {
        guard let profile = activeProfile,
              profileModsProfileID == profile.id,
              profileModsRevision == profile.revision,
              !profileModsIsLoading,
              profileModsErrorMessage == nil,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              profileModUpdateReview == nil,
              !catalogPackageDownloadIsRunning,
              !localPackageImportIsRunning,
              !profileFolderSyncIsRunning else {
            return false
        }
        return true
    }

    var appUpdateStatusSymbol: String {
        if appUpdateErrorMessage != nil { return "exclamationmark.triangle" }
        if appUpdateCheckInProgress || appUpdateStageInProgress { return "arrow.triangle.2.circlepath" }
        if stagedAppUpdate != nil { return "checkmark.shield" }
        if availableAppUpdate != nil { return "arrow.down.app" }
        return "checkmark.circle"
    }

    var automaticUpdateStagingEnabled: Bool { savedDownloadUpdates }

    init() {
        do {
            bridge = try CoreBridge()
            refresh()
            if didLoadSavedSettings && checkForUpdates {
                checkAppUpdate(saveCurrentSettings: false, allowAutomaticStaging: true)
            }
        } catch {
            bridge = nil
            statusMessage = error.localizedDescription
        }
    }

    func openMods() {
        do {
            try loadProfiles(openMods: true, loadMods: true)
        } catch {
            reportLocalPackageError(error.localizedDescription)
        }
    }

    private func loadProfiles(openMods: Bool, loadMods shouldLoadProfileMods: Bool) throws {
        if let rows = try bridge?.request(["type": openMods ? "open-mods" : "list-profiles"]) as? [[String: Any]] {
            profiles = rows.compactMap { row in
                guard let id = row["id"] as? String,
                      let name = row["name"] as? String,
                      let target = ProfileTarget(jsonValue: row["target"]) else { return nil }
                return ProfileSummary(
                    id: id,
                    name: name,
                    target: target,
                    targetDisplayName: row["target_display_name"] as? String,
                    revision: row["revision"] as? UInt64 ?? 0,
                    installedCount: row["installed_package_count"] as? Int ?? 0,
                    enabledCount: row["enabled_package_count"] as? Int ?? 0,
                    isActive: row["is_active"] as? Bool ?? false
                )
            }
            if shouldLoadProfileMods {
                loadProfileModsIfNeeded()
            }
        }
    }

    func refresh(loadProfileMods shouldLoadProfileMods: Bool = true) {
        do {
            if let overview = try bridge?.request(["type": "get-overview"]) as? [String: Any] {
                runtimeVerifiedCellCount = overview["runtime_verified_cells"] as? Int ?? 0
                moddedLaunchAvailable = overview["modded_launch_available"] as? Bool ?? false
            }
            try loadProfiles(openMods: false, loadMods: shouldLoadProfileMods)
            if let settings = try bridge?.request(["type": "get-settings"]) as? [String: Any] {
                appearance = AppearancePreference(rawValue: settings["appearance"] as? String ?? "system") ?? .system
                updateChannel = settings["update_channel"] as? String ?? "stable"
                locale = settings["locale"] as? String ?? "system"
                checkForUpdates = settings["check_for_updates_on_start"] as? Bool ?? true
                downloadUpdates = checkForUpdates && (settings["download_updates_automatically"] as? Bool ?? false)
                savedDownloadUpdates = downloadUpdates
                shortcuts = Self.shortcutPreferences(from: settings["shortcuts"])
                didLoadSavedSettings = true
            }
            refreshActivity()
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func refreshGameInstallations() {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameInstallations = []
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameInstallationsIsLoading = true
        gameLibraryErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return GameLibraryTaskResult.loaded(try bridge.listGameInstallations())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameInstallationsIsLoading = false
            self.finishGameLibraryTask(result)
        }
    }

    func reportGameLibraryError(_ message: String) {
        gameLibraryStatusMessage = ""
        gameLibraryErrorMessage = message
    }

    func discoverGamesFromStores() {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.discovering")
        gameLibraryErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return GameLibraryTaskResult.discovered(try bridge.discoverGames())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }

    func addGameInstallation(at folderURL: URL) {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let folderAccess = GameFolderAccess(url: folderURL)
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.adding_installation")
        gameLibraryErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let installation = try bridge.addGameInstallation(path: folderAccess.url.path)
                    let installations = try bridge.listGameInstallations()
                    guard installations.contains(where: { $0.id == installation.id }) else {
                        throw CoreBridgeError.invalidResponse
                    }
                    return GameLibraryTaskResult.added(installations)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }

    var runningBundles: Set<String> = []
    var openingBundles: Set<String> = []

    func updateRunningGames() {
        runningBundles = Set(NSWorkspace.shared.runningApplications.compactMap { app -> String? in
            guard !app.isTerminated else { return nil }
            return app.bundleURL?.standardizedFileURL.path
        })
    }

    func openLocalGame(_ installation: GameInstallation) {
        let url = URL(fileURLWithPath: installation.path).standardizedFileURL
        updateRunningGames()
        guard installation.present, installation.source == "manual",
              url.pathExtension.lowercased() == "app", Bundle(url: url)?.executableURL != nil,
              !runningBundles.contains(url.path), openingBundles.insert(url.path).inserted else { return }
        gameLibraryErrorMessage = nil
        Task {
            defer { openingBundles.remove(url.path) }
            do {
                let app = try await NSWorkspace.shared.openApplication(at: url, configuration: .init())
                updateRunningGames()
                if !app.isTerminated, app.bundleURL?.standardizedFileURL.path == url.path {
                    runningBundles.insert(url.path)
                }
            } catch { reportGameLibraryError(error.localizedDescription) }
        }
    }

    func selectGameInstallation(_ installation: GameInstallation, then completion: @escaping () -> Void) {
        if installation.isSelected {
            completion()
            return
        }
        guard !installation.isSelected,
              !gameInstallationsIsLoading,
              !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.selecting_installation", installation.displayName)
        gameLibraryErrorMessage = nil
        let installationID = installation.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    try bridge.selectGameInstallation(id: installationID)
                    return GameLibraryTaskResult.selected(try bridge.listGameInstallations())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
            if case .selected(let rows) = result,
               rows.contains(where: { $0.id == installationID && $0.isSelected && $0.present }) {
                completion()
            }
        }
    }

    func removeGameInstallation(_ installation: GameInstallation) {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.removing_installation", installation.displayName)
        gameLibraryErrorMessage = nil
        let installationID = installation.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    try bridge.removeGameInstallation(id: installationID)
                    return GameLibraryTaskResult.removed(try bridge.listGameInstallations())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }

    func launchStandardGame(_ installation: GameInstallation) {
        guard installation.present,
              installation.isSelected,
              installation.standardLaunchAvailable,
              !gameInstallationsIsLoading,
              !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.standard_launch_handoff_in_progress")
        gameLibraryErrorMessage = nil
        let installationID = installation.id
        Task {
            let routeResult = await Task.detached(priority: .utility) {
                do {
                    return StandardLaunchTaskResult.route(
                        try bridge.standardLaunchRoute(installationID: installationID)
                    )
                } catch {
                    return StandardLaunchTaskResult.failure(error.localizedDescription)
                }
            }.value

            guard case .route(let route) = routeResult else {
                if case .failure(let message) = routeResult {
                    self.gameLibraryIsOperating = false
                    self.gameLibraryStatusMessage = ""
                    self.gameLibraryErrorMessage = message
                }
                return
            }

            let handedOff = NSWorkspace.shared.open(route.uri)
            let recordResult = await Task.detached(priority: .utility) {
                do {
                    try bridge.recordStandardLaunchHandoff(
                        installationID: route.installationID,
                        handedOff: handedOff
                    )
                    return StandardLaunchRecordResult.recorded
                } catch {
                    return StandardLaunchRecordResult.failure(error.localizedDescription)
                }
            }.value

            self.gameLibraryIsOperating = false
            switch recordResult {
            case .recorded:
                self.gameLibraryStatusMessage = waypointString(
                    handedOff ? "library.standard_launch_handed_off" : "library.standard_launch_handoff_failed"
                )
                self.gameLibraryErrorMessage = nil
            case .failure(let message):
                self.gameLibraryStatusMessage = waypointString(
                    handedOff ? "library.standard_launch_handed_off" : "library.standard_launch_handoff_failed"
                )
                self.gameLibraryErrorMessage = message
            }
        }
    }

    private func finishGameLibraryTask(_ result: GameLibraryTaskResult) {
        let previousProfileTarget = selectedProfileTarget
        switch result {
        case .loaded(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installations_loaded", String(installations.count))
            gameLibraryErrorMessage = nil
        case .discovered(let discovery):
            gameInstallations = discovery.installations
            let summary = waypointString(
                "library.discovery_finished",
                String(discovery.discoveredCount),
                String(discovery.totalInstallations)
            )
            gameLibraryStatusMessage = discovery.providerWarningCount == 0
                ? summary
                : waypointString("library.discovery_warnings", summary, String(discovery.providerWarningCount))
            gameLibraryErrorMessage = nil
        case .added(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installations_loaded", String(installations.count))
            gameLibraryErrorMessage = nil
        case .selected(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installation_selected")
            gameLibraryErrorMessage = nil
        case .removed(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installation_removed")
            gameLibraryErrorMessage = nil
        case .failure(let message):
            gameInstallations = []
            gameLibraryStatusMessage = ""
            gameLibraryErrorMessage = message
        }
        if previousProfileTarget != selectedProfileTarget {
            loadProfileModsIfNeeded(force: true)
        }
    }

    func loadProfileModsIfNeeded(force: Bool = false, preserveOperationError: Bool = true) {
        guard let profile = activeProfile else {
            profileModsLoadRequestID = UUID()
            profileModsLoadProfileID = nil
            profileModsIsLoading = false
            profileMods = []
            profileModsProfileID = nil
            profileModsRevision = nil
            profileModsErrorMessage = nil
            return
        }
        if !force,
           !profileModsIsLoading,
           profileModsProfileID == profile.id,
           profileModsRevision == profile.revision {
            return
        }
        if !force, profileModsIsLoading, profileModsLoadProfileID == profile.id {
            return
        }
        loadProfileMods(profile, preserveOperationError: preserveOperationError)
    }

    func reloadProfileMods() {
        loadProfileModsIfNeeded(force: true, preserveOperationError: false)
    }

    private func loadProfileMods(_ profile: ProfileSummary, preserveOperationError: Bool) {
        guard let bridge else {
            profileModsErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let requestID = UUID()
        profileModsLoadRequestID = requestID
        profileModsLoadProfileID = profile.id
        profileModsIsLoading = true
        profileModsStatusMessage = waypointString("mods.loading_profile", profile.name)
        profileModsErrorMessage = nil
        if !preserveOperationError { profileModsOperationErrorMessage = nil }
        let profileID = profile.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return ProfileModsTaskResult.success(try bridge.listProfileMods(profileID: profileID))
                } catch {
                    return ProfileModsTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard self.profileModsLoadRequestID == requestID else { return }
            self.profileModsIsLoading = false
            switch result {
            case .success(let snapshot):
                guard self.activeProfile?.id == profileID else {
                    self.loadProfileModsIfNeeded(force: true)
                    return
                }
                self.profileMods = snapshot.mods.sorted { left, right in
                    switch (left.loadOrderIndex, right.loadOrderIndex) {
                    case let (leftIndex?, rightIndex?) where leftIndex != rightIndex:
                        return leftIndex < rightIndex
                    case (_?, nil): return true
                    case (nil, _?): return false
                    default: return left.packageID < right.packageID
                    }
                }
                self.profileModsProfileID = snapshot.profileID
                self.profileModsRevision = snapshot.revision
                self.profileModsStatusMessage = waypointString(
                    "mods.profile_loaded",
                    profile.name,
                    String(snapshot.mods.count)
                )
                self.profileModsErrorMessage = nil
                if var review = self.localPackageReview, review.profileID == snapshot.profileID {
                    review.expectedRevision = snapshot.revision
                    self.localPackageReview = review
                }
            case .failure(let message):
                self.profileModsErrorMessage = message
                self.profileModsStatusMessage = waypointString("mods.profile_load_failed")
            }
        }
    }

    func previewProfileModUpdates(
        _ candidates: [ProfileModUpdateCandidate],
        profileID: String,
        expectedRevision: UInt64,
        isBatch: Bool
    ) {
        guard canStartProfileModUpdates,
              let profile = activeProfile,
              profile.id == profileID,
              profileModsProfileID == profileID,
              profileModsRevision == expectedRevision,
              let bridge else {
            profileUpdateStatusMessage = waypointString("mods.update_operation_busy")
            profileUpdateErrorMessage = waypointString("mods.update_operation_busy")
            return
        }
        guard !candidates.isEmpty,
              Set(candidates.map(\.packageID)).count == candidates.count,
              candidates.allSatisfy({ $0.status == .available && $0.planSHA256 != nil }) else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }
        let currentCandidates = Dictionary(
            uniqueKeysWithValues: profileMods.compactMap { mod in
                mod.updateCandidate.map { (mod.packageID, $0) }
            }
        )
        guard candidates.allSatisfy({ currentCandidates[$0.packageID] == $0 }) else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }

        profileModUpdateReview = nil
        profileUpdatePreviewIsRunning = true
        profileUpdateErrorMessage = nil
        profileUpdateStatusMessage = waypointString(
            "mods.update_review_preparing",
            profile.name,
            candidates.count.formatted()
        )
        let profileName = profile.name
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return ProfileModUpdatePreviewTaskResult.success(
                        try bridge.previewProfileModUpdates(
                            profileID: profileID,
                            profileName: profileName,
                            expectedRevision: expectedRevision,
                            candidates: candidates,
                            isBatch: isBatch
                        )
                    )
                } catch {
                    return ProfileModUpdatePreviewTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileUpdatePreviewIsRunning = false
            switch result {
            case .success(let review):
                guard self.activeProfile?.id == review.profileID,
                      self.activeProfile?.revision == review.revision,
                      self.profileModsRevision == review.revision else {
                    self.profileUpdateStatusMessage = waypointString("mods.update_review_stale")
                    self.profileUpdateErrorMessage = waypointString("mods.update_review_stale")
                    self.loadProfileModsIfNeeded(force: true)
                    return
                }
                self.profileModUpdateReview = review
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_review_ready",
                    review.updates.count.formatted()
                )
                self.profileUpdateErrorMessage = nil
            case .failure(let message):
                self.profileUpdateStatusMessage = waypointString("mods.update_review_failed")
                self.profileUpdateErrorMessage = message
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: true)
            }
        }
    }

    func dismissProfileModUpdateReview() {
        guard !profileUpdateIsRunning else { return }
        profileModUpdateReview = nil
    }

    func confirmProfileModUpdateReview(_ review: ProfileModUpdateReview) {
        guard profileModUpdateReview == review else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }
        profileModUpdateReview = nil
        startProfileModUpdates(review)
    }

    private func startProfileModUpdates(_ review: ProfileModUpdateReview) {
        guard !profileUpdateIsRunning,
              !profileUpdatePreviewIsRunning,
              !review.updates.isEmpty,
              Set(review.updates.map(\.packageID)).count == review.updates.count,
              review.updates.contains(where: { $0.status == .available }) else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }
        guard let profile = activeProfile,
              profile.id == review.profileID,
              profile.name == review.profileName,
              profile.revision == review.revision,
              profileModsProfileID == review.profileID,
              profileModsRevision == review.revision,
              let bridge else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            self.loadProfileModsIfNeeded(force: true)
            return
        }
        guard canStartProfileModUpdates else {
            profileUpdateStatusMessage = waypointString("mods.update_operation_busy")
            profileUpdateErrorMessage = waypointString("mods.update_operation_busy")
            return
        }
        let currentCandidates = Dictionary(
            uniqueKeysWithValues: profileMods.compactMap { mod in
                mod.updateCandidate.map { (mod.packageID, $0) }
            }
        )
        let reviewMatchesCurrentCandidates = review.updates.allSatisfy { update in
            guard let candidate = currentCandidates[update.packageID],
                  let candidateVersion = candidate.candidateVersion else { return false }
            return candidate.status == .available
                && candidate.catalogID == update.catalogID
                && candidate.currentVersion == update.currentVersion
                && candidateVersion == update.candidateVersion
                && candidate.planSHA256 == update.expectedPlanSHA256
        }
        guard reviewMatchesCurrentCandidates else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            self.loadProfileModsIfNeeded(force: true)
            return
        }

        let reviewedCount = review.updates.count
        profileUpdateIsRunning = true
        profileUpdateProfileID = review.profileID
        profileUpdateCurrentPackageID = nil
        profileUpdateErrorMessage = nil
        profileUpdateStatusMessage = waypointString(
            "mods.update_preparing",
            review.profileName,
            reviewedCount.formatted()
        )

        Task {
            var expectedRevision = review.revision
            var updatedCount = 0
            var includedCount = 0
            var cleanupPendingCount = 0
            var failedUpdate: ProfileModUpdatePreview?
            var failureMessage: String?

            for (offset, update) in review.updates.enumerated() {
                if update.status == .includedInUpdatePlan {
                    includedCount += 1
                    continue
                }
                guard update.status == .available,
                      let planSHA256 = update.planSHA256 else {
                    failedUpdate = update
                    failureMessage = waypointString("error.invalid_response")
                    break
                }
                self.profileUpdateCurrentPackageID = update.packageID
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_progress",
                    update.packageID,
                    update.candidateVersion,
                    (offset + 1).formatted(),
                    reviewedCount.formatted()
                )
                let requestRevision = expectedRevision
                let downloadResult = await Task.detached(priority: .utility) {
                    do {
                        return ProfileUpdateStepTaskResult.downloaded(
                            try bridge.downloadCatalogPackage(
                                catalogID: update.catalogID,
                                packageID: update.packageID,
                                version: update.candidateVersion,
                                profileID: review.profileID,
                                expectedRevision: requestRevision,
                                expectedPlanSHA256: planSHA256
                            )
                        )
                    } catch {
                        return ProfileUpdateStepTaskResult.failure(error.localizedDescription)
                    }
                }.value
                guard case .downloaded(let receipt) = downloadResult,
                      receipt.revision > expectedRevision else {
                    failedUpdate = update
                    if case .failure(let message) = downloadResult {
                        failureMessage = message
                    } else {
                        failureMessage = waypointString("error.invalid_response")
                    }
                    break
                }
                expectedRevision = receipt.revision
                updatedCount += 1
                if receipt.cleanupPending { cleanupPendingCount += 1 }
            }

            self.profileUpdateIsRunning = false
            self.profileUpdateCurrentPackageID = nil
            self.profileUpdateProfileID = nil
            if let failedUpdate {
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_partial_failure",
                    updatedCount.formatted(),
                    includedCount.formatted(),
                    reviewedCount.formatted(),
                    failedUpdate.packageID,
                    failedUpdate.candidateVersion
                )
                self.profileUpdateErrorMessage = failureMessage ?? waypointString("error.invalid_response")
            } else {
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_completed",
                    updatedCount.formatted(),
                    includedCount.formatted(),
                    reviewedCount.formatted(),
                    review.profileName
                )
                self.profileUpdateErrorMessage = nil
            }
            if cleanupPendingCount > 0 {
                self.profileUpdateStatusMessage += " " + waypointString(
                    "mods.update_cleanup_pending",
                    cleanupPendingCount.formatted()
                )
            }
            self.refresh(loadProfileMods: false)
            self.loadProfileModsIfNeeded(force: true)
            self.refreshActivity()
        }
    }

    func reportLocalPackageError(_ message: String) {
        localPackageErrorMessage = message
        localPackageStatusMessage = waypointString("mods.local_package_review_failed")
    }

    func reviewLocalPackage(at url: URL, for profile: ProfileSummary) {
        guard !localPackageReviewIsRunning,
              !localPackageImportIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning else { return }
        guard let bridge else {
            reportLocalPackageError(waypointString("error.manager_unavailable"))
            return
        }
        localPackageReview = nil
        localPackageReviewIsRunning = true
        localPackageErrorMessage = nil
        localPackageStatusMessage = waypointString("mods.local_package_reviewing", url.lastPathComponent)
        let profileID = profile.id
        let profileName = profile.name
        let fileAccessError = waypointString("error.local_package_file_access")
        let expectedRevision = profileModsProfileID == profile.id
            ? (profileModsRevision ?? profile.revision)
            : profile.revision
        Task {
            let result = await Task.detached(priority: .utility) {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                guard scoped || FileManager.default.isReadableFile(atPath: url.path) else {
                    return LocalPackageReviewTaskResult.failure(fileAccessError)
                }
                do {
                    return LocalPackageReviewTaskResult.success(try bridge.reviewLocalPackage(archivePath: url.path))
                } catch {
                    return LocalPackageReviewTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.localPackageReviewIsRunning = false
            switch result {
            case .success(let archiveReview):
                guard self.profiles.contains(where: { $0.id == profileID }) else {
                    self.discardLocalPackageReviewToken(archiveReview.reviewID)
                    self.reportLocalPackageError(waypointString("mods.local_package_profile_missing"))
                    return
                }
                self.localPackageReview = LocalPackageReview(
                    review: archiveReview,
                    archiveURL: url,
                    profileID: profileID,
                    profileName: profileName,
                    expectedRevision: expectedRevision
                )
                self.localPackageStatusMessage = waypointString("mods.local_package_review_ready", archiveReview.fileName)
                self.localPackageErrorMessage = nil
            case .failure(let message):
                self.reportLocalPackageError(message)
            }
        }
    }

    func importLocalPackage(packageID: String, version: String) {
        guard !localPackageImportIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              let review = localPackageReview else { return }
        guard activeProfile?.id == review.profileID else {
            reportLocalPackageError(waypointString("mods.local_package_profile_required"))
            return
        }
        guard let bridge else {
            reportLocalPackageError(waypointString("error.manager_unavailable"))
            return
        }
        let normalizedPackageID = packageID.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalizedVersion = version.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !normalizedPackageID.isEmpty, !normalizedVersion.isEmpty else {
            localPackageErrorMessage = waypointString("mods.local_package_id_version_required")
            return
        }
        localPackageImportIsRunning = true
        localPackageErrorMessage = nil
        localPackageStatusMessage = waypointString("mods.local_package_importing", normalizedPackageID)
        let archiveURL = review.archiveURL
        let reviewID = review.review.reviewID
        let fileAccessError = waypointString("error.local_package_file_access")
        Task {
            let result = await Task.detached(priority: .utility) {
                let scoped = archiveURL.startAccessingSecurityScopedResource()
                defer { if scoped { archiveURL.stopAccessingSecurityScopedResource() } }
                guard scoped || FileManager.default.isReadableFile(atPath: archiveURL.path) else {
                    return LocalPackageImportTaskResult.failure(fileAccessError)
                }
                do {
                    return LocalPackageImportTaskResult.success(try bridge.importLocalPackage(
                        reviewID: review.review.reviewID,
                        profileID: review.profileID,
                        expectedRevision: review.expectedRevision,
                        packageID: normalizedPackageID,
                        version: normalizedVersion
                    ))
                } catch {
                    return LocalPackageImportTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.localPackageImportIsRunning = false
            switch result {
            case .success(let imported):
                self.localPackageStatusMessage = waypointString(
                    imported.reusedExisting ? "mods.local_package_reused" : "mods.local_package_imported",
                    imported.packageID,
                    imported.version
                )
                if imported.cleanupPending {
                    self.localPackageStatusMessage += " " + waypointString("mods.local_package_cleanup_pending")
                }
                self.localPackageErrorMessage = nil
                self.localPackageReview = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let message):
                self.discardLocalPackageReviewToken(reviewID)
                self.localPackageReview = nil
                self.localPackageStatusMessage = waypointString("mods.local_package_import_failed")
                self.localPackageErrorMessage = message
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            }
        }
    }

    func cancelLocalPackageReview(reviewID: String? = nil) {
        guard !localPackageImportIsRunning else { return }
        let currentReview = localPackageReview
        let tokenID = reviewID ?? currentReview?.review.reviewID
        if let tokenID { discardLocalPackageReviewToken(tokenID) }
        guard currentReview?.review.reviewID == tokenID else { return }
        localPackageReview = nil
        localPackageErrorMessage = nil
        localPackageStatusMessage = waypointString("mods.local_package_review_cancelled")
    }

    private func discardLocalPackageReviewToken(_ reviewID: String) {
        guard let bridge else { return }
        Task.detached(priority: .utility) {
            try? bridge.cancelLocalPackageReview(reviewID: reviewID)
        }
    }

    func setProfileModEnabled(_ mod: ProfileModSummary, enabled: Bool) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .setEnabled(profileID: profileID, packageID: mod.packageID, enabled: enabled, revision: revision),
            success: waypointString(enabled ? "mods.mod_enabled" : "mods.mod_disabled", mod.packageID)
        )
    }

    func setProfileModPin(_ mod: ProfileModSummary, version: String?) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .setPin(profileID: profileID, packageID: mod.packageID, version: version, revision: revision),
            success: waypointString(
                version == nil ? "mods.mod_pin_cleared" : "mods.mod_pinned",
                mod.packageID,
                version ?? ""
            )
        )
    }

    func setProfileModIgnore(_ mod: ProfileModSummary, version: String?) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .setIgnore(profileID: profileID, packageID: mod.packageID, version: version, revision: revision),
            success: waypointString(
                version == nil ? "mods.mod_ignore_cleared" : "mods.mod_ignored",
                mod.packageID,
                version ?? ""
            )
        )
    }

    func setProfileModConfiguration(
        profileID: String,
        expectedRevision: UInt64,
        _ mod: ProfileModSummary,
        configurationJSON: String?,
        completion: @escaping @MainActor (Bool) -> Void
    ) {
        guard !profileModMutationIsRunning,
              !profileModsIsLoading,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              let bridge,
              profileModsProfileID == profileID,
              profileModsRevision == expectedRevision else {
            completion(false)
            return
        }
        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("configuration.saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    try bridge.setProfileModConfiguration(
                        profileID: profileID,
                        packageID: mod.packageID,
                        configurationJSON: configurationJSON,
                        expectedRevision: expectedRevision
                    )
                    return ProfileConfigSaveTaskResult.saved
                } catch {
                    return ProfileConfigSaveTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileModMutationIsRunning = false
            switch result {
            case .saved:
                self.profileModsStatusMessage = waypointString(
                    configurationJSON == nil ? "configuration.override_cleared" : "configuration.saved"
                )
                self.profileModsErrorMessage = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                completion(true)
            case .failure(let message):
                self.profileModsOperationErrorMessage = message
                self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                completion(false)
            }
            self.refreshActivity()
        }
    }

    func removeProfileMod(_ mod: ProfileModSummary) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .remove(profileID: profileID, packageID: mod.packageID, revision: revision),
            success: waypointString("mods.mod_removed", mod.packageID)
        )
    }

    private func performProfileModMutation(_ command: ProfileModMutationCommand, success: String) {
        guard !profileModMutationIsRunning, !profileModsIsLoading,
              !profileUpdatePreviewIsRunning, !profileUpdateIsRunning,
              let bridge else { return }
        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let removal = try bridge.mutateProfileMod(command)
                    if let removal { return ProfileModMutationTaskResult.removed(removal) }
                    return .updated
                } catch {
                    return ProfileModMutationTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileModMutationIsRunning = false
            switch result {
            case .updated:
                self.profileModsStatusMessage = success
                self.profileModsErrorMessage = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .removed(let removal):
                let cleanupMessage: String
                switch removal.cleanupStatus {
                case "retained-profile-history":
                    cleanupMessage = waypointString("mods.cleanup_retained_profile_history")
                case "not-local":
                    cleanupMessage = waypointString("mods.cleanup_not_local")
                default:
                    cleanupMessage = waypointString("mods.cleanup_unknown")
                }
                self.profileModsStatusMessage = waypointString(
                    "mods.mod_removed_with_cleanup_status",
                    removal.packageID,
                    cleanupMessage
                )
                self.profileModsErrorMessage = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let message):
                self.profileModsOperationErrorMessage = message
                self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            }
            self.refreshActivity()
        }
    }

    struct Download: Identifiable {
        let id: UInt64
        let manager: Bool
        let completed: Int64
        let total: Int64
        let cancelling: Bool
    }

    var downloads: [Download] = []

    func refreshDownloads(cancel id: UInt64? = nil) {
        guard let bridge else { return }
        do {
            var command: [String: Any] = ["type": "list-downloads"]
            if let id { command = ["type": "cancel-download", "id": id] }
            guard let result = try bridge.request(command) as? [String: Any],
                  let rows = result["downloads"] as? [[String: Any]] else { return }
            downloads = rows.compactMap { row in
                guard let id = row["id"] as? UInt64,
                      let completed = row["completed_bytes"] as? Int64,
                      let total = row["total_bytes"] as? Int64,
                      let cancelling = row["cancel_requested"] as? Bool else { return nil }
                return Download(id: id, manager: row["kind"] as? String == "manager",
                                completed: completed, total: total, cancelling: cancelling)
            }
        } catch { statusMessage = error.localizedDescription }
    }

    func clearRecentActivity() {
        do {
            _ = try bridge?.request(["type": "clear-recent-activity"])
            recentActivity.removeAll()
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func refreshActivity() {
        do {
            guard let rows = try bridge?.request([
                "type": "list-recent-activity",
                "limit": 100,
            ]) as? [[String: Any]] else {
                throw CoreBridgeError.invalidResponse
            }
            recentActivity = rows.enumerated().compactMap { index, row in
                guard let timestamp = (row["timestamp_unix_millis"] as? NSNumber)?.uint64Value,
                      let code = row["code"] as? String,
                      let component = row["component"] as? String,
                      let level = row["level"] as? String else { return nil }
                return ActivityEntry(
                    id: "\(timestamp)-\(index)",
                    timestampUnixMillis: timestamp,
                    code: code,
                    component: component,
                    level: level
                )
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func refreshPackageRecovery() {
        guard let bridge else {
            packageRecoveryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        guard !packageRecoveryIsLoading, !packageRecoveryIsRunning else { return }
        packageRecoveryIsLoading = true
        packageRecoveryErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    guard let rows = try bridge.request(["type": "list-package-recovery"]) as? [[String: Any]] else {
                        throw CoreBridgeError.invalidResponse
                    }
                    let operations = rows.compactMap(PackageRecoveryOperation.parse)
                    guard operations.count == rows.count else {
                        throw CoreBridgeError.invalidResponse
                    }
                    return PackageRecoveryTaskResult.listed(operations)
                } catch {
                    return PackageRecoveryTaskResult.failed(error.localizedDescription)
                }
            }.value
            self.packageRecoveryIsLoading = false
            switch result {
            case .listed(let operations):
                self.packageRecoveryOperations = operations
                self.packageRecoveryStatusMessage = operations.isEmpty
                    ? waypointString("recovery.empty")
                    : waypointString("recovery.pending_count", String(operations.count))
                self.packageRecoveryErrorMessage = nil
            case .failed(let message):
                self.packageRecoveryErrorMessage = message
            case .completed:
                break
            }
        }
    }

    func reviewPackageRecovery(
        _ operation: PackageRecoveryOperation,
        completion: @escaping (PackageRecoveryOperation?) -> Void
    ) {
        guard let bridge else {
            packageRecoveryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        guard !packageRecoveryIsLoading, !packageRecoveryIsRunning else { return }
        packageRecoveryIsRunning = true
        packageRecoveryErrorMessage = nil
        packageRecoveryStatusMessage = waypointString("recovery.reviewing")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    guard let row = try bridge.request([
                        "type": "preview-package-recovery",
                        "operation_id": operation.id,
                    ]) as? [String: Any],
                    let preview = PackageRecoveryOperation.parse(row) else {
                        throw CoreBridgeError.invalidResponse
                    }
                    return PackageRecoveryPreviewResult.previewed(preview)
                } catch {
                    return PackageRecoveryPreviewResult.failed(error.localizedDescription)
                }
            }.value
            self.packageRecoveryIsRunning = false
            switch result {
            case .previewed(let preview):
                guard preview.kind == operation.kind,
                      preview.kind == "incomplete-staging"
                        || (preview.kind == "interrupted-uninstall" && preview.canRestore) else {
                    self.packageRecoveryErrorMessage = preview.reasonDescription
                        ?? waypointString("recovery.no_longer_available")
                    completion(nil)
                    self.refreshPackageRecovery()
                    return
                }
                completion(preview)
            case .failed(let message):
                self.packageRecoveryErrorMessage = message
                completion(nil)
                self.refreshPackageRecovery()
            }
        }
    }

    func resolvePackageRecovery(_ operation: PackageRecoveryOperation, restore: Bool) {
        guard let bridge else {
            packageRecoveryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        guard !packageRecoveryIsRunning else { return }
        packageRecoveryIsRunning = true
        packageRecoveryErrorMessage = nil
        Task {
            let operationID = operation.id
            let result = await Task.detached(priority: .utility) {
                do {
                    _ = try bridge.request([
                        "type": restore ? "restore-package-recovery" : "discard-package-recovery",
                        "operation_id": operationID,
                        "confirmed": true,
                    ])
                    return PackageRecoveryTaskResult.completed
                } catch {
                    return PackageRecoveryTaskResult.failed(error.localizedDescription)
                }
            }.value
            self.packageRecoveryIsRunning = false
            switch result {
            case .completed:
                self.packageRecoveryStatusMessage = waypointString(
                    restore ? "recovery.restore_complete" : "recovery.discard_complete"
                )
                self.refreshPackageRecovery()
                self.refreshActivity()
            case .failed(let message):
                self.packageRecoveryErrorMessage = message
                self.refreshPackageRecovery()
            case .listed:
                break
            }
        }
    }

    func createProfile(name: String) {
        perform(["type": "create-profile", "name": name], success: waypointString("status.profile_created"))
    }

    func setProfileTarget(_ profile: ProfileSummary, target: ProfileTarget) {
        perform([
            "type": "set-profile-target",
            "profile_id": profile.id,
            "target": target.requestValue,
            "expected_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("profile.scope_changed", profileScopeLabel(target)))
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

    var archiveBusy = false

    private func archiveRequest(_ command: [String: Any], url: URL) async throws -> [String: Any] {
        guard let bridge, !archiveBusy else { throw CoreBridgeError.unavailable }
        archiveBusy = true
        defer { archiveBusy = false }
        let input = try JSONSerialization.data(withJSONObject: command)
        let output = try await Task.detached(priority: .userInitiated) {
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let request = try JSONSerialization.jsonObject(with: input) as? [String: Any] else {
                throw CoreBridgeError.invalidResponse
            }
            return try JSONSerialization.data(withJSONObject: bridge.request(request))
        }.value
        guard let result = try JSONSerialization.jsonObject(with: output) as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        return result
    }

    func exportBundle(_ profile: ProfileSummary, selected: [String], to url: URL) async throws {
        _ = try await archiveRequest([
            "type": "export-profile-bundle", "profile_id": profile.id,
            "archive_path": url.path, "expected_revision": profile.revision, "selected": selected
        ], url: url)
        statusMessage = waypointString("status.profile_exported", url.lastPathComponent)
    }

    func previewBundle(_ url: URL) async {
        importReview = nil
        do {
            let result = try await archiveRequest([
                "type": "preview-profile-bundle", "archive_path": url.path
            ], url: url)
            guard let hash = result["sha256"] as? String,
                  let json = result["archive_json"] as? String,
                  let packages = result["packages"] as? [[String: Any]],
                  let bytes = result["total_bytes"] as? Int64,
                  let id = result["profile_id"] as? String,
                  let name = result["name"] as? String,
                  let source = ProfileTarget(jsonValue: result["source_target"]),
                  let target = ProfileTarget(jsonValue: result["target"]) else {
                throw CoreBridgeError.invalidResponse
            }
            let rows = try packages.map { package in
                guard let id = package["package_id"] as? String,
                      let version = package["version"] as? String else { throw CoreBridgeError.invalidResponse }
                return id + " · " + version
            }
            importReview = ProfileImportReview(
                id: id, name: name, existingRevision: result["existing_revision"] as? UInt64,
                sourceTarget: source, sourceTargetDisplayName: result["source_target_display_name"] as? String,
                target: target, targetDisplayName: result["target_display_name"] as? String,
                scopeChanged: source != target, archiveJSON: json, bundleURL: url, bundleHash: hash,
                bundleContents: ([ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)] + rows).joined(separator: "\n")
            )
        } catch { statusMessage = error.localizedDescription }
    }

    func previewImport(_ url: URL) {
        importReview = nil
        let hasAccess = url.startAccessingSecurityScopedResource()
        defer { if hasAccess { url.stopAccessingSecurityScopedResource() } }
        do {
            let values = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
            guard values.isRegularFile == true,
                  let fileSize = values.fileSize,
                  fileSize <= maximumProfileArchiveBytes else {
                throw CoreBridgeError.requestFailed(waypointString("error.profile_archive_size"))
            }
            let file = try FileHandle(forReadingFrom: url)
            var archiveData = Data()
            while archiveData.count <= maximumProfileArchiveBytes {
                let remaining = maximumProfileArchiveBytes + 1 - archiveData.count
                guard let chunk = try file.read(upToCount: remaining), !chunk.isEmpty else { break }
                archiveData.append(chunk)
            }
            try file.close()
            guard archiveData.count <= maximumProfileArchiveBytes else {
                throw CoreBridgeError.requestFailed(waypointString("error.profile_archive_size"))
            }
            guard let archiveJSON = String(data: archiveData, encoding: .utf8) else {
                throw CoreBridgeError.requestFailed(waypointString("error.invalid_profile_archive"))
            }
            guard let result = try bridge?.request([
                "type": "preview-profile-import",
                "archive_json": archiveJSON,
            ]) as? [String: Any],
            let id = result["profile_id"] as? String,
            let name = result["name"] as? String,
            let sourceTarget = ProfileTarget(jsonValue: result["source_target"]),
            let target = ProfileTarget(jsonValue: result["target"]) else {
                throw CoreBridgeError.invalidResponse
            }
            importReview = ProfileImportReview(
                id: id,
                name: name,
                existingRevision: result["existing_revision"] as? UInt64,
                sourceTarget: sourceTarget,
                sourceTargetDisplayName: result["source_target_display_name"] as? String,
                target: target,
                targetDisplayName: result["target_display_name"] as? String,
                scopeChanged: result["scope_changed"] as? Bool ?? false,
                archiveJSON: archiveJSON
            )
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    func commitImport(_ review: ProfileImportReview, resolution: [String: Any]) async -> Bool {
        var command = resolution
        if let url = review.bundleURL, let hash = review.bundleHash {
            command["type"] = "import-profile-bundle"
            command["expected_sha256"] = hash
            command["archive_path"] = url.path
            command["target"] = review.target.requestValue
            command["confirmed"] = true
            do {
                _ = try await archiveRequest(command, url: url)
                importReview = nil
                refresh()
                statusMessage = waypointString("status.profile_import_completed")
                return true
            } catch {
                statusMessage = error.localizedDescription
                return false
            }
        }
        command["archive_json"] = review.archiveJSON
        command["target"] = review.target.requestValue
        command["type"] = "commit-profile-import"
        let committed = perform(command, success: waypointString("status.profile_import_completed"))
        if committed {
            importReview = nil
        }
        return committed
    }

    func refreshImportReview(_ review: ProfileImportReview) -> ProfileImportReview? {
        guard review.bundleURL == nil else { return nil }
        do {
            guard let result = try bridge?.request([
                "type": "preview-profile-import",
                "archive_json": review.archiveJSON,
            ]) as? [String: Any],
            let id = result["profile_id"] as? String,
            let name = result["name"] as? String,
            let sourceTarget = ProfileTarget(jsonValue: result["source_target"]),
            let target = ProfileTarget(jsonValue: result["target"]) else {
                throw CoreBridgeError.invalidResponse
            }
            let refreshed = ProfileImportReview(
                id: id,
                name: name,
                existingRevision: result["existing_revision"] as? UInt64,
                sourceTarget: sourceTarget,
                sourceTargetDisplayName: result["source_target_display_name"] as? String,
                target: target,
                targetDisplayName: result["target_display_name"] as? String,
                scopeChanged: result["scope_changed"] as? Bool ?? false,
                archiveJSON: review.archiveJSON
            )
            importReview = refreshed
            statusMessage = waypointString("status.profile_import_review_updated")
            return refreshed
        } catch {
            statusMessage = error.localizedDescription
            return nil
        }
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
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    func restoreProfile(_ profile: ProfileSummary, revision: UInt64) -> Bool {
        perform([
            "type": "restore-profile",
            "profile_id": profile.id,
            "source_revision": revision,
            "expected_current_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("status.profile_restored", String(revision)))
    }

    func syncProfileFolder(_ profile: ProfileSummary, folderURL: URL) {
        guard !profileFolderSyncIsRunning else { return }
        guard let bridge else {
            profileFolderSyncStatus = waypointString("error.manager_unavailable")
            return
        }
        let folderAccess = ProfileSyncFolderAccess(url: folderURL)
        profileFolderSyncIsRunning = true
        profileFolderSyncStatus = waypointString("profile.sync_running", profile.name)
        let profileID = profile.id
        let profileName = profile.name
        let folderPath = folderURL.path
        profileFolderSyncFolderPath = folderPath

        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let outcome = try bridge.syncProfileFolder(profileID: profileID, folderPath: folderPath)
                    return ProfileFolderSyncTaskResult.success(outcome, folderAccess)
                } catch {
                    return ProfileFolderSyncTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileFolderSyncIsRunning = false
            switch result {
            case .failure(let message):
                self.profileFolderSyncStatus = message
                self.refreshActivity()
            case .success(let outcome, let folderAccess):
                self.applyProfileFolderSyncOutcome(
                    outcome,
                    profileID: profileID,
                    profileName: profileName,
                    folderPath: folderPath,
                    folderAccess: folderAccess,
                    resolution: nil
                )
            }
        }
    }

    func resolveProfileFolderSync(_ review: ProfileFolderSyncReview, using resolution: ProfileFolderSyncResolution) {
        guard !profileFolderSyncIsRunning else { return }
        guard let bridge else {
            profileFolderSyncStatus = waypointString("error.manager_unavailable")
            return
        }
        profileFolderSyncIsRunning = true
        profileFolderSyncStatus = waypointString("profile.sync_resolving", review.profileName)
        let profileID = review.profileID
        let profileName = review.profileName
        let folderPath = review.folderPath
        let folderAccess = review.folderAccess

        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let outcome = try bridge.resolveProfileFolderSync(
                        profileID: profileID,
                        folderPath: folderPath,
                        resolution: resolution
                    )
                    return ProfileFolderSyncTaskResult.success(outcome, folderAccess)
                } catch {
                    return ProfileFolderSyncTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileFolderSyncIsRunning = false
            switch result {
            case .failure(let message):
                self.profileFolderSyncStatus = message
                self.refreshActivity()
            case .success(let outcome, let folderAccess):
                self.applyProfileFolderSyncOutcome(
                    outcome,
                    profileID: profileID,
                    profileName: profileName,
                    folderPath: folderPath,
                    folderAccess: folderAccess,
                    resolution: resolution
                )
            }
        }
    }

    func dismissProfileFolderSyncReview(_ review: ProfileFolderSyncReview) {
        guard !profileFolderSyncIsRunning, profileFolderSyncReview?.id == review.id else { return }
        profileFolderSyncReview = nil
        profileFolderSyncStatus = waypointString("profile.sync_conflict_kept")
    }

    private func applyProfileFolderSyncOutcome(
        _ outcome: ProfileFolderSyncOutcome,
        profileID: String,
        profileName: String,
        folderPath: String,
        folderAccess: ProfileSyncFolderAccess?,
        resolution: ProfileFolderSyncResolution?
    ) {
        switch outcome {
        case .published(let sharedRevision):
            profileFolderSyncReview = nil
            if resolution == .useShared {
                profileFolderSyncStatus = waypointString("profile.sync_used_shared", profileName, String(sharedRevision))
            } else {
                profileFolderSyncStatus = waypointString("profile.sync_published", profileName, String(sharedRevision))
            }
            refresh()
        case .pulled(let sharedRevision, let localRevision):
            profileFolderSyncReview = nil
            profileFolderSyncStatus = waypointString("profile.sync_pulled", profileName, String(sharedRevision), String(localRevision))
            refresh()
        case .unchanged(let sharedRevision):
            profileFolderSyncReview = nil
            profileFolderSyncStatus = waypointString("profile.sync_unchanged", profileName, String(sharedRevision))
            refreshActivity()
        case .conflict(let sharedRevision, let localCopy, let sharedCopy):
            guard let folderAccess else {
                profileFolderSyncStatus = waypointString("error.profile_sync_folder_access")
                profileFolderSyncReview = nil
                return
            }
            profileFolderSyncStatus = waypointString("profile.sync_conflict", profileName)
            refreshActivity()
            profileFolderSyncReview = ProfileFolderSyncReview(
                profileID: profileID,
                profileName: profileName,
                folderPath: folderPath,
                sharedRevision: sharedRevision,
                localCopyPath: localCopy,
                sharedCopyPath: sharedCopy,
                folderAccess: folderAccess
            )
        }
    }

    @discardableResult
    func saveSettings() -> Bool {
        if let conflict = shortcutConflict {
            statusMessage = waypointString(
                "settings.shortcut_conflict",
                navigationShortcutTitle(conflict.first),
                navigationShortcutTitle(conflict.second)
            )
            return false
        }
        let settings: [String: Any] = [
            "schema_version": 2,
            "appearance": appearance.rawValue,
            "locale": locale,
            "update_channel": updateChannel,
            "check_for_updates_on_start": checkForUpdates,
            "download_updates_automatically": downloadUpdates,
            "shortcuts": shortcuts.mapValues { ["key": $0.key, "modifiers": $0.modifiers] },
        ]
        let saved = perform(["type": "save-settings", "settings": settings], success: waypointString("status.settings_saved"))
        if saved {
            savedDownloadUpdates = downloadUpdates
        }
        return saved
    }

    var shortcutConflict: (first: String, second: String)? {
        var assigned: [String: String] = [:]
        for (action, shortcut) in shortcuts.sorted(by: { $0.key < $1.key }) {
            let signature = "\(shortcut.modifiers.sorted().joined(separator: "+")):\(shortcut.key.lowercased())"
            if let previous = assigned[signature] {
                return (previous, action)
            }
            assigned[signature] = action
        }
        return nil
    }

    func setNavigationShortcut(_ action: String, key: String) {
        if key.isEmpty {
            shortcuts.removeValue(forKey: action)
        } else {
            let modifiers = shortcuts[action]?.modifiers ?? Self.defaultShortcutModifiers
            shortcuts[action] = ShortcutPreference(key: key, modifiers: modifiers)
        }
    }

    private static var defaultShortcutModifiers: [String] {
        ["super"]
    }

    private static func shortcutPreferences(from value: Any?) -> [String: ShortcutPreference] {
        guard let raw = value as? [String: [String: Any]] else { return [:] }
        return raw.compactMapValues { item in
            guard let key = item["key"] as? String,
                  let modifiers = item["modifiers"] as? [String] else {
                return nil
            }
            return ShortcutPreference(key: key, modifiers: modifiers)
        }
    }

    func checkAppUpdateManually() {
        checkAppUpdate(saveCurrentSettings: true, allowAutomaticStaging: false)
    }

    func stageAppUpdate(_ update: AvailableAppUpdate) {
        stageAppUpdate(update, automatically: false)
    }

    func retryAutomaticAppUpdateStage(_ update: AvailableAppUpdate) {
        guard savedDownloadUpdates else { return }
        stageAppUpdate(update, automatically: true)
    }

    private func stageAppUpdate(_ update: AvailableAppUpdate, automatically: Bool) {
        guard !appUpdateCheckInProgress, !appUpdateStageInProgress else { return }
        guard !automatically || savedDownloadUpdates else { return }
        guard update.channel == updateChannel else {
            appUpdateStatusMessage = waypointString("settings.update_channel_changed")
            return
        }
        guard let bridge else {
            appUpdateErrorMessage = waypointString("error.manager_unavailable")
            appUpdateStatusMessage = waypointString("settings.update_stage_failed")
            return
        }
        appUpdateStageInProgress = true
        appUpdateErrorMessage = nil
        appUpdateStatusMessage = waypointString(
            automatically ? "settings.update_auto_staging" : "settings.update_staging",
            update.tag
        )
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return AppUpdateTaskResult.staged(try bridge.stageAppUpdate(for: update))
                } catch {
                    return AppUpdateTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.appUpdateStageInProgress = false
            switch result {
            case .staged(let staged):
                self.stagedAppUpdate = staged
                self.appUpdateStatusMessage = waypointString("settings.update_staged", staged.tag)
                self.appUpdateErrorMessage = nil
            case .failure(let message):
                self.appUpdateStatusMessage = waypointString("settings.update_stage_failed")
                self.appUpdateErrorMessage = message
            case .checked(_):
                self.appUpdateStatusMessage = waypointString("error.invalid_response")
                self.appUpdateErrorMessage = waypointString("error.invalid_response")
            }
            self.refreshActivity()
        }
    }

    private func checkAppUpdate(saveCurrentSettings: Bool, allowAutomaticStaging: Bool) {
        guard !appUpdateCheckInProgress, !appUpdateStageInProgress else { return }
        if saveCurrentSettings && !saveSettings() {
            appUpdateStatusMessage = waypointString("settings.update_settings_save_failed")
            appUpdateErrorMessage = statusMessage
            return
        }
        guard let bridge else {
            appUpdateStatusMessage = waypointString("settings.update_check_failed")
            appUpdateErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        appUpdateCheckInProgress = true
        appUpdateErrorMessage = nil
        availableAppUpdate = nil
        appUpdateFoundByManualCheck = false
        appUpdateStatusMessage = waypointString("settings.update_checking")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return AppUpdateTaskResult.checked(try bridge.checkAppUpdate())
                } catch {
                    return AppUpdateTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.appUpdateCheckInProgress = false
            switch result {
            case .checked(.upToDate(let channel)):
                guard channel == self.updateChannel else {
                    self.appUpdateStatusMessage = waypointString("settings.update_channel_changed")
                    self.appUpdateErrorMessage = nil
                    self.refreshActivity()
                    return
                }
                let channelKey = channel == "nightly"
                    ? "settings.update_channel_nightly"
                    : "settings.update_channel_stable"
                self.appUpdateStatusMessage = waypointString("settings.update_up_to_date", waypointString(channelKey))
            case .checked(.available(let update)):
                guard update.channel == self.updateChannel else {
                    self.appUpdateStatusMessage = waypointString("settings.update_channel_changed")
                    self.appUpdateErrorMessage = nil
                    self.refreshActivity()
                    return
                }
                self.availableAppUpdate = update
                self.appUpdateFoundByManualCheck = !allowAutomaticStaging
                self.appUpdateStatusMessage = waypointString("settings.update_available", update.tag)
                if allowAutomaticStaging && self.savedDownloadUpdates && self.stagedAppUpdate?.tag != update.tag {
                    self.stageAppUpdate(update, automatically: true)
                }
            case .failure(let message):
                self.appUpdateStatusMessage = waypointString("settings.update_check_failed")
                self.appUpdateErrorMessage = message
            case .staged(_):
                self.appUpdateStatusMessage = waypointString("error.invalid_response")
                self.appUpdateErrorMessage = waypointString("error.invalid_response")
            }
            self.refreshActivity()
        }
    }

    func loadCatalogsIfNeeded() {
        guard !didLoadCatalogs else { return }
        refreshCatalogs()
    }

    func refreshCatalogs() {
        guard !catalogListIsLoading else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogListIsLoading = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.loading_sources")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogListResult.success(try bridge.listCatalogs())
                } catch {
                    return CatalogListResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogListIsLoading = false
            switch result {
            case .success(let sources):
                self.catalogs = sources
                self.refreshCatalogFilterOptions()
                self.didLoadCatalogs = true
                self.catalogOperationMessage = waypointString("catalog.sources_loaded", String(sources.count))
                self.searchCatalogPackages()
            case .failure(let message):
                self.catalogErrorMessage = message
                self.catalogOperationMessage = waypointString("catalog.sources_load_failed")
            }
        }
    }

    func addCustomCatalog(id: String, name: String, indexURL: String) {
        guard !catalogMutationIsRunning else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.adding_source", name)
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.source(try bridge.addCustomCatalog(id: id, name: name, indexURL: indexURL))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(result, success: waypointString("catalog.source_added", name))
        }
    }

    func setCatalog(_ catalog: CatalogSummary, enabled: Bool) {
        guard !catalogMutationIsRunning else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString(enabled ? "catalog.enabling_source" : "catalog.disabling_source", catalog.name)
        let catalogID = catalog.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.source(try bridge.setCatalogEnabled(id: catalogID, enabled: enabled))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(
                result,
                success: waypointString(
                    enabled ? "catalog.source_enabled_message" : "catalog.source_disabled_message",
                    catalog.name
                )
            )
        }
    }

    func removeCustomCatalog(_ catalog: CatalogSummary) {
        guard !catalogMutationIsRunning else { return }
        guard catalog.origin == "user-added" else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.removing_source", catalog.name)
        let catalogID = catalog.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.removed(try bridge.removeCustomCatalog(id: catalogID))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(result, success: waypointString("catalog.source_removed", catalog.name))
        }
    }

    func refreshCatalog(_ catalog: CatalogSummary) {
        guard !catalogMutationIsRunning else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.refreshing_source", catalog.name)
        let catalogID = catalog.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.refreshed(try bridge.refreshCatalog(id: catalogID))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(result)
        }
    }

    func searchCatalogPackages() {
        guard !catalogSearchIsLoading, !catalogMutationIsRunning else { return }
        guard catalogSearchQuery.utf8.count <= 256 else {
            catalogSearchResults = []
            catalogResultsTruncated = false
            catalogHasSearched = true
            catalogSearchHasError = true
            catalogErrorMessage = waypointString("catalog.search_query_too_long")
            return
        }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            catalogSearchHasError = true
            return
        }
        let query = catalogSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        let sourceID = catalogSourceFilterID.isEmpty ? nil : catalogSourceFilterID
        let installedFilter = catalogInstalledFilter
        catalogSearchIsLoading = true
        catalogSearchHasError = false
        catalogErrorMessage = nil
        catalogSearchResults = []
        catalogResultsTruncated = false
        catalogOperationMessage = waypointString("catalog.searching")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogSearchResult.success(try bridge.searchCatalogs(
                        query: query,
                        sourceID: sourceID,
                        installedFilter: installedFilter
                    ))
                } catch {
                    return CatalogSearchResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogSearchIsLoading = false
            switch result {
            case .success(let page):
                self.catalogSearchResults = page.results
                self.catalogResultsTruncated = page.truncated
                self.catalogHasSearched = true
                self.catalogSearchHasError = false
                self.catalogOperationMessage = waypointString("catalog.search_results", String(page.results.count))
            case .failure(let message):
                self.catalogSearchResults = []
                self.catalogResultsTruncated = false
                self.catalogHasSearched = true
                self.catalogSearchHasError = true
                self.catalogErrorMessage = message
                self.catalogOperationMessage = waypointString("catalog.search_failed")
            }
        }
    }

    func openCatalogPackage(_ hit: CatalogSearchHit) {
        catalogPackageInstallReview = nil
        let fallback = CatalogPackageDetail(
            catalogID: hit.catalogID,
            catalogName: hit.catalogName,
            origin: hit.origin,
            freshness: hit.freshness,
            package: CatalogPackage(
                packageID: hit.package.packageID,
                name: hit.package.name,
                author: hit.package.author,
                description: hit.package.description,
                readmeURL: nil,
                releases: []
            )
        )
        selectedCatalogPackage = fallback
        catalogPackageIsLoading = true
        catalogPackageDetailsLoaded = false
        catalogPackageErrorMessage = nil
        catalogPackageDownloadStatusMessage = ""
        catalogPackageDownloadErrorMessage = nil
        guard let bridge else {
            catalogPackageIsLoading = false
            catalogPackageErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let selectedID = fallback.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogPackageResult.success(try bridge.getCatalogPackage(
                        catalogID: hit.catalogID,
                        packageID: hit.package.packageID
                    ))
                } catch {
                    return CatalogPackageResult.failure(error.localizedDescription)
                }
            }.value
            guard self.selectedCatalogPackage?.id == selectedID else { return }
            self.catalogPackageIsLoading = false
            switch result {
            case .success(let detail):
                self.selectedCatalogPackage = detail
                self.catalogPackageDetailsLoaded = true
            case .failure(let message): self.catalogPackageErrorMessage = message
            }
        }
    }

    func canDownloadCatalogRelease(_ release: CatalogRelease) -> Bool {
        guard let profile = activeProfile,
              profileModsProfileID == profile.id,
              profileModsRevision == profile.revision,
              !profileModsIsLoading,
              profileModsErrorMessage == nil,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              !catalogPackageDownloadIsRunning,
              catalogPackageInstallReview == nil,
              release.resolutionPreview?.status == "ready",
              release.hasArtifactForCurrentMacBuild else {
            return false
        }
        return true
    }

    func previewCatalogPackageInstall(_ detail: CatalogPackageDetail, release: CatalogRelease) {
        guard canDownloadCatalogRelease(release),
              let profile = activeProfile,
              let expectedRevision = profileModsRevision,
              let bridge else {
            catalogPackageDownloadErrorMessage = waypointString("catalog.download_unavailable")
            return
        }

        catalogPackageDownloadIsRunning = true
        catalogPackageDownloadErrorMessage = nil
        catalogPackageDownloadStatusMessage = waypointString(
            "catalog.resolving_install_plan",
            detail.package.name,
            release.version
        )
        let packageID = detail.package.packageID
        let profileID = profile.id
        let profileName = profile.name
        let catalogID = detail.catalogID
        let version = release.version
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogPackageInstallPreviewResult.success(try bridge.previewCatalogPackageInstall(
                        catalogID: catalogID,
                        packageID: packageID,
                        version: version,
                        profileID: profileID,
                        expectedRevision: expectedRevision
                    ))
                } catch {
                    return CatalogPackageInstallPreviewResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogPackageDownloadIsRunning = false
            switch result {
            case .success(let preview):
                guard self.activeProfile?.id == profileID,
                      self.activeProfile?.revision == expectedRevision,
                      self.profileModsProfileID == profileID,
                      self.profileModsRevision == expectedRevision,
                      self.selectedCatalogPackage?.id == "\(catalogID)/\(packageID)" else {
                    self.catalogPackageInstallReview = nil
                    self.catalogPackageDownloadErrorMessage = waypointString("catalog.review_profile_changed")
                    return
                }
                self.catalogPackageDownloadErrorMessage = nil
                self.catalogPackageDownloadStatusMessage = ""
                self.catalogPackageInstallReview = CatalogPackageInstallReview(
                    id: UUID(),
                    catalogID: preview.catalogID,
                    packageID: preview.packageID,
                    packageName: detail.package.name,
                    version: preview.version,
                    profileID: preview.profileID,
                    profileName: profileName,
                    revision: preview.revision,
                    planSHA256: preview.planSHA256,
                    packages: preview.packages
                )
            case .failure(let message):
                self.catalogPackageDownloadStatusMessage = ""
                self.catalogPackageDownloadErrorMessage = message
            }
        }
    }

    func cancelCatalogPackageInstallReview(id: UUID) {
        guard catalogPackageInstallReview?.id == id else { return }
        catalogPackageInstallReview = nil
    }

    func confirmCatalogPackageInstallReview(id: UUID) {
        guard let review = catalogPackageInstallReview, review.id == id,
              activeProfile?.id == review.profileID,
              activeProfile?.revision == review.revision,
              profileModsProfileID == review.profileID,
              profileModsRevision == review.revision,
              selectedCatalogPackage?.id == "\(review.catalogID)/\(review.packageID)",
              let bridge else {
            catalogPackageInstallReview = nil
            catalogPackageDownloadErrorMessage = waypointString("catalog.review_profile_changed")
            return
        }
        catalogPackageInstallReview = nil
        catalogPackageDownloadIsRunning = true
        catalogPackageDownloadErrorMessage = nil
        catalogPackageDownloadStatusMessage = waypointString(
            "catalog.downloading",
            review.packageName,
            review.version
        )
        let expectedRevision = review.revision
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogPackageDownloadTaskResult.success(try bridge.downloadCatalogPackage(
                        catalogID: review.catalogID,
                        packageID: review.packageID,
                        version: review.version,
                        profileID: review.profileID,
                        expectedRevision: expectedRevision,
                        expectedPlanSHA256: review.planSHA256
                    ))
                } catch {
                    return CatalogPackageDownloadTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogPackageDownloadIsRunning = false
            switch result {
            case .success(let receipt):
                self.catalogPackageDownloadErrorMessage = nil
                self.catalogPackageDownloadStatusMessage = receipt.cleanupPending
                    ? waypointString("catalog.download_completed_recovery", review.profileName)
                    : waypointString("catalog.download_completed", review.profileName)
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                self.searchCatalogPackages()
            case .failure(let message):
                self.catalogPackageDownloadStatusMessage = ""
                self.catalogPackageDownloadErrorMessage = message
            }
        }
    }

    private func finishCatalogMutation(_ result: CatalogMutationResult, success: String? = nil) {
        switch result {
        case .source(let source):
            replaceCatalog(source)
            if !source.enabled && catalogSourceFilterID == source.id {
                catalogSourceFilterID = ""
            }
            catalogOperationMessage = success ?? ""
            catalogErrorMessage = nil
            searchCatalogPackages()
        case .removed(let catalogID):
            catalogs.removeAll { $0.id == catalogID }
            refreshCatalogFilterOptions()
            if catalogSourceFilterID == catalogID { catalogSourceFilterID = "" }
            catalogOperationMessage = success ?? ""
            catalogErrorMessage = nil
            searchCatalogPackages()
        case .refreshed(let refreshed):
            replaceCatalog(refreshed.catalog)
            catalogOperationMessage = waypointString(
                "catalog.source_refreshed_count",
                refreshed.catalog.name,
                String(refreshed.packageCount)
            )
            catalogErrorMessage = nil
            searchCatalogPackages()
        case .failure(let message):
            catalogOperationMessage = waypointString("catalog.operation_failed")
            catalogErrorMessage = message
            if let bridge {
                Task {
                    let sources = await Task.detached(priority: .utility) {
                        try? bridge.listCatalogs()
                    }.value
                    guard let sources else { return }
                    self.catalogs = sources
                    self.refreshCatalogFilterOptions()
                }
            }
        }
    }

    private func replaceCatalog(_ catalog: CatalogSummary) {
        if let index = catalogs.firstIndex(where: { $0.id == catalog.id }) {
            catalogs[index] = catalog
        } else {
            catalogs.append(catalog)
            catalogs.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        }
        refreshCatalogFilterOptions()
    }

    private func refreshCatalogFilterOptions() {
        enabledCatalogOptions = catalogs.compactMap { catalog in
            catalog.enabled ? CatalogFilterOption(id: catalog.id, name: catalog.name) : nil
        }
    }

    func previewDiagnostics() {
        diagnosticPreview = nil
        do {
            guard let bridge else {
                statusMessage = waypointString("error.manager_unavailable")
                return
            }
            let result = try bridge.request(["type": "preview-diagnostics"])
            let data = try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys])
            diagnosticPreview = String(decoding: data, as: UTF8.self)
            statusMessage = waypointString("status.diagnostics_preview_ready")
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    private func perform(_ command: [String: Any], success: String) -> Bool {
        do {
            guard let bridge else {
                statusMessage = waypointString("error.manager_unavailable")
                return false
            }
            _ = try bridge.request(command)
            statusMessage = success
            refresh()
            return true
        } catch {
            statusMessage = error.localizedDescription
            return false
        }
    }
}
