import Foundation

extension ShellModel {
    func setProfileModEnabled(_ mod: ProfileModSummary, enabled: Bool) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .setEnabled(profileID: profileID, packageID: mod.packageID, enabled: enabled, revision: revision),
            success: waypointString(enabled ? "mods.mod_enabled" : "mods.mod_disabled", mod.packageID)
        )
    }

    func setProfileModPin(_ mod: ProfileModSummary, version: String?) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .setPin(profileID: profileID, packageID: mod.packageID, version: version, revision: revision),
            success: waypointString(
                version == nil ? "mods.mod_pin_cleared" : "mods.mod_pinned",
                mod.packageID,
                version ?? ""
            )
        )
    }

    func setProfileModIgnore(_ mod: ProfileModSummary, version: String?) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .setIgnore(profileID: profileID, packageID: mod.packageID, version: version, revision: revision),
            success: waypointString(
                version == nil ? "mods.mod_ignore_cleared" : "mods.mod_ignored",
                mod.packageID,
                version ?? ""
            )
        )
    }

    func setProfileModConfiguration(
        profileID: String,
        expectedRevision: UInt64,
        _ mod: ProfileModSummary,
        configurationJSON: String?,
        completion: @escaping @MainActor (Bool) -> Void
    ) {
        guard !profileModMutationIsRunning,
              !profileModsIsLoading,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              let bridge,
              profileModsProfileID == profileID,
              profileModsRevision == expectedRevision else {
            completion(false)
            return
        }
        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("configuration.saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    try bridge.setProfileModConfiguration(
                        profileID: profileID,
                        packageID: mod.packageID,
                        configurationJSON: configurationJSON,
                        expectedRevision: expectedRevision
                    )
                    return ProfileConfigSaveTaskResult.saved
                } catch {
                    return ProfileConfigSaveTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileModMutationIsRunning = false
            switch result {
            case .saved:
                self.profileModsStatusMessage = waypointString(
                    configurationJSON == nil ? "configuration.override_cleared" : "configuration.saved"
                )
                self.profileModsErrorMessage = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                completion(true)
            case .failure(let message):
                self.profileModsOperationErrorMessage = message
                self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                completion(false)
            }
            self.refreshActivity()
        }
    }

    func removeProfileMod(_ mod: ProfileModSummary) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        performProfileModMutation(
            .remove(profileID: profileID, packageID: mod.packageID, revision: revision),
            success: waypointString("mods.mod_removed", mod.packageID)
        )
    }

    private func performProfileModMutation(_ command: ProfileModMutationCommand, success: String) {
        guard !profileModMutationIsRunning, !profileModsIsLoading,
              !profileUpdatePreviewIsRunning, !profileUpdateIsRunning,
              let bridge else { return }
        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let removal = try bridge.mutateProfileMod(command)
                    if let removal { return ProfileModMutationTaskResult.removed(removal) }
                    return .updated
                } catch {
                    return ProfileModMutationTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileModMutationIsRunning = false
            switch result {
            case .updated:
                self.profileModsStatusMessage = success
                self.profileModsErrorMessage = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .removed(let removal):
                let cleanupMessage: String
                switch removal.cleanupStatus {
                case "retained-profile-history":
                    cleanupMessage = waypointString("mods.cleanup_retained_profile_history")
                case "not-local":
                    cleanupMessage = waypointString("mods.cleanup_not_local")
                default:
                    cleanupMessage = waypointString("mods.cleanup_unknown")
                }
                self.profileModsStatusMessage = waypointString(
                    "mods.mod_removed_with_cleanup_status",
                    removal.packageID,
                    cleanupMessage
                )
                self.profileModsErrorMessage = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let message):
                self.profileModsOperationErrorMessage = message
                self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            }
            self.refreshActivity()
        }
    }
}
