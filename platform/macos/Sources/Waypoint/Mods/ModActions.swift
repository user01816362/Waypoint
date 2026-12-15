import Foundation

extension ShellModel {
    func setProfileModEnabled(_ mod: ProfileModSummary, enabled: Bool) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              profileModsRevision != nil,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              bridge != nil,
              !pendingModToggleIDs.contains(mod.packageID),
              let index = profileMods.firstIndex(where: { $0.packageID == mod.packageID }),
              profileMods[index].enabled != enabled else {
            return
        }
        let previousEnabled = profileMods[index].enabled
        profileMods[index].enabled = enabled
        pendingModToggleIDs.insert(mod.packageID)
        profileModsOperationErrorMessage = nil
        syncActiveProfileModCounts(profileID: profileID)
        modToggleQueue.append(PendingModToggleRequest(
            profileID: profileID,
            packageID: mod.packageID,
            desiredEnabled: enabled,
            previousEnabled: previousEnabled
        ))
        ensureModToggleWorkerRunning()
    }

    func setAllProfileModsEnabled(_ enabled: Bool) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              profileModsRevision != nil,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              pendingModToggleIDs.isEmpty,
              bridge != nil else {
            return
        }
        let ordered = orderedModsForBulkToggle(desiredEnabled: enabled)
        guard !ordered.isEmpty else { return }

        profileModsOperationErrorMessage = nil
        for mod in ordered {
            guard let index = profileMods.firstIndex(where: { $0.packageID == mod.packageID }) else { continue }
            let previousEnabled = profileMods[index].enabled
            guard previousEnabled != enabled else { continue }
            profileMods[index].enabled = enabled
            pendingModToggleIDs.insert(mod.packageID)
            modToggleQueue.append(PendingModToggleRequest(
                profileID: profileID,
                packageID: mod.packageID,
                desiredEnabled: enabled,
                previousEnabled: previousEnabled
            ))
        }
        syncActiveProfileModCounts(profileID: profileID)
        ensureModToggleWorkerRunning()
    }

    private func orderedModsForBulkToggle(desiredEnabled: Bool) -> [ProfileModSummary] {
        let installedIDs = Set(profileMods.map(\.packageID))
        var simulatedEnabled = Set(profileMods.filter(\.enabled).map(\.packageID))
        var remaining = profileMods.filter { $0.enabled != desiredEnabled }
        var ordered: [ProfileModSummary] = []
        ordered.reserveCapacity(remaining.count)

        if desiredEnabled {
            while !remaining.isEmpty {
                let ready = remaining.filter { mod in
                    mod.dependencies
                        .filter { installedIDs.contains($0) }
                        .allSatisfy { simulatedEnabled.contains($0) }
                }
                guard !ready.isEmpty else { break }
                for mod in ready {
                    ordered.append(mod)
                    simulatedEnabled.insert(mod.packageID)
                }
                let readyIDs = Set(ready.map(\.packageID))
                remaining.removeAll { readyIDs.contains($0.packageID) }
            }
        } else {
            while !remaining.isEmpty {
                let enabledMods = profileMods.filter { simulatedEnabled.contains($0.packageID) }
                let ready = remaining.filter { candidate in
                    !enabledMods.contains { other in
                        other.packageID != candidate.packageID
                            && other.dependencies.contains(candidate.packageID)
                    }
                }
                guard !ready.isEmpty else { break }
                for mod in ready {
                    ordered.append(mod)
                    simulatedEnabled.remove(mod.packageID)
                }
                let readyIDs = Set(ready.map(\.packageID))
                remaining.removeAll { readyIDs.contains($0.packageID) }
            }
        }
        ordered.append(contentsOf: remaining)
        return ordered
    }

    private func ensureModToggleWorkerRunning() {
        guard modToggleWorkerTask == nil else { return }
        modToggleWorkerTask = Task { [weak self] in
            guard let self else { return }
            await self.drainModToggleQueue()
            self.modToggleWorkerTask = nil
        }
    }

    private func drainModToggleQueue() async {
        var hadFailure = false
        while !modToggleQueue.isEmpty {
            let request = modToggleQueue.removeFirst()
            guard activeProfile?.id == request.profileID,
                  profileModsProfileID == request.profileID,
                  let expectedRevision = profileModsRevision,
                  let bridge else {
                rollbackPendingToggle(request)
                rollbackQueuedToggles(forProfileID: request.profileID)
                needsProfileModsReloadAfterToggles = true
                continue
            }
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    return ProfileModToggleTaskResult.updated(try bridge.setProfileModEnabled(
                        profileID: request.profileID,
                        packageID: request.packageID,
                        enabled: request.desiredEnabled,
                        expectedRevision: expectedRevision
                    ))
                } catch {
                    return ProfileModToggleTaskResult.failure(error.localizedDescription)
                }
            }.value

            pendingModToggleIDs.remove(request.packageID)
            guard activeProfile?.id == request.profileID,
                  profileModsProfileID == request.profileID else {
                rollbackQueuedToggles(forProfileID: request.profileID)
                needsProfileModsReloadAfterToggles = true
                continue
            }

            switch result {
            case .updated(let toggleResult):
                profileModsRevision = toggleResult.revision
                if let index = profileMods.firstIndex(where: { $0.packageID == request.packageID }) {
                    profileMods[index].enabled = toggleResult.enabled
                }
                applyUpdatedLoadOrder(toggleResult.loadOrder)
                syncActiveProfileModCounts(profileID: request.profileID, revision: toggleResult.revision)
                if var review = localPackageReview, review.profileID == request.profileID {
                    review.expectedRevision = toggleResult.revision
                    localPackageReview = review
                }
                profileModsStatusMessage = waypointString(
                    toggleResult.enabled ? "mods.mod_enabled" : "mods.mod_disabled",
                    request.packageID
                )
                profileModsErrorMessage = nil
            case .failure(let message):
                hadFailure = true
                if let index = profileMods.firstIndex(where: { $0.packageID == request.packageID }) {
                    profileMods[index].enabled = request.previousEnabled
                }
                rollbackQueuedToggles(forProfileID: request.profileID)
                syncActiveProfileModCounts(profileID: request.profileID)
                profileModsOperationErrorMessage = message
                profileModsStatusMessage = waypointString("mods.mod_operation_failed")
            }
        }

        let shouldReload = hadFailure || needsProfileModsReloadAfterToggles
        needsProfileModsReloadAfterToggles = false
        if shouldReload {
            refresh(loadProfileMods: false)
            loadProfileModsIfNeeded(force: true, preserveOperationError: hadFailure)
        }
    }

    private func rollbackPendingToggle(_ request: PendingModToggleRequest) {
        pendingModToggleIDs.remove(request.packageID)
        if profileModsProfileID == request.profileID,
           let index = profileMods.firstIndex(where: { $0.packageID == request.packageID }) {
            profileMods[index].enabled = request.previousEnabled
            syncActiveProfileModCounts(profileID: request.profileID)
        }
    }

    private func rollbackQueuedToggles(forProfileID profileID: String) {
        var remaining: [PendingModToggleRequest] = []
        remaining.reserveCapacity(modToggleQueue.count)
        var revertedAny = false
        for queued in modToggleQueue {
            if queued.profileID == profileID {
                pendingModToggleIDs.remove(queued.packageID)
                if profileModsProfileID == profileID,
                   let index = profileMods.firstIndex(where: { $0.packageID == queued.packageID }) {
                    profileMods[index].enabled = queued.previousEnabled
                    revertedAny = true
                }
            } else {
                remaining.append(queued)
            }
        }
        modToggleQueue = remaining
        if revertedAny {
            syncActiveProfileModCounts(profileID: profileID)
        }
    }

    private func applyUpdatedLoadOrder(_ loadOrder: [String]) {
        var positions: [String: UInt64] = [:]
        positions.reserveCapacity(loadOrder.count)
        for (offset, packageID) in loadOrder.enumerated() {
            positions[packageID] = UInt64(offset)
        }
        for index in profileMods.indices {
            let newOrder = positions[profileMods[index].packageID]
            if profileMods[index].loadOrderIndex != newOrder {
                profileMods[index].loadOrderIndex = newOrder
            }
        }
    }

    private func syncActiveProfileModCounts(profileID: String, revision: UInt64? = nil) {
        guard let profileIndex = profiles.firstIndex(where: { $0.id == profileID }) else { return }
        profiles[profileIndex].enabledCount = profileMods.filter(\.enabled).count
        if let revision {
            profiles[profileIndex].revision = revision
        }
    }

    func setProfileModPin(_ mod: ProfileModSummary, version: String?) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        let successMessage = if let version {
            waypointString("mods.mod_pinned", mod.packageID, version)
        } else {
            waypointString("mods.mod_pin_cleared", mod.packageID)
        }
        performProfileModMutation(
            .setPin(profileID: profileID, packageID: mod.packageID, version: version, revision: revision),
            success: successMessage
        )
    }

    func setProfileModIgnore(_ mod: ProfileModSummary, version: String?) {
        guard let profileID = profileModsProfileID, let revision = profileModsRevision else { return }
        let successMessage = if let version {
            waypointString("mods.mod_ignored", mod.packageID, version)
        } else {
            waypointString("mods.mod_ignore_cleared", mod.packageID)
        }
        performProfileModMutation(
            .setIgnore(profileID: profileID, packageID: mod.packageID, version: version, revision: revision),
            success: successMessage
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
              pendingModToggleIDs.isEmpty,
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
        guard !profileModMutationIsRunning,
              pendingModToggleIDs.isEmpty,
              !profileModsIsLoading,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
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
