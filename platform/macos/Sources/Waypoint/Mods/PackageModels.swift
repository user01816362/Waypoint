import Foundation

struct LocalPackageArchiveEntry: Identifiable, Equatable, Sendable {
    var id: String { relativePath }
    let relativePath: String
    let uncompressedBytes: UInt64
    let isDirectory: Bool
}

struct LocalPackageArchiveReview: Equatable, Sendable {
    let suggestions: [String: String]
    let reviewID: String
    let fileName: String
    let archiveSHA256: String
    let archiveBytes: UInt64
    let uncompressedBytes: UInt64
    let entries: [LocalPackageArchiveEntry]
}

struct LocalPackageReview: Identifiable, Equatable, Sendable {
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

struct ProfileModSource: Equatable, Sendable {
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

struct ProfileModSummary: Identifiable, Equatable, Sendable {
    var id: String { packageID }
    let packageID: String
    let version: String
    var enabled: Bool
    let source: ProfileModSource
    let dependencies: [String]
    let pinnedVersion: String?
    let ignoredVersion: String?
    let updateCandidate: ProfileModUpdateCandidate?
    var loadOrderIndex: UInt64?
    let hasConfigurationOverride: Bool
    let configurationJSON: String
}

struct ProfileModToggleResult: Equatable, Sendable {
    let revision: UInt64
    let enabled: Bool
    let loadOrder: [String]
}

enum ProfileModToggleTaskResult: Sendable {
    case updated(ProfileModToggleResult)
    case failure(String)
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

enum LocalPackageReviewTaskResult: Sendable {
    case success(LocalPackageArchiveReview)
    case failure(String)
}

enum ProfileModsTaskResult: Sendable {
    case success(ProfileModsSnapshot)
    case failure(String)
}

enum ProfileUpdateStepTaskResult: Sendable {
    case downloaded(CatalogPackageDownloadReceipt)
    case failure(String)
}

enum ProfileModUpdatePreviewTaskResult: Sendable {
    case success(ProfileModUpdateReview)
    case failure(String)
}

enum ProfileModMutationTaskResult: Sendable {
    case updated
    case removed(ProfileModRemovalResult)
    case failure(String)
}

enum ProfileConfigSaveTaskResult: Sendable {
    case saved
    case failure(String)
}

enum LocalPackageImportTaskResult: Sendable {
    case success(LocalPackageImportResult)
    case failure(String)
}
