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

    func exportProfileCode(profileID: String) throws -> String {
        let result = try request([
            "type": "export-profile-code",
            "profile_id": profileID,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              let code = payload["code"] as? String,
              !code.isEmpty else {
            throw CoreBridgeError.invalidResponse
        }
        return code
    }

    func previewProfileCode(code: String) throws -> ProfileCodePreview {
        let result = try request([
            "type": "preview-profile-code",
            "code": code,
        ])
        return try Self.parseProfileCodePreview(from: result, code: code)
    }

    static func parseProfileCodePreview(from value: Any, code: String) throws -> ProfileCodePreview {
        guard let payload = value as? [String: Any],
              let profileID = payload["profile_id"] as? String,
              !profileID.isEmpty,
              let name = (payload["name"] as? String) ?? (payload["profile_name"] as? String),
              let modCount = Self.nonnegativeInt(payload["mod_count"]),
              let enabledCount = Self.nonnegativeInt(payload["enabled_count"]),
              let sourceTarget = ProfileTarget(jsonValue: payload["source_target"]),
              let target = ProfileTarget(jsonValue: payload["target"]) else {
            throw CoreBridgeError.invalidResponse
        }
        let existingRevision = Self.nonnegativeUInt64(payload["existing_revision"])
        let collision = payload["collision"] as? Bool ?? (existingRevision != nil)
        return ProfileCodePreview(
            code: code,
            profileID: profileID,
            name: name,
            modCount: modCount,
            enabledCount: enabledCount,
            existingRevision: existingRevision,
            collision: collision,
            sourceTarget: sourceTarget,
            sourceTargetDisplayName: payload["source_target_display_name"] as? String,
            target: target,
            targetDisplayName: payload["target_display_name"] as? String,
            scopeChanged: payload["scope_changed"] as? Bool ?? (sourceTarget != target)
        )
    }

    func commitProfileCode(
        code: String,
        resolution: ProfileImportResolution,
        target: ProfileTarget?
    ) throws -> ProfileCodeCommitResult {
        var command: [String: Any] = [
            "type": "commit-profile-code",
            "code": code,
            "resolution": resolution.requestValue,
        ]
        if let target {
            command["target"] = target.requestValue
        }
        let result = try request(command)
        guard let payload = result as? [String: Any],
              let profileID = payload["profile_id"] as? String,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let name = payload["name"] as? String,
              let resolvedTarget = ProfileTarget(jsonValue: payload["target"]) else {
            throw CoreBridgeError.invalidResponse
        }
        return ProfileCodeCommitResult(
            profileID: profileID,
            revision: revision,
            name: name,
            target: resolvedTarget
        )
    }
}
