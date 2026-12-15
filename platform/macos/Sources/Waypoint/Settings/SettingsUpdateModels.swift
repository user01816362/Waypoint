import Foundation

struct AppUpdateAsset: Equatable, Sendable {
    let name: String
    let downloadURL: String
    let sizeBytes: UInt64
    let sha256: String
    let signatureStatus: String
}

struct AvailableAppUpdate: Identifiable, Equatable, Sendable {
    var id: String { tag }
    let tag: String
    let version: String?
    let channel: String
    let releaseNotes: String
    let publishedAt: String?
    let source: String
    let asset: AppUpdateAsset
}

struct StagedAppUpdate: Equatable, Sendable {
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

let maximumUpdateAssetBytes: UInt64 = 2 * 1024 * 1024 * 1024

enum AppUpdateTaskResult: Sendable {
    case checked(AppUpdateCheckResult)
    case staged(StagedAppUpdate)
    case failure(String)
}

struct UnusedPackageSummary: Identifiable, Equatable, Sendable {
    var id: String { "\(packageID)@\(version)" }
    let packageID: String
    let version: String
    let fileCount: Int
    let totalBytes: UInt64
    let retainedForHistory: Bool
}

struct UnusedPackagesSnapshot: Equatable, Sendable {
    let packages: [UnusedPackageSummary]
    let totalReclaimableBytes: UInt64
    let totalStoredBytes: UInt64
    let totalStoredCount: Int
}

struct PruneUnusedPackagesResult: Equatable, Sendable {
    let removedCount: Int
    let skippedReferencedCount: Int
    let skippedModifiedCount: Int
    let pendingRecoveryCount: Int
    let reclaimedBytes: UInt64
}
