import Foundation

extension ShellModel {
    func refreshDownloads(cancel id: UInt64? = nil) {
        Task { [weak self] in
            await self?.refreshDownloadsAsync(cancel: id)
        }
    }

    func refreshDownloadsAsync(cancel id: UInt64? = nil) async {
        guard let bridge else { return }
        let result: Result<[Download]?, Error> = await Task.detached(priority: .userInitiated) {
            do {
                let command: [String: Any]
                if let id {
                    command = ["type": "cancel-download", "id": id]
                } else {
                    command = ["type": "list-downloads"]
                }
                guard let payload = try bridge.request(command) as? [String: Any] else {
                    return .success(nil)
                }
                return .success(ShellModel.parseDownloads(from: payload))
            } catch {
                return .failure(error)
            }
        }.value
        switch result {
        case .success(let parsed):
            if let parsed {
                downloads = parsed
            }
        case .failure(let error):
            statusMessage = error.localizedDescription
        }
    }

    func clearRecentActivity() {
        guard let bridge else { return }
        Task { [weak self] in
            let errorMessage: String? = await Task.detached(priority: .userInitiated) {
                do {
                    _ = try bridge.request(["type": "clear-recent-activity"])
                    return nil
                } catch {
                    return error.localizedDescription
                }
            }.value
            guard let self else { return }
            if let errorMessage {
                self.statusMessage = errorMessage
            } else {
                self.recentActivity.removeAll()
            }
        }
    }

    func refreshActivity() {
        Task { [weak self] in
            await self?.refreshActivityAsync()
        }
    }

    func refreshActivityAsync() async {
        guard let bridge else { return }
        let result: Result<[ActivityEntry], Error> = await Task.detached(priority: .userInitiated) {
            do {
                guard let rows = try bridge.request([
                    "type": "list-recent-activity",
                    "limit": 100,
                ]) as? [[String: Any]] else {
                    throw CoreBridgeError.invalidResponse
                }
                return .success(ShellModel.parseActivityEntries(from: rows))
            } catch {
                return .failure(error)
            }
        }.value
        switch result {
        case .success(let entries):
            recentActivity = entries
        case .failure(let error):
            statusMessage = error.localizedDescription
        }
    }

    func refreshPackageRecovery() {
        guard let bridge else {
            packageRecoveryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        guard !packageRecoveryIsLoading, !packageRecoveryIsRunning else { return }
        packageRecoveryIsLoading = true
        packageRecoveryErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    guard let rows = try bridge.request(["type": "list-package-recovery"]) as? [[String: Any]] else {
                        throw CoreBridgeError.invalidResponse
                    }
                    let operations = rows.compactMap(PackageRecoveryOperation.parse)
                    guard operations.count == rows.count else {
                        throw CoreBridgeError.invalidResponse
                    }
                    return PackageRecoveryTaskResult.listed(operations)
                } catch {
                    return PackageRecoveryTaskResult.failed(error.localizedDescription)
                }
            }.value
            self.packageRecoveryIsLoading = false
            switch result {
            case .listed(let operations):
                self.packageRecoveryOperations = operations
                self.packageRecoveryStatusMessage = operations.isEmpty
                    ? waypointString("recovery.empty")
                    : waypointString("recovery.pending_count", String(operations.count))
                self.packageRecoveryErrorMessage = nil
            case .failed(let message):
                self.packageRecoveryErrorMessage = message
            case .completed:
                break
            }
        }
    }

    func reviewPackageRecovery(
        _ operation: PackageRecoveryOperation,
        completion: @escaping @MainActor (PackageRecoveryOperation?) -> Void
    ) {
        guard let bridge else {
            packageRecoveryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        guard !packageRecoveryIsLoading, !packageRecoveryIsRunning else { return }
        packageRecoveryIsRunning = true
        packageRecoveryErrorMessage = nil
        packageRecoveryStatusMessage = waypointString("recovery.reviewing")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    guard let row = try bridge.request([
                        "type": "preview-package-recovery",
                        "operation_id": operation.id,
                    ]) as? [String: Any],
                    let preview = PackageRecoveryOperation.parse(row) else {
                        throw CoreBridgeError.invalidResponse
                    }
                    return PackageRecoveryPreviewResult.previewed(preview)
                } catch {
                    return PackageRecoveryPreviewResult.failed(error.localizedDescription)
                }
            }.value
            self.packageRecoveryIsRunning = false
            switch result {
            case .previewed(let preview):
                guard preview.kind == operation.kind,
                      preview.kind == "incomplete-staging"
                        || (preview.kind == "interrupted-uninstall" && preview.canRestore) else {
                    self.packageRecoveryErrorMessage = preview.reasonDescription
                        ?? waypointString("recovery.no_longer_available")
                    completion(nil)
                    self.refreshPackageRecovery()
                    return
                }
                completion(preview)
            case .failed(let message):
                self.packageRecoveryErrorMessage = message
                completion(nil)
                self.refreshPackageRecovery()
            }
        }
    }

    func resolvePackageRecovery(_ operation: PackageRecoveryOperation, restore: Bool) {
        guard let bridge else {
            packageRecoveryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        guard !packageRecoveryIsRunning else { return }
        packageRecoveryIsRunning = true
        packageRecoveryErrorMessage = nil
        Task {
            let operationID = operation.id
            let result = await Task.detached(priority: .utility) {
                do {
                    _ = try bridge.request([
                        "type": restore ? "restore-package-recovery" : "discard-package-recovery",
                        "operation_id": operationID,
                        "confirmed": true,
                    ])
                    return PackageRecoveryTaskResult.completed
                } catch {
                    return PackageRecoveryTaskResult.failed(error.localizedDescription)
                }
            }.value
            self.packageRecoveryIsRunning = false
            switch result {
            case .completed:
                self.packageRecoveryStatusMessage = waypointString(
                    restore ? "recovery.restore_complete" : "recovery.discard_complete"
                )
                self.refreshPackageRecovery()
                self.refreshActivity()
            case .failed(let message):
                self.packageRecoveryErrorMessage = message
                self.refreshPackageRecovery()
            case .listed:
                break
            }
        }
    }
}
