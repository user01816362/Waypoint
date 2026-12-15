import Foundation

extension ShellModel {
    func loadCatalogsIfNeeded() {
        guard !didLoadCatalogs else { return }
        refreshCatalogs()
    }

    func refreshCatalogs() {
        guard !catalogListIsLoading else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogListIsLoading = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.loading_sources")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let sources = try bridge.listCatalogs()
                    let presets = (try? bridge.listCatalogPresets()) ?? []
                    return CatalogListResult.success(sources, presets)
                } catch {
                    return CatalogListResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogListIsLoading = false
            switch result {
            case .success(let sources, let presets):
                self.catalogs = sources
                self.catalogPresets = presets
                self.refreshCatalogFilterOptions()
                self.didLoadCatalogs = true
                self.catalogOperationMessage = waypointString("catalog.sources_loaded", String(sources.count))
                self.searchCatalogPackages()
            case .failure(let message):
                self.catalogErrorMessage = message
                self.catalogOperationMessage = waypointString("catalog.sources_load_failed")
            }
        }
    }

    func refreshCatalogPresets() {
        guard let bridge else { return }
        Task { [weak self] in
            let presets = await Task.detached(priority: .utility) {
                try? bridge.listCatalogPresets()
            }.value
            guard let self, let presets else { return }
            self.catalogPresets = presets
        }
    }

    func addCustomCatalog(
        id: String,
        name: String,
        indexURL: String,
        catalogFormat: CatalogFormat? = nil
    ) {
        guard !catalogMutationIsRunning else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.adding_source", name)
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.source(try bridge.addCustomCatalog(
                        id: id,
                        name: name,
                        indexURL: indexURL,
                        catalogFormat: catalogFormat
                    ))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(result, success: waypointString("catalog.source_added", name))
            self.refreshCatalogPresets()
        }
    }

    func setCatalog(_ catalog: CatalogSummary, enabled: Bool) {
        guard !catalogMutationIsRunning else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString(enabled ? "catalog.enabling_source" : "catalog.disabling_source", catalog.name)
        let catalogID = catalog.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.source(try bridge.setCatalogEnabled(id: catalogID, enabled: enabled))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(
                result,
                success: waypointString(
                    enabled ? "catalog.source_enabled_message" : "catalog.source_disabled_message",
                    catalog.name
                )
            )
        }
    }

    func removeCustomCatalog(_ catalog: CatalogSummary) {
        guard !catalogMutationIsRunning else { return }
        guard catalog.origin == "user-added" else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.removing_source", catalog.name)
        let catalogID = catalog.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.removed(try bridge.removeCustomCatalog(id: catalogID))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(result, success: waypointString("catalog.source_removed", catalog.name))
            self.refreshCatalogPresets()
        }
    }

    func refreshCatalog(_ catalog: CatalogSummary) {
        guard !catalogMutationIsRunning else { return }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        catalogMutationIsRunning = true
        catalogErrorMessage = nil
        catalogOperationMessage = waypointString("catalog.refreshing_source", catalog.name)
        let catalogID = catalog.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogMutationResult.refreshed(try bridge.refreshCatalog(id: catalogID))
                } catch {
                    return CatalogMutationResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogMutationIsRunning = false
            self.finishCatalogMutation(result)
        }
    }

    func searchCatalogPackages() {
        guard !catalogSearchIsLoading, !catalogMutationIsRunning else { return }
        guard catalogSearchQuery.utf8.count <= 256 else {
            catalogSearchResults = []
            catalogResultsTruncated = false
            catalogHasSearched = true
            catalogSearchHasError = true
            catalogErrorMessage = waypointString("catalog.search_query_too_long")
            return
        }
        guard let bridge else {
            catalogErrorMessage = waypointString("error.manager_unavailable")
            catalogSearchHasError = true
            return
        }
        let query = catalogSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        let sourceID = catalogSourceFilterID.isEmpty ? nil : catalogSourceFilterID
        let gameID: String?
        if catalogGameScope == .activeGame,
           let activeGameID = selectedInstallation?.gameID,
           !activeGameID.isEmpty {
            gameID = activeGameID
        } else {
            gameID = nil
        }
        let installedFilter = catalogInstalledFilter
        catalogSearchIsLoading = true
        catalogSearchHasError = false
        catalogErrorMessage = nil
        catalogSearchResults = []
        catalogResultsTruncated = false
        catalogOperationMessage = waypointString("catalog.searching")
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogSearchResult.success(try bridge.searchCatalogs(
                        query: query,
                        sourceID: sourceID,
                        gameID: gameID,
                        installedFilter: installedFilter
                    ))
                } catch {
                    return CatalogSearchResult.failure(error.localizedDescription)
                }
            }.value
            self.catalogSearchIsLoading = false
            switch result {
            case .success(let page):
                self.catalogSearchResults = page.results
                self.catalogResultsTruncated = page.truncated
                self.catalogHasSearched = true
                self.catalogSearchHasError = false
                self.catalogOperationMessage = waypointString("catalog.search_results", String(page.results.count))
            case .failure(let message):
                self.catalogSearchResults = []
                self.catalogResultsTruncated = false
                self.catalogHasSearched = true
                self.catalogSearchHasError = true
                self.catalogErrorMessage = message
                self.catalogOperationMessage = waypointString("catalog.search_failed")
            }
        }
    }

    func openCatalogPackage(_ hit: CatalogSearchHit) {
        catalogPackageInstallReview = nil
        let fallback = CatalogPackageDetail(
            catalogID: hit.catalogID,
            catalogName: hit.catalogName,
            origin: hit.origin,
            format: hit.format,
            freshness: hit.freshness,
            package: CatalogPackage(
                packageID: hit.package.packageID,
                name: hit.package.name,
                author: hit.package.author,
                description: hit.package.description,
                readmeURL: nil,
                categories: hit.package.categories,
                isDeprecated: hit.package.isDeprecated,
                downloads: hit.package.downloads,
                ratingScore: hit.package.ratingScore,
                iconURL: hit.package.iconURL,
                packageURL: hit.package.packageURL,
                releases: []
            )
        )
        selectedCatalogPackage = fallback
        catalogPackageIsLoading = true
        catalogPackageDetailsLoaded = false
        catalogPackageErrorMessage = nil
        catalogPackageDownloadStatusMessage = ""
        catalogPackageDownloadErrorMessage = nil
        guard let bridge else {
            catalogPackageIsLoading = false
            catalogPackageErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let selectedID = fallback.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return CatalogPackageResult.success(try bridge.getCatalogPackage(
                        catalogID: hit.catalogID,
                        packageID: hit.package.packageID
                    ))
                } catch {
                    return CatalogPackageResult.failure(error.localizedDescription)
                }
            }.value
            guard self.selectedCatalogPackage?.id == selectedID else { return }
            self.catalogPackageIsLoading = false
            switch result {
            case .success(let detail):
                self.selectedCatalogPackage = detail
                self.catalogPackageDetailsLoaded = true
            case .failure(let message): self.catalogPackageErrorMessage = message
            }
        }
    }
}
