import Foundation

extension ShellModel {
    func loadProfileModsIfNeeded(force: Bool = false, preserveOperationError: Bool = true) {
        guard let profile = activeProfile else {
            profileModsLoadRequestID = UUID()
            profileModsLoadProfileID = nil
            profileModsIsLoading = false
            profileMods = []
            profileLoadOrder = []
            profileFileConflicts = []
            profileHealthRequestID = UUID()
            profileHealthReport = nil
            profileHealthIsLoading = false
            pendingCascadeToggle = nil
            profileModsProfileID = nil
            profileModsRevision = nil
            profileModsErrorMessage = nil
            needsProfileModsReloadAfterToggles = false
            return
        }
        if profileModsProfileID != profile.id
            || (profileHealthReport != nil && profileHealthReport?.profileID != profile.id) {
            profileHealthRequestID = UUID()
            profileHealthReport = nil
            profileHealthIsLoading = false
            if pendingCascadeToggle?.profileID != profile.id {
                pendingCascadeToggle = nil
            }
        }
        if !pendingModToggleIDs.isEmpty {
            needsProfileModsReloadAfterToggles = true
            return
        }
        if !force,
           !profileModsIsLoading,
           profileModsProfileID == profile.id,
           profileModsRevision == profile.revision {
            return
        }
        if !force, profileModsIsLoading, profileModsLoadProfileID == profile.id {
            return
        }
        needsProfileModsReloadAfterToggles = false
        loadProfileMods(profile, preserveOperationError: preserveOperationError)
    }

    func reloadProfileMods() {
        loadProfileModsIfNeeded(force: true, preserveOperationError: false)
    }

    func loadProfileMods(_ profile: ProfileSummary, preserveOperationError: Bool) {
        guard let bridge else {
            profileModsErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        if profileModsProfileID != profile.id
            || (profileHealthReport != nil && profileHealthReport?.profileID != profile.id) {
            profileHealthRequestID = UUID()
            profileHealthReport = nil
            profileHealthIsLoading = false
            if pendingCascadeToggle?.profileID != profile.id {
                pendingCascadeToggle = nil
            }
        }
        let requestID = UUID()
        profileModsLoadRequestID = requestID
        profileModsLoadProfileID = profile.id
        profileModsIsLoading = true
        profileModsStatusMessage = waypointString("mods.loading_profile", profile.name)
        profileModsErrorMessage = nil
        if !preserveOperationError { profileModsOperationErrorMessage = nil }
        let profileID = profile.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return ProfileModsTaskResult.success(try bridge.listProfileMods(profileID: profileID))
                } catch {
                    return ProfileModsTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard self.profileModsLoadRequestID == requestID else { return }
            self.profileModsIsLoading = false
            if !self.pendingModToggleIDs.isEmpty {
                self.needsProfileModsReloadAfterToggles = true
                return
            }
            switch result {
            case .success(let snapshot):
                guard self.activeProfile?.id == profileID else {
                    self.loadProfileModsIfNeeded(force: true)
                    return
                }
                self.profileMods = snapshot.mods.sorted { left, right in
                    switch (left.loadOrderIndex, right.loadOrderIndex) {
                    case let (leftIndex?, rightIndex?) where leftIndex != rightIndex:
                        return leftIndex < rightIndex
                    case (_?, nil): return true
                    case (nil, _?): return false
                    default: return left.packageID < right.packageID
                    }
                }
                self.profileLoadOrder = snapshot.loadOrder
                self.profileFileConflicts = snapshot.fileConflicts
                self.profileModsProfileID = snapshot.profileID
                self.profileModsRevision = snapshot.revision
                self.profileModsStatusMessage = waypointString(
                    "mods.profile_loaded",
                    profile.name,
                    String(snapshot.mods.count)
                )
                self.profileModsErrorMessage = nil
                if var review = self.localPackageReview, review.profileID == snapshot.profileID {
                    review.expectedRevision = snapshot.revision
                    self.localPackageReview = review
                }
                self.refreshProfileHealth()
            case .failure(let message):
                self.profileModsErrorMessage = message
                self.profileModsStatusMessage = waypointString("mods.profile_load_failed")
            }
        }
    }

