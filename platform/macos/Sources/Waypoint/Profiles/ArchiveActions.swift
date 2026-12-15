import AppKit
import Foundation

extension ShellModel {
    func copyProfileShareCode(_ profile: ProfileSummary) {
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return
        }
        let profileID = profile.id
        let profileName = profile.name
        Task { [weak self] in
            let result: Result<String, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.exportProfileCode(profileID: profileID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            switch result {
            case .success(let code):
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(code, forType: .string)
                self.statusMessage = waypointString("profile.share_code_copied", profileName)
            case .failure(let error):
                self.statusMessage = error.localizedDescription
            }
        }
    }

    func previewProfileShareCode(_ rawCode: String) async throws -> ProfileCodePreview {
        guard let bridge else { throw CoreBridgeError.unavailable }
        let trimmed = rawCode.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw CoreBridgeError.requestFailed(waypointString("profile.share_code_empty"))
        }
        return try await Task.detached(priority: .userInitiated) {
            try bridge.previewProfileCode(code: trimmed)
        }.value
    }

    func commitProfileShareCode(
        _ preview: ProfileCodePreview,
        resolution: ProfileImportResolution
    ) async throws -> ProfileCodeCommitResult {
        guard let bridge, !archiveBusy else { throw CoreBridgeError.unavailable }
        archiveBusy = true
        defer { archiveBusy = false }
        let code = preview.code
        let target = preview.target
        let committed = try await Task.detached(priority: .userInitiated) {
            try bridge.commitProfileCode(code: code, resolution: resolution, target: target)
        }.value
        await refreshAsync()
        statusMessage = waypointString("profile.share_code_imported", committed.name)
        return committed
    }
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

    func previewImport(_ url: URL) async {
        importReview = nil
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return
        }
        let sizeError = waypointString("error.profile_archive_size")
        let invalidError = waypointString("error.invalid_profile_archive")
        let access = SecurityScopedFileAccess(url: url)
        defer { access.stop() }
        let result: Result<ProfileImportReview, Error> = await Task.detached(priority: .userInitiated) {
            do {
                let values = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
                guard values.isRegularFile == true,
                      let fileSize = values.fileSize,
                      fileSize <= maximumProfileArchiveBytes else {
                    throw CoreBridgeError.requestFailed(sizeError)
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
                    throw CoreBridgeError.requestFailed(sizeError)
                }
                guard let archiveJSON = String(data: archiveData, encoding: .utf8) else {
                    throw CoreBridgeError.requestFailed(invalidError)
                }
                guard let payload = try bridge.request([
                    "type": "preview-profile-import",
                    "archive_json": archiveJSON,
                ]) as? [String: Any],
                let id = payload["profile_id"] as? String,
                let name = payload["name"] as? String,
                let sourceTarget = ProfileTarget(jsonValue: payload["source_target"]),
                let target = ProfileTarget(jsonValue: payload["target"]) else {
                    throw CoreBridgeError.invalidResponse
                }
                return .success(ProfileImportReview(
                    id: id,
                    name: name,
                    existingRevision: CoreBridge.nonnegativeUInt64(payload["existing_revision"]),
                    sourceTarget: sourceTarget,
                    sourceTargetDisplayName: payload["source_target_display_name"] as? String,
                    target: target,
                    targetDisplayName: payload["target_display_name"] as? String,
                    scopeChanged: payload["scope_changed"] as? Bool ?? false,
                    archiveJSON: archiveJSON
                ))
            } catch {
                return .failure(error)
            }
        }.value
        switch result {
        case .success(let review):
            importReview = review
        case .failure(let error):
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
                await refreshAsync()
                statusMessage = waypointString("status.profile_import_completed")
                return true
            } catch {
                statusMessage = error.localizedDescription
                return false
            }
        }
        guard !archiveBusy else { return false }
        archiveBusy = true
        defer { archiveBusy = false }
        command["archive_json"] = review.archiveJSON
        command["target"] = review.target.requestValue
        command["type"] = "commit-profile-import"
        let committed = await performAsync(command, success: waypointString("status.profile_import_completed"))
        if committed {
            importReview = nil
        }
        return committed
    }

    func refreshImportReview(_ review: ProfileImportReview) async -> ProfileImportReview? {
        guard review.bundleURL == nil, let bridge else { return nil }
        let archiveJSON = review.archiveJSON
        let result: Result<ProfileImportReview, Error> = await Task.detached(priority: .userInitiated) {
            do {
                guard let payload = try bridge.request([
                    "type": "preview-profile-import",
                    "archive_json": archiveJSON,
                ]) as? [String: Any],
                let id = payload["profile_id"] as? String,
                let name = payload["name"] as? String,
                let sourceTarget = ProfileTarget(jsonValue: payload["source_target"]),
                let target = ProfileTarget(jsonValue: payload["target"]) else {
                    throw CoreBridgeError.invalidResponse
                }
                return .success(ProfileImportReview(
                    id: id,
                    name: name,
                    existingRevision: CoreBridge.nonnegativeUInt64(payload["existing_revision"]),
                    sourceTarget: sourceTarget,
                    sourceTargetDisplayName: payload["source_target_display_name"] as? String,
                    target: target,
                    targetDisplayName: payload["target_display_name"] as? String,
                    scopeChanged: payload["scope_changed"] as? Bool ?? false,
                    archiveJSON: archiveJSON
                ))
            } catch {
                return .failure(error)
            }
        }.value
        switch result {
        case .success(let refreshed):
            importReview = refreshed
            statusMessage = waypointString("status.profile_import_review_updated")
            return refreshed
        case .failure(let error):
            statusMessage = error.localizedDescription
            return nil
        }
    }

    func loadHistory(for profile: ProfileSummary) {
        guard let bridge else { return }
        let profileID = profile.id
        Task { [weak self] in
            let result: Result<[ProfileHistoryRecord], Error> = await Task.detached(priority: .userInitiated) {
                do {
                    let rows = try bridge.request([
                        "type": "list-profile-history",
                        "profile_id": profileID,
                    ]) as? [[String: Any]] ?? []
                    let records = rows.compactMap { row -> ProfileHistoryRecord? in
                        guard let revision = CoreBridge.nonnegativeUInt64(row["revision"]) else { return nil }
                        return ProfileHistoryRecord(revision: revision, deleted: row["deleted"] as? Bool ?? false)
                    }
                    return .success(records)
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            switch result {
            case .success(let records):
                self.historyReview = records
            case .failure(let error):
                self.statusMessage = error.localizedDescription
            }
        }
    }

    @discardableResult
    func restoreProfile(_ profile: ProfileSummary, revision: UInt64) async -> Bool {
        guard !archiveBusy else { return false }
        archiveBusy = true
        defer { archiveBusy = false }
        return await performAsync([
            "type": "restore-profile",
            "profile_id": profile.id,
            "source_revision": revision,
            "expected_current_revision": profile.revision,
            "confirmed": true,
        ], success: waypointString("status.profile_restored", String(revision)))
    }
}
