import Foundation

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

final class ProfileSyncFolderAccess: @unchecked Sendable {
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
    let folderAccess: ProfileSyncFolderAccess
}

enum ProfileFolderSyncTaskResult: Sendable {
    case success(ProfileFolderSyncOutcome, ProfileSyncFolderAccess?)
    case failure(String)
}
