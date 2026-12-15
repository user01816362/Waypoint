import Foundation

struct ProfileImportReview: Identifiable, Equatable, Sendable {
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

struct ProfileCodePreview: Identifiable, Equatable, Sendable {
    var id: String { profileID }
    let code: String
    let profileID: String
    let name: String
    let modCount: Int
    let enabledCount: Int
    let existingRevision: UInt64?
    let collision: Bool
    let sourceTarget: ProfileTarget
    let sourceTargetDisplayName: String?
    let target: ProfileTarget
    let targetDisplayName: String?
    let scopeChanged: Bool
}

struct ProfileCodeCommitResult: Equatable, Sendable {
    let profileID: String
    let revision: UInt64
    let name: String
    let target: ProfileTarget
}

enum ProfileImportResolution: Equatable, Sendable {
    case useArchiveID
    case keepBoth(newID: String)
    case replaceExisting(expectedRevision: UInt64)

    var requestValue: [String: Any] {
        switch self {
        case .useArchiveID:
            return ["type": "use-archive-id"]
        case .keepBoth(let newID):
            return ["type": "keep-both", "new_id": newID]
        case .replaceExisting(let expectedRevision):
            return ["type": "replace-existing", "expected_revision": expectedRevision]
        }
    }
}

struct ProfileHistoryRecord: Identifiable, Equatable, Sendable {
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

struct ProfileFolderSyncReview: Identifiable, Equatable, Sendable {
    let id = UUID()
    let profileID: String
    let profileName: String
    let folderPath: String
    let sharedRevision: UInt64?
    let localCopyPath: String
    let sharedCopyPath: String?
    let folderAccess: ProfileSyncFolderAccess

    static func == (lhs: ProfileFolderSyncReview, rhs: ProfileFolderSyncReview) -> Bool {
        lhs.id == rhs.id
            && lhs.profileID == rhs.profileID
            && lhs.profileName == rhs.profileName
            && lhs.folderPath == rhs.folderPath
            && lhs.sharedRevision == rhs.sharedRevision
            && lhs.localCopyPath == rhs.localCopyPath
            && lhs.sharedCopyPath == rhs.sharedCopyPath
            && lhs.folderAccess === rhs.folderAccess
    }
}

enum ProfileFolderSyncTaskResult: Sendable {
    case success(ProfileFolderSyncOutcome, ProfileSyncFolderAccess?)
    case failure(String)
}
