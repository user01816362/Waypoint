import Foundation

extension CoreBridge {
    func listProfileMods(profileID: String) throws -> ProfileModsSnapshot {
        let result = try request(["type": "list-profile-mods", "profile_id": profileID])
        guard let payload = result as? [String: Any],
              let resultProfileID = payload["profile_id"] as? String,
              let revision = (payload["revision"] as? NSNumber)?.uint64Value,
              let mods = payload["mods"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let parsedMods = try mods.map { mod -> ProfileModSummary in
            guard let packageID = mod["package_id"] as? String,
                  let version = mod["version"] as? String,
                  let enabled = mod["enabled"] as? Bool,
                  let sourceValue = mod["source"] as? [String: Any],
                  let kind = sourceValue["kind"] as? String,
                  let dependencies = mod["dependencies"] as? [String],
                  let pinValue = mod["pinned_version"],
                  let ignoreValue = mod["ignored_version"],
                  let rawOrder = mod["load_order_index"],
                  let hasConfigurationOverride = mod["has_config_override"] as? Bool,
                  let configurationJSON = mod["config_json"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            let source: ProfileModSource
            switch kind {
            case "local":
                guard let sha256 = sourceValue["sha256"] as? String,
                      Self.isSHA256(sha256),
                      let originalFilename = sourceValue["original_filename"] as? String else {
                    throw CoreBridgeError.invalidResponse
                }
                source = ProfileModSource(
                    kind: kind,
                    catalogID: nil,
                    sha256: sha256,
                    originalFilename: originalFilename
                )
            case "catalog":
                guard let catalogID = sourceValue["catalog_id"] as? String else {
                    throw CoreBridgeError.invalidResponse
                }
                source = ProfileModSource(
                    kind: kind,
                    catalogID: catalogID,
                    sha256: nil,
                    originalFilename: nil
                )
            default:
                throw CoreBridgeError.invalidResponse
            }
            let pinnedVersion = try Self.optionalString(pinValue)
            let ignoredVersion = try Self.optionalString(ignoreValue)
            guard let rawUpdateCandidate = mod["update_candidate"] else {
                throw CoreBridgeError.invalidResponse
            }
            let updateCandidate = try Self.profileModUpdateCandidate(
                from: rawUpdateCandidate,
                source: source,
                packageID: packageID,
                currentVersion: version
            )
            let loadOrderIndex = rawOrder is NSNull ? nil : Self.nonnegativeUInt64(rawOrder)
            guard rawOrder is NSNull || loadOrderIndex != nil else {
                throw CoreBridgeError.invalidResponse
            }
            let conflictCount = Self.nonnegativeInt(mod["conflict_count"]) ?? 0
            let conflictingPackages = mod["conflicting_packages"] as? [String] ?? []
            return ProfileModSummary(
                packageID: packageID,
                version: version,
                enabled: enabled,
                source: source,
                dependencies: dependencies,
                pinnedVersion: pinnedVersion,
                ignoredVersion: ignoredVersion,
                updateCandidate: updateCandidate,
                loadOrderIndex: loadOrderIndex,
                hasConfigurationOverride: hasConfigurationOverride,
                configurationJSON: configurationJSON,
                conflictCount: conflictCount,
                conflictingPackages: conflictingPackages
            )
        }
        guard Set(parsedMods.map(\.packageID)).count == parsedMods.count else {
            throw CoreBridgeError.invalidResponse
        }
        guard resultProfileID == profileID else { throw CoreBridgeError.invalidResponse }
        let loadOrder = payload["load_order"] as? [String] ?? []
        let rawConflicts = payload["file_conflicts"] as? [[String: Any]] ?? []
        let fileConflicts = try rawConflicts.map(Self.parseProfileFileConflict(from:))
        return ProfileModsSnapshot(
            profileID: resultProfileID,
            revision: revision,
            loadOrder: loadOrder,
            fileConflicts: fileConflicts,
            mods: parsedMods
        )
    }

    static func parseProfileFileConflict(from row: [String: Any]) throws -> ProfileFileConflict {
        guard let relativePath = row["relative_path"] as? String,
              !relativePath.isEmpty,
              let packages = row["packages"] as? [String],
              let winningPackageID = row["winning_package_id"] as? String,
              let identicalContent = row["identical_content"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        return ProfileFileConflict(
            relativePath: relativePath,
            packages: packages,
            winningPackageID: winningPackageID,
            identicalContent: identicalContent
        )
    }

    func analyzeProfileHealth(profileID: String) throws -> ProfileHealthReport {
        let result = try request([
            "type": "analyze-profile-health",
            "profile_id": profileID,
        ])
        return try Self.parseProfileHealthReport(from: result, expectedProfileID: profileID)
    }

    static func parseProfileHealthReport(
        from value: Any,
        expectedProfileID: String? = nil
    ) throws -> ProfileHealthReport {
        guard let payload = value as? [String: Any],
              let profileID = payload["profile_id"] as? String,
              !profileID.isEmpty,
              expectedProfileID == nil || profileID == expectedProfileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let statusRaw = payload["status"] as? String,
              let status = ProfileHealthStatus(rawValue: statusRaw),
              let errorCount = Self.nonnegativeInt(payload["error_count"]),
              let warningCount = Self.nonnegativeInt(payload["warning_count"]),
              let fileConflictCount = Self.nonnegativeInt(payload["file_conflict_count"]),
              let missingDependencyCount = Self.nonnegativeInt(payload["missing_dependency_count"]),
              let disabledDependencyCount = Self.nonnegativeInt(payload["disabled_dependency_count"]),
              let updateAvailableCount = Self.nonnegativeInt(payload["update_available_count"]),
              let rawIssues = payload["issues"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let issues: [ProfileHealthIssue] = try rawIssues.enumerated().map { index, row in
            guard let severity = row["severity"] as? String,
                  let code = row["code"] as? String,
                  let relatedPackages = row["related_packages"] as? [String],
                  let detail = row["detail"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            let packageID = row["package_id"] as? String
            let fixableAction = row["fixable_action"] as? String
            return ProfileHealthIssue(
                id: "\(index)-\(code)-\(packageID ?? "profile")",
                severity: severity,
                code: code,
                packageID: packageID,
                relatedPackages: relatedPackages,
                detail: detail,
                fixableAction: fixableAction
            )
        }
        return ProfileHealthReport(
            profileID: profileID,
            revision: revision,
            status: status,
            errorCount: errorCount,
            warningCount: warningCount,
            fileConflictCount: fileConflictCount,
            missingDependencyCount: missingDependencyCount,
            disabledDependencyCount: disabledDependencyCount,
            updateAvailableCount: updateAvailableCount,
            issues: issues
        )
    }

    func previewProfileModUpdates(
        profileID: String,
        profileName: String,
        expectedRevision: UInt64,
        candidates: [ProfileModUpdateCandidate],
        isBatch: Bool
    ) throws -> ProfileModUpdateReview {
        guard !candidates.isEmpty,
              candidates.count <= 4_096,
              Set(candidates.map(\.packageID)).count == candidates.count,
              candidates.allSatisfy({
                  $0.status == .available
                      && $0.candidateVersion != nil
                      && $0.planSHA256.map(Self.isSHA256) == true
              }) else {
            throw CoreBridgeError.invalidResponse
        }
        let updates: [[String: Any]] = try candidates.map { candidate in
            guard let candidateVersion = candidate.candidateVersion,
                  let planSHA256 = candidate.planSHA256 else {
                throw CoreBridgeError.invalidResponse
            }
            return [
                "catalog_id": candidate.catalogID,
                "package_id": candidate.packageID,
                "current_version": candidate.currentVersion,
                "candidate_version": candidateVersion,
                "expected_plan_sha256": planSHA256,
            ]
        }
        let result = try request([
            "type": "preview-profile-mod-updates",
            "profile_id": profileID,
            "expected_revision": expectedRevision,
            "updates": updates,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              revision == expectedRevision,
              let rows = payload["updates"] as? [[String: Any]],
              rows.count == candidates.count else {
            throw CoreBridgeError.invalidResponse
        }
        let preview = try zip(candidates, rows).map { candidate, row in
            try Self.profileModUpdatePreview(from: row, requested: candidate)
        }
        guard Set(preview.map(\.packageID)).count == preview.count else {
            throw CoreBridgeError.invalidResponse
        }
        var planCoveredVersions: [String: String] = [:]
        for update in preview {
            switch update.status {
            case .available:
                for package in update.planPackages {
                    planCoveredVersions[package.packageID] = package.version
                }
            case .includedInUpdatePlan:
                guard planCoveredVersions[update.packageID] == update.candidateVersion else {
                    throw CoreBridgeError.invalidResponse
                }
            }
        }
        return ProfileModUpdateReview(
            id: UUID(),
            profileID: profileID,
            profileName: profileName,
            revision: revision,
            isBatch: isBatch,
            updates: preview
        )
    }

    private static func profileModUpdatePreview(
        from row: [String: Any],
        requested: ProfileModUpdateCandidate
    ) throws -> ProfileModUpdatePreview {
        guard let statusRaw = row["status"] as? String,
              let status = ProfileModUpdatePreviewStatus(rawValue: statusRaw),
              let requestedCandidateVersion = requested.candidateVersion,
              let catalogID = row["catalog_id"] as? String,
              catalogID == requested.catalogID,
              let packageID = row["package_id"] as? String,
              packageID == requested.packageID,
              let reportedCurrentVersion = row["current_version"] as? String,
              reportedCurrentVersion == requested.currentVersion,
              let candidateVersion = row["candidate_version"] as? String,
              candidateVersion == requestedCandidateVersion,
              let requestedPlanSHA256 = requested.planSHA256 else {
            throw CoreBridgeError.invalidResponse
        }
        let cacheFreshness: String
        if let rawFreshness = row["cache_freshness"] {
            guard let freshness = rawFreshness as? String,
                  freshness == requested.cacheFreshness else {
                throw CoreBridgeError.invalidResponse
            }
            cacheFreshness = freshness
        } else {
            cacheFreshness = requested.cacheFreshness
        }
        guard let rawPlanPackages = row["plan_packages"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let planPackages = try rawPlanPackages.map { try Self.profileModUpdatePlanPackage(from: $0) }
        guard Set(planPackages.map(\.packageID)).count == planPackages.count else {
            throw CoreBridgeError.invalidResponse
        }

        let planSHA256: String?
        switch status {
        case .available:
            guard let digest = row["plan_sha256"] as? String,
                  Self.isSHA256(digest),
                  !planPackages.isEmpty,
                  let requestedArtifact = requested.artifact,
                  let rootPackage = planPackages.first(where: { $0.packageID == packageID }),
                  rootPackage.action == .update,
                  let previousVersion = rootPackage.previousVersion,
                  !previousVersion.isEmpty,
                  rootPackage.version == candidateVersion,
                  rootPackage.artifact == requestedArtifact else {
                throw CoreBridgeError.invalidResponse
            }
            planSHA256 = digest
        case .includedInUpdatePlan:
            guard planPackages.isEmpty else {
                throw CoreBridgeError.invalidResponse
            }
            planSHA256 = nil
        }

        return ProfileModUpdatePreview(
            status: status,
            catalogID: catalogID,
            packageID: packageID,
            currentVersion: requested.currentVersion,
            previousVersion: planPackages.first(where: { $0.packageID == packageID })?.previousVersion,
            candidateVersion: candidateVersion,
            cacheFreshness: cacheFreshness,
            expectedPlanSHA256: requestedPlanSHA256,
            planSHA256: planSHA256,
            planPackages: planPackages
        )
    }

    static func profileModUpdatePlanPackage(
        from row: [String: Any]
    ) throws -> ProfileModUpdatePlanPackage {
        guard let catalogID = row["catalog_id"] as? String,
              !catalogID.isEmpty,
              let packageID = row["package_id"] as? String,
              !packageID.isEmpty,
              let version = row["version"] as? String,
              !version.isEmpty,
              let actionRaw = row["action"] as? String,
              let action = ProfileModUpdatePlanAction(rawValue: actionRaw),
              let rawPreviousVersion = row["previous_version"],
              let enabled = row["enabled"] as? Bool,
              let rawArtifact = row["artifact"] else {
            throw CoreBridgeError.invalidResponse
        }
        let previousVersion = try Self.optionalString(rawPreviousVersion)
        switch action {
        case .add:
            guard previousVersion == nil else { throw CoreBridgeError.invalidResponse }
        case .update:
            guard let previousVersion, previousVersion != version else {
                throw CoreBridgeError.invalidResponse
            }
        case .keep:
            guard previousVersion == version else { throw CoreBridgeError.invalidResponse }
        }
        let dependencies: [String]
        if let rawDependencies = row["dependencies"] {
            guard let parsed = rawDependencies as? [String] else {
                throw CoreBridgeError.invalidResponse
            }
            dependencies = parsed
        } else {
            dependencies = []
        }
        let artifact = try Self.profileModUpdateArtifact(from: rawArtifact)
        guard artifact.sizeBytes > 0 else { throw CoreBridgeError.invalidResponse }
        return ProfileModUpdatePlanPackage(
            catalogID: catalogID,
            packageID: packageID,
            version: version,
            action: action,
            previousVersion: previousVersion,
            enabled: enabled,
            dependencies: dependencies,
            artifact: artifact
        )
    }

    private static func profileModUpdateArtifact(from value: Any) throws -> ProfileModUpdateArtifact {
        guard let artifactValue = value as? [String: Any],
              let filename = artifactValue["filename"] as? String,
              !filename.isEmpty,
              let sizeBytes = Self.nonnegativeUInt64(artifactValue["size_bytes"]) else {
            throw CoreBridgeError.invalidResponse
        }
        let sha256 = try Self.optionalString(artifactValue["sha256"] ?? NSNull())
        if let sha256, !Self.isSHA256(sha256) {
            throw CoreBridgeError.invalidResponse
        }
        let checksumStatus = artifactValue["checksum_status"] as? String
            ?? (sha256 != nil ? "declared" : "computed-on-download")
        guard ["declared", "computed-on-download"].contains(checksumStatus),
              (sha256 != nil) == (checksumStatus == "declared") else {
            throw CoreBridgeError.invalidResponse
        }
        return ProfileModUpdateArtifact(
            filename: filename,
            sizeBytes: sizeBytes,
            sha256: sha256,
            checksumStatus: checksumStatus
        )
    }

    private static func profileModUpdateCandidate(
        from value: Any,
        source: ProfileModSource,
        packageID: String,
        currentVersion: String
    ) throws -> ProfileModUpdateCandidate? {
        if value is NSNull {
            guard source.kind == "local" else { throw CoreBridgeError.invalidResponse }
            return nil
        }
        guard source.kind == "catalog",
              let candidate = value as? [String: Any],
              let statusRaw = candidate["status"] as? String,
              let status = ProfileModUpdateStatus(rawValue: statusRaw),
              let catalogID = candidate["catalog_id"] as? String,
              catalogID == source.catalogID,
              let candidatePackageID = candidate["package_id"] as? String,
              candidatePackageID == packageID,
              let reportedCurrentVersion = candidate["current_version"] as? String,
              reportedCurrentVersion == currentVersion,
              let cacheFreshness = candidate["cache_freshness"] as? String,
              ["fresh", "stale", "clock-skew", "missing"].contains(cacheFreshness) else {
            throw CoreBridgeError.invalidResponse
        }

        let candidateVersion: String?
        if let rawCandidateVersion = candidate["candidate_version"] {
            candidateVersion = try Self.optionalString(rawCandidateVersion)
        } else {
            candidateVersion = nil
        }
        let dependencyCount: Int?
        if let rawDependencyCount = candidate["dependency_count"] {
            guard let number = rawDependencyCount as? NSNumber,
                  number.int64Value >= 0,
                  number.int64Value <= Int64(Int.max) else {
                throw CoreBridgeError.invalidResponse
            }
            dependencyCount = number.intValue
        } else {
            dependencyCount = nil
        }

        let artifact: ProfileModUpdateArtifact?
        if let rawArtifact = candidate["artifact"], !(rawArtifact is NSNull) {
            artifact = try Self.profileModUpdateArtifact(from: rawArtifact)
        } else {
            artifact = nil
        }
        let reasonCode: ProfileModUpdateReasonCode?
        if let rawReasonCode = candidate["reason_code"], !(rawReasonCode is NSNull) {
            guard let rawReasonCode = rawReasonCode as? String else {
                throw CoreBridgeError.invalidResponse
            }
            reasonCode = ProfileModUpdateReasonCode(rawValue: rawReasonCode) ?? .unknown
        } else {
            reasonCode = nil
        }

        let planSHA256: String?
        if let rawPlanSHA256 = candidate["plan_sha256"], !(rawPlanSHA256 is NSNull) {
            guard let value = rawPlanSHA256 as? String, Self.isSHA256(value) else {
                throw CoreBridgeError.invalidResponse
            }
            planSHA256 = value
        } else {
            planSHA256 = nil
        }

        if status == .available {
            guard let candidateVersion,
                  !candidateVersion.isEmpty,
                  candidateVersion != currentVersion,
                  dependencyCount != nil,
                  let artifact,
                  artifact.sizeBytes > 0,
                  artifact.sha256.map(Self.isSHA256) ?? (artifact.checksumStatus == "computed-on-download"),
                  planSHA256 != nil else {
                throw CoreBridgeError.invalidResponse
            }
        }
        return ProfileModUpdateCandidate(
            status: status,
            catalogID: catalogID,
            packageID: candidatePackageID,
            currentVersion: reportedCurrentVersion,
            candidateVersion: candidateVersion,
            cacheFreshness: cacheFreshness,
            dependencyCount: dependencyCount,
            artifact: artifact,
            reasonCode: reasonCode,
            planSHA256: planSHA256
        )
    }
}
