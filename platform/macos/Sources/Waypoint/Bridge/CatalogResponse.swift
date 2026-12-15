import Foundation

extension CoreBridge {
    static func catalogFormat(from value: Any?) throws -> CatalogFormat {
        guard let value, !(value is NSNull) else { return .waypointV1 }
        guard let raw = value as? String, let parsed = CatalogFormat(rawValue: raw) else {
            throw CoreBridgeError.invalidResponse
        }
        return parsed
    }

    static func catalogPresetSummary(from value: Any) throws -> CatalogPresetSummary {
        guard let row = value as? [String: Any],
              let id = row["id"] as? String,
              !id.isEmpty,
              let name = row["name"] as? String,
              !name.isEmpty,
              let communitySlug = row["community_slug"] as? String,
              let gameID = row["game_id"] as? String,
              let indexURL = row["index_url"] as? String,
              indexURL.hasPrefix("https://"),
              let alreadyAdded = row["already_added"] as? Bool else {
            throw CoreBridgeError.invalidResponse
        }
        let format = try Self.catalogFormat(from: row["catalog_format"])
        return CatalogPresetSummary(
            id: id,
            name: name,
            communitySlug: communitySlug,
            gameID: gameID,
            indexURL: indexURL,
            catalogFormat: format,
            alreadyAdded: alreadyAdded
        )
    }

    static func catalogSummary(from value: Any) throws -> CatalogSummary {
        guard let catalog = value as? [String: Any],
              let id = catalog["id"] as? String,
              let name = catalog["name"] as? String,
              let indexURL = catalog["index_url"] as? String,
              let origin = catalog["origin"] as? String,
              let enabled = catalog["enabled"] as? Bool,
              let rawPackageCount = catalog["cached_package_count"],
              let rawFetchedAt = catalog["fetched_at_unix_seconds"],
              let freshness = catalog["freshness"] as? String,
              let lastRefreshStatus = catalog["last_refresh_status"] as? String,
              let rawLastRefreshAttempt = catalog["last_refresh_attempt_at_unix_seconds"],
              let rawLastRefreshError = catalog["last_refresh_error_code"] else {
            throw CoreBridgeError.invalidResponse
        }
        let format = try Self.catalogFormat(from: catalog["format"])
        let cachedPackageCount: Int?
        if rawPackageCount is NSNull {
            cachedPackageCount = nil
        } else if let value = rawPackageCount as? NSNumber,
                  value.int64Value >= 0,
                  value.doubleValue.rounded(.towardZero) == value.doubleValue {
            cachedPackageCount = value.intValue
        } else {
            throw CoreBridgeError.invalidResponse
        }
        let fetchedAtUnixSeconds: UInt64?
        if rawFetchedAt is NSNull {
            fetchedAtUnixSeconds = nil
        } else if let value = rawFetchedAt as? NSNumber,
                  value.int64Value >= 0,
                  value.doubleValue.rounded(.towardZero) == value.doubleValue {
            fetchedAtUnixSeconds = value.uint64Value
        } else {
            throw CoreBridgeError.invalidResponse
        }
        let lastRefreshAttemptAtUnixSeconds: UInt64?
        if rawLastRefreshAttempt is NSNull {
            lastRefreshAttemptAtUnixSeconds = nil
        } else if let value = rawLastRefreshAttempt as? NSNumber,
                  value.int64Value >= 0,
                  value.doubleValue.rounded(.towardZero) == value.doubleValue {
            lastRefreshAttemptAtUnixSeconds = value.uint64Value
        } else {
            throw CoreBridgeError.invalidResponse
        }
        let lastRefreshErrorCode: String?
        if rawLastRefreshError is NSNull {
            lastRefreshErrorCode = nil
        } else if let value = rawLastRefreshError as? String, !value.isEmpty {
            lastRefreshErrorCode = value
        } else {
            throw CoreBridgeError.invalidResponse
        }
        guard !id.isEmpty,
              !name.isEmpty,
              indexURL.hasPrefix("https://"),
              (cachedPackageCount == nil) == (fetchedAtUnixSeconds == nil),
              ["included", "user-added"].contains(origin),
              ["missing", "fresh", "stale", "clock-skew"].contains(freshness),
              (freshness == "missing") == (cachedPackageCount == nil),
              ["not-checked", "running", "succeeded", "failed"].contains(lastRefreshStatus),
              (lastRefreshStatus == "not-checked") == (lastRefreshAttemptAtUnixSeconds == nil),
              (lastRefreshStatus == "failed") == (lastRefreshErrorCode != nil) else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogSummary(
            id: id,
            name: name,
            indexURL: indexURL,
            origin: origin,
            format: format,
            enabled: enabled,
            cachedPackageCount: cachedPackageCount,
            fetchedAtUnixSeconds: fetchedAtUnixSeconds,
            freshness: freshness,
            lastRefreshStatus: lastRefreshStatus,
            lastRefreshAttemptAtUnixSeconds: lastRefreshAttemptAtUnixSeconds,
            lastRefreshErrorCode: lastRefreshErrorCode
        )
    }

