import Foundation

extension CoreBridge {
    func listUnusedPackages(includeHistoryRetained: Bool) throws -> UnusedPackagesSnapshot {
        let result = try request([
            "type": "list-unused-packages",
            "include_history_retained": includeHistoryRetained,
        ])
        guard let payload = result as? [String: Any],
              let rawPackages = payload["packages"] as? [[String: Any]],
              let totalReclaimableBytes = Self.nonnegativeUInt64(payload["total_reclaimable_bytes"]),
              let totalStoredBytes = Self.nonnegativeUInt64(payload["total_stored_bytes"]),
              let totalStoredCount = Self.nonnegativeInt(payload["total_stored_count"]) else {
            throw CoreBridgeError.invalidResponse
        }
        let packages: [UnusedPackageSummary] = try rawPackages.map { row in
            guard let packageID = row["package_id"] as? String,
                  !packageID.isEmpty,
                  let version = row["version"] as? String,
                  !version.isEmpty,
                  let fileCount = Self.nonnegativeInt(row["file_count"]),
                  let totalBytes = Self.nonnegativeUInt64(row["total_bytes"]),
                  let retainedForHistory = row["retained_for_history"] as? Bool else {
                throw CoreBridgeError.invalidResponse
            }
            return UnusedPackageSummary(
                packageID: packageID,
                version: version,
                fileCount: fileCount,
                totalBytes: totalBytes,
                retainedForHistory: retainedForHistory
            )
        }
        return UnusedPackagesSnapshot(
            packages: packages,
            totalReclaimableBytes: totalReclaimableBytes,
            totalStoredBytes: totalStoredBytes,
            totalStoredCount: totalStoredCount
        )
    }

    func pruneUnusedPackages(
        _ packages: [UnusedPackageSummary],
        includeHistoryRetained: Bool
    ) throws -> PruneUnusedPackagesResult {
        let refs: [[String: Any]] = packages.map { item in
            [
                "package_id": item.packageID,
                "version": item.version,
            ]
        }
        let result = try request([
            "type": "prune-unused-packages",
            "packages": refs,
            "include_history_retained": includeHistoryRetained,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let removed = payload["removed"] as? [[String: Any]],
              let skippedReferenced = payload["skipped_referenced"] as? [[String: Any]],
              let skippedModified = payload["skipped_modified"] as? [[String: Any]],
              let pendingRecovery = payload["pending_recovery"] as? [[String: Any]],
              let reclaimedBytes = Self.nonnegativeUInt64(payload["reclaimed_bytes"]) else {
            throw CoreBridgeError.invalidResponse
        }
        return PruneUnusedPackagesResult(
            removedCount: removed.count,
            skippedReferencedCount: skippedReferenced.count,
            skippedModifiedCount: skippedModified.count,
            pendingRecoveryCount: pendingRecovery.count,
            reclaimedBytes: reclaimedBytes
        )
    }
}
