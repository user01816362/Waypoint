import Foundation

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
