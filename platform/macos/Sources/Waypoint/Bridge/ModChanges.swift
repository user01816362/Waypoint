import Foundation

extension CoreBridge {
    func previewModToggle(
        profileID: String,
        packageID: String,
        enabled: Bool
    ) throws -> ModTogglePreview {
        let result = try request([
            "type": "preview-mod-toggle",
            "profile_id": profileID,
            "package_id": packageID,
            "enabled": enabled,
        ])
        return try Self.parseModTogglePreview(
            from: result,
            expectedProfileID: profileID,
            expectedPackageID: packageID
        )
    }

    static func parseModTogglePreview(
        from value: Any,
        expectedProfileID: String? = nil,
        expectedPackageID: String? = nil
    ) throws -> ModTogglePreview {
        guard let payload = value as? [String: Any],
              let profileID = payload["profile_id"] as? String,
              expectedProfileID == nil || profileID == expectedProfileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let packageID = payload["package_id"] as? String,
              expectedPackageID == nil || packageID == expectedPackageID,
              let targetEnabled = payload["target_enabled"] as? Bool,
              let alreadyInState = payload["already_in_state"] as? Bool,
              let dependenciesToEnable = payload["dependencies_to_enable"] as? [String],
              let missingDependencies = payload["missing_dependencies"] as? [String],
              let dependantsToDisable = payload["dependants_to_disable"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        return ModTogglePreview(
            profileID: profileID,
            revision: revision,
            packageID: packageID,
            targetEnabled: targetEnabled,
            alreadyInState: alreadyInState,
            dependenciesToEnable: dependenciesToEnable,
            missingDependencies: missingDependencies,
            dependantsToDisable: dependantsToDisable
        )
    }

    func setProfileModEnabled(
        profileID: String,
        packageID: String,
        enabled: Bool,
        expectedRevision: UInt64,
        cascade: Bool = false
    ) throws -> ProfileModToggleResult {
        let result = try request([
            "type": "set-profile-mod-enabled",
            "profile_id": profileID,
            "package_id": packageID,
            "enabled": enabled,
            "expected_revision": expectedRevision,
            "cascade": cascade,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              payload["package_id"] as? String == packageID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let resultingEnabled = payload["enabled"] as? Bool,
              resultingEnabled == enabled,
              let loadOrder = payload["load_order"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        let affectedPackages = payload["affected_packages"] as? [String] ?? [packageID]
        return ProfileModToggleResult(
            revision: revision,
            enabled: resultingEnabled,
            affectedPackages: affectedPackages,
            loadOrder: loadOrder
        )
    }

    func setAllProfileModsEnabled(
        profileID: String,
        enabled: Bool,
        expectedRevision: UInt64
    ) throws -> SetAllModsEnabledResult {
        let result = try request([
            "type": "set-all-profile-mods-enabled",
            "profile_id": profileID,
            "enabled": enabled,
            "expected_revision": expectedRevision,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let resultingEnabled = payload["enabled"] as? Bool,
              resultingEnabled == enabled,
              let changedPackages = payload["changed_packages"] as? [String],
              let loadOrder = payload["load_order"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        let skipped = payload["skipped_missing_dependencies"] as? [String: [String]] ?? [:]
        return SetAllModsEnabledResult(
            revision: revision,
            enabled: resultingEnabled,
            changedPackages: changedPackages,
            skippedMissingDependencies: skipped,
            loadOrder: loadOrder
        )
    }

    func bulkProfileMods(
        profileID: String,
        action: BulkModAction,
        packageIDs: [String],
        expectedRevision: UInt64,
        cascade: Bool,
        confirmed: Bool
    ) throws -> BulkProfileModsResult {
        let result = try request([
            "type": "bulk-profile-mods",
            "profile_id": profileID,
            "action": action.rawValue,
            "package_ids": packageIDs,
            "expected_revision": expectedRevision,
            "cascade": cascade,
            "confirmed": confirmed,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let actionRaw = payload["action"] as? String,
              let resolvedAction = BulkModAction(rawValue: actionRaw),
              resolvedAction == action,
              let changedPackages = payload["changed_packages"] as? [String],
              let affectedDependencies = payload["affected_dependencies"] as? [String],
              let loadOrder = payload["load_order"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        let skipped = payload["skipped"] as? [String: String] ?? [:]
        return BulkProfileModsResult(
            revision: revision,
            action: resolvedAction,
            changedPackages: changedPackages,
            affectedDependencies: affectedDependencies,
            skipped: skipped,
            loadOrder: loadOrder
        )
    }

    func reorderProfileMod(
        profileID: String,
        packageID: String,
        targetIndex: Int,
        expectedRevision: UInt64
    ) throws -> ReorderModResult {
        let result = try request([
            "type": "reorder-profile-mod",
            "profile_id": profileID,
            "package_id": packageID,
            "target_index": targetIndex,
            "expected_revision": expectedRevision,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              payload["package_id"] as? String == packageID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let loadOrder = payload["load_order"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        return ReorderModResult(
            revision: revision,
            packageID: packageID,
            loadOrder: loadOrder
        )
    }

    func listProfileConfigFiles(
        profileID: String,
        packageID: String,
        includeInstallationConfigs: Bool = true
    ) throws -> ProfileConfigFilesSnapshot {
        let result = try request([
            "type": "list-profile-config-files",
            "profile_id": profileID,
            "package_id": packageID,
            "include_installation_configs": includeInstallationConfigs,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              payload["package_id"] as? String == packageID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let rawFiles = payload["files"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let rawFolders = payload["config_folders"] as? [[String: Any]] ?? []
        let configFolders: [ProfileConfigFolder] = try rawFolders.map { row in
            guard let relativePath = row["relative_path"] as? String,
                  let path = row["path"] as? String,
                  let exists = row["exists"] as? Bool else {
                throw CoreBridgeError.invalidResponse
            }
            return ProfileConfigFolder(relativePath: relativePath, path: path, exists: exists)
        }
        let files = try rawFiles.map(Self.parseProfileConfigFile(from:))
        return ProfileConfigFilesSnapshot(
            profileID: profileID,
            revision: revision,
            packageID: packageID,
            configFolders: configFolders,
            files: files
        )
    }

    func saveProfileConfigFile(
        profileID: String,
        packageID: String,
        relativePath: String,
        edits: [String: String],
        rawText: String?,
        expectedRevision: UInt64,
        syncToInstallation: Bool = false
    ) throws -> ProfileConfigFileSaveResult {
        var command: [String: Any] = [
            "type": "save-profile-config-file",
            "profile_id": profileID,
            "package_id": packageID,
            "relative_path": relativePath,
            "edits": edits,
            "expected_revision": expectedRevision,
            "sync_to_installation": syncToInstallation,
        ]
        if let rawText {
            command["raw_text"] = rawText
        }
        let result = try request(command)
        return try Self.parseProfileConfigFileSaveResult(
            from: result,
            expectedProfileID: profileID,
            expectedPackageID: packageID
        )
    }

    func resetProfileConfigFile(
        profileID: String,
        packageID: String,
        relativePath: String,
        expectedRevision: UInt64
    ) throws -> ProfileConfigFileSaveResult {
        let result = try request([
            "type": "reset-profile-config-file",
            "profile_id": profileID,
            "package_id": packageID,
            "relative_path": relativePath,
            "expected_revision": expectedRevision,
        ])
        return try Self.parseProfileConfigFileSaveResult(
            from: result,
            expectedProfileID: profileID,
            expectedPackageID: packageID
        )
    }

    func openConfigFolder(installationID: String) throws -> OpenConfigFolderResult {
        let result = try request([
            "type": "open-config-folder",
            "installation_id": installationID,
        ])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == installationID,
              let path = payload["path"] as? String,
              !path.isEmpty,
              let relativePath = payload["relative_path"] as? String,
              let exists = payload["exists"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        return OpenConfigFolderResult(
            installationID: installationID,
            path: path,
            relativePath: relativePath,
            exists: exists
        )
    }

    private static func parseProfileConfigFileSaveResult(
        from value: Any,
        expectedProfileID: String,
        expectedPackageID: String
    ) throws -> ProfileConfigFileSaveResult {
        guard let payload = value as? [String: Any],
              payload["profile_id"] as? String == expectedProfileID,
              payload["package_id"] as? String == expectedPackageID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let rawFile = payload["file"] as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        let syncedToInstallation = payload["synced_to_installation"] as? Bool ?? false
        let file = try Self.parseProfileConfigFile(from: rawFile)
        return ProfileConfigFileSaveResult(
            profileID: expectedProfileID,
            revision: revision,
            packageID: expectedPackageID,
            syncedToInstallation: syncedToInstallation,
            file: file
        )
    }

    static func parseProfileConfigFile(from row: [String: Any]) throws -> ProfileConfigFile {
        guard let relativePath = row["relative_path"] as? String,
              !relativePath.isEmpty,
              let format = row["format"] as? String,
              let rawText = row["raw_text"] as? String,
              let hasOverride = row["has_override"] as? Bool,
              let rawEntries = row["entries"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let sourceRaw = row["config_source"] as? String ?? "package"
        guard let configSource = ProfileConfigSource(rawValue: sourceRaw) else {
            throw CoreBridgeError.invalidResponse
        }
        let syncedWithInstallation: Bool?
        if let rawSynced = row["synced_with_installation"] {
            if rawSynced is NSNull {
                syncedWithInstallation = nil
            } else if let boolValue = rawSynced as? Bool {
                syncedWithInstallation = boolValue
            } else {
                throw CoreBridgeError.invalidResponse
            }
        } else {
            syncedWithInstallation = nil
        }
        let entries = try rawEntries.map { entry -> ProfileConfigFileEntry in
            guard let section = entry["section"] as? String,
                  let key = entry["key"] as? String,
                  let value = entry["value"] as? String,
                  let description = entry["description"] as? String,
                  let kindRaw = entry["value_kind"] as? String,
                  let valueKind = ProfileConfigValueKind(rawValue: kindRaw),
                  let acceptableValues = entry["acceptable_values"] as? [String] else {
                throw CoreBridgeError.invalidResponse
            }
            let defaultValue = entry["default_value"] as? String
            let minValue = Self.numericValue(entry["min_value"])?.doubleValue
            let maxValue = Self.numericValue(entry["max_value"])?.doubleValue
            return ProfileConfigFileEntry(
                section: section,
                key: key,
                value: value,
                defaultValue: defaultValue,
                description: description,
                valueKind: valueKind,
                acceptableValues: acceptableValues,
                minValue: minValue,
                maxValue: maxValue
            )
        }
        return ProfileConfigFile(
            relativePath: relativePath,
            format: format,
            rawText: rawText,
            hasOverride: hasOverride,
            configSource: configSource,
            syncedWithInstallation: syncedWithInstallation,
            entries: entries
        )
    }

    func mutateProfileMod(_ command: ProfileModMutationCommand) throws -> ProfileModRemovalResult? {
        let requestValue: [String: Any]
        let removingProfileID: String?
        let removingPackageID: String?
        switch command {
        case let .setEnabled(profileID, packageID, enabled, revision):
            requestValue = [
                "type": "set-profile-mod-enabled",
                "profile_id": profileID,
                "package_id": packageID,
                "enabled": enabled,
                "expected_revision": revision,
            ]
            removingProfileID = nil
            removingPackageID = nil
        case let .setPin(profileID, packageID, version, revision):
            requestValue = [
                "type": "set-profile-mod-pin",
                "profile_id": profileID,
                "package_id": packageID,
                "version": version.map { $0 as Any } ?? NSNull(),
                "expected_revision": revision,
            ]
            removingProfileID = nil
            removingPackageID = nil
        case let .setIgnore(profileID, packageID, version, revision):
            requestValue = [
                "type": "set-profile-mod-ignore",
                "profile_id": profileID,
                "package_id": packageID,
                "version": version.map { $0 as Any } ?? NSNull(),
                "expected_revision": revision,
            ]
            removingProfileID = nil
            removingPackageID = nil
        case let .remove(profileID, packageID, revision):
            requestValue = [
                "type": "remove-profile-mod",
                "profile_id": profileID,
                "package_id": packageID,
                "expected_revision": revision,
                "confirmed": true,
            ]
            removingProfileID = profileID
            removingPackageID = packageID
        }
        let result = try request(requestValue)
        guard let removingProfileID, let removingPackageID else { return nil }
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == removingProfileID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              payload["package_id"] as? String == removingPackageID,
              payload["removed"] as? Bool == true,
              let cleanupStatus = payload["store_cleanup_status"] as? String,
              let recoveryOperation = payload["recovery_operation"],
              recoveryOperation is NSNull else {
            throw CoreBridgeError.invalidResponse
        }
        guard cleanupStatus == "retained-profile-history" || cleanupStatus == "not-local" else {
            throw CoreBridgeError.invalidResponse
        }
        return ProfileModRemovalResult(packageID: removingPackageID, revision: revision, cleanupStatus: cleanupStatus)
    }

    func setProfileModConfiguration(
        profileID: String,
        packageID: String,
        configurationJSON: String?,
        expectedRevision: UInt64
    ) throws {
        let command: [String: Any]
        if let configurationJSON {
            command = [
                "type": "set-profile-mod-config",
                "profile_id": profileID,
                "package_id": packageID,
                "config_json": configurationJSON,
                "expected_revision": expectedRevision,
            ]
        } else {
            command = [
                "type": "clear-profile-mod-config",
                "profile_id": profileID,
                "package_id": packageID,
                "expected_revision": expectedRevision,
            ]
        }
        let result = try request(command)
        guard let payload = result as? [String: Any],
              let revision = Self.nonnegativeUInt64(payload["revision"]) else {
            throw CoreBridgeError.invalidResponse
        }
        let nextRevision = expectedRevision.addingReportingOverflow(1)
        let revisionMatches = revision == expectedRevision
            || (!nextRevision.overflow && revision == nextRevision.partialValue)
        guard payload["profile_id"] as? String == profileID,
              payload["package_id"] as? String == packageID,
              revisionMatches,
              let hasConfigurationOverride = payload["has_config_override"] as? Bool,
              configurationJSON != nil || !hasConfigurationOverride else {
            throw CoreBridgeError.invalidResponse
        }
    }
}
