import Foundation

extension CoreBridge {
    static func appUpdateCheckResult(from value: Any) throws -> AppUpdateCheckResult {
        guard let result = value as? [String: Any],
              let status = result["status"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        switch status {
        case "up-to-date":
            guard let channel = result["channel"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            guard channel == "stable" || channel == "nightly" else {
                throw CoreBridgeError.invalidResponse
            }
            return .upToDate(channel: channel)
        case "update-available":
            guard let update = result["update"] as? [String: Any],
                  let tag = update["tag"] as? String,
                  let channel = update["channel"] as? String,
                  let releaseNotes = update["release_notes"] as? String,
                  let source = update["source"] as? String,
                  let asset = update["asset"] as? [String: Any],
                  let assetName = asset["name"] as? String,
                  let downloadURL = asset["download_url"] as? String,
                  let sizeNumber = asset["size_bytes"] as? NSNumber,
                  sizeNumber.int64Value > 0,
                  let sha256 = asset["sha256"] as? String,
                  let signatureStatus = asset["signature_status"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            let version = try optionalString(update["version"])
            let publishedAt = try optionalString(update["published_at"])
            let sizeBytes = sizeNumber.uint64Value
            guard (channel == "stable" || channel == "nightly"),
                  !tag.isEmpty,
                  tag.utf8.count <= 64,
                  !tag.contains("/"),
                  !tag.contains("\\"),
                  tag.rangeOfCharacter(from: .controlCharacters) == nil,
                  source == "GitHub Releases",
                  releaseNotes.utf8.count <= 512 * 1024,
                  publishedAt?.isEmpty == false,
                  (publishedAt?.utf8.count ?? 0) <= 128,
                  signatureStatus == "unsigned",
                  Self.isSHA256(sha256),
                  sha256 == sha256.lowercased(),
                  sizeBytes <= maximumUpdateAssetBytes,
                  let expectedAssetName = Self.expectedUpdateAssetName,
                  assetName == expectedAssetName,
                  Self.isTrustedUpdateURL(downloadURL),
                  Self.isValidUpdateVersion(version, channel: channel) else {
                throw CoreBridgeError.invalidResponse
            }
            return .available(AvailableAppUpdate(
                tag: tag,
                version: version,
                channel: channel,
                releaseNotes: releaseNotes,
                publishedAt: publishedAt,
                source: waypointString("settings.update_source_github_releases"),
                asset: AppUpdateAsset(
                    name: assetName,
                    downloadURL: downloadURL,
                    sizeBytes: sizeBytes,
                    sha256: sha256,
                    signatureStatus: signatureStatus
                )
            ))
        default:
            throw CoreBridgeError.invalidResponse
        }
    }

    private static func isTrustedUpdateURL(_ value: String) -> Bool {
        guard let components = URLComponents(string: value) else { return false }
        return components.scheme == "https"
            && components.host?.lowercased() == "github.com"
            && components.user == nil
            && components.password == nil
            && components.fragment == nil
    }

    private static func isValidUpdateVersion(_ version: String?, channel: String) -> Bool {
        switch channel {
        case "stable":
            guard let version else { return false }
            return !version.isEmpty
                && version.utf8.count <= 64
                && version.rangeOfCharacter(from: .controlCharacters) == nil
        case "nightly":
            return version == nil
        default:
            return false
        }
    }
}
