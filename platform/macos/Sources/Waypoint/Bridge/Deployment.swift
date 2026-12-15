import Foundation

extension CoreBridge {
    func getDeploymentStatus(installationID: String) throws -> DeploymentStatus {
        let result = try request([
            "type": "get-deployment-status",
            "installation_id": installationID,
        ])
        return try Self.parseDeploymentStatus(from: result, expectedInstallationID: installationID)
    }

    static func parseDeploymentStatus(
        from value: Any,
        expectedInstallationID: String? = nil
    ) throws -> DeploymentStatus {
        guard let payload = value as? [String: Any],
              let installationID = payload["installation_id"] as? String,
              !installationID.isEmpty,
              expectedInstallationID == nil || installationID == expectedInstallationID,
              let hasDeployment = payload["has_deployment"] as? Bool,
              let deployedFileCount = Self.nonnegativeInt(payload["deployed_file_count"]),
              let backupCount = Self.nonnegativeInt(payload["backup_count"]),
              let gameFilesModified = payload["game_files_modified"] as? Bool,
              let moddedLaunchAvailable = payload["modded_launch_available"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        let operationID = try Self.optionalString(payload["operation_id"] ?? NSNull())
        let profileID = try Self.optionalString(payload["profile_id"] ?? NSNull())
        let phaseRaw = try Self.optionalString(payload["phase"] ?? NSNull())
        let phase: DeploymentPhase?
        if let phaseRaw {
            guard let parsed = DeploymentPhase(rawValue: phaseRaw) else {
                throw CoreBridgeError.invalidResponse
            }
            phase = parsed
        } else {
            phase = nil
        }
        return DeploymentStatus(
            installationID: installationID,
            hasDeployment: hasDeployment,
            operationID: operationID,
            profileID: profileID,
            phase: phase,
            deployedFileCount: deployedFileCount,
            backupCount: backupCount,
            gameFilesModified: gameFilesModified,
            moddedLaunchAvailable: moddedLaunchAvailable
        )
    }

    func previewProfileDeployment(
        profileID: String,
        profileName: String,
        installationID: String,
        installationName: String,
        expectedRevision: UInt64
    ) throws -> DeploymentPreview {
        let result = try request([
            "type": "preview-profile-deployment",
            "profile_id": profileID,
            "installation_id": installationID,
            "expected_revision": expectedRevision,
        ])
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              payload["installation_id"] as? String == installationID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              revision == expectedRevision,
              let fileCount = Self.nonnegativeInt(payload["file_count"]),
              let totalBytes = Self.nonnegativeUInt64(payload["total_bytes"]),
              let backupCount = Self.nonnegativeInt(payload["backup_count"]),
              let configOverrideCount = Self.nonnegativeInt(payload["config_override_count"]),
              let conflictCount = Self.nonnegativeInt(payload["conflict_count"]),
              let rawFiles = payload["files"] as? [[String: Any]],
              let filesTruncated = payload["files_truncated"] as? Bool,
              let moddedLaunchAvailable = payload["modded_launch_available"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        let phaseRaw = try Self.optionalString(payload["current_deployment_phase"] ?? NSNull())
        let currentPhase = phaseRaw.flatMap(DeploymentPhase.init(rawValue:))
        if phaseRaw != nil && currentPhase == nil {
            throw CoreBridgeError.invalidResponse
        }
        let files = try rawFiles.map { row -> DeploymentPreviewFile in
            guard let relativePath = row["relative_path"] as? String,
                  !relativePath.isEmpty,
                  let sizeBytes = Self.nonnegativeUInt64(row["size_bytes"]),
                  let sourcePackageID = row["source_package_id"] as? String,
                  let isConfigOverride = row["is_config_override"] as? Bool,
                  let willBackup = row["will_backup"] as? Bool,
                  let hasConflict = row["has_conflict"] as? Bool else {
                throw CoreBridgeError.invalidResponse
            }
            return DeploymentPreviewFile(
                relativePath: relativePath,
                sizeBytes: sizeBytes,
                sourcePackageID: sourcePackageID,
                isConfigOverride: isConfigOverride,
                willBackup: willBackup,
                hasConflict: hasConflict
            )
        }
        return DeploymentPreview(
            id: UUID(),
            profileID: profileID,
            profileName: profileName,
            installationID: installationID,
            installationName: installationName,
            revision: revision,
            currentDeploymentPhase: currentPhase,
            fileCount: fileCount,
            totalBytes: totalBytes,
            backupCount: backupCount,
            configOverrideCount: configOverrideCount,
            conflictCount: conflictCount,
            files: files,
            filesTruncated: filesTruncated,
            moddedLaunchAvailable: moddedLaunchAvailable
        )
    }

    func deployProfileToInstallation(
        profileID: String,
        installationID: String,
        expectedRevision: UInt64,
        replaceExisting: Bool
    ) throws -> DeploymentCommitResult {
        let result = try request([
            "type": "deploy-profile-to-installation",
            "profile_id": profileID,
            "installation_id": installationID,
            "expected_revision": expectedRevision,
            "replace_existing": replaceExisting,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let operationID = payload["operation_id"] as? String,
              payload["profile_id"] as? String == profileID,
              payload["installation_id"] as? String == installationID,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let phaseRaw = payload["phase"] as? String,
              let phase = DeploymentPhase(rawValue: phaseRaw),
              let deployedFileCount = Self.nonnegativeInt(payload["deployed_file_count"]),
              let backupCount = Self.nonnegativeInt(payload["backup_count"]),
              let createdDirectoryCount = Self.nonnegativeInt(payload["created_directory_count"]),
              let configOverrideCount = Self.nonnegativeInt(payload["config_override_count"]),
              let gameFilesModified = payload["game_files_modified"] as? Bool,
              let moddedLaunchAvailable = payload["modded_launch_available"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        return DeploymentCommitResult(
            operationID: operationID,
            profileID: profileID,
            installationID: installationID,
            revision: revision,
            phase: phase,
            deployedFileCount: deployedFileCount,
            backupCount: backupCount,
            createdDirectoryCount: createdDirectoryCount,
            configOverrideCount: configOverrideCount,
            gameFilesModified: gameFilesModified,
            moddedLaunchAvailable: moddedLaunchAvailable
        )
    }

    func verifyProfileDeployment(installationID: String) throws -> DeploymentVerificationResult {
        let result = try request([
            "type": "verify-profile-deployment",
            "installation_id": installationID,
        ])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == installationID,
              let hasDeployment = payload["has_deployment"] as? Bool,
              let intact = payload["intact"] as? Bool,
              let missingFiles = payload["missing_files"] as? [String],
              let modifiedFiles = payload["modified_files"] as? [String],
              let missingBackups = payload["missing_backups"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        let operationID = try Self.optionalString(payload["operation_id"] ?? NSNull())
        let phaseRaw = try Self.optionalString(payload["phase"] ?? NSNull())
        let phase = phaseRaw.flatMap(DeploymentPhase.init(rawValue:))
        if phaseRaw != nil && phase == nil {
            throw CoreBridgeError.invalidResponse
        }
        return DeploymentVerificationResult(
            installationID: installationID,
            hasDeployment: hasDeployment,
            operationID: operationID,
            phase: phase,
            intact: intact,
            missingFiles: missingFiles,
            modifiedFiles: modifiedFiles,
            missingBackups: missingBackups
        )
    }

    func restoreInstallationVanilla(installationID: String) throws -> DeploymentRestoreResult {
        let result = try request([
            "type": "restore-installation-vanilla",
            "installation_id": installationID,
            "confirmed": true,
        ])
        return try Self.parseDeploymentRestoreResult(from: result, expectedInstallationID: installationID)
    }

    func recoverInstallationDeployment(installationID: String) throws -> DeploymentRestoreResult {
        let result = try request([
            "type": "recover-installation-deployment",
            "installation_id": installationID,
            "confirmed": true,
        ])
        return try Self.parseDeploymentRestoreResult(from: result, expectedInstallationID: installationID)
    }

    private static func parseDeploymentRestoreResult(
        from value: Any,
        expectedInstallationID: String
    ) throws -> DeploymentRestoreResult {
        guard let payload = value as? [String: Any],
              payload["installation_id"] as? String == expectedInstallationID,
              let operationID = payload["operation_id"] as? String,
              let removedFiles = payload["removed_files"] as? [String],
              let restoredBackups = payload["restored_backups"] as? [String],
              let preservedModifiedFiles = payload["preserved_modified_files"] as? [String],
              let removedDirectories = Self.nonnegativeInt(payload["removed_directories"]),
              let gameFilesModified = payload["game_files_modified"] as? Bool,
              let moddedLaunchAvailable = payload["modded_launch_available"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        let recovered = payload["recovered"] as? Bool ?? false
        return DeploymentRestoreResult(
            installationID: expectedInstallationID,
            operationID: operationID,
            recovered: recovered,
            removedFiles: removedFiles,
            restoredBackups: restoredBackups,
            preservedModifiedFiles: preservedModifiedFiles,
            removedDirectories: removedDirectories,
            gameFilesModified: gameFilesModified,
            moddedLaunchAvailable: moddedLaunchAvailable
        )
    }
}
