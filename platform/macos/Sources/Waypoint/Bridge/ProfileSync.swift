import Foundation

extension CoreBridge {
    func syncProfileFolder(profileID: String, folderPath: String) throws -> ProfileFolderSyncOutcome {
        let result = try request([
            "type": "sync-profile-folder",
            "profile_id": profileID,
            "folder_path": folderPath,
        ])
        return try Self.profileFolderSyncOutcome(from: result)
    }

    func resolveProfileFolderSync(
        profileID: String,
        folderPath: String,
        resolution: ProfileFolderSyncResolution
    ) throws -> ProfileFolderSyncOutcome {
        let result = try request([
            "type": "resolve-profile-folder-sync",
            "profile_id": profileID,
            "folder_path": folderPath,
            "resolution": ["type": resolution.rawValue],
        ])
        return try Self.profileFolderSyncOutcome(from: result)
    }
}
