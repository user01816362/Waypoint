import Foundation

extension ShellModel {
    var shouldPollDownloads: Bool {
        appUpdateStageInProgress
            || catalogPackageDownloadIsRunning
            || profileUpdateIsRunning
            || !downloads.isEmpty
    }

    var availableProfileModUpdates: [ProfileModSummary] {
        guard profileModsProfileID == activeProfile?.id else { return [] }
        return profileMods.filter { $0.updateCandidate?.status == .available }
    }

    var canStartProfileModUpdates: Bool {
        guard let profile = activeProfile,
              profileModsProfileID == profile.id,
              profileModsRevision == profile.revision,
              !profileModsIsLoading,
              profileModsErrorMessage == nil,
              !profileModMutationIsRunning,
              pendingModToggleIDs.isEmpty,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              profileModUpdateReview == nil,
              !catalogPackageDownloadIsRunning,
              !localPackageImportIsRunning,
              !profileFolderSyncIsRunning else {
            return false
        }
        return true
    }

    var appUpdateStatusSymbol: String {
        if appUpdateErrorMessage != nil { return "exclamationmark.triangle" }
        if appUpdateCheckInProgress || appUpdateStageInProgress { return "arrow.triangle.2.circlepath" }
        if stagedAppUpdate != nil { return "checkmark.shield" }
        if availableAppUpdate != nil { return "arrow.down.app" }
        return "checkmark.circle"
    }

    var automaticUpdateStagingEnabled: Bool { savedDownloadUpdates }

    nonisolated static func parseActivityEntries(from rows: [[String: Any]]) -> [ActivityEntry] {
        var counts: [String: Int] = [:]
        var chronological: [ActivityEntry] = []
        chronological.reserveCapacity(rows.count)
        for row in rows.reversed() {
            guard let timestamp = CoreBridge.nonnegativeUInt64(row["timestamp_unix_millis"]),
                  let code = row["code"] as? String,
                  let component = row["component"] as? String,
                  let level = row["level"] as? String else { continue }
            let baseKey = "\(timestamp)-\(component)-\(code)-\(level)"
            let occurrence = counts[baseKey, default: 0]
            counts[baseKey] = occurrence + 1
            chronological.append(ActivityEntry(
                id: "\(baseKey)-\(occurrence)",
                timestampUnixMillis: timestamp,
                code: code,
                component: component,
                level: level
            ))
        }
        return chronological.reversed()
    }

    nonisolated static func parseDownloads(from result: [String: Any]) -> [Download]? {
        guard let rows = result["downloads"] as? [[String: Any]] else { return nil }
        return rows.compactMap { row in
            guard let id = CoreBridge.nonnegativeUInt64(row["id"]),
                  let completed = CoreBridge.numericValue(row["completed_bytes"])?.int64Value,
                  let total = CoreBridge.numericValue(row["total_bytes"])?.int64Value,
                  let cancelling = row["cancel_requested"] as? Bool else { return nil }
            return Download(
                id: id,
                manager: row["kind"] as? String == "manager",
                completed: completed,
                total: total,
                cancelling: cancelling
            )
        }
    }

    // MARK: - Staged Update Recovery

