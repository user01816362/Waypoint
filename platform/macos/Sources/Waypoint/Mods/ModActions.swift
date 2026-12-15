import Foundation

extension ShellModel {
    func refreshProfileHealth() {
        guard let profileID = activeProfile?.id, let bridge else {
            profileHealthRequestID = UUID()
            profileHealthReport = nil
            profileHealthIsLoading = false
            return
        }
        if let existingReport = profileHealthReport, existingReport.profileID != profileID {
            profileHealthReport = nil
        }
        let requestID = UUID()
        profileHealthRequestID = requestID
        profileHealthIsLoading = true
        Task { [weak self] in
            let result: Result<ProfileHealthReport, Error> = await Task.detached(priority: .utility) {
                do {
                    return .success(try bridge.analyzeProfileHealth(profileID: profileID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self, self.profileHealthRequestID == requestID else { return }
            self.profileHealthIsLoading = false
            guard self.activeProfile?.id == profileID else {
                self.profileHealthReport = nil
                return
            }
            if case .success(let report) = result {
                self.profileHealthReport = report
                let loadedDifferingConflictCount = self.profileFileConflicts.filter { !$0.identicalContent }.count
                let conflictCountChanged = report.fileConflictCount != loadedDifferingConflictCount
                let revisionChanged = self.profileModsRevision != nil && report.revision != self.profileModsRevision
                if self.profileModsProfileID == profileID,
                   !self.profileModsIsLoading,
                   self.pendingModToggleIDs.isEmpty,
                   conflictCountChanged || revisionChanged {
                    self.loadProfileModsIfNeeded(force: true)
                }
            }
        }
    }

    func requestToggleProfileMod(_ mod: ProfileModSummary, enabled: Bool) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              profileModsRevision != nil,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              let bridge,
              !pendingModToggleIDs.contains(mod.packageID),
              let index = profileMods.firstIndex(where: { $0.packageID == mod.packageID }),
              profileMods[index].enabled != enabled else {
            return
        }
        let packageID = mod.packageID
        pendingModToggleIDs.insert(packageID)
        profileModsOperationErrorMessage = nil

        Task { [weak self] in
            let previewResult: Result<ModTogglePreview, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.previewModToggle(
                        profileID: profileID,
                        packageID: packageID,
                        enabled: enabled
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.pendingModToggleIDs.remove(packageID)

            guard self.activeProfile?.id == profileID,
                  self.profileModsProfileID == profileID else {
                if self.pendingModToggleIDs.isEmpty && self.needsProfileModsReloadAfterToggles {
                    self.loadProfileModsIfNeeded(force: true)
                }
                return
            }

            switch previewResult {
            case .success(let preview):
                if preview.alreadyInState {
                    if self.pendingModToggleIDs.isEmpty && self.needsProfileModsReloadAfterToggles {
                        self.loadProfileModsIfNeeded(force: true)
                    }
                    return
                }
                if preview.requiresCascadeConfirmation {
                    self.pendingCascadeToggle = preview
                    if self.pendingModToggleIDs.isEmpty && self.needsProfileModsReloadAfterToggles {
                        self.loadProfileModsIfNeeded(force: true)
                    }
                } else {
                    self.enqueueProfileModToggle(
                        profileID: profileID,
                        packageID: packageID,
                        enabled: enabled,
                        cascade: false,
                        optimisticPackageIDs: [packageID]
                    )
                }
            case .failure(let error):
                self.profileModsOperationErrorMessage = error.localizedDescription
                self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                if self.pendingModToggleIDs.isEmpty && self.needsProfileModsReloadAfterToggles {
                    self.loadProfileModsIfNeeded(force: true, preserveOperationError: true)
                }
            }
        }
    }

    func confirmCascadeToggle(_ preview: ModTogglePreview) {
        pendingCascadeToggle = nil
        guard preview.missingDependencies.isEmpty else { return }
        let affected = preview.targetEnabled
            ? preview.dependenciesToEnable + [preview.packageID]
            : preview.dependantsToDisable + [preview.packageID]
        enqueueProfileModToggle(
            profileID: preview.profileID,
            packageID: preview.packageID,
            enabled: preview.targetEnabled,
            cascade: true,
            optimisticPackageIDs: affected
        )
    }

    func dismissCascadeToggle() {
        pendingCascadeToggle = nil
    }

    private func enqueueProfileModToggle(
        profileID: String,
        packageID: String,
        enabled: Bool,
        cascade: Bool,
        optimisticPackageIDs: [String]
    ) {
        var affectedIDs: [String] = []
        var seenIDs: Set<String> = []
        for id in optimisticPackageIDs + [packageID] {
            if seenIDs.insert(id).inserted {
                affectedIDs.append(id)
            }
        }
        guard activeProfile?.id == profileID,
              profileModsProfileID == profileID,
              profileModsRevision != nil,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              bridge != nil,
              profileMods.contains(where: { $0.packageID == packageID }),
              affectedIDs.allSatisfy({ !pendingModToggleIDs.contains($0) }) else {
            if pendingModToggleIDs.isEmpty && needsProfileModsReloadAfterToggles {
                loadProfileModsIfNeeded(force: true)
            }
            return
        }
        var previousStates: [PendingModToggleRequest.PreviousState] = []
        previousStates.reserveCapacity(affectedIDs.count)
        for id in affectedIDs {
            if let modIndex = profileMods.firstIndex(where: { $0.packageID == id }) {
                previousStates.append(PendingModToggleRequest.PreviousState(
                    packageID: id,
                    previousEnabled: profileMods[modIndex].enabled
                ))
                profileMods[modIndex].enabled = enabled
                pendingModToggleIDs.insert(id)
            }
        }
        profileModsOperationErrorMessage = nil
        syncActiveProfileModCounts(profileID: profileID)
        modToggleQueue.append(PendingModToggleRequest(
            profileID: profileID,
            packageID: packageID,
            desiredEnabled: enabled,
            previousStates: previousStates,
            cascade: cascade
        ))
        ensureModToggleWorkerRunning()
    }

    func setAllProfileModsEnabled(_ enabled: Bool) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              let expectedRevision = profileModsRevision,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              pendingModToggleIDs.isEmpty,
              let bridge else {
            return
        }
        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil

        Task { [weak self] in
            let result: Result<SetAllModsEnabledResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.setAllProfileModsEnabled(
                        profileID: profileID,
                        enabled: enabled,
                        expectedRevision: expectedRevision
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.profileModMutationIsRunning = false
            let isTargetStillCurrent = self.activeProfile?.id == profileID && self.profileModsProfileID == profileID
            switch result {
            case .success(let outcome):
                if isTargetStillCurrent {
                    self.profileModsRevision = outcome.revision
                    self.profileLoadOrder = outcome.loadOrder
                    self.applyUpdatedLoadOrder(outcome.loadOrder)
                    for changedID in outcome.changedPackages {
                        if let idx = self.profileMods.firstIndex(where: { $0.packageID == changedID }) {
                            self.profileMods[idx].enabled = outcome.enabled
                        }
                    }
                    self.syncActiveProfileModCounts(profileID: profileID, revision: outcome.revision)
                    if !outcome.skippedMissingDependencies.isEmpty {
                        let skippedNames = outcome.skippedMissingDependencies.keys.sorted().formatted(.list(type: .and))
                        self.profileModsStatusMessage = waypointString(
                            "mods.bulk_skipped_missing_dependencies",
                            outcome.changedPackages.count.formatted(),
                            skippedNames
                        )
                    } else {
                        self.profileModsStatusMessage = waypointString(
                            outcome.enabled ? "mods.bulk_enabled_count" : "mods.bulk_disabled_count",
                            outcome.changedPackages.count.formatted()
                        )
                    }
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let error):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = error.localizedDescription
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            }
            self.refreshActivity()
        }
    }

    func bulkSetProfileModsEnabled(_ packageIDs: Set<String>, enabled: Bool) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              let expectedRevision = profileModsRevision,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              pendingModToggleIDs.isEmpty,
              let bridge else {
            return
        }
        let targetIDs = profileMods
            .filter { packageIDs.contains($0.packageID) && $0.enabled != enabled }
            .map(\.packageID)
        guard !targetIDs.isEmpty else { return }

        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil

        let action: BulkModAction = enabled ? .enable : .disable
        Task { [weak self] in
            let outcome: Result<BulkProfileModsResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.bulkProfileMods(
                        profileID: profileID,
                        action: action,
                        packageIDs: targetIDs,
                        expectedRevision: expectedRevision,
                        cascade: true,
                        confirmed: false
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.profileModMutationIsRunning = false
            let isTargetStillCurrent = self.activeProfile?.id == profileID && self.profileModsProfileID == profileID
            switch outcome {
            case .success(let result):
                if isTargetStillCurrent {
                    self.profileModsRevision = result.revision
                    self.profileLoadOrder = result.loadOrder
                    self.applyUpdatedLoadOrder(result.loadOrder)
                    for changedID in result.changedPackages {
                        if let idx = self.profileMods.firstIndex(where: { $0.packageID == changedID }) {
                            self.profileMods[idx].enabled = enabled
                        }
                    }
                    self.syncActiveProfileModCounts(profileID: profileID, revision: result.revision)
                    self.profileModsStatusMessage = self.bulkToggleStatusMessage(for: result, enabled: enabled)
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let error):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = error.localizedDescription
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            }
            self.refreshActivity()
        }
    }

    func bulkRemoveProfileMods(_ packageIDs: Set<String>) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              let expectedRevision = profileModsRevision,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              pendingModToggleIDs.isEmpty,
              let bridge else {
            return
        }
        let targetIDs = profileMods
            .filter { packageIDs.contains($0.packageID) }
            .map(\.packageID)
        guard !targetIDs.isEmpty else { return }

        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil

        Task { [weak self] in
            let outcome: Result<BulkProfileModsResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.bulkProfileMods(
                        profileID: profileID,
                        action: .remove,
                        packageIDs: targetIDs,
                        expectedRevision: expectedRevision,
                        cascade: false,
                        confirmed: true
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.profileModMutationIsRunning = false
            let isTargetStillCurrent = self.activeProfile?.id == profileID && self.profileModsProfileID == profileID
            switch outcome {
            case .success(let result):
                if isTargetStillCurrent {
                    self.profileModsRevision = result.revision
                    self.profileLoadOrder = result.loadOrder
                    if !result.skipped.isEmpty {
                        let skippedNames = result.skipped.keys.sorted().formatted(.list(type: .and))
                        self.profileModsStatusMessage = waypointString(
                            "mods.bulk_removed_skipped",
                            result.changedPackages.count.formatted(),
                            skippedNames
                        )
                    } else {
                        self.profileModsStatusMessage = waypointString(
                            "mods.bulk_removed_count",
                            result.changedPackages.count.formatted()
                        )
                    }
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let error):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = error.localizedDescription
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            }
            self.refreshActivity()
        }
    }

    func reorderProfileMod(_ packageID: String, delta: Int) {
        guard let currentIndex = profileLoadOrder.firstIndex(of: packageID) else {
            return
        }
        let targetIndex = currentIndex + delta
        guard profileLoadOrder.indices.contains(targetIndex), targetIndex != currentIndex else {
            return
        }
        reorderProfileMod(packageID: packageID, toIndex: targetIndex)
    }

    func reorderProfileMod(packageID: String, toIndex targetIndex: Int) {
        guard let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              let expectedRevision = profileModsRevision,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              pendingModToggleIDs.isEmpty,
              let bridge,
              let currentIndex = profileLoadOrder.firstIndex(of: packageID) else {
            return
        }
        let clampedTarget = max(0, min(targetIndex, profileLoadOrder.count - 1))
        guard clampedTarget != currentIndex else { return }

        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil

        Task { [weak self] in
            let result: Result<ReorderModResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.reorderProfileMod(
                        profileID: profileID,
                        packageID: packageID,
                        targetIndex: clampedTarget,
                        expectedRevision: expectedRevision
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.profileModMutationIsRunning = false
            let isTargetStillCurrent = self.activeProfile?.id == profileID && self.profileModsProfileID == profileID
            switch result {
            case .success(let reordered):
                if isTargetStillCurrent {
                    self.profileModsRevision = reordered.revision
                    self.profileLoadOrder = reordered.loadOrder
                    self.applyUpdatedLoadOrder(reordered.loadOrder)
                    self.syncActiveProfileModCounts(profileID: profileID, revision: reordered.revision)
                    self.profileModsStatusMessage = waypointString(
                        "mods.load_order_moved",
                        packageID,
                        (clampedTarget + 1).formatted()
                    )
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let error):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = error.localizedDescription
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            }
            self.refreshActivity()
        }
    }

    func fixDisabledDependencies(for issue: ProfileHealthIssue) {
        guard issue.fixableAction == "enable-dependencies",
              !issue.relatedPackages.isEmpty,
              let profileID = profileModsProfileID,
              activeProfile?.id == profileID,
              let expectedRevision = profileModsRevision,
              !profileModsIsLoading,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              pendingModToggleIDs.isEmpty,
              let bridge else {
            return
        }
        let dependenciesToEnable = issue.relatedPackages
        profileModMutationIsRunning = true
        profileModsStatusMessage = waypointString("mods.mod_saving")
        profileModsErrorMessage = nil
        profileModsOperationErrorMessage = nil

        Task { [weak self] in
            let outcome: Result<BulkProfileModsResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.bulkProfileMods(
                        profileID: profileID,
                        action: .enable,
                        packageIDs: dependenciesToEnable,
                        expectedRevision: expectedRevision,
                        cascade: true,
                        confirmed: false
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.profileModMutationIsRunning = false
            let isTargetStillCurrent = self.activeProfile?.id == profileID && self.profileModsProfileID == profileID
            switch outcome {
            case .success(let result):
                if isTargetStillCurrent {
                    self.profileModsRevision = result.revision
                    self.profileLoadOrder = result.loadOrder
                    self.applyUpdatedLoadOrder(result.loadOrder)
                    for changedID in result.changedPackages {
                        if let idx = self.profileMods.firstIndex(where: { $0.packageID == changedID }) {
                            self.profileMods[idx].enabled = true
                        }
                    }
                    self.syncActiveProfileModCounts(profileID: profileID, revision: result.revision)
                    self.profileModsStatusMessage = self.bulkToggleStatusMessage(for: result, enabled: true)
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let error):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = error.localizedDescription
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            }
            self.refreshActivity()
        }
    }

    private func bulkToggleStatusMessage(
        for result: BulkProfileModsResult,
        enabled: Bool
    ) -> String {
        guard !result.skipped.isEmpty else {
            return waypointString(
                enabled ? "mods.bulk_enabled_count" : "mods.bulk_disabled_count",
                result.changedPackages.count.formatted()
            )
        }
        let skippedNames = result.skipped.keys.sorted().formatted(.list(type: .and))
        let reasons = Set(result.skipped.values)
        let key: String
        if reasons.count == 1, let onlyReason = reasons.first {
            switch onlyReason {
            case "missing-dependency":
                key = "mods.bulk_skipped_missing_dependencies"
            case "dependency-cycle":
                key = "mods.bulk_skipped_dependency_cycle"
            case "dependency-disabled":
                key = "mods.bulk_skipped_dependency_disabled"
            case "required-by-dependent":
                key = "mods.bulk_skipped_required_by_dependent"
            default:
                key = "mods.bulk_skipped_generic"
            }
        } else {
            key = "mods.bulk_skipped_generic"
        }
        return waypointString(
            key,
            result.changedPackages.count.formatted(),
            skippedNames
        )
    }

    func listProfileConfigFiles(
        profileID: String,
        packageID: String,
        includeInstallationConfigs: Bool = true
    ) async throws -> ProfileConfigFilesSnapshot {
        guard let bridge else { throw CoreBridgeError.unavailable }
        return try await Task.detached(priority: .userInitiated) {
            try bridge.listProfileConfigFiles(
                profileID: profileID,
                packageID: packageID,
                includeInstallationConfigs: includeInstallationConfigs
            )
        }.value
    }

    func saveProfileConfigFile(
        profileID: String,
        packageID: String,
        relativePath: String,
        edits: [String: String],
        rawText: String?,
        expectedRevision: UInt64,
        syncToInstallation: Bool = false
    ) async throws -> ProfileConfigFileSaveResult {
        guard let bridge else { throw CoreBridgeError.unavailable }
        do {
            let saved = try await Task.detached(priority: .userInitiated) {
                try bridge.saveProfileConfigFile(
                    profileID: profileID,
                    packageID: packageID,
                    relativePath: relativePath,
                    edits: edits,
                    rawText: rawText,
                    expectedRevision: expectedRevision,
                    syncToInstallation: syncToInstallation
                )
            }.value
            let isTargetStillCurrent = activeProfile?.id == profileID && profileModsProfileID == profileID
            if isTargetStillCurrent {
                profileModsRevision = saved.revision
                syncActiveProfileModCounts(profileID: profileID, revision: saved.revision)
                profileModsStatusMessage = waypointString(
                    saved.syncedToInstallation ? "configuration.saved_and_synced" : "configuration.saved"
                )
                profileModsOperationErrorMessage = nil
            }
            refresh(loadProfileMods: false)
            loadProfileModsIfNeeded(force: true)
            refreshActivity()
            return saved
        } catch {
            let isTargetStillCurrent = activeProfile?.id == profileID && profileModsProfileID == profileID
            if isTargetStillCurrent {
                profileModsOperationErrorMessage = error.localizedDescription
                profileModsStatusMessage = waypointString("mods.mod_operation_failed")
            }
            refresh(loadProfileMods: false)
            loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            refreshActivity()
            throw error
        }
    }

    func resetProfileConfigFile(
        profileID: String,
        packageID: String,
        relativePath: String,
        expectedRevision: UInt64
    ) async throws -> ProfileConfigFileSaveResult {
        guard let bridge else { throw CoreBridgeError.unavailable }
        do {
            let reset = try await Task.detached(priority: .userInitiated) {
                try bridge.resetProfileConfigFile(
                    profileID: profileID,
                    packageID: packageID,
                    relativePath: relativePath,
                    expectedRevision: expectedRevision
                )
            }.value
            let isTargetStillCurrent = activeProfile?.id == profileID && profileModsProfileID == profileID
            if isTargetStillCurrent {
                profileModsRevision = reset.revision
                syncActiveProfileModCounts(profileID: profileID, revision: reset.revision)
                profileModsStatusMessage = waypointString("configuration.override_cleared")
                profileModsOperationErrorMessage = nil
            }
            refresh(loadProfileMods: false)
            loadProfileModsIfNeeded(force: true)
            refreshActivity()
            return reset
        } catch {
            let isTargetStillCurrent = activeProfile?.id == profileID && profileModsProfileID == profileID
            if isTargetStillCurrent {
                profileModsOperationErrorMessage = error.localizedDescription
                profileModsStatusMessage = waypointString("mods.mod_operation_failed")
            }
            refresh(loadProfileMods: false)
            loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            refreshActivity()
            throw error
        }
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
        var hadSuccess = false
        var hadConflictImpact = false
        while !modToggleQueue.isEmpty {
            let request = modToggleQueue.removeFirst()
            let requestAffectedConflicts = !profileFileConflicts.isEmpty
                || request.previousStates.contains { state in
                    (profileMods.first(where: { $0.packageID == state.packageID })?.conflictCount ?? 0) > 0
                }
            guard activeProfile?.id == request.profileID,
                  profileModsProfileID == request.profileID,
                  let expectedRevision = profileModsRevision,
                  let bridge else {
                rollbackQueuedToggles(forProfileID: request.profileID)
                rollbackPendingToggle(request)
                needsProfileModsReloadAfterToggles = true
                continue
            }
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    return ProfileModToggleTaskResult.updated(try bridge.setProfileModEnabled(
                        profileID: request.profileID,
                        packageID: request.packageID,
                        enabled: request.desiredEnabled,
                        expectedRevision: expectedRevision,
                        cascade: request.cascade
                    ))
                } catch {
                    return ProfileModToggleTaskResult.failure(error.localizedDescription)
                }
            }.value

            guard activeProfile?.id == request.profileID,
                  profileModsProfileID == request.profileID else {
                rollbackQueuedToggles(forProfileID: request.profileID)
                releasePendingToggleIDs(for: request)
                needsProfileModsReloadAfterToggles = true
                continue
            }
            releasePendingToggleIDs(for: request)

            switch result {
            case .updated(let toggleResult):
                hadSuccess = true
                if requestAffectedConflicts {
                    hadConflictImpact = true
                }
                profileModsRevision = toggleResult.revision
                profileLoadOrder = toggleResult.loadOrder
                for affectedID in toggleResult.affectedPackages {
                    if let index = profileMods.firstIndex(where: { $0.packageID == affectedID }) {
                        profileMods[index].enabled = toggleResult.enabled
                    }
                }
                if let index = profileMods.firstIndex(where: { $0.packageID == request.packageID }) {
                    profileMods[index].enabled = toggleResult.enabled
                }
                applyUpdatedLoadOrder(toggleResult.loadOrder)
                syncActiveProfileModCounts(profileID: request.profileID, revision: toggleResult.revision)
                if var review = localPackageReview, review.profileID == request.profileID {
                    review.expectedRevision = toggleResult.revision
                    localPackageReview = review
                }
                if toggleResult.affectedPackages.count > 1 {
                    profileModsStatusMessage = waypointString(
                        toggleResult.enabled ? "mods.bulk_enabled_count" : "mods.bulk_disabled_count",
                        toggleResult.affectedPackages.count.formatted()
                    )
                } else {
                    profileModsStatusMessage = waypointString(
                        toggleResult.enabled ? "mods.mod_enabled" : "mods.mod_disabled",
                        request.packageID
                    )
                }
                profileModsErrorMessage = nil
            case .failure(let message):
                hadFailure = true
                rollbackQueuedToggles(forProfileID: request.profileID)
                rollbackPendingToggle(request)
                profileModsOperationErrorMessage = message
                profileModsStatusMessage = waypointString("mods.mod_operation_failed")
            }
        }

        let shouldReload = hadFailure || hadSuccess || hadConflictImpact || needsProfileModsReloadAfterToggles
        needsProfileModsReloadAfterToggles = false
        if shouldReload {
            refresh(loadProfileMods: false)
            loadProfileModsIfNeeded(force: true, preserveOperationError: hadFailure)
        }
    }

    private func releasePendingToggleIDs(for request: PendingModToggleRequest) {
        let stillQueued = Set(modToggleQueue.flatMap { queued in
            queued.previousStates.map(\.packageID) + [queued.packageID]
        })
        for state in request.previousStates where !stillQueued.contains(state.packageID) {
            pendingModToggleIDs.remove(state.packageID)
        }
        if !stillQueued.contains(request.packageID) {
            pendingModToggleIDs.remove(request.packageID)
        }
    }

    private func rollbackPendingToggle(_ request: PendingModToggleRequest) {
        releasePendingToggleIDs(for: request)
        guard profileModsProfileID == request.profileID else { return }
        var revertedAny = false
        for state in request.previousStates {
            if let index = profileMods.firstIndex(where: { $0.packageID == state.packageID }) {
                profileMods[index].enabled = state.previousEnabled
                revertedAny = true
            }
        }
        if revertedAny {
            syncActiveProfileModCounts(profileID: request.profileID)
        }
    }

    private func rollbackQueuedToggles(forProfileID profileID: String) {
        var remaining: [PendingModToggleRequest] = []
        remaining.reserveCapacity(modToggleQueue.count)
        var toRollback: [PendingModToggleRequest] = []
        for queued in modToggleQueue {
            if queued.profileID == profileID {
                toRollback.append(queued)
            } else {
                remaining.append(queued)
            }
        }
        modToggleQueue = remaining
        var revertedAny = false
        for queued in toRollback.reversed() {
            releasePendingToggleIDs(for: queued)
            if profileModsProfileID == profileID {
                for state in queued.previousStates {
                    if let index = profileMods.firstIndex(where: { $0.packageID == state.packageID }) {
                        profileMods[index].enabled = state.previousEnabled
                        revertedAny = true
                    }
                }
            }
        }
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
            let isTargetStillCurrent = self.activeProfile?.id == profileID && self.profileModsProfileID == profileID
            switch result {
            case .saved:
                if isTargetStillCurrent {
                    self.profileModsStatusMessage = waypointString(
                        configurationJSON == nil ? "configuration.override_cleared" : "configuration.saved"
                    )
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                completion(true)
            case .failure(let message):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = message
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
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
            let targetProfileID = command.profileID
            let isTargetStillCurrent = self.activeProfile?.id == targetProfileID
                && self.profileModsProfileID == targetProfileID
            switch result {
            case .updated:
                if isTargetStillCurrent {
                    self.profileModsStatusMessage = success
                    self.profileModsErrorMessage = nil
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .removed(let removal):
                if isTargetStillCurrent {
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
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let message):
                if isTargetStillCurrent {
                    self.profileModsOperationErrorMessage = message
                    self.profileModsStatusMessage = waypointString("mods.mod_operation_failed")
                }
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true, preserveOperationError: isTargetStillCurrent)
            }
            self.refreshActivity()
        }
    }
}
