import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct ModsScreen: View {
    private enum Page { case installed, browse, sources }

    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    let onBackToLibrary: () -> Void
    let onOpenConfiguration: () -> Void
    let onCreateProfile: () -> Void

    @State private var page: Page = .installed
    @State private var showingAddCatalog = false
    @State private var catalogToRemove: CatalogSummary?
    @State private var isDropTargeted = false
    @State private var inspectedPackageID: String?
    @State private var isInspectorPresented = false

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

    private var scopedProfiles: [ProfileSummary] {
        model.profiles.filter { $0.target == model.selectedProfileTarget }
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            VStack(alignment: .leading, spacing: 16) {
                ModsGameHeroStrip(
                    model: model,
                    profiles: scopedProfiles,
                    onBackToLibrary: onBackToLibrary,
                    onCreateProfile: onCreateProfile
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
                                    .buttonStyle(.glass)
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
                                    .buttonStyle(.glass)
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
                isInspectorPresented = false
            }
        }
        .onChange(of: model.profileMods) { _, mods in
            if let id = inspectedPackageID, !mods.contains(where: { $0.packageID == id }) {
                isInspectorPresented = false
                inspectedPackageID = nil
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

private struct ModsGameHeroStrip: View {
    let model: ShellModel
    let profiles: [ProfileSummary]
    let onBackToLibrary: () -> Void
    let onCreateProfile: () -> Void

    @State private var showingHealthPopover = false

    private var gameIcon: NSImage? {
        model.selectedInstallation.flatMap { model.installationIcon(for: $0) }
    }

    private var enabledCount: Int {
        if let profile = model.activeProfile, model.profileModsProfileID == profile.id {
            return model.profileMods.filter(\.enabled).count
        }
        return model.activeProfile?.enabledCount ?? 0
    }

    private var totalCount: Int {
        if let profile = model.activeProfile, model.profileModsProfileID == profile.id {
            return model.profileMods.count
        }
        return model.activeProfile?.installedCount ?? 0
    }

    var body: some View {
        HStack(spacing: 10) {
            Button(action: onBackToLibrary) {
                Label(waypointString("navigation.library"), systemImage: "chevron.left")
            }
            .buttonStyle(.glass)
            .controlSize(.small)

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

            Text(model.selectedInstallation?.displayName ?? waypointString("mods.context_no_game"))
                .font(.headline)
                .lineLimit(1)

            Menu {
                if profiles.isEmpty {
                    Text(waypointString("toolbar.no_profiles"))
                } else {
                    ForEach(profiles) { profile in
                        Button {
                            model.selectProfile(profile)
                        } label: {
                            if profile.isActive {
                                Label(profile.name, systemImage: "checkmark")
                            } else {
                                Text(profile.name)
                            }
                        }
                    }
                }
                Divider()
                Button(waypointString("profile.create"), systemImage: "plus", action: onCreateProfile)
            } label: {
                HStack(spacing: 4) {
                    Text(model.activeProfile?.name ?? waypointString("mods.no_active_profile"))
                        .font(.subheadline.weight(.medium))
                        .lineLimit(1)
                    if model.activeProfile != nil {
                        Text(verbatim: "(\(enabledCount)/\(totalCount))")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .menuStyle(.button)
            .buttonStyle(.glass)
            .controlSize(.small)

            if model.activeProfile != nil {
                Button {
                    showingHealthPopover.toggle()
                } label: {
                    ProfileHealthBadgeLabel(
                        report: model.profileHealthReport,
                        isLoading: model.profileHealthIsLoading
                    )
                }
                .buttonStyle(.plain)
                .popover(isPresented: $showingHealthPopover, arrowEdge: .bottom) {
                    ProfileHealthPopover(
                        report: model.profileHealthReport,
                        isLoading: model.profileHealthIsLoading,
                        isBusy: model.profileModMutationIsRunning
                            || model.profileModsIsLoading
                            || model.profileUpdatePreviewIsRunning
                            || model.profileUpdateIsRunning
                            || !model.pendingModToggleIDs.isEmpty,
                        onRefresh: model.refreshProfileHealth,
                        onFixDependencies: { issue in
                            showingHealthPopover = false
                            model.fixDisabledDependencies(for: issue)
                        }
                    )
                }
            }

            Spacer(minLength: 4)

            if model.canPlaySelectedInstallation {
                if model.isSelectedInstallationRunning {
                    Label(waypointString("library.running"), systemImage: "play.circle.fill")
                        .font(.callout.weight(.medium))
                        .foregroundStyle(.green)
                } else {
                    Button {
                        model.playSelectedInstallation()
                    } label: {
                        Label(
                            waypointString(model.isSelectedInstallationOpening ? "library.starting" : "library.play"),
                            systemImage: "play.fill"
                        )
                    }
                    .buttonStyle(.glassProminent)
                    .controlSize(.small)
                    .disabled(model.gameLibraryIsOperating || model.isSelectedInstallationOpening)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }
}

private struct ProfileHealthBadgeLabel: View {
    let report: ProfileHealthReport?
    let isLoading: Bool

    var body: some View {
        HStack(spacing: 5) {
            if isLoading && report == nil {
                ProgressView()
                    .controlSize(.mini)
                Text(waypointString("mods.health_checking"))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
            } else if let report {
                switch report.status {
                case .healthy:
                    Image(systemName: "checkmark.shield.fill")
                        .foregroundStyle(.green)
                    Text(waypointString("mods.health_healthy"))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.green)
                case .warning:
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(waypointString("mods.health_warnings", report.warningCount.formatted()))
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(.orange)
                case .error:
                    let total = report.errorCount + report.warningCount
                    Image(systemName: "xmark.octagon.fill")
                        .foregroundStyle(.red)
                    Text(waypointString("mods.health_issues", total.formatted()))
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(.red)
                }
            } else {
                Image(systemName: "shield")
                    .foregroundStyle(.secondary)
                Text(waypointString("mods.health_title"))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background {
            Capsule().fill(badgeFillColor)
        }
    }

    private var badgeFillColor: Color {
        guard let report else { return Color.secondary.opacity(0.14) }
        switch report.status {
        case .healthy: return Color.green.opacity(0.14)
        case .warning: return Color.orange.opacity(0.16)
        case .error: return Color.red.opacity(0.16)
        }
    }
}

private struct ProfileHealthPopover: View {
    let report: ProfileHealthReport?
    let isLoading: Bool
    let isBusy: Bool
    let onRefresh: () -> Void
    let onFixDependencies: (ProfileHealthIssue) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(waypointString("mods.health_title"))
                        .font(.headline)
                    Spacer()
                    if isLoading {
                        ProgressView()
                            .controlSize(.small)
                    }
                    Button(waypointString("action.refresh"), systemImage: "arrow.clockwise", action: onRefresh)
                        .labelStyle(.iconOnly)
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(isLoading)
                }

                if let report {
                    HStack(spacing: 12) {
                        healthCounter(waypointString("mods.health_errors_label"), value: report.errorCount, color: report.errorCount > 0 ? .red : .secondary)
                        healthCounter(waypointString("mods.health_warnings_label"), value: report.warningCount, color: report.warningCount > 0 ? .orange : .secondary)
                        healthCounter(waypointString("mods.health_conflicts_label"), value: report.fileConflictCount, color: report.fileConflictCount > 0 ? .orange : .secondary)
                        healthCounter(waypointString("mods.health_updates_label"), value: report.updateAvailableCount, color: report.updateAvailableCount > 0 ? .accentColor : .secondary)
                    }

                    Divider()

                    if report.issues.isEmpty {
                        Label(waypointString("mods.health_no_issues"), systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                            .font(.callout)
                    } else {
                        VStack(alignment: .leading, spacing: 10) {
                            ForEach(report.issues) { issue in
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack(alignment: .top, spacing: 6) {
                                        Image(systemName: severitySymbol(for: issue.severity))
                                            .foregroundStyle(severityColor(for: issue.severity))
                                            .font(.callout)
                                        VStack(alignment: .leading, spacing: 2) {
                                            if let pkg = issue.packageID {
                                                Text(pkg)
                                                    .font(.callout.weight(.semibold))
                                            }
                                            Text(issue.detail)
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                                .fixedSize(horizontal: false, vertical: true)
                                            if !issue.relatedPackages.isEmpty {
                                                Text(issue.relatedPackages.joined(separator: ", "))
                                                    .font(.caption2.monospaced())
                                                    .foregroundStyle(.secondary)
                                                    .fixedSize(horizontal: false, vertical: true)
                                            }
                                        }
                                    }
                                    if issue.fixableAction == "enable-dependencies" {
                                        Button(waypointString("mods.health_fix_enable_dependencies"), systemImage: "wand.and.stars") {
                                            onFixDependencies(issue)
                                        }
                                        .buttonStyle(.glassProminent)
                                        .controlSize(.small)
                                        .disabled(isBusy)
                                        .padding(.top, 2)
                                    }
                                }
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    }
                } else {
                    Text(waypointString("mods.health_unavailable"))
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(16)
        }
        .frame(minWidth: 380, maxWidth: 380, maxHeight: 460)
    }

    private func healthCounter(_ label: String, value: Int, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(value.formatted())
                .font(.headline.monospacedDigit())
                .foregroundStyle(color)
            Text(label)
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func severitySymbol(for severity: String) -> String {
        switch severity {
        case "error": "xmark.octagon.fill"
        case "warning": "exclamationmark.triangle.fill"
        default: "info.circle.fill"
        }
    }

    private func severityColor(for severity: String) -> Color {
        switch severity {
        case "error": .red
        case "warning": .orange
        default: .secondary
        }
    }
}

private struct ProfileModInspectorView: View {
    let model: ShellModel
    let mod: ProfileModSummary
    let profileID: String
    let profileRevision: UInt64
    let onEditConfig: () -> Void
    let onClose: () -> Void

    @State private var versionEditKind: ModVersionEditKind = .pin
    @State private var showingVersionEditor = false
    @State private var versionText = ""
    @State private var showingRemoveConfirmation = false

    private var isBusy: Bool {
        model.profileModsIsLoading
            || model.profileModMutationIsRunning
            || model.profileUpdatePreviewIsRunning
            || model.profileUpdateIsRunning
            || !model.pendingModToggleIDs.isEmpty
    }

    private var loadOrderPosition: Int? {
        model.profileLoadOrder.firstIndex(of: mod.packageID)
    }

    private var relevantConflicts: [ProfileFileConflict] {
        model.profileFileConflicts.filter { $0.packages.contains(mod.packageID) }
    }

    private var installedMap: [String: Bool] {
        Dictionary(uniqueKeysWithValues: model.profileMods.map { ($0.packageID, $0.enabled) })
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(mod.packageID)
                            .font(.headline)
                            .textSelection(.enabled)
                        Text(waypointString("mods.package_version", mod.version))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 8)
                    Button(action: onClose) {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(waypointString("catalog.close_details"))
                }

                HStack(spacing: 8) {
                    Button(waypointString("mods.edit_config"), systemImage: "slider.horizontal.3", action: onEditConfig)
                        .buttonStyle(.glassProminent)
                        .controlSize(.small)
                    Button(waypointString("action.delete"), systemImage: "trash", role: .destructive) {
                        showingRemoveConfirmation = true
                    }
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .disabled(isBusy)
                }

                Divider()

                // Load Order controls
                VStack(alignment: .leading, spacing: 8) {
                    Text(waypointString("mods.load_order_section"))
                        .font(.subheadline.weight(.semibold))
                    HStack {
                        if let pos = loadOrderPosition {
                            Text(waypointString(
                                "mods.load_order_position_of",
                                (pos + 1).formatted(),
                                model.profileLoadOrder.count.formatted()
                            ))
                            .font(.callout.monospacedDigit())
                            .foregroundStyle(.secondary)
                        } else {
                            Text(waypointString("mods.load_order_unset"))
                                .font(.callout)
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button {
                            model.reorderProfileMod(mod.packageID, delta: -1)
                        } label: {
                            Image(systemName: "arrow.up")
                        }
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(isBusy || (loadOrderPosition ?? 0) <= 0)
                        .accessibilityLabel(waypointString("mods.move_up"))
                        .help(waypointString("mods.move_up"))

                        Button {
                            model.reorderProfileMod(mod.packageID, delta: 1)
                        } label: {
                            Image(systemName: "arrow.down")
                        }
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(isBusy || loadOrderPosition.map { $0 + 1 >= model.profileLoadOrder.count } ?? true)
                        .accessibilityLabel(waypointString("mods.move_down"))
                        .help(waypointString("mods.move_down"))
                    }
                }

                Divider()

                // Provenance
                VStack(alignment: .leading, spacing: 6) {
                    Text(waypointString("mods.provenance_section"))
                        .font(.subheadline.weight(.semibold))
                    Label(
                        profileModSourceLabel(mod.source),
                        systemImage: mod.source.kind == "local" ? "archivebox" : "shippingbox"
                    )
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                    if let sha256 = mod.source.sha256 {
                        Text(waypointString("mods.source_sha256", sha256))
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    if let updateCandidate = mod.updateCandidate {
                        ProfileModUpdateControl(
                            candidate: updateCandidate,
                            profileID: profileID,
                            profileRevision: profileRevision,
                            isWorking: isBusy,
                            isUpdating: model.profileUpdateIsRunning
                                && model.profileUpdateProfileID == profileID
                                && model.profileUpdateCurrentPackageID == mod.packageID,
                            onUpdate: { candidate, pid, rev in
                                model.previewProfileModUpdates(
                                    [candidate],
                                    profileID: pid,
                                    expectedRevision: rev,
                                    isBatch: false
                                )
                            }
                        )
                    }
                }

                Divider()

                // Dependencies
                VStack(alignment: .leading, spacing: 6) {
                    Text(waypointString("catalog.dependencies"))
                        .font(.subheadline.weight(.semibold))
                    if mod.dependencies.isEmpty {
                        Text(waypointString("mods.dependencies_none"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(mod.dependencies, id: \.self) { depID in
                            let state = installedMap[depID]
                            HStack(spacing: 6) {
                                Image(systemName: state == true ? "checkmark.circle.fill" : (state == false ? "pause.circle.fill" : "exclamationmark.circle.fill"))
                                    .foregroundStyle(state == true ? Color.green : (state == false ? Color.orange : Color.red))
                                    .font(.caption)
                                Text(depID)
                                    .font(.callout)
                                    .lineLimit(1)
                                Spacer()
                                Text(waypointString(state == true ? "mods.dep_enabled" : (state == false ? "mods.dep_disabled" : "mods.dep_missing")))
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }

                Divider()

                // File Conflicts
                VStack(alignment: .leading, spacing: 6) {
                    Text(waypointString("mods.file_conflicts_section"))
                        .font(.subheadline.weight(.semibold))
                    if relevantConflicts.isEmpty {
                        Text(waypointString("mods.file_conflicts_none"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(relevantConflicts) { conflict in
                            VStack(alignment: .leading, spacing: 3) {
                                Text(conflict.relativePath)
                                    .font(.caption.monospaced())
                                    .textSelection(.enabled)
                                    .fixedSize(horizontal: false, vertical: true)
                                HStack(spacing: 6) {
                                    Text(conflict.winningPackageID == mod.packageID
                                        ? waypointString("mods.conflict_wins")
                                        : waypointString("mods.conflict_overwritten_by", conflict.winningPackageID))
                                        .font(.caption2)
                                        .foregroundStyle(conflict.winningPackageID == mod.packageID ? Color.green : Color.orange)
                                    Text(verbatim: "·")
                                        .foregroundStyle(.secondary)
                                    Text(waypointString(conflict.identicalContent ? "mods.conflict_identical" : "mods.conflict_differs"))
                                        .font(.caption2)
                                        .foregroundStyle(conflict.identicalContent ? Color.secondary : Color.orange)
                                }
                            }
                            .padding(8)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }

                Divider()

                // Version Policy (Pin / Ignore)
                VStack(alignment: .leading, spacing: 8) {
                    Text(waypointString("mods.policy_section"))
                        .font(.subheadline.weight(.semibold))
                    if let pinned = mod.pinnedVersion {
                        Text(waypointString("mods.pin_status", pinned))
                            .font(.caption)
                            .foregroundStyle(.orange)
                    }
                    if let ignored = mod.ignoredVersion {
                        Text(waypointString("mods.ignore_status", ignored))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    HStack(spacing: 8) {
                        if mod.pinnedVersion == nil {
                            Button(waypointString("mods.pin_version"), systemImage: "pin") {
                                versionEditKind = .pin
                                versionText = mod.version
                                showingVersionEditor = true
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(isBusy)
                        } else {
                            Button(waypointString("mods.clear_pin"), systemImage: "pin.slash") {
                                model.setProfileModPin(mod, version: nil)
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(isBusy)
                        }

                        if mod.ignoredVersion == nil {
                            Button(waypointString("mods.ignore_version"), systemImage: "bell.slash") {
                                versionEditKind = .ignore
                                versionText = mod.updateCandidate?.candidateVersion ?? mod.version
                                showingVersionEditor = true
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(isBusy)
                        } else {
                            Button(waypointString("mods.clear_ignore"), systemImage: "bell") {
                                model.setProfileModIgnore(mod, version: nil)
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(isBusy)
                        }
                    }
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .alert(
            waypointString(versionEditKind == .pin ? "mods.version_editor_pin_title" : "mods.version_editor_ignore_title"),
            isPresented: $showingVersionEditor
        ) {
            TextField(waypointString("mods.version_placeholder"), text: $versionText)
                .accessibilityLabel(waypointString("mods.version_placeholder"))
            Button(waypointString("mods.save_version")) {
                let selectedVersion = versionText.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !selectedVersion.isEmpty else { return }
                switch versionEditKind {
                case .pin: model.setProfileModPin(mod, version: selectedVersion)
                case .ignore: model.setProfileModIgnore(mod, version: selectedVersion)
                }
            }
            .disabled(versionText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isBusy)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.version_editor_message"))
        }
        .confirmationDialog(
            waypointString("mods.remove_package_title", mod.packageID),
            isPresented: $showingRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("mods.confirm_remove_package"), role: .destructive) {
                model.removeProfileMod(mod)
                onClose()
            }
            .disabled(isBusy)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.remove_package_message"))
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