    static func catalogSearchPage(from value: Any) throws -> CatalogSearchPage {
        guard let payload = value as? [String: Any],
              let results = payload["results"] as? [[String: Any]],
              let truncated = payload["truncated"] as? Bool,
              results.count <= 200 else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogSearchPage(results: try results.map(catalogSearchHit(from:)), truncated: truncated)
    }

    private static func catalogSearchHit(from value: [String: Any]) throws -> CatalogSearchHit {
        guard let catalogID = value["catalog_id"] as? String,
              let catalogName = value["catalog_name"] as? String,
              let origin = value["origin"] as? String,
              let freshness = value["freshness"] as? String,
              let package = value["package"] as? [String: Any],
              let packageID = package["id"] as? String,
              let packageName = package["name"] as? String,
              let author = package["author"] as? String,
              let description = package["description"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        let format = try Self.catalogFormat(from: value["format"])
        let categories = package["categories"] as? [String] ?? []
        let isDeprecated = package["is_deprecated"] as? Bool ?? false
        let downloads = Self.nonnegativeUInt64(package["downloads"])
        let ratingScore = Self.nonnegativeUInt64(package["rating_score"])
        let latestVersion = package["latest_version"] as? String
        let iconURL = package["icon_url"] as? String
        let packageURL = package["package_url"] as? String
        return CatalogSearchHit(
            catalogID: catalogID,
            catalogName: catalogName,
            origin: origin,
            format: format,
            freshness: freshness,
            package: CatalogSearchPackage(
                packageID: packageID,
                name: packageName,
                author: author,
                description: description,
                categories: categories,
                isDeprecated: isDeprecated,
                downloads: downloads,
                ratingScore: ratingScore,
                latestVersion: latestVersion,
                iconURL: iconURL,
                packageURL: packageURL
            )
        )
    }

    static func catalogPackageDetail(from value: Any) throws -> CatalogPackageDetail {
        guard let detail = value as? [String: Any],
              let catalogID = detail["catalog_id"] as? String,
              let catalogName = detail["catalog_name"] as? String,
              let origin = detail["origin"] as? String,
              let freshness = detail["freshness"] as? String,
              let packageValue = detail["package"] else {
            throw CoreBridgeError.invalidResponse
        }
        let format = try Self.catalogFormat(from: detail["format"])
        return CatalogPackageDetail(
            catalogID: catalogID,
            catalogName: catalogName,
            origin: origin,
            format: format,
            freshness: freshness,
            package: try Self.catalogPackage(from: packageValue)
        )
    }

    private static func catalogPackage(from value: Any) throws -> CatalogPackage {
        guard let package = value as? [String: Any],
              let id = package["id"] as? String,
              let name = package["name"] as? String,
              let author = package["author"] as? String,
              let description = package["description"] as? String,
              let releases = package["releases"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let categories = package["categories"] as? [String] ?? []
        let isDeprecated = package["is_deprecated"] as? Bool ?? false
        let downloads = Self.nonnegativeUInt64(package["downloads"])
        let ratingScore = Self.nonnegativeUInt64(package["rating_score"])
        let iconURL = package["icon_url"] as? String
        let packageURL = package["package_url"] as? String
        return CatalogPackage(
            packageID: id,
            name: name,
            author: author,
            description: description,
            readmeURL: package["readme_url"] as? String,
            categories: categories,
            isDeprecated: isDeprecated,
            downloads: downloads,
            ratingScore: ratingScore,
            iconURL: iconURL,
            packageURL: packageURL,
            releases: try releases.map(catalogRelease(from:))
        )
    }

    private static func catalogRelease(from value: [String: Any]) throws -> CatalogRelease {
        guard let version = value["version"] as? String,
              let releaseNotes = value["release_notes"] as? String,
              let dependencies = value["dependencies"] as? [[String: Any]],
              let conflicts = value["conflicts"] as? [String],
              let targets = value["targets"] as? [[String: Any]],
              let artifacts = value["artifacts"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        let parsedDependencies = try dependencies.map { dependency -> CatalogDependency in
            guard let packageID = dependency["package_id"] as? String,
                  let versionRequirement = dependency["version_requirement"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return CatalogDependency(packageID: packageID, versionRequirement: versionRequirement)
        }
        let parsedTargets = try targets.map { target -> CatalogTarget in
            guard let gameID = target["game_id"] as? String,
                  let gameBuilds = target["game_builds"] as? [String],
                  let runtimes = target["runtimes"] as? [String],
                  let operatingSystem = target["operating_system"] as? String,
                  let architecture = target["architecture"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return CatalogTarget(
                gameID: gameID,
                gameBuilds: gameBuilds,
                runtimes: runtimes,
                operatingSystem: operatingSystem,
                architecture: architecture
            )
        }
        let parsedArtifacts = try artifacts.map { artifact -> CatalogArtifact in
            guard let filename = artifact["filename"] as? String,
                  let downloadURL = artifact["download_url"] as? String,
                  let sizeNumber = artifact["size_bytes"] as? NSNumber,
                  sizeNumber.int64Value >= 0,
                  let operatingSystem = artifact["operating_system"] as? String,
                  let architecture = artifact["architecture"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            let sha256 = try Self.optionalString(artifact["sha256"] ?? NSNull())
            if let sha256, !Self.isSHA256(sha256) {
                throw CoreBridgeError.invalidResponse
            }
            let checksumStatus = artifact["checksum_status"] as? String
                ?? (sha256 != nil ? "declared" : "computed-on-download")
            guard ["declared", "computed-on-download"].contains(checksumStatus),
                  (sha256 != nil) == (checksumStatus == "declared") else {
                throw CoreBridgeError.invalidResponse
            }
            return CatalogArtifact(
                filename: filename,
                downloadURL: downloadURL,
                sizeBytes: sizeNumber.uint64Value,
                sha256: sha256,
                checksumStatus: checksumStatus,
                operatingSystem: operatingSystem,
                architecture: architecture
            )
        }
        let resolutionPreview = (value["resolution_preview"] as? [String: Any]).map { preview in
            CatalogResolutionPreview(
                status: preview["status"] as? String ?? "not-evaluated",
                errorCode: preview["error_code"] as? String,
                packageID: preview["package_id"] as? String,
                conflictingPackageID: preview["conflicting_package_id"] as? String,
                packages: (preview["packages"] as? [[String: Any]] ?? []).compactMap { package in
                    guard let packageID = package["package_id"] as? String,
                          let catalogID = package["catalog_id"] as? String,
                          let version = package["version"] as? String else {
                        return nil
                    }
                    let freshness = package["catalog_freshness"] as? String ?? "unknown"
                    return waypointString(
                        "catalog.resolution_source_detail",
                        packageID,
                        version,
                        catalogID,
                        waypointString("catalog.cache_freshness.\(freshness)")
                    )
                }
            )
        }
        return CatalogRelease(
            version: version,
            releaseNotes: releaseNotes,
            dependencies: parsedDependencies,
            conflicts: conflicts,
            targets: parsedTargets,
            artifacts: parsedArtifacts,
            resolutionPreview: resolutionPreview
        )
    }
}
