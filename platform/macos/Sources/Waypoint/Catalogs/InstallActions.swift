import Foundation

extension ShellModel {
    func canDownloadCatalogRelease(_ release: CatalogRelease) -> Bool {
        guard let profile = activeProfile,
              profileModsProfileID == profile.id,
              profileModsRevision == profile.revision,
              !profileModsIsLoading,
              profileModsErrorMessage == nil,
              !profileModMutationIsRunning,
              pendingModToggleIDs.isEmpty,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              !catalogPackageDownloadIsRunning,
              catalogPackageInstallReview == nil,
              release.resolutionPreview?.status == "ready",
              release.hasArtifactForCurrentMacBuild else {
            return false
        }
        return true
    }

    func previewCatalogPackageInstall(_ detail: CatalogPackageDetail, release: CatalogRelease) {
        guard canDownloadCatalogRelease(release),
              let profile = activeProfile,
              let expectedRevision = profileModsRevision,
              let bridge else {
            catalogPackageDownloadErrorMessage = waypointString("catalog.download_unavailable")
            return
        }

        catalogPackageDownloadIsRunning = true
        catalogPackageDownloadErrorMessage = nil
        catalogPackageDownloadStatusMessage = waypointString(
            "catalog.resolving_install_plan",
            detail.package.name,
            release.version
        )
        let packageID = detail.package.packageID
        let profileID = profile.id
        let profileName = profile.name
        let catalogID = detail.catalogID
        let version = release.version
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogPackageInstallPreviewResult.success(try bridge.previewCatalogPackageInstall(
                        catalogID: catalogID,
                        packageID: packageID,
                        version: version,
                        profileID: profileID,
                        expectedRevision: expectedRevision
                    ))
                } catch {
                    return CatalogPackageInstallPreviewResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogPackageDownloadIsRunning = false
            switch result {
            case .success(let preview):
                guard self.activeProfile?.id == profileID,
                      self.activeProfile?.revision == expectedRevision,
                      self.profileModsProfileID == profileID,
                      self.profileModsRevision == expectedRevision,
                      self.selectedCatalogPackage?.id == "\(catalogID)/\(packageID)" else {
                    self.catalogPackageInstallReview = nil
                    self.catalogPackageDownloadErrorMessage = waypointString("catalog.review_profile_changed")
                    return
                }
                self.catalogPackageDownloadErrorMessage = nil
                self.catalogPackageDownloadStatusMessage = ""
                self.catalogPackageInstallReview = CatalogPackageInstallReview(
                    id: UUID(),
                    catalogID: preview.catalogID,
                    packageID: preview.packageID,
                    packageName: detail.package.name,
                    version: preview.version,
                    profileID: preview.profileID,
                    profileName: profileName,
                    revision: preview.revision,
                    planSHA256: preview.planSHA256,
                    packages: preview.packages
                )
            case .failure(let message):
                self.catalogPackageDownloadStatusMessage = ""
                self.catalogPackageDownloadErrorMessage = message
            }
        }
    }

    func cancelCatalogPackageInstallReview(id: UUID) {
        guard catalogPackageInstallReview?.id == id else { return }
        catalogPackageInstallReview = nil
    }

    func confirmCatalogPackageInstallReview(id: UUID) {
        guard let review = catalogPackageInstallReview, review.id == id,
              activeProfile?.id == review.profileID,
              activeProfile?.revision == review.revision,
              profileModsProfileID == review.profileID,
              profileModsRevision == review.revision,
              selectedCatalogPackage?.id == "\(review.catalogID)/\(review.packageID)",
              let bridge else {
            catalogPackageInstallReview = nil
            catalogPackageDownloadErrorMessage = waypointString("catalog.review_profile_changed")
            return
        }
        catalogPackageInstallReview = nil
        catalogPackageDownloadIsRunning = true
        catalogPackageDownloadErrorMessage = nil
        catalogPackageDownloadStatusMessage = waypointString(
            "catalog.downloading",
            review.packageName,
            review.version
        )
        let expectedRevision = review.revision
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogPackageDownloadTaskResult.success(try bridge.downloadCatalogPackage(
                        catalogID: review.catalogID,
                        packageID: review.packageID,
                        version: review.version,
                        profileID: review.profileID,
                        expectedRevision: expectedRevision,
                        expectedPlanSHA256: review.planSHA256
                    ))
                } catch {
                    return CatalogPackageDownloadTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogPackageDownloadIsRunning = false
            switch result {
            case .success(let receipt):
                self.catalogPackageDownloadErrorMessage = nil
                self.catalogPackageDownloadStatusMessage = receipt.cleanupPending
                    ? waypointString("catalog.download_completed_recovery", review.profileName)
                    : waypointString("catalog.download_completed", review.profileName)
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
                self.searchCatalogPackages()
            case .failure(let message):
                self.catalogPackageDownloadStatusMessage = ""
                self.catalogPackageDownloadErrorMessage = message
            }
        }
    }

    func finishCatalogMutation(_ result: CatalogMutationResult, success: String? = nil) {
        switch result {
        case .source(let source):
            replaceCatalog(source)
            if !source.enabled && catalogSourceFilterID == source.id {
                catalogSourceFilterID = ""
            }
            catalogOperationMessage = success ?? ""
            catalogErrorMessage = nil
            searchCatalogPackages()
        case .removed(let catalogID):
            catalogs.removeAll { $0.id == catalogID }
            refreshCatalogFilterOptions()
            if catalogSourceFilterID == catalogID { catalogSourceFilterID = "" }
            catalogOperationMessage = success ?? ""
            catalogErrorMessage = nil
            searchCatalogPackages()
        case .refreshed(let refreshed):
            replaceCatalog(refreshed.catalog)
            catalogOperationMessage = waypointString(
                "catalog.source_refreshed_count",
                refreshed.catalog.name,
                String(refreshed.packageCount)
            )
            catalogErrorMessage = nil
            searchCatalogPackages()
        case .failure(let message):
            catalogOperationMessage = waypointString("catalog.operation_failed")
            catalogErrorMessage = message
            if let bridge {
                Task {
                    let sources = await Task.detached(priority: .utility) {
                        try? bridge.listCatalogs()
                    }.value
                    guard let sources else { return }
                    self.catalogs = sources
                    self.refreshCatalogFilterOptions()
                }
            }
        }
    }

    private func replaceCatalog(_ catalog: CatalogSummary) {
        if let index = catalogs.firstIndex(where: { $0.id == catalog.id }) {
            catalogs[index] = catalog
        } else {
            catalogs.append(catalog)
            catalogs.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        }
        refreshCatalogFilterOptions()
    }

    func refreshCatalogFilterOptions() {
        enabledCatalogOptions = catalogs.compactMap { catalog in
            catalog.enabled ? CatalogFilterOption(id: catalog.id, name: catalog.name) : nil
        }
    }
}
