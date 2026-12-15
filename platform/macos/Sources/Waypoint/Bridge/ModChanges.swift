import Foundation

extension CoreBridge {
    func setProfileModEnabled(
        profileID: String,
        packageID: String,
        enabled: Bool,
        expectedRevision: UInt64
    ) throws -> ProfileModToggleResult {
        let result = try request([
            "type": "set-profile-mod-enabled",
            "profile_id": profileID,
            "package_id": packageID,
            "enabled": enabled,
            "expected_revision": expectedRevision,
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
        return ProfileModToggleResult(
            revision: revision,
            enabled: resultingEnabled,
            loadOrder: loadOrder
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
              Self.nonnegativeUInt64(payload["revision"]) != nil,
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
        return ProfileModRemovalResult(packageID: removingPackageID, cleanupStatus: cleanupStatus)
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
              hasConfigurationOverride == (configurationJSON != nil) else {
            throw CoreBridgeError.invalidResponse
        }
    }
}
