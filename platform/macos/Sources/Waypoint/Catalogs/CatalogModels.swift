import Foundation

enum CatalogProfileFilter: String, CaseIterable, Identifiable, Sendable {
    case all = "all"
    case activeProfile = "installed"
    case notInActiveProfile = "available"

    var id: String { rawValue }
}

enum CatalogGameScope: String, CaseIterable, Identifiable, Sendable {
    case activeGame
    case allGames

    var id: String { rawValue }
}

enum CatalogFormat: String, CaseIterable, Identifiable, Equatable, Sendable {
    case waypointV1 = "waypoint-v1"
    case thunderstoreV1 = "thunderstore-v1"

    var id: String { rawValue }

    var displayName: String {
        switch self {
        case .waypointV1: waypointString("catalog.format_waypoint")
        case .thunderstoreV1: waypointString("catalog.format_thunderstore")
        }
    }
}

struct CatalogPresetSummary: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let communitySlug: String
    let gameID: String
    let indexURL: String
    let catalogFormat: CatalogFormat
    let alreadyAdded: Bool
}

struct CatalogSummary: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let indexURL: String
    let origin: String
    let format: CatalogFormat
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

struct CatalogDependency: Equatable, Sendable {
    let packageID: String
    let versionRequirement: String
}

struct CatalogTarget: Equatable, Sendable {
    let gameID: String
    let gameBuilds: [String]
    let runtimes: [String]
    let operatingSystem: String
    let architecture: String
}

struct CatalogArtifact: Equatable, Sendable {
    let filename: String
    let downloadURL: String
    let sizeBytes: UInt64
    let sha256: String?
    let checksumStatus: String
    let operatingSystem: String
    let architecture: String
}

struct CatalogRelease: Identifiable, Equatable, Sendable {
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
        artifacts.contains {
            ($0.operatingSystem == "mac-os" || $0.operatingSystem == "any")
                && ($0.architecture == "aarch64" || $0.architecture == "any")
        }
        #elseif arch(x86_64)
        artifacts.contains {
            ($0.operatingSystem == "mac-os" || $0.operatingSystem == "any")
                && ($0.architecture == "x86-64" || $0.architecture == "any")
        }
        #else
        false
        #endif
    }
}

struct CatalogResolutionPreview: Equatable, Sendable {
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

struct CatalogPackage: Identifiable, Equatable, Sendable {
    var id: String { packageID }
    let packageID: String
    let name: String
    let author: String
    let description: String
    let readmeURL: String?
    let categories: [String]
    let isDeprecated: Bool
    let downloads: UInt64?
    let ratingScore: UInt64?
    let iconURL: String?
    let packageURL: String?
    let releases: [CatalogRelease]
}

struct CatalogSearchPackage: Identifiable, Equatable, Sendable {
    var id: String { packageID }
    let packageID: String
    let name: String
    let author: String
    let description: String
    let categories: [String]
    let isDeprecated: Bool
    let downloads: UInt64?
    let ratingScore: UInt64?
    let latestVersion: String?
    let iconURL: String?
    let packageURL: String?
}

struct CatalogSearchHit: Identifiable, Equatable, Sendable {
    var id: String { "\(catalogID)/\(package.packageID)" }
    let catalogID: String
    let catalogName: String
    let origin: String
    let format: CatalogFormat
    let freshness: String
    let package: CatalogSearchPackage
}

struct CatalogSearchPage: Equatable, Sendable {
    let results: [CatalogSearchHit]
    let truncated: Bool
}

struct CatalogPackageDetail: Identifiable, Equatable, Sendable {
    var id: String { "\(catalogID)/\(package.packageID)" }
    let catalogID: String
    let catalogName: String
    let origin: String
    let format: CatalogFormat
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
