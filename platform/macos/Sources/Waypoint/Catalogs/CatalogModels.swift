import Foundation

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
    let sha256: String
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
        artifacts.contains { $0.operatingSystem == "mac-os" && $0.architecture == "aarch64" }
        #elseif arch(x86_64)
        artifacts.contains { $0.operatingSystem == "mac-os" && $0.architecture == "x86-64" }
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
    let releases: [CatalogRelease]
}

struct CatalogSearchPackage: Identifiable, Equatable, Sendable {
    var id: String { packageID }
    let packageID: String
    let name: String
    let author: String
    let description: String
}

struct CatalogSearchHit: Identifiable, Equatable, Sendable {
    var id: String { "\(catalogID)/\(package.packageID)" }
    let catalogID: String
    let catalogName: String
    let origin: String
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
