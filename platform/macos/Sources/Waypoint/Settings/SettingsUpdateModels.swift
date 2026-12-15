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
