import Foundation

extension ShellModel {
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

    func exportProfile(_ profile: ProfileSummary) -> Data? {
        do {
            guard let result = try bridge?.request([
                "type": "export-profile",
                "profile_id": profile.id,
            ]) as? [String: Any],
            let archiveJSON = result["archive_json"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            statusMessage = waypointString("status.profile_export_ready")
            return Data(archiveJSON.utf8)
        } catch {
            statusMessage = error.localizedDescription
            return nil
        }
    }
}