    func refreshStagedUpdates() {
        guard !stagedUpdatesIsLoading, let bridge else { return }
        stagedUpdatesIsLoading = true
        stagedUpdateRecoveryError = nil
        Task { [weak self] in
            let result: Result<[String], Error> = await Task.detached(priority: .utility) {
                do {
                    return .success(try bridge.listStagedUpdates())
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.stagedUpdatesIsLoading = false
            switch result {
            case .success(let tags):
                self.stagedUpdateTags = tags
            case .failure(let error):
                self.stagedUpdateRecoveryError = error.localizedDescription
            }
        }
    }

    func recoverStagedUpdate(tag: String) {
        guard !stagedUpdateRecoveryInProgress, let bridge else { return }
        stagedUpdateRecoveryInProgress = true
        stagedUpdateRecoveryError = nil
        stagedUpdateRecoveryMessage = waypointString("settings.staged_recovering", tag)
        Task { [weak self] in
            let result: Result<StagedAppUpdate, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.recoverStagedUpdate(tag: tag))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.stagedUpdateRecoveryInProgress = false
            switch result {
            case .success(let recovered):
                self.stagedAppUpdate = recovered
                self.stagedUpdateRecoveryMessage = waypointString("settings.staged_recovered", recovered.tag)
                self.stagedUpdateRecoveryError = nil
                self.refreshStagedUpdates()
                self.refreshActivity()
            case .failure(let error):
                self.stagedUpdateRecoveryMessage = ""
                self.stagedUpdateRecoveryError = error.localizedDescription
                self.refreshStagedUpdates()
                self.refreshActivity()
            }
        }
    }

    // MARK: - Storage Cleanup (Unused Packages)

    func scanUnusedPackages(preserveStatusMessage: Bool = false) {
        guard !unusedPackagesIsLoading, !unusedPackagesIsPruning else { return }
        guard let bridge else {
            storageCleanupErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let includeHistory = includeHistoryRetainedUnused
        unusedPackagesIsLoading = true
        if !preserveStatusMessage {
            storageCleanupErrorMessage = nil
            storageCleanupStatusMessage = waypointString("settings.storage_scanning")
        }
        Task { [weak self] in
            let result: Result<UnusedPackagesSnapshot, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.listUnusedPackages(includeHistoryRetained: includeHistory))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.unusedPackagesIsLoading = false
            guard self.includeHistoryRetainedUnused == includeHistory else { return }
            switch result {
            case .success(let snapshot):
                self.unusedPackagesSnapshot = snapshot
                if !preserveStatusMessage {
                    if snapshot.packages.isEmpty {
                        self.storageCleanupStatusMessage = waypointString("settings.storage_none_unused")
                    } else {
                        let reclaimableText = ByteCountFormatter.string(
                            fromByteCount: Int64(clamping: snapshot.totalReclaimableBytes),
                            countStyle: .file
                        )
                        self.storageCleanupStatusMessage = waypointString(
                            "settings.storage_scan_summary",
                            snapshot.packages.count.formatted(),
                            reclaimableText
                        )
                    }
                    self.storageCleanupErrorMessage = nil
                }
            case .failure(let error):
                if !preserveStatusMessage {
                    self.storageCleanupStatusMessage = ""
                    self.storageCleanupErrorMessage = error.localizedDescription
                }
            }
        }
    }

    func pruneUnusedPackages() {
        guard !unusedPackagesIsLoading,
              !unusedPackagesIsPruning,
              let snapshot = unusedPackagesSnapshot,
              !snapshot.packages.isEmpty else {
            return
        }
        guard let bridge else {
            storageCleanupErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let targets = snapshot.packages
        let includeHistory = includeHistoryRetainedUnused
        unusedPackagesIsPruning = true
        storageCleanupErrorMessage = nil
        storageCleanupStatusMessage = waypointString("settings.storage_pruning")
        Task { [weak self] in
            let result: Result<PruneUnusedPackagesResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.pruneUnusedPackages(
                        targets,
                        includeHistoryRetained: includeHistory
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.unusedPackagesIsPruning = false
            switch result {
            case .success(let outcome):
                let reclaimedText = ByteCountFormatter.string(
                    fromByteCount: Int64(clamping: outcome.reclaimedBytes),
                    countStyle: .file
                )
                let baseSummary = waypointString(
                    "settings.storage_pruned_summary",
                    outcome.removedCount.formatted(),
                    reclaimedText
                )
                if outcome.skippedReferencedCount > 0 {
                    let referencedNote = waypointString(
                        "settings.storage_pruned_skipped_referenced",
                        outcome.skippedReferencedCount.formatted()
                    )
                    self.storageCleanupStatusMessage = waypointString(
                        "settings.storage_pruned_with_details",
                        baseSummary,
                        referencedNote
                    )
                } else {
                    self.storageCleanupStatusMessage = baseSummary
                }

                var warningDetails: [String] = []
                if outcome.skippedModifiedCount > 0 {
                    warningDetails.append(waypointString(
                        "settings.storage_pruned_skipped_modified",
                        outcome.skippedModifiedCount.formatted()
                    ))
                }
                if outcome.pendingRecoveryCount > 0 {
                    warningDetails.append(waypointString(
                        "settings.storage_pruned_pending_recovery",
                        outcome.pendingRecoveryCount.formatted()
                    ))
                }
                if warningDetails.isEmpty {
                    self.storageCleanupErrorMessage = nil
                } else {
                    self.storageCleanupErrorMessage = waypointString(
                        "settings.storage_pruned_warnings",
                        warningDetails.formatted(.list(type: .and))
                    )
                }
                self.scanUnusedPackages(preserveStatusMessage: true)
                self.refreshPackageRecovery()
                self.refreshActivity()
            case .failure(let error):
                self.storageCleanupStatusMessage = ""
                self.storageCleanupErrorMessage = error.localizedDescription
                self.scanUnusedPackages(preserveStatusMessage: true)
                self.refreshActivity()
            }
        }
    }
}
