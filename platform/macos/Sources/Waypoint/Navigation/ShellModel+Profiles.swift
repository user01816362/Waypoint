import Foundation

extension ShellModel {
    var activeProfile: ProfileSummary? {
        let target = selectedProfileTarget
        return profiles.first { $0.isActive && $0.target == target }
    }

    var selectedProfileTarget: ProfileTarget {
        guard let installation = selectedInstallation else { return .unassigned }
        return profileTarget(for: installation)
    }

    func profileTarget(for installation: GameInstallation) -> ProfileTarget {
        if installation.identityStatus == "game-validated",
           let gameID = installation.gameID,
           !gameID.isEmpty {
            return .game(gameID)
        }
        return .installation(installation.id)
    }

    func profileScopeLabel(_ target: ProfileTarget, displayName: String? = nil) -> String {
        switch target {
        case .unassigned:
            return waypointString("profile.scope_unassigned")
        case .installation(let id):
            let name = displayName
                ?? gameInstallations.first(where: { $0.id == id })?.displayName
                ?? id
            return waypointString("profile.scope_installation_named", name)
        case .game(let id):
            return waypointString("profile.scope_game_named", displayName ?? id)
        }
    }

    nonisolated static func parseProfiles(from rows: [[String: Any]]) -> [ProfileSummary] {
        rows.compactMap { row in
            guard let id = row["id"] as? String,
                  let name = row["name"] as? String,
                  let target = ProfileTarget(jsonValue: row["target"]) else { return nil }
            return ProfileSummary(
                id: id,
                name: name,
                target: target,
                targetDisplayName: row["target_display_name"] as? String,
                revision: CoreBridge.nonnegativeUInt64(row["revision"]) ?? 0,
                installedCount: CoreBridge.nonnegativeInt(row["installed_package_count"]) ?? 0,
                enabledCount: CoreBridge.nonnegativeInt(row["enabled_package_count"]) ?? 0,
                isActive: row["is_active"] as? Bool ?? false
            )
        }
    }

    func createProfile(name: String) {
        perform(["type": "create-profile", "name": name], success: waypointString("status.profile_created"))
    }

    func setProfileTarget(_ profile: ProfileSummary, target: ProfileTarget) {
        perform([
            "type": "set-profile-target",
            "profile_id": profile.id,
            "target": target.requestValue,
            "expected_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("profile.scope_changed", profileScopeLabel(target)))
    }

    func selectProfile(_ profile: ProfileSummary) {
        perform(["type": "select-profile", "profile_id": profile.id], success: waypointString("status.active_profile_changed"))
    }

    func cloneProfile(_ profile: ProfileSummary, name: String) {
        perform(["type": "clone-profile", "source_id": profile.id, "name": name], success: waypointString("status.profile_duplicated"))
    }

    func renameProfile(_ profile: ProfileSummary, name: String) {
        perform([
            "type": "rename-profile",
            "profile_id": profile.id,
            "name": name,
            "expected_revision": profile.revision,
        ], success: waypointString("status.profile_renamed"))
    }

    func deleteProfile(_ profile: ProfileSummary) {
        perform([
            "type": "delete-profile",
            "profile_id": profile.id,
            "expected_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("status.profile_deleted"))
    }

    func exportProfileAsync(_ profile: ProfileSummary) async -> Data? {
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return nil
        }
        let profileID = profile.id
        let result: Result<Data, Error> = await Task.detached(priority: .userInitiated) {
            do {
                guard let payload = try bridge.request([
                    "type": "export-profile",
                    "profile_id": profileID,
                ]) as? [String: Any],
                let archiveJSON = payload["archive_json"] as? String else {
                    throw CoreBridgeError.invalidResponse
                }
                return .success(Data(archiveJSON.utf8))
            } catch {
                return .failure(error)
            }
        }.value
        switch result {
        case .success(let data):
            statusMessage = waypointString("status.profile_export_ready")
            return data
        case .failure(let error):
            statusMessage = error.localizedDescription
            return nil
        }
    }
}
