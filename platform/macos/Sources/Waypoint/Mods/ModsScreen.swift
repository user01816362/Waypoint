import SwiftUI
import UniformTypeIdentifiers

private struct AddCatalogSheetContext: Identifiable {
    let id = UUID()
    let preset: CatalogPresetSummary?
}

struct ModsScreen: View {
    private enum Page { case installed, browse, sources }

    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    let onOpenConfiguration: () -> Void

    @State private var page: Page = .installed
    @State private var addCatalogContext: AddCatalogSheetContext?
    @State private var catalogToRemove: CatalogSummary?
    @State private var isDropTargeted = false
    @State private var inspectedPackageID: String?
    @State private var isInspectorPresented = false
    @State private var showingRestoreVanillaConfirmation = false
    @State private var showingRecoverDeploymentConfirmation = false

    private var canAcceptModDrop: Bool {
        page == .installed
            && !model.localPackageReviewIsRunning
            && !model.localPackageImportIsRunning
            && !model.profileUpdatePreviewIsRunning
            && !model.profileUpdateIsRunning
    }

    private var inspectedMod: ProfileModSummary? {
        guard let inspectedPackageID else { return nil }
        return model.profileMods.first { $0.packageID == inspectedPackageID }
    }

    private var canScopeCatalogToActiveGame: Bool {
        model.selectedInstallation?.gameID?.isEmpty == false
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            VStack(alignment: .leading, spacing: 16) {
                ModsStatusAndDeployStrip(
                    model: model,
                    onDeploy: model.previewActiveProfileDeployment,
                    onVerify: model.verifyActiveDeployment,
                    onRequestRestoreVanilla: { showingRestoreVanillaConfirmation = true },
                    onRequestRecoverDeployment: { showingRecoverDeploymentConfirmation = true },
                    onOpenLaunchOptions: {
                        if let installation = model.selectedInstallation {
                            model.openLaunchOptions(for: installation)
                        }
                    }
                )

                DeploymentStatusBanner(
                    isOperating: model.deploymentOperationIsRunning,
                    statusMessage: model.deploymentStatusMessage,
                    errorMessage: model.deploymentErrorMessage,
                    verification: model.deploymentVerification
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
                        onImportLocalPackage: onImportLocalPackage,
                        inspectedPackageID: isInspectorPresented ? inspectedPackageID : nil,
                        onInspectPackage: { packageID in
                            inspectedPackageID = packageID
                            isInspectorPresented = true
                        },
                        onEditConfig: { packageID in
                            model.selectedConfigurationPackageID = packageID
                            onOpenConfiguration()
                        }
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
                        gameScope: $model.catalogGameScope,
                        canScopeToActiveGame: canScopeCatalogToActiveGame,
                        activeGameName: model.selectedInstallation?.displayName,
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
                    CatalogSourcesSection(
                        catalogs: model.catalogs,
                        presets: model.catalogPresets,
                        activeGameID: model.selectedInstallation?.gameID,
                        isLoading: model.catalogListIsLoading,
                        isMutationRunning: model.catalogMutationIsRunning,
                        onAddCustom: { addCatalogContext = AddCatalogSheetContext(preset: nil) },
                        onSelectPreset: { preset in addCatalogContext = AddCatalogSheetContext(preset: preset) },
                        onRefreshSources: model.refreshCatalogs,
                        onSetEnabled: { catalog, enabled in model.setCatalog(catalog, enabled: enabled) },
                        onRefreshCatalog: model.refreshCatalog,
                        onRemoveCatalog: { catalogToRemove = $0 }
                    )
                }
            }
        }
        .inspector(isPresented: $isInspectorPresented) {
            if let mod = inspectedMod, let profile = model.activeProfile {
                ProfileModInspectorView(
                    model: model,
                    mod: mod,
                    profileID: profile.id,
                    profileRevision: model.profileModsRevision ?? profile.revision,
                    onEditConfig: {
                        model.selectedConfigurationPackageID = mod.packageID
                        onOpenConfiguration()
                    },
                    onClose: { isInspectorPresented = false }
                )
                .inspectorColumnWidth(min: 290, ideal: 330, max: 400)
            } else {
                ContentUnavailableView {
                    Label(waypointString("mods.inspector_empty"), systemImage: "sidebar.right")
                }
                .inspectorColumnWidth(min: 290, ideal: 330, max: 400)
            }
        }
        .dropDestination(for: URL.self, isEnabled: canAcceptModDrop) { urls, session in
            isDropTargeted = false
            guard session.localSession == nil else { return }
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
            guard canAcceptModDrop, session.localSession == nil else {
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
                isInspectorPresented = false
            }
        }
        .onChange(of: model.profileMods) { _, mods in
            if let id = inspectedPackageID, !mods.contains(where: { $0.packageID == id }) {
                isInspectorPresented = false
                inspectedPackageID = nil
            }
        }
        .onChange(of: model.selectedInstallation?.gameID) { _, newGameID in
            if newGameID?.isEmpty != false {
                if model.catalogGameScope == .activeGame {
                    model.catalogGameScope = .allGames
                    if model.catalogHasSearched {
                        model.searchCatalogPackages()
                    }
                }
            } else if model.catalogGameScope == .activeGame && model.catalogHasSearched {
                model.searchCatalogPackages()
            }
        }
        .onDisappear {
            isDropTargeted = false
        }
        .task {
            model.loadGameInstallationsIfNeeded()
            model.openMods()
            model.loadCatalogsIfNeeded()
            model.refreshDeploymentStatus()
        }
        .sheet(item: $addCatalogContext) { context in
            AddCatalogSheet(
                preset: context.preset,
                isWorking: model.catalogMutationIsRunning,
                onAdd: { id, name, url, format in
                    model.addCustomCatalog(id: id, name: name, indexURL: url, catalogFormat: format)
                }
            )
        }
        .sheet(item: $model.selectedCatalogPackage) { _ in
            CatalogPackageDetailSheet(model: model)
                .frame(minWidth: 620, minHeight: 520)
        }
        .sheet(item: $model.deploymentPreview) { preview in
            DeploymentPreviewSheet(
                preview: preview,
                isWorking: model.deploymentOperationIsRunning,
                onConfirm: { model.confirmProfileDeployment(preview) },
                onCancel: model.dismissDeploymentPreview
            )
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
        .confirmationDialog(
            waypointString("deploy.restore_vanilla_confirm_title"),
            isPresented: $showingRestoreVanillaConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("deploy.restore_vanilla_confirm_action"), role: .destructive) {
                model.restoreActiveInstallationVanilla()
            }
            .disabled(model.deploymentOperationIsRunning)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("deploy.restore_vanilla_confirm_message"))
        }
        .confirmationDialog(
            waypointString("deploy.recover_confirm_title"),
            isPresented: $showingRecoverDeploymentConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("deploy.recover_confirm_action"), role: .destructive) {
                model.recoverActiveInstallationDeployment()
            }
            .disabled(model.deploymentOperationIsRunning)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("deploy.recover_confirm_message"))
        }
        .alert(
            cascadeAlertTitle(for: model.pendingCascadeToggle),
            item: $model.pendingCascadeToggle
        ) { preview in
            if !preview.missingDependencies.isEmpty {
                Button(waypointString("action.done"), role: .cancel) {
                    model.dismissCascadeToggle()
                }
            } else if preview.targetEnabled {
                Button(waypointString("mods.cascade_enable_confirm")) {
                    model.confirmCascadeToggle(preview)
                }
                Button(waypointString("action.cancel"), role: .cancel) {
                    model.dismissCascadeToggle()
                }
            } else {
                Button(waypointString("mods.cascade_disable_confirm"), role: .destructive) {
                    model.confirmCascadeToggle(preview)
                }
                Button(waypointString("action.cancel"), role: .cancel) {
                    model.dismissCascadeToggle()
                }
            }
        } message: { preview in
            Text(cascadeAlertMessage(for: preview))
        }
    }

    private func cascadeAlertTitle(for preview: ModTogglePreview?) -> String {
        guard let preview else { return "" }
        if !preview.missingDependencies.isEmpty {
            return waypointString("mods.cascade_missing_title", preview.packageID)
        }
        if preview.targetEnabled {
            return waypointString("mods.cascade_enable_title", preview.packageID)
        }
        return waypointString("mods.cascade_disable_title", preview.packageID)
    }

    private func cascadeAlertMessage(for preview: ModTogglePreview) -> String {
        if !preview.missingDependencies.isEmpty {
            return waypointString(
                "mods.cascade_missing_message",
                preview.packageID,
                preview.missingDependencies.formatted(.list(type: .and))
            )
        }
        if preview.targetEnabled {
            return waypointString(
                "mods.cascade_enable_message",
                preview.packageID,
                preview.dependenciesToEnable.formatted(.list(type: .and))
            )
        }
        return waypointString(
            "mods.cascade_disable_message",
            preview.packageID,
            preview.dependantsToDisable.formatted(.list(type: .and))
        )
    }
}
