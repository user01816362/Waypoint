import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct ModsScreen: View {
    private enum Page { case installed, browse, sources }
    @State private var page: Page = .installed
    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    @State private var showingAddCatalog = false
    @State private var catalogToRemove: CatalogSummary?
    @State private var isDropTargeted = false

    private var canAcceptModDrop: Bool {
        page == .installed
            && !model.localPackageReviewIsRunning
            && !model.localPackageImportIsRunning
            && !model.profileUpdatePreviewIsRunning
            && !model.profileUpdateIsRunning
    }

    private var enabledModCount: Int {
        if let profile = model.activeProfile, model.profileModsProfileID == profile.id {
            return model.profileMods.filter(\.enabled).count
        }
        return model.activeProfile?.enabledCount ?? 0
    }

    private var totalModCount: Int {
        if let profile = model.activeProfile, model.profileModsProfileID == profile.id {
            return model.profileMods.count
        }
        return model.activeProfile?.installedCount ?? 0
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            VStack(alignment: .leading, spacing: 18) {
                ModsWorkspaceContextBar(
                    gameIcon: model.selectedInstallation.flatMap { model.installationIcon(for: $0) },
                    gameName: model.selectedInstallation?.displayName,
                    profileName: model.activeProfile?.name,
                    enabledCount: enabledModCount,
                    totalCount: totalModCount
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
                    ProfileModsPanel(
                        model: model,
                        onImportLocalPackage: onImportLocalPackage
                    )
                case .browse:
                    CatalogStatusMessage(
                        message: model.catalogOperationMessage,
                        error: model.catalogErrorMessage,
                        isWorking: model.catalogMutationIsRunning || model.catalogListIsLoading
                    )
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
                    CatalogStatusMessage(
                        message: model.catalogOperationMessage,
                        error: model.catalogErrorMessage,
                        isWorking: model.catalogMutationIsRunning || model.catalogListIsLoading
                    )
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
                                            onRemove: { catalogToRemove = catalog }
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
        .dropDestination(for: URL.self, isEnabled: canAcceptModDrop) { urls, _ in
            isDropTargeted = false
            guard urls.count == 1, let url = urls.first, url.isFileURL else {
                model.reportLocalPackageError(waypointString("mods.drop_one"))
                return
            }
            guard let profile = model.activeProfile else {
                model.reportLocalPackageError(waypointString("mods.local_package_profile_required"))
                return
            }
            model.reviewLocalPackage(at: url, for: profile)
        }
        .onDropSessionUpdated { session in
            guard canAcceptModDrop else {
                isDropTargeted = false
                return
            }
            switch session.phase {
            case .entering, .active:
                isDropTargeted = true
            default:
                isDropTargeted = false
            }
        }
        .overlay {
            if isDropTargeted && canAcceptModDrop {
                ModsDropOverlay()
            }
        }
        .onChange(of: page) { _, newPage in
            if newPage != .installed {
                isDropTargeted = false
            }
        }
        .onDisappear {
            isDropTargeted = false
        }
        .task {
            model.loadGameInstallationsIfNeeded()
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
            item: $catalogToRemove,
            titleVisibility: .visible
        ) { catalog in
            Button(waypointString("catalog.confirm_remove"), role: .destructive) {
                model.removeCustomCatalog(catalog)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
            Text(waypointString("catalog.remove_confirmation_message"))
        }
    }
}

private struct ModsWorkspaceContextBar: View {
    let gameIcon: NSImage?
    let gameName: String?
    let profileName: String?
    let enabledCount: Int
    let totalCount: Int

    var body: some View {
        HStack(spacing: 12) {
            if let gameIcon {
                Image(nsImage: gameIcon)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 28, height: 28)
                    .accessibilityHidden(true)
            } else {
                Image(systemName: "gamecontroller")
                    .font(.title3)
                    .foregroundStyle(.secondary)
                    .frame(width: 28, height: 28)
                    .accessibilityHidden(true)
            }

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    Text(gameName ?? waypointString("mods.context_no_game"))
                        .font(.headline)
                        .lineLimit(1)
                    Text(verbatim: "·")
                        .foregroundStyle(.secondary)
                    Label(
                        profileName ?? waypointString("mods.no_active_profile"),
                        systemImage: "person.crop.square"
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(gameName ?? waypointString("mods.context_no_game"))
                        .font(.headline)
                        .lineLimit(1)
                    Text(profileName ?? waypointString("mods.no_active_profile"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 8)

            if profileName != nil {
                Text(waypointString("mods.context_counts", enabledCount.formatted(), totalCount.formatted()))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background {
                        Capsule().fill(.separator.opacity(0.18))
                    }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }
}

private struct ModsDropOverlay: View {
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16)
                .fill(.ultraThinMaterial)
            RoundedRectangle(cornerRadius: 16)
                .strokeBorder(
                    Color.accentColor,
                    style: StrokeStyle(lineWidth: 2, dash: [8, 5])
                )
            VStack(spacing: 10) {
                Image(systemName: "square.and.arrow.down")
                    .font(.largeTitle)
                    .foregroundStyle(Color.accentColor)
                Text(waypointString("mods.drop_overlay_title"))
                    .font(.title3.weight(.semibold))
                Text(waypointString("mods.local_package_description"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .padding(24)
        }
        .padding(20)
        .allowsHitTesting(false)
    }
}
