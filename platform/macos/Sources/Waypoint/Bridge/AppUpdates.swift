import Foundation

extension CoreBridge {
    func checkAppUpdate() throws -> AppUpdateCheckResult {
        let result = try request(["type": "check-app-update"])
        return try Self.appUpdateCheckResult(from: result)
    }

    func stageAppUpdate(for update: AvailableAppUpdate) throws -> StagedAppUpdate {
        guard let platformTarget = Self.expectedUpdatePlatformTarget else {
            throw CoreBridgeError.invalidResponse
        }
        let result = try request([
            "type": "stage-app-update",
            "expected_tag": update.tag,
            "expected_sha256": update.asset.sha256,
            "expected_size": update.asset.sizeBytes,
            "confirmed": true,
        ])
        guard let staged = result as? [String: Any],
              let tag = staged["tag"] as? String,
              tag == update.tag,
              staged["platform_target"] as? String == platformTarget,
              let path = staged["path"] as? String,
              let sizeNumber = staged["size_bytes"] as? NSNumber,
              sizeNumber.int64Value > 0,
              let sha256 = staged["sha256"] as? String,
              Self.isSHA256(sha256),
              let integrityStatus = staged["integrity_status"] as? String,
              integrityStatus == "sha256-verified",
              let signatureStatus = staged["signature_status"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        let sizeBytes = sizeNumber.uint64Value
        let expectedFilename = "waypoint-update-\(platformTarget)-\(tag).zip"
        let stagedURL = URL(fileURLWithPath: path).standardizedFileURL
        let stagedDirectory = stagedURL.deletingLastPathComponent()
            .resolvingSymlinksInPath()
            .standardizedFileURL
        let expectedDirectory = updateStagingDirectory
            .resolvingSymlinksInPath()
            .standardizedFileURL
        guard signatureStatus == "unsigned",
              sizeBytes <= maximumUpdateAssetBytes,
              sizeBytes == update.asset.sizeBytes,
              sha256 == update.asset.sha256,
              stagedURL.isFileURL,
              stagedURL.path.hasPrefix("/"),
              stagedURL.lastPathComponent == expectedFilename,
              stagedDirectory == expectedDirectory else {
            throw CoreBridgeError.invalidResponse
        }
        return StagedAppUpdate(
            tag: tag,
            path: path,
            sizeBytes: sizeBytes,
            sha256: sha256,
            integrityStatus: integrityStatus,
            signatureStatus: signatureStatus
        )
    }

    private static var expectedUpdatePlatformTarget: String? {
        #if arch(arm64)
        "macos-arm64"
        #else
        nil
        #endif
    }

    static var expectedUpdateAssetName: String? {
        expectedUpdatePlatformTarget.map { "Waypoint-\($0).zip" }
    }
}
