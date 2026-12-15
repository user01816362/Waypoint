import Foundation

enum DeploymentPhase: String, Equatable, Sendable {
    case staging
    case backedUp = "backed-up"
    case deploying
    case committed
    case restored
    case rolledBack = "rolled-back"

    var isActive: Bool {
        self != .restored && self != .rolledBack
    }

    var isInterrupted: Bool {
        self == .staging || self == .backedUp || self == .deploying
    }
}

struct DeploymentStatus: Equatable, Sendable {
    let installationID: String
    let hasDeployment: Bool
    let operationID: String?
    let profileID: String?
    let phase: DeploymentPhase?
    let deployedFileCount: Int
    let backupCount: Int
    let gameFilesModified: Bool
    let moddedLaunchAvailable: Bool

    var isInterrupted: Bool {
        phase?.isInterrupted == true
    }

    var isCommitted: Bool {
        hasDeployment && phase == .committed
    }
}

struct DeploymentPreviewFile: Identifiable, Equatable, Sendable {
    var id: String { relativePath }
    let relativePath: String
    let sizeBytes: UInt64
    let sourcePackageID: String
    let isConfigOverride: Bool
    let willBackup: Bool
    let hasConflict: Bool
}

struct DeploymentPreview: Identifiable, Equatable, Sendable {
    let id: UUID
    let profileID: String
    let profileName: String
    let installationID: String
    let installationName: String
    let revision: UInt64
    let currentDeploymentPhase: DeploymentPhase?
    let fileCount: Int
    let totalBytes: UInt64
    let backupCount: Int
    let configOverrideCount: Int
    let conflictCount: Int
    let files: [DeploymentPreviewFile]
    let filesTruncated: Bool
    let moddedLaunchAvailable: Bool

    var willReplaceExisting: Bool {
        currentDeploymentPhase == .committed
    }
}

struct DeploymentCommitResult: Equatable, Sendable {
    let operationID: String
    let profileID: String
    let installationID: String
    let revision: UInt64
    let phase: DeploymentPhase
    let deployedFileCount: Int
    let backupCount: Int
    let createdDirectoryCount: Int
    let configOverrideCount: Int
    let gameFilesModified: Bool
    let moddedLaunchAvailable: Bool
}

struct DeploymentVerificationResult: Equatable, Sendable {
    let installationID: String
    let hasDeployment: Bool
    let operationID: String?
    let phase: DeploymentPhase?
    let intact: Bool
    let missingFiles: [String]
    let modifiedFiles: [String]
    let missingBackups: [String]
}

struct DeploymentRestoreResult: Equatable, Sendable {
    let installationID: String
    let operationID: String
    let recovered: Bool
    let removedFiles: [String]
    let restoredBackups: [String]
    let preservedModifiedFiles: [String]
    let removedDirectories: Int
    let gameFilesModified: Bool
    let moddedLaunchAvailable: Bool
}