    func previewProfileModUpdates(
        _ candidates: [ProfileModUpdateCandidate],
        profileID: String,
        expectedRevision: UInt64,
        isBatch: Bool
    ) {
        guard canStartProfileModUpdates,
              let profile = activeProfile,
              profile.id == profileID,
              profileModsProfileID == profileID,
              profileModsRevision == expectedRevision,
              let bridge else {
            profileUpdateStatusMessage = waypointString("mods.update_operation_busy")
            profileUpdateErrorMessage = waypointString("mods.update_operation_busy")
            return
        }
        guard !candidates.isEmpty,
              Set(candidates.map(\.packageID)).count == candidates.count,
              candidates.allSatisfy({ $0.status == .available && $0.planSHA256 != nil }) else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }
        let currentCandidates = Dictionary(
            uniqueKeysWithValues: profileMods.compactMap { mod in
                mod.updateCandidate.map { (mod.packageID, $0) }
            }
        )
        guard candidates.allSatisfy({ currentCandidates[$0.packageID] == $0 }) else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }

        profileModUpdateReview = nil
        profileUpdatePreviewIsRunning = true
        profileUpdateErrorMessage = nil
        profileUpdateStatusMessage = waypointString(
            "mods.update_review_preparing",
            profile.name,
            candidates.count.formatted()
        )
        let profileName = profile.name
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return ProfileModUpdatePreviewTaskResult.success(
                        try bridge.previewProfileModUpdates(
                            profileID: profileID,
                            profileName: profileName,
                            expectedRevision: expectedRevision,
                            candidates: candidates,
                            isBatch: isBatch
                        )
                    )
                } catch {
                    return ProfileModUpdatePreviewTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.profileUpdatePreviewIsRunning = false
            switch result {
            case .success(let review):
                guard self.activeProfile?.id == review.profileID,
                      self.activeProfile?.revision == review.revision,
                      self.profileModsRevision == review.revision else {
                    self.profileUpdateStatusMessage = waypointString("mods.update_review_stale")
                    self.profileUpdateErrorMessage = waypointString("mods.update_review_stale")
                    self.loadProfileModsIfNeeded(force: true)
                    return
                }
                self.profileModUpdateReview = review
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_review_ready",
                    review.updates.count.formatted()
                )
                self.profileUpdateErrorMessage = nil
            case .failure(let message):
                self.profileUpdateStatusMessage = waypointString("mods.update_review_failed")
                self.profileUpdateErrorMessage = message
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: true)
            }
        }
    }

    func dismissProfileModUpdateReview() {
        guard !profileUpdateIsRunning else { return }
        profileModUpdateReview = nil
    }

    func confirmProfileModUpdateReview(_ review: ProfileModUpdateReview) {
        guard profileModUpdateReview == review else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }
        profileModUpdateReview = nil
        startProfileModUpdates(review)
    }

    private func startProfileModUpdates(_ review: ProfileModUpdateReview) {
        guard !profileUpdateIsRunning,
              !profileUpdatePreviewIsRunning,
              !review.updates.isEmpty,
              Set(review.updates.map(\.packageID)).count == review.updates.count,
              review.updates.contains(where: { $0.status == .available }) else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            return
        }
        guard let profile = activeProfile,
              profile.id == review.profileID,
              profile.name == review.profileName,
              profile.revision == review.revision,
              profileModsProfileID == review.profileID,
              profileModsRevision == review.revision,
              let bridge else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            self.loadProfileModsIfNeeded(force: true)
            return
        }
        guard canStartProfileModUpdates else {
            profileUpdateStatusMessage = waypointString("mods.update_operation_busy")
            profileUpdateErrorMessage = waypointString("mods.update_operation_busy")
            return
        }
        let currentCandidates = Dictionary(
            uniqueKeysWithValues: profileMods.compactMap { mod in
                mod.updateCandidate.map { (mod.packageID, $0) }
            }
        )
        let reviewMatchesCurrentCandidates = review.updates.allSatisfy { update in
            guard let candidate = currentCandidates[update.packageID],
                  let candidateVersion = candidate.candidateVersion else { return false }
            return candidate.status == .available
                && candidate.catalogID == update.catalogID
                && candidate.currentVersion == update.currentVersion
                && candidateVersion == update.candidateVersion
                && candidate.planSHA256 == update.expectedPlanSHA256
        }
        guard reviewMatchesCurrentCandidates else {
            profileUpdateStatusMessage = waypointString("mods.update_review_stale")
            profileUpdateErrorMessage = waypointString("mods.update_review_stale")
            self.loadProfileModsIfNeeded(force: true)
            return
        }

        let reviewedCount = review.updates.count
        profileUpdateIsRunning = true
        profileUpdateProfileID = review.profileID
        profileUpdateCurrentPackageID = nil
        profileUpdateErrorMessage = nil
        profileUpdateStatusMessage = waypointString(
            "mods.update_preparing",
            review.profileName,
            reviewedCount.formatted()
        )

        Task {
            var expectedRevision = review.revision
            var updatedCount = 0
            var includedCount = 0
            var cleanupPendingCount = 0
            var failedUpdate: ProfileModUpdatePreview?
            var failureMessage: String?

            for (offset, update) in review.updates.enumerated() {
                if update.status == .includedInUpdatePlan {
                    includedCount += 1
                    continue
                }
                guard update.status == .available,
                      let planSHA256 = update.planSHA256 else {
                    failedUpdate = update
                    failureMessage = waypointString("error.invalid_response")
                    break
                }
                self.profileUpdateCurrentPackageID = update.packageID
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_progress",
                    update.packageID,
                    update.candidateVersion,
                    (offset + 1).formatted(),
                    reviewedCount.formatted()
                )
                let requestRevision = expectedRevision
                let downloadResult = await Task.detached(priority: .utility) {
                    do {
                        return ProfileUpdateStepTaskResult.downloaded(
                            try bridge.downloadCatalogPackage(
                                catalogID: update.catalogID,
                                packageID: update.packageID,
                                version: update.candidateVersion,
                                profileID: review.profileID,
                                expectedRevision: requestRevision,
                                expectedPlanSHA256: planSHA256
                            )
                        )
                    } catch {
                        return ProfileUpdateStepTaskResult.failure(error.localizedDescription)
                    }
                }.value
                guard case .downloaded(let receipt) = downloadResult,
                      receipt.revision > expectedRevision else {
                    failedUpdate = update
                    if case .failure(let message) = downloadResult {
                        failureMessage = message
                    } else {
                        failureMessage = waypointString("error.invalid_response")
                    }
                    break
                }
                expectedRevision = receipt.revision
                updatedCount += 1
                if receipt.cleanupPending { cleanupPendingCount += 1 }
            }

            self.profileUpdateIsRunning = false
            self.profileUpdateCurrentPackageID = nil
            self.profileUpdateProfileID = nil
            if let failedUpdate {
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_partial_failure",
                    updatedCount.formatted(),
                    includedCount.formatted(),
                    reviewedCount.formatted(),
                    failedUpdate.packageID,
                    failedUpdate.candidateVersion
                )
                self.profileUpdateErrorMessage = failureMessage ?? waypointString("error.invalid_response")
            } else {
                self.profileUpdateStatusMessage = waypointString(
                    "mods.update_completed",
                    updatedCount.formatted(),
                    includedCount.formatted(),
                    reviewedCount.formatted(),
                    review.profileName
                )
                self.profileUpdateErrorMessage = nil
            }
            if cleanupPendingCount > 0 {
                self.profileUpdateStatusMessage += " " + waypointString(
                    "mods.update_cleanup_pending",
                    cleanupPendingCount.formatted()
                )
            }
            self.refresh(loadProfileMods: false)
            self.loadProfileModsIfNeeded(force: true)
            self.refreshActivity()
        }
    }
}
