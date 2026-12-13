import SwiftUI

struct ModsScreen: View {
    private enum Page { case installed, browse, sources }
    @State private var page: Page = .installed
    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    @State private var showingAddCatalog = false
    @State private var catalogToRemove: CatalogSummary?
    @State private var showingRemoveConfirmation = false

    var body: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            VStack(alignment: .leading, spacing: 18) {
                CatalogStatusMessage(
                    message: model.catalogOperationMessage,
                    error: model.catalogErrorMessage,
                    isWorking: model.catalogMutationIsRunning || model.catalogListIsLoading
                )

                Picker(waypointString("navigation.mods"), selection: $page) {
                    Text(waypointString("mods.installed")).tag(Page.installed)
                    Text(waypointString("mods.browse")).tag(Page.browse)
                    Text(waypointString("mods.sources")).tag(Page.sources)
                }
                .pickerStyle(.segmented)
                .labelsHidden()

                switch page {
                case .installed:
                    LocalPackageImportPanel(model: model, onImport: onImportLocalPackage)
                    ProfileModsPanel(model: model)
                case .browse:
                    CatalogSearchPanel(
                        query: $model.catalogSearchQuery,
                        sourceFilterID: $model.catalogSourceFilterID,
                        installedFilter: $model.catalogInstalledFilter,
                        catalogs: model.enabledCatalogOptions,
                        results: model.catalogSearchResults,
                        hasSearched: model.catalogHasSearched,
                        searchHasError: model.catalogSearchHasError,
                        isLoading: model.catalogSearchIsLoading,
                        isMutationRunning: model.catalogMutationIsRunning || model.catalogListIsLoading,
                        isTruncated: model.catalogResultsTruncated,
                        onSearch: model.searchCatalogPackages,
                        onSelectPackage: model.openCatalogPackage
                    )
                case .sources:
                    GroupBox(waypointString("catalog.sources_heading")) {
                        VStack(alignment: .leading, spacing: 14) {
                            Text(waypointString("catalog.sources_description"))
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                            ViewThatFits(in: .horizontal) {
                                HStack {
                                    Button(waypointString("catalog.add_source"), systemImage: "plus") {
                                        showingAddCatalog = true
                                    }
                                    .buttonStyle(.glassProminent)
                                    .disabled(model.catalogMutationIsRunning || model.catalogListIsLoading)
                                    Button(waypointString("catalog.refresh_sources"), systemImage: "arrow.clockwise") {
                                        model.refreshCatalogs()
                                    }
                                    .disabled(model.catalogListIsLoading || model.catalogMutationIsRunning)
                                    Spacer(minLength: 0)
                                }
                                VStack(alignment: .leading) {
                                    Button(waypointString("catalog.add_source"), systemImage: "plus") {
                                        showingAddCatalog = true
                                    }
                                    .buttonStyle(.glassProminent)
                                    .disabled(model.catalogMutationIsRunning || model.catalogListIsLoading)
                                    Button(waypointString("catalog.refresh_sources"), systemImage: "arrow.clockwise") {
                                        model.refreshCatalogs()
                                    }
                                    .disabled(model.catalogListIsLoading || model.catalogMutationIsRunning)
                                }
                            }

                            if model.catalogListIsLoading && model.catalogs.isEmpty {
                                ProgressView(waypointString("catalog.loading_sources"))
                            } else if model.catalogs.isEmpty {
                                ContentUnavailableView {
                                    Label(waypointString("catalog.no_sources"), systemImage: "shippingbox")
                                } description: {
                                    Text(waypointString("catalog.no_sources_description"))
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                            } else {
                                LazyVStack(spacing: 10) {
                                    ForEach(model.catalogs) { catalog in
                                        CatalogSourceCard(
                                            name: catalog.name,
                                            origin: catalog.origin,
                                            enabled: catalog.enabled,
                                            indexURL: catalog.indexURL,
                                            cachedPackageCount: catalog.cachedPackageCount,
                                            fetchedAtUnixSeconds: catalog.fetchedAtUnixSeconds,
                                            freshness: catalog.freshness,
                                            lastRefreshStatus: catalog.lastRefreshStatus,
                                            lastRefreshAttemptAtUnixSeconds: catalog.lastRefreshAttemptAtUnixSeconds,
                                            lastRefreshErrorCode: catalog.lastRefreshErrorCode,
                                            isWorking: model.catalogMutationIsRunning || model.catalogListIsLoading,
                                            onSetEnabled: { enabled in model.setCatalog(catalog, enabled: enabled) },
                                            onRefresh: { model.refreshCatalog(catalog) },
                                            onRemove: {
                                                catalogToRemove = catalog
                                                showingRemoveConfirmation = true
                                            }
                                        )
                                    }
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        }
        .task {
            model.openMods()
            model.loadCatalogsIfNeeded()
        }
        .sheet(isPresented: $showingAddCatalog) {
            AddCatalogSheet(
                isWorking: model.catalogMutationIsRunning,
                onAdd: model.addCustomCatalog
            )
        }
        .sheet(item: $model.selectedCatalogPackage) { _ in
            CatalogPackageDetailSheet(model: model)
                .frame(minWidth: 620, minHeight: 520)
        }
        .confirmationDialog(
            waypointString("catalog.remove_confirmation_title", catalogToRemove?.name ?? ""),
            isPresented: $showingRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("catalog.confirm_remove"), role: .destructive) {
                if let catalogToRemove { model.removeCustomCatalog(catalogToRemove) }
                catalogToRemove = nil
            }
            Button(waypointString("action.cancel"), role: .cancel) { catalogToRemove = nil }
        } message: {
            Text(waypointString("catalog.remove_confirmation_message"))
        }
    }
}
