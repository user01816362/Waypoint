import Foundation

extension CoreBridge {
    func reviewLocalPackage(archivePath: String) throws -> LocalPackageArchiveReview {
        let result = try request([
            "type": "review-local-package",
            "archive_path": archivePath,
        ])
        guard let review = result as? [String: Any],
              let reviewID = review["review_id"] as? String,
              let fileName = review["file_name"] as? String,
              let archiveSHA256 = review["archive_sha256"] as? String,
              Self.isSHA256(archiveSHA256),
              let archiveBytes = Self.nonnegativeUInt64(review["archive_bytes"]),
              let uncompressedBytes = Self.nonnegativeUInt64(review["uncompressed_bytes"]),
              let entries = review["entries"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let parsedEntries = try entries.map { entry -> LocalPackageArchiveEntry in
            guard let relativePath = entry["relative_path"] as? String,
                  !relativePath.isEmpty,
                  let size = Self.nonnegativeUInt64(entry["uncompressed_bytes"]),
                  let isDirectory = entry["is_directory"] as? Bool else {
                throw CoreBridgeError.invalidResponse
            }
            return LocalPackageArchiveEntry(
                relativePath: relativePath,
                uncompressedBytes: size,
                isDirectory: isDirectory
            )
        }
        guard Set(parsedEntries.map(\.relativePath)).count == parsedEntries.count else {
            throw CoreBridgeError.invalidResponse
        }
        return LocalPackageArchiveReview(
            suggestions: review["suggestions"] as? [String: String] ?? [:],
            reviewID: reviewID,
            fileName: fileName,
            archiveSHA256: archiveSHA256,
            archiveBytes: archiveBytes,
            uncompressedBytes: uncompressedBytes,
            entries: parsedEntries
        )
    }

    func cancelLocalPackageReview(reviewID: String) throws {
        let result = try request([
            "type": "cancel-local-package-review",
            "review_id": reviewID,
        ])
        guard let payload = result as? [String: Any],
              payload["review_id"] as? String == reviewID,
              payload["cancelled"] as? Bool != nil else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func importLocalPackage(
        reviewID: String,
        profileID: String,
        expectedRevision: UInt64,
        packageID: String,
        version: String
    ) throws -> LocalPackageImportResult {
        let result = try request([
            "type": "import-local-package",
            "review_id": reviewID,
            "profile_id": profileID,
            "expected_revision": expectedRevision,
            "package_id": packageID,
            "version": version,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let resultProfileID = payload["profile_id"] as? String,
              let revision = (payload["revision"] as? NSNumber)?.uint64Value,
              let resultPackageID = payload["package_id"] as? String,
              let resultVersion = payload["version"] as? String,
              let enabled = payload["enabled"] as? Bool,
              !enabled,
              let sourceSHA256 = payload["source_sha256"] as? String,
              Self.isSHA256(sourceSHA256),
              let reusedExisting = payload["reused_existing"] as? Bool,
              let cleanupPending = payload["cleanup_pending"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        guard resultProfileID == profileID,
              resultPackageID == packageID,
              resultVersion == version else {
            throw CoreBridgeError.invalidResponse
        }
        return LocalPackageImportResult(
            profileID: resultProfileID,
            revision: revision,
            packageID: resultPackageID,
            version: resultVersion,
            enabled: enabled,
            sourceSHA256: sourceSHA256,
            reusedExisting: reusedExisting,
            cleanupPending: cleanupPending
        )
    }
}
