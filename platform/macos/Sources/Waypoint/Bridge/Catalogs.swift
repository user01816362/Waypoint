import Foundation

extension CoreBridge {
    func listCatalogs() throws -> [CatalogSummary] {
        let result = try request(["type": "list-catalogs"])
        guard let payload = result as? [String: Any],
              let catalogs = payload["catalogs"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        return try catalogs.map(Self.catalogSummary(from:))
    }

    func listCatalogPresets() throws -> [CatalogPresetSummary] {
        let result = try request(["type": "list-catalog-presets"])
        guard let payload = result as? [String: Any],
              let presets = payload["presets"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        return try presets.map(Self.catalogPresetSummary(from:))
    }

    func addCustomCatalog(
        id: String,
        name: String,
        indexURL: String,
        catalogFormat: CatalogFormat? = nil
    ) throws -> CatalogSummary {
        var command: [String: Any] = [
            "type": "add-custom-catalog",
            "id": id,
            "name": name,
            "index_url": indexURL,
            "confirmed": true,
        ]
        if let catalogFormat {
            command["catalog_format"] = catalogFormat.rawValue
        }
        let result = try request(command)
        guard let payload = result as? [String: Any],
              let catalog = payload["catalog"] else {
            throw CoreBridgeError.invalidResponse
        }
        return try Self.catalogSummary(from: catalog)
    }

    func setCatalogEnabled(id: String, enabled: Bool) throws -> CatalogSummary {
        let result = try request([
            "type": "set-catalog-enabled",
            "id": id,
            "enabled": enabled,
        ])
        guard let payload = result as? [String: Any],
              let catalog = payload["catalog"] else {
            throw CoreBridgeError.invalidResponse
        }
        return try Self.catalogSummary(from: catalog)
    }

    func removeCustomCatalog(id: String) throws -> String {
        let result = try request([
            "type": "remove-custom-catalog",
            "id": id,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              let removedID = payload["removed_catalog_id"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        return removedID
    }

    func refreshCatalog(id: String) throws -> CatalogRefreshResult {
        let result = try request(["type": "refresh-catalog", "id": id])
        guard let payload = result as? [String: Any],
              let catalog = payload["catalog"],
              let packageCount = (payload["package_count"] as? NSNumber)?.intValue,
              packageCount >= 0 else {
            throw CoreBridgeError.invalidResponse
        }
        let summary = try Self.catalogSummary(from: catalog)
        guard summary.id == id,
              summary.lastRefreshStatus == "succeeded",
              summary.cachedPackageCount == packageCount,
              summary.lastRefreshErrorCode == nil else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogRefreshResult(
            catalog: summary,
            packageCount: packageCount
        )
    }

    func searchCatalogs(
        query: String,
        sourceID: String?,
        gameID: String? = nil,
        installedFilter: CatalogProfileFilter
    ) throws -> CatalogSearchPage {
        let sourceValue: Any = sourceID.map { $0 as Any } ?? NSNull()
        let gameValue: Any = gameID.map { $0 as Any } ?? NSNull()
        let result = try request([
            "type": "search-catalogs",
            "query": query,
            "source_id": sourceValue,
            "game_id": gameValue,
            "installed_filter": installedFilter.rawValue,
        ])
        return try Self.catalogSearchPage(from: result)
    }

    func getCatalogPackage(catalogID: String, packageID: String) throws -> CatalogPackageDetail {
        let result = try request([
            "type": "get-catalog-package",
            "catalog_id": catalogID,
            "package_id": packageID,
        ])
        return try Self.catalogPackageDetail(from: result)
    }

    func previewCatalogPackageInstall(
        catalogID: String,
        packageID: String,
        version: String,
        profileID: String,
        expectedRevision: UInt64
    ) throws -> CatalogPackageInstallPreview {
        let result = try request([
            "type": "preview-catalog-package-install",
            "catalog_id": catalogID,
            "package_id": packageID,
            "version": version,
            "profile_id": profileID,
            "expected_revision": expectedRevision,
        ])
        guard let payload = result as? [String: Any],
              payload["catalog_id"] as? String == catalogID,
              payload["package_id"] as? String == packageID,
              payload["version"] as? String == version,
              payload["profile_id"] as? String == profileID,
              Self.nonnegativeUInt64(payload["revision"]) == expectedRevision,
              payload["game_files_modified"] as? Bool == false,
              let planSHA256 = payload["plan_sha256"] as? String,
              Self.isSHA256(planSHA256),
              let rawPackages = payload["plan_packages"] as? [[String: Any]],
              !rawPackages.isEmpty,
              rawPackages.count <= 256 else {
            throw CoreBridgeError.invalidResponse
        }
        let packages = try rawPackages.map { try Self.profileModUpdatePlanPackage(from: $0) }
        guard Set(packages.map(\.packageID)).count == packages.count,
              let root = packages.first(where: { $0.packageID == packageID }),
              root.version == version else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogPackageInstallPreview(
            catalogID: catalogID,
            packageID: packageID,
            version: version,
            profileID: profileID,
            revision: expectedRevision,
            planSHA256: planSHA256,
            packages: packages
        )
    }

    func downloadCatalogPackage(
        catalogID: String,
        packageID: String,
        version: String,
        profileID: String,
        expectedRevision: UInt64,
        expectedPlanSHA256: String
    ) throws -> CatalogPackageDownloadReceipt {
        if !Self.isSHA256(expectedPlanSHA256) {
            throw CoreBridgeError.invalidResponse
        }
        let command: [String: Any] = [
            "type": "download-catalog-package",
            "catalog_id": catalogID,
            "package_id": packageID,
            "version": version,
            "profile_id": profileID,
            "expected_revision": expectedRevision,
            "expected_plan_sha256": expectedPlanSHA256,
            "confirmed": true,
        ]
        let result = try request(command)
        guard let payload = result as? [String: Any],
              payload["profile_id"] as? String == profileID,
              payload["root_package_id"] as? String == packageID,
              payload["root_version"] as? String == version,
              let revision = Self.nonnegativeUInt64(payload["revision"]),
              let packageCount = Self.nonnegativeInt(payload["package_count"]),
              packageCount > 0,
              let downloadedCount = Self.nonnegativeInt(payload["downloaded_count"]),
              let reusedCount = Self.nonnegativeInt(payload["reused_count"]),
              let cleanupPending = payload["cleanup_pending"] as? Bool,
              payload["game_files_modified"] as? Bool == false,
              payload["modded_launch_available"] is Bool else {
            throw CoreBridgeError.invalidResponse
        }
        let (reportedPackageCount, countOverflow) = downloadedCount.addingReportingOverflow(reusedCount)
        guard !countOverflow, reportedPackageCount == packageCount else {
            throw CoreBridgeError.invalidResponse
        }
        return CatalogPackageDownloadReceipt(
            revision: revision,
            packageCount: packageCount,
            downloadedCount: downloadedCount,
            reusedCount: reusedCount,
            cleanupPending: cleanupPending
        )
    }
}
