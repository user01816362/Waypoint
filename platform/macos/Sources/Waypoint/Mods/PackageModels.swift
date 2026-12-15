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
    let sha256: String?
    let checksumStatus: String

    var displayIntegrity: String {
        if let sha256, !sha256.isEmpty {
            return sha256
        }
        return waypointString("catalog.checksum_verified_on_download")
    }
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

struct ProfileFileConflict: Identifiable, Equatable, Sendable {
    var id: String { relativePath }
    let relativePath: String
    let packages: [String]
    let winningPackageID: String
    let identicalContent: Bool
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
    let conflictCount: Int
    let conflictingPackages: [String]
}

struct ProfileModToggleResult: Equatable, Sendable {
    let revision: UInt64
    let enabled: Bool
    let affectedPackages: [String]
    let loadOrder: [String]
}

struct ModTogglePreview: Identifiable, Equatable, Sendable {
    var id: String { "\(profileID):\(packageID):\(targetEnabled)" }
    let profileID: String
    let revision: UInt64
    let packageID: String
    let targetEnabled: Bool
    let alreadyInState: Bool
    let dependenciesToEnable: [String]
    let missingDependencies: [String]
    let dependantsToDisable: [String]

    var requiresCascadeConfirmation: Bool {
        !dependenciesToEnable.isEmpty || !dependantsToDisable.isEmpty || !missingDependencies.isEmpty
    }
}

struct SetAllModsEnabledResult: Equatable, Sendable {
    let revision: UInt64
    let enabled: Bool
    let changedPackages: [String]
    let skippedMissingDependencies: [String: [String]]
    let loadOrder: [String]
}

enum BulkModAction: String, Equatable, Sendable {
    case enable
    case disable
    case remove
}

struct BulkProfileModsResult: Equatable, Sendable {
    let revision: UInt64
    let action: BulkModAction
    let changedPackages: [String]
    let affectedDependencies: [String]
    let skipped: [String: String]
    let loadOrder: [String]
}

struct ReorderModResult: Equatable, Sendable {
    let revision: UInt64
    let packageID: String
    let loadOrder: [String]
}

enum ProfileHealthStatus: String, Equatable, Sendable {
    case healthy
    case warning
    case error
}

struct ProfileHealthIssue: Identifiable, Equatable, Sendable {
    let id: String
    let severity: String
    let code: String
    let packageID: String?
    let relatedPackages: [String]
    let detail: String
    let fixableAction: String?
}

struct ProfileHealthReport: Equatable, Sendable {
    let profileID: String
    let revision: UInt64
    let status: ProfileHealthStatus
    let errorCount: Int
    let warningCount: Int
    let fileConflictCount: Int
    let missingDependencyCount: Int
    let disabledDependencyCount: Int
    let updateAvailableCount: Int
    let issues: [ProfileHealthIssue]
}

enum ProfileConfigValueKind: String, Equatable, Sendable {
    case boolean
    case integer
    case float
    case enumValue = "enum"
    case string
}

struct ProfileConfigFileEntry: Identifiable, Equatable, Sendable {
    var id: String { compositeKey }
    let section: String
    let key: String
    var value: String
    let defaultValue: String?
    let description: String
    let valueKind: ProfileConfigValueKind
    let acceptableValues: [String]
    let minValue: Double?
    let maxValue: Double?

    var compositeKey: String {
        section.isEmpty ? key : "\(section)::\(key)"
    }
}

enum ProfileConfigSource: String, Equatable, Sendable {
    case package
    case installation
}

struct ProfileConfigFolder: Identifiable, Equatable, Sendable {
    var id: String { relativePath }
    let relativePath: String
    let path: String
    let exists: Bool
}

struct OpenConfigFolderResult: Equatable, Sendable {
    let installationID: String
    let path: String
    let relativePath: String
    let exists: Bool
}

struct ProfileConfigFile: Identifiable, Equatable, Sendable {
    var id: String { relativePath }
    let relativePath: String
    let format: String
    let rawText: String
    let hasOverride: Bool
    let configSource: ProfileConfigSource
    let syncedWithInstallation: Bool?
    let entries: [ProfileConfigFileEntry]
}

struct ProfileConfigFilesSnapshot: Equatable, Sendable {
    let profileID: String
    let revision: UInt64
    let packageID: String
    let configFolders: [ProfileConfigFolder]
    let files: [ProfileConfigFile]
}

struct ProfileConfigFileSaveResult: Equatable, Sendable {
    let profileID: String
    let revision: UInt64
    let packageID: String
    let syncedToInstallation: Bool
    let file: ProfileConfigFile
}

enum ProfileModToggleTaskResult: Sendable {
    case updated(ProfileModToggleResult)
    case failure(String)
}

struct ProfileModsSnapshot: Sendable {
    let profileID: String
    let revision: UInt64
    let loadOrder: [String]
    let fileConflicts: [ProfileFileConflict]
    let mods: [ProfileModSummary]
}

struct ProfileModRemovalResult: Sendable {
    let packageID: String
    let revision: UInt64
    let cleanupStatus: String
}

enum ProfileModMutationCommand: Sendable {
    case setEnabled(profileID: String, packageID: String, enabled: Bool, revision: UInt64)
    case setPin(profileID: String, packageID: String, version: String?, revision: UInt64)
    case setIgnore(profileID: String, packageID: String, version: String?, revision: UInt64)
    case remove(profileID: String, packageID: String, revision: UInt64)

    var profileID: String {
        switch self {
        case .setEnabled(let profileID, _, _, _),
             .setPin(let profileID, _, _, _),
             .setIgnore(let profileID, _, _, _),
             .remove(let profileID, _, _):
            return profileID
        }
    }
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
