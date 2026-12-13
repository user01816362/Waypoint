import Foundation

extension ShellModel {
    private func archiveRequest(_ command: [String: Any], url: URL) async throws -> [String: Any] {
        guard let bridge, !archiveBusy else { throw CoreBridgeError.unavailable }
        archiveBusy = true
        defer { archiveBusy = false }
        let input = try JSONSerialization.data(withJSONObject: command)
        let output = try await Task.detached(priority: .userInitiated) {
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let request = try JSONSerialization.jsonObject(with: input) as? [String: Any] else {
                throw CoreBridgeError.invalidResponse
            }
            return try JSONSerialization.data(withJSONObject: bridge.request(request))
        }.value
        guard let result = try JSONSerialization.jsonObject(with: output) as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        return result
    }

    func exportBundle(_ profile: ProfileSummary, selected: [String], to url: URL) async throws {
        _ = try await archiveRequest([
            "type": "export-profile-bundle", "profile_id": profile.id,
            "archive_path": url.path, "expected_revision": profile.revision, "selected": selected
        ], url: url)
        statusMessage = waypointString("status.profile_exported", url.lastPathComponent)
    }

    func previewBundle(_ url: URL) async {
        importReview = nil
        do {
            let result = try await archiveRequest([
                "type": "preview-profile-bundle", "archive_path": url.path
            ], url: url)
            guard let hash = result["sha256"] as? String,
                  let json = result["archive_json"] as? String,
                  let packages = result["packages"] as? [[String: Any]],
                  let bytes = result["total_bytes"] as? Int64,
                  let id = result["profile_id"] as? String,
                  let name = result["name"] as? String,
                  let source = ProfileTarget(jsonValue: result["source_target"]),
                  let target = ProfileTarget(jsonValue: result["target"]) else {
                throw CoreBridgeError.invalidResponse
            }
            let rows = try packages.map { package in
                guard let id = package["package_id"] as? String,
                      let version = package["version"] as? String else { throw CoreBridgeError.invalidResponse }
                return id + " · " + version
            }
            importReview = ProfileImportReview(
                id: id, name: name, existingRevision: result["existing_revision"] as? UInt64,
                sourceTarget: source, sourceTargetDisplayName: result["source_target_display_name"] as? String,
                target: target, targetDisplayName: result["target_display_name"] as? String,
                scopeChanged: source != target, archiveJSON: json, bundleURL: url, bundleHash: hash,
                bundleContents: ([ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)] + rows).joined(separator: "\n")
            )
        } catch { statusMessage = error.localizedDescription }
    }

    func previewImport(_ url: URL) {
        importReview = nil
        let hasAccess = url.startAccessingSecurityScopedResource()
        defer { if hasAccess { url.stopAccessingSecurityScopedResource() } }
        do {
            let values = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
            guard values.isRegularFile == true,
                  let fileSize = values.fileSize,
                  fileSize <= maximumProfileArchiveBytes else {
                throw CoreBridgeError.requestFailed(waypointString("error.profile_archive_size"))
            }
            let file = try FileHandle(forReadingFrom: url)
            var archiveData = Data()
            while archiveData.count <= maximumProfileArchiveBytes {
                let remaining = maximumProfileArchiveBytes + 1 - archiveData.count
                guard let chunk = try file.read(upToCount: remaining), !chunk.isEmpty else { break }
                archiveData.append(chunk)
            }
            try file.close()
            guard archiveData.count <= maximumProfileArchiveBytes else {
                throw CoreBridgeError.requestFailed(waypointString("error.profile_archive_size"))
            }
            guard let archiveJSON = String(data: archiveData, encoding: .utf8) else {
                throw CoreBridgeError.requestFailed(waypointString("error.invalid_profile_archive"))
            }
            guard let result = try bridge?.request([
                "type": "preview-profile-import",
                "archive_json": archiveJSON,
            ]) as? [String: Any],
            let id = result["profile_id"] as? String,
            let name = result["name"] as? String,
            let sourceTarget = ProfileTarget(jsonValue: result["source_target"]),
            let target = ProfileTarget(jsonValue: result["target"]) else {
                throw CoreBridgeError.invalidResponse
            }
            importReview = ProfileImportReview(
                id: id,
                name: name,
                existingRevision: result["existing_revision"] as? UInt64,
                sourceTarget: sourceTarget,
                sourceTargetDisplayName: result["source_target_display_name"] as? String,
                target: target,
                targetDisplayName: result["target_display_name"] as? String,
                scopeChanged: result["scope_changed"] as? Bool ?? false,
                archiveJSON: archiveJSON
            )
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    func commitImport(_ review: ProfileImportReview, resolution: [String: Any]) async -> Bool {
        var command = resolution
        if let url = review.bundleURL, let hash = review.bundleHash {
            command["type"] = "import-profile-bundle"
            command["expected_sha256"] = hash
            command["archive_path"] = url.path
            command["target"] = review.target.requestValue
            command["confirmed"] = true
            do {
                _ = try await archiveRequest(command, url: url)
                importReview = nil
                refresh()
                statusMessage = waypointString("status.profile_import_completed")
                return true
            } catch {
                statusMessage = error.localizedDescription
                return false
            }
        }
        command["archive_json"] = review.archiveJSON
        command["target"] = review.target.requestValue
        command["type"] = "commit-profile-import"
        let committed = perform(command, success: waypointString("status.profile_import_completed"))
        if committed {
            importReview = nil
        }
        return committed
    }

    func refreshImportReview(_ review: ProfileImportReview) -> ProfileImportReview? {
        guard review.bundleURL == nil else { return nil }
        do {
            guard let result = try bridge?.request([
                "type": "preview-profile-import",
                "archive_json": review.archiveJSON,
            ]) as? [String: Any],
            let id = result["profile_id"] as? String,
            let name = result["name"] as? String,
            let sourceTarget = ProfileTarget(jsonValue: result["source_target"]),
            let target = ProfileTarget(jsonValue: result["target"]) else {
                throw CoreBridgeError.invalidResponse
            }
            let refreshed = ProfileImportReview(
                id: id,
                name: name,
                existingRevision: result["existing_revision"] as? UInt64,
                sourceTarget: sourceTarget,
                sourceTargetDisplayName: result["source_target_display_name"] as? String,
                target: target,
                targetDisplayName: result["target_display_name"] as? String,
                scopeChanged: result["scope_changed"] as? Bool ?? false,
                archiveJSON: review.archiveJSON
            )
            importReview = refreshed
            statusMessage = waypointString("status.profile_import_review_updated")
            return refreshed
        } catch {
            statusMessage = error.localizedDescription
            return nil
        }
    }

    func loadHistory(for profile: ProfileSummary) {
        do {
            let result = try bridge?.request([
                "type": "list-profile-history",
                "profile_id": profile.id,
            ]) as? [[String: Any]] ?? []
            historyReview = result.compactMap { row in
                guard let revision = row["revision"] as? UInt64 else { return nil }
                return ProfileHistoryRecord(revision: revision, deleted: row["deleted"] as? Bool ?? false)
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    func restoreProfile(_ profile: ProfileSummary, revision: UInt64) -> Bool {
        perform([
            "type": "restore-profile",
            "profile_id": profile.id,
            "source_revision": revision,
            "expected_current_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("status.profile_restored", String(revision)))
    }
}
