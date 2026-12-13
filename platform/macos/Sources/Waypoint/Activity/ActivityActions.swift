import Foundation

extension ShellModel {
    func refreshDownloads(cancel id: UInt64? = nil) {
        guard let bridge else { return }
        do {
            var command: [String: Any] = ["type": "list-downloads"]
            if let id { command = ["type": "cancel-download", "id": id] }
            guard let result = try bridge.request(command) as? [String: Any],
                  let rows = result["downloads"] as? [[String: Any]] else { return }
            downloads = rows.compactMap { row in
                guard let id = row["id"] as? UInt64,
                      let completed = row["completed_bytes"] as? Int64,
                      let total = row["total_bytes"] as? Int64,
                      let cancelling = row["cancel_requested"] as? Bool else { return nil }
                return Download(id: id, manager: row["kind"] as? String == "manager",
                                completed: completed, total: total, cancelling: cancelling)
            }
        } catch { statusMessage = error.localizedDescription }
    }

    func clearRecentActivity() {
        do {
            _ = try bridge?.request(["type": "clear-recent-activity"])
            recentActivity.removeAll()
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    func refreshActivity() {
        do {
            guard let rows = try bridge?.request([
                "type": "list-recent-activity",
                "limit": 100,
            ]) as? [[String: Any]] else {
                throw CoreBridgeError.invalidResponse
            }
            recentActivity = rows.enumerated().compactMap { index, row in
                guard let timestamp = (row["timestamp_unix_millis"] as? NSNumber)?.uint64Value,
                      let code = row["code"] as? String,
                      let component = row["component"] as? String,
                      let level = row["level"] as? String else { return nil }
                return ActivityEntry(
                    id: "\(timestamp)-\(index)",
                    timestampUnixMillis: timestamp,
                    code: code,
                    component: component,
                    level: level
                )
            }
        } catch {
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
        completion: @escaping (PackageRecoveryOperation?) -> Void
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
