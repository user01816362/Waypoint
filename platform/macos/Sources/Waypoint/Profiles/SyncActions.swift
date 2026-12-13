import Foundation

extension ShellModel {
    func syncProfileFolder(_ profile: ProfileSummary, folderURL: URL) {
        guard !profileFolderSyncIsRunning else { return }
        guard let bridge else {
            profileFolderSyncStatus = waypointString("error.manager_unavailable")
            return
        }
        let folderAccess = ProfileSyncFolderAccess(url: folderURL)
        profileFolderSyncIsRunning = true
        profileFolderSyncStatus = waypointString("profile.sync_running", profile.name)
        let profileID = profile.id
        let profileName = profile.name
        let folderPath = folderURL.path
        profileFolderSyncFolderPath = folderPath

        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let outcome = try bridge.syncProfileFolder(profileID: profileID, folderPath: folderPath)
                    return ProfileFolderSyncTaskResult.success(outcome, folderAccess)
                } catch {
                    return ProfileFolderSyncTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileFolderSyncIsRunning = false
            switch result {
            case .failure(let message):
                self.profileFolderSyncStatus = message
                self.refreshActivity()
            case .success(let outcome, let folderAccess):
                self.applyProfileFolderSyncOutcome(
                    outcome,
                    profileID: profileID,
                    profileName: profileName,
                    folderPath: folderPath,
                    folderAccess: folderAccess,
                    resolution: nil
                )
            }
        }
    }

    func resolveProfileFolderSync(_ review: ProfileFolderSyncReview, using resolution: ProfileFolderSyncResolution) {
        guard !profileFolderSyncIsRunning else { return }
        guard let bridge else {
            profileFolderSyncStatus = waypointString("error.manager_unavailable")
            return
        }
        profileFolderSyncIsRunning = true
        profileFolderSyncStatus = waypointString("profile.sync_resolving", review.profileName)
        let profileID = review.profileID
        let profileName = review.profileName
        let folderPath = review.folderPath
        let folderAccess = review.folderAccess

        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let outcome = try bridge.resolveProfileFolderSync(
                        profileID: profileID,
                        folderPath: folderPath,
                        resolution: resolution
                    )
                    return ProfileFolderSyncTaskResult.success(outcome, folderAccess)
                } catch {
                    return ProfileFolderSyncTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileFolderSyncIsRunning = false
            switch result {
            case .failure(let message):
                self.profileFolderSyncStatus = message
                self.refreshActivity()
            case .success(let outcome, let folderAccess):
                self.applyProfileFolderSyncOutcome(
                    outcome,
                    profileID: profileID,
                    profileName: profileName,
                    folderPath: folderPath,
                    folderAccess: folderAccess,
                    resolution: resolution
                )
            }
        }
    }

    func dismissProfileFolderSyncReview(_ review: ProfileFolderSyncReview) {
        guard !profileFolderSyncIsRunning, profileFolderSyncReview?.id == review.id else { return }
        profileFolderSyncReview = nil
        profileFolderSyncStatus = waypointString("profile.sync_conflict_kept")
    }

    private func applyProfileFolderSyncOutcome(
        _ outcome: ProfileFolderSyncOutcome,
        profileID: String,
        profileName: String,
        folderPath: String,
        folderAccess: ProfileSyncFolderAccess?,
        resolution: ProfileFolderSyncResolution?
    ) {
        switch outcome {
        case .published(let sharedRevision):
            profileFolderSyncReview = nil
            if resolution == .useShared {
                profileFolderSyncStatus = waypointString("profile.sync_used_shared", profileName, String(sharedRevision))
            } else {
                profileFolderSyncStatus = waypointString("profile.sync_published", profileName, String(sharedRevision))
            }
            refresh()
        case .pulled(let sharedRevision, let localRevision):
            profileFolderSyncReview = nil
            profileFolderSyncStatus = waypointString("profile.sync_pulled", profileName, String(sharedRevision), String(localRevision))
            refresh()
        case .unchanged(let sharedRevision):
            profileFolderSyncReview = nil
            profileFolderSyncStatus = waypointString("profile.sync_unchanged", profileName, String(sharedRevision))
            refreshActivity()
        case .conflict(let sharedRevision, let localCopy, let sharedCopy):
            guard let folderAccess else {
                profileFolderSyncStatus = waypointString("error.profile_sync_folder_access")
                profileFolderSyncReview = nil
                return
            }
            profileFolderSyncStatus = waypointString("profile.sync_conflict", profileName)
            refreshActivity()
            profileFolderSyncReview = ProfileFolderSyncReview(
                profileID: profileID,
                profileName: profileName,
                folderPath: folderPath,
                sharedRevision: sharedRevision,
                localCopyPath: localCopy,
                sharedCopyPath: sharedCopy,
                folderAccess: folderAccess
            )
        }
    }
}
