import SwiftUI

private enum InstalledModFilter: String, CaseIterable, Identifiable {
    case all
    case enabled
    case disabled

    var id: String { rawValue }

    var label: String {
        switch self {
        case .all: waypointString("mods.filter_all")
        case .enabled: waypointString("mods.filter_enabled")
        case .disabled: waypointString("mods.filter_disabled")
        }
    }
}

private enum InstalledModSort: String, CaseIterable, Identifiable {
    case loadOrder
    case name
    case enabledFirst
    case updates
    case conflicts

    var id: String { rawValue }

    var label: String {
        switch self {
        case .loadOrder: waypointString("mods.sort_load_order")
        case .name: waypointString("mods.sort_name")
        case .enabledFirst: waypointString("mods.sort_enabled_first")
        case .updates: waypointString("mods.sort_updates")
        case .conflicts: waypointString("mods.sort_conflicts")
        }
    }
}

struct ProfileModsPanel: View {
    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    let inspectedPackageID: String?
    let onInspectPackage: (String) -> Void
    let onEditConfig: (String) -> Void

    @State private var installedPackageSearch = ""
    @State private var filter: InstalledModFilter = .all
    @State private var sort: InstalledModSort = .loadOrder
    @State private var selectedPackageIDs: Set<String> = []
    @State private var showingBulkRemoveConfirmation = false
    @State private var displayedMods: [ProfileModSummary] = []
    @State private var hasComputedDisplayedMods = false

    private var activeProfile: ProfileSummary? { model.activeProfile }
    private var showsCurrentProfileMods: Bool {
        activeProfile?.id == model.profileModsProfileID
    }
    private var availableUpdates: [ProfileModSummary] { model.availableProfileModUpdates }

    private var hasActiveFilterOrSearch: Bool {
        filter != .all || !installedPackageSearch.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var isBulkBusy: Bool {
        model.profileModsIsLoading
            || model.profileModMutationIsRunning
            || model.profileUpdatePreviewIsRunning
            || model.profileUpdateIsRunning
    }

    private var hasDisabledMods: Bool {
        model.profileMods.contains { !$0.enabled }
    }

    private var hasEnabledMods: Bool {
        model.profileMods.contains(where: \.enabled)
    }

    private var installedPackageIDSet: Set<String> {
        Set(model.profileMods.map(\.packageID))
    }

    private var enabledPackageIDSet: Set<String> {
        Set(model.profileMods.filter(\.enabled).map(\.packageID))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let profile = activeProfile {
                ProfileModsToolbar(
                    searchText: $installedPackageSearch,
                    filter: $filter,
                    sort: $sort,
                    availableUpdateCount: availableUpdates.count,
                    canStartUpdates: model.canStartProfileModUpdates,
                    canImport: !model.profileUpdatePreviewIsRunning
                        && !model.profileUpdateIsRunning
                        && !model.localPackageReviewIsRunning
                        && !model.localPackageImportIsRunning,
                    canEnableAll: showsCurrentProfileMods && hasDisabledMods && !isBulkBusy && model.pendingModToggleIDs.isEmpty,
                    canDisableAll: showsCurrentProfileMods && hasEnabledMods && !isBulkBusy && model.pendingModToggleIDs.isEmpty,
                    isBusy: isBulkBusy || !model.pendingModToggleIDs.isEmpty,
                    hasMods: showsCurrentProfileMods && !model.profileMods.isEmpty,
                    onImport: onImportLocalPackage,
                    onUpdateAll: beginUpdateAllReview,
                    onEnableAll: { model.setAllProfileModsEnabled(true) },
                    onDisableAll: { model.setAllProfileModsEnabled(false) },
                    onRefresh: model.reloadProfileMods
                )

                if !selectedPackageIDs.isEmpty {
                    ModsSelectionActionBar(
                        selectedCount: selectedPackageIDs.count,
                        isBusy: isBulkBusy || !model.pendingModToggleIDs.isEmpty,
                        onEnable: {
                            let targets = selectedPackageIDs
                            selectedPackageIDs.removeAll()
                            model.bulkSetProfileModsEnabled(targets, enabled: true)
                        },
                        onDisable: {
                            let targets = selectedPackageIDs
                            selectedPackageIDs.removeAll()
                            model.bulkSetProfileModsEnabled(targets, enabled: false)
                        },
                        onRemove: { showingBulkRemoveConfirmation = true },
                        onClear: { selectedPackageIDs.removeAll() }
                    )
                }

                ProfileModsStatusBanner(
                    localReviewIsRunning: model.localPackageReviewIsRunning,
                    localImportIsRunning: model.localPackageImportIsRunning,
                    localStatusMessage: model.localPackageStatusMessage,
                    localErrorMessage: model.localPackageErrorMessage,
                    updatePreviewIsRunning: model.profileUpdatePreviewIsRunning,
                    updateIsRunning: model.profileUpdateIsRunning,
                    updateStatusMessage: model.profileUpdateStatusMessage,
                    updateErrorMessage: model.profileUpdateErrorMessage,
                    modsIsLoading: model.profileModsIsLoading,
                    modsStatusMessage: model.profileModsStatusMessage,
                    modsErrorMessage: model.profileModsErrorMessage,
                    modsOperationErrorMessage: model.profileModsOperationErrorMessage
                )

                if !model.profileModsIsLoading && showsCurrentProfileMods && model.profileMods.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("mods.no_profile_packages"), systemImage: "shippingbox")
                    } description: {
                        Text(waypointString("mods.no_profile_packages_description"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else if showsCurrentProfileMods && !model.profileMods.isEmpty {
                    if hasComputedDisplayedMods && displayedMods.isEmpty && hasActiveFilterOrSearch {
                        ContentUnavailableView {
                            Label(waypointString("mods.no_matching_installed_packages"), systemImage: "magnifyingglass")
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    } else if !displayedMods.isEmpty {
                        let loadOrderPositions = Dictionary(
                            uniqueKeysWithValues: model.profileLoadOrder.enumerated().map { ($0.element, $0.offset) }
                        )
                        let totalLoadOrder = model.profileLoadOrder.count
                        LazyVStack(spacing: 6) {
                            ForEach(displayedMods) { mod in
                                let orderPosition = loadOrderPositions[mod.packageID]
                                let missingDeps = mod.dependencies.filter { !installedPackageIDSet.contains($0) }
                                let disabledDeps = mod.dependencies.filter {
                                    installedPackageIDSet.contains($0) && !enabledPackageIDSet.contains($0)
                                }
                                ProfileModRow(
                                    packageID: mod.packageID,
                                    version: mod.version,
                                    enabled: mod.enabled,
                                    source: mod.source,
                                    pinnedVersion: mod.pinnedVersion,
                                    ignoredVersion: mod.ignoredVersion,
                                    updateCandidate: mod.updateCandidate,
                                    conflictCount: mod.conflictCount,
                                    missingDependencyCount: missingDeps.count,
                                    disabledDependencyCount: disabledDeps.count,
                                    loadOrderPosition: orderPosition,
                                    canMoveUp: orderPosition.map { $0 > 0 } ?? false,
                                    canMoveDown: orderPosition.map { $0 + 1 < totalLoadOrder } ?? false,
                                    isSelected: selectedPackageIDs.contains(mod.packageID),
                                    isInspected: inspectedPackageID == mod.packageID,
                                    profileID: profile.id,
                                    profileRevision: model.profileModsRevision ?? profile.revision,
                                    isPendingToggle: model.pendingModToggleIDs.contains(mod.packageID),
                                    hasPendingModToggles: !model.pendingModToggleIDs.isEmpty,
                                    isRowBusy: isBulkBusy,
                                    isUpdating: model.profileUpdateIsRunning
                                        && model.profileUpdateProfileID == profile.id
                                        && model.profileUpdateCurrentPackageID == mod.packageID,
                                    onToggleSelection: { toggleSelection(mod.packageID) },
                                    onInspect: { onInspectPackage(mod.packageID) },
                                    onSetEnabled: { model.requestToggleProfileMod(mod, enabled: $0) },
                                    onMoveUp: { model.reorderProfileMod(mod.packageID, delta: -1) },
                                    onMoveDown: { model.reorderProfileMod(mod.packageID, delta: 1) },
                                    onSetPin: { model.setProfileModPin(mod, version: $0) },
                                    onSetIgnore: { model.setProfileModIgnore(mod, version: $0) },
                                    onEditConfig: { onEditConfig(mod.packageID) },
                                    onUpdate: { candidate, profileID, revision in
                                        model.previewProfileModUpdates(
                                            [candidate],
                                            profileID: profileID,
                                            expectedRevision: revision,
                                            isBatch: false
                                        )
                                    },
                                    onRemove: { model.removeProfileMod(mod) }
                                )
                            }
                        }
                    }
                }
            } else {
                ContentUnavailableView {
                    Label(waypointString("mods.no_active_profile"), systemImage: "person.crop.square")
                } description: {
                    Text(waypointString("mods.no_active_profile_description"))
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: model.profileMods, initial: true) { _, mods in
            let validIDs = Set(mods.map(\.packageID))
            selectedPackageIDs = selectedPackageIDs.intersection(validIDs)
            recomputeDisplayedMods()
        }
        .onChange(of: model.profileLoadOrder) { _, _ in recomputeDisplayedMods() }
        .onChange(of: installedPackageSearch) { _, _ in recomputeDisplayedMods() }
        .onChange(of: filter) { _, _ in recomputeDisplayedMods() }
        .onChange(of: sort) { _, _ in recomputeDisplayedMods() }
        .sheet(item: $model.profileModUpdateReview) { review in
            ProfileModUpdateReviewSheet(
                review: review,
                onConfirm: { model.confirmProfileModUpdateReview(review) },
                onCancel: model.dismissProfileModUpdateReview
            )
            .frame(minWidth: 680, minHeight: 560)
        }
        .confirmationDialog(
            waypointString("mods.bulk_remove_title", selectedPackageIDs.count.formatted()),
            isPresented: $showingBulkRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("mods.bulk_remove_confirm"), role: .destructive) {
                let targets = selectedPackageIDs
                selectedPackageIDs.removeAll()
                model.bulkRemoveProfileMods(targets)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.remove_package_message"))
        }
    }

    private func toggleSelection(_ packageID: String) {
        if selectedPackageIDs.contains(packageID) {
            selectedPackageIDs.remove(packageID)
        } else {
            selectedPackageIDs.insert(packageID)
        }
    }

    private func recomputeDisplayedMods() {
        let query = installedPackageSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        var filtered = model.profileMods
        switch filter {
        case .all:
            break
        case .enabled:
            filtered = filtered.filter(\.enabled)
        case .disabled:
            filtered = filtered.filter { !$0.enabled }
        }
        if !query.isEmpty {
            filtered = filtered.filter { mod in
                mod.packageID.localizedStandardContains(query)
                    || mod.version.localizedStandardContains(query)
                    || mod.source.kind.localizedStandardContains(query)
                    || (mod.source.catalogID ?? "").localizedStandardContains(query)
            }
        }
        switch sort {
        case .loadOrder:
            let orderMap = Dictionary(
                uniqueKeysWithValues: model.profileLoadOrder.enumerated().map { ($0.element, $0.offset) }
            )
            filtered.sort { left, right in
                let leftOrder = orderMap[left.packageID] ?? left.loadOrderIndex.map(Int.init)
                let rightOrder = orderMap[right.packageID] ?? right.loadOrderIndex.map(Int.init)
                switch (leftOrder, rightOrder) {
                case let (l?, r?) where l != r: return l < r
                case (_?, nil): return true
                case (nil, _?): return false
                default:
                    return left.packageID.localizedStandardCompare(right.packageID) == .orderedAscending
                }
            }
        case .name:
            filtered.sort {
                $0.packageID.localizedStandardCompare($1.packageID) == .orderedAscending
            }
        case .enabledFirst:
            filtered.sort { left, right in
                if left.enabled != right.enabled { return left.enabled && !right.enabled }
                return left.packageID.localizedStandardCompare(right.packageID) == .orderedAscending
            }
        case .updates:
            filtered.sort { left, right in
                let leftAvail = left.updateCandidate?.status == .available
                let rightAvail = right.updateCandidate?.status == .available
                if leftAvail != rightAvail { return leftAvail && !rightAvail }
                return left.packageID.localizedStandardCompare(right.packageID) == .orderedAscending
            }
        case .conflicts:
            filtered.sort { left, right in
                if left.conflictCount != right.conflictCount { return left.conflictCount > right.conflictCount }
                return left.packageID.localizedStandardCompare(right.packageID) == .orderedAscending
            }
        }
        displayedMods = filtered
        hasComputedDisplayedMods = true
    }

    private func beginUpdateAllReview() {
        guard model.canStartProfileModUpdates,
              let profile = activeProfile,
              let revision = model.profileModsRevision else {
            return
        }
        let candidates = availableUpdates.compactMap(\.updateCandidate)
        guard !candidates.isEmpty else { return }
        model.previewProfileModUpdates(
            candidates,
            profileID: profile.id,
            expectedRevision: revision,
            isBatch: true
        )
    }
}

private struct ProfileModsToolbar: View {
    @Binding var searchText: String
    @Binding var filter: InstalledModFilter
    @Binding var sort: InstalledModSort
    let availableUpdateCount: Int
    let canStartUpdates: Bool
    let canImport: Bool
    let canEnableAll: Bool
    let canDisableAll: Bool
    let isBusy: Bool
    let hasMods: Bool
    let onImport: () -> Void
    let onUpdateAll: () -> Void
    let onEnableAll: () -> Void
    let onDisableAll: () -> Void
    let onRefresh: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    primaryActions
                    Spacer(minLength: 6)
                    bulkActions
                    refreshButton
                }
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        primaryActions
                        Spacer(minLength: 6)
                        refreshButton
                    }
                    HStack(spacing: 8) {
                        bulkActions
                    }
                }
            }

            if hasMods {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) {
                        searchField
                        filterPicker
                        sortPicker
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        searchField
                        HStack(spacing: 8) {
                            filterPicker
                            sortPicker
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var primaryActions: some View {
        if availableUpdateCount > 0 {
            Button(
                waypointString("mods.update_all_count", availableUpdateCount.formatted()),
                systemImage: "arrow.down.circle",
                action: onUpdateAll
            )
            .buttonStyle(.glassProminent)
            .disabled(!canStartUpdates)
            .help(waypointString(canStartUpdates ? "mods.update_all_help" : "mods.update_unavailable_help"))

            Button(waypointString("mods.import_button"), systemImage: "square.and.arrow.down", action: onImport)
                .buttonStyle(.glass)
                .disabled(!canImport)
                .help(waypointString("mods.local_package_description"))
        } else {
            Button(waypointString("mods.import_button"), systemImage: "square.and.arrow.down", action: onImport)
                .buttonStyle(.glassProminent)
                .disabled(!canImport)
                .help(waypointString("mods.local_package_description"))
        }
    }

    @ViewBuilder
    private var bulkActions: some View {
        Button(waypointString("mods.enable_all"), systemImage: "checkmark.circle", action: onEnableAll)
            .buttonStyle(.glass)
            .disabled(!canEnableAll)
        Button(waypointString("mods.disable_all"), systemImage: "slash.circle", action: onDisableAll)
            .buttonStyle(.glass)
            .disabled(!canDisableAll)
    }

    private var refreshButton: some View {
        Button(waypointString("mods.refresh_packages"), systemImage: "arrow.clockwise", action: onRefresh)
            .labelStyle(.iconOnly)
            .buttonStyle(.glass)
            .disabled(isBusy)
            .help(waypointString("mods.refresh_packages_help"))
    }

    private var searchField: some View {
        TextField(waypointString("mods.search_installed_packages"), text: $searchText)
            .textFieldStyle(.roundedBorder)
            .accessibilityLabel(waypointString("mods.search_installed_packages"))
    }

    private var filterPicker: some View {
        Picker(waypointString("mods.filter_label"), selection: $filter) {
            ForEach(InstalledModFilter.allCases) { item in
                Text(item.label).tag(item)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .accessibilityLabel(waypointString("mods.filter_label"))
    }

    private var sortPicker: some View {
        Picker(waypointString("mods.sort_label"), selection: $sort) {
            ForEach(InstalledModSort.allCases) { item in
                Text(item.label).tag(item)
            }
        }
        .pickerStyle(.menu)
        .fixedSize()
        .accessibilityLabel(waypointString("mods.sort_label"))
    }
}

private struct ModsSelectionActionBar: View {
    let selectedCount: Int
    let isBusy: Bool
    let onEnable: () -> Void
    let onDisable: () -> Void
    let onRemove: () -> Void
    let onClear: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Label(
                waypointString("mods.selected_count", selectedCount.formatted()),
                systemImage: "checkmark.square.fill"
            )
            .font(.callout.weight(.semibold))
            .foregroundStyle(Color.accentColor)

            Spacer(minLength: 8)

            Button(waypointString("mods.selection_enable"), action: onEnable)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(isBusy)

            Button(waypointString("mods.selection_disable"), action: onDisable)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(isBusy)

            Button(waypointString("action.delete"), role: .destructive, action: onRemove)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(isBusy)

            Button(waypointString("mods.selection_clear"), action: onClear)
                .buttonStyle(.plain)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
                .disabled(isBusy)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background {
            RoundedRectangle(cornerRadius: 10)
                .fill(Color.accentColor.opacity(0.10))
        }
        .overlay {
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(Color.accentColor.opacity(0.35), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }
}

private struct ProfileModsStatusBanner: View {
    let localReviewIsRunning: Bool
    let localImportIsRunning: Bool
    let localStatusMessage: String
    let localErrorMessage: String?
    let updatePreviewIsRunning: Bool
    let updateIsRunning: Bool
    let updateStatusMessage: String
    let updateErrorMessage: String?
    let modsIsLoading: Bool
    let modsStatusMessage: String
    let modsErrorMessage: String?
    let modsOperationErrorMessage: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if localReviewIsRunning || localImportIsRunning {
                ProgressView(localStatusMessage)
                    .accessibilityLabel(localStatusMessage)
            } else if !localStatusMessage.isEmpty {
                Label(localStatusMessage, systemImage: "info.circle")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let localErrorMessage {
                Label(
                    waypointString("catalog.error_with_message", waypointString("catalog.error_status"), localErrorMessage),
                    systemImage: "exclamationmark.triangle"
                )
                .font(.callout)
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
            }
            if updatePreviewIsRunning || updateIsRunning {
                ProgressView(updateStatusMessage)
                    .accessibilityLabel(updateStatusMessage)
            } else if !updateStatusMessage.isEmpty {
                Label(updateStatusMessage, systemImage: "checkmark.circle")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let updateErrorMessage {
                Label(updateErrorMessage, systemImage: "exclamationmark.triangle")
                    .font(.callout)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            if modsIsLoading {
                ProgressView(modsStatusMessage)
                    .controlSize(.small)
            }
            if let modsErrorMessage {
                Label(
                    waypointString("catalog.error_with_message", waypointString("catalog.error_status"), modsErrorMessage),
                    systemImage: "exclamationmark.triangle"
                )
                .font(.callout)
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
            }
            if let modsOperationErrorMessage {
                Label(
                    waypointString("catalog.error_with_message", waypointString("catalog.error_status"), modsOperationErrorMessage),
                    systemImage: "exclamationmark.triangle"
                )
                .font(.callout)
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

private struct ProfileModRow: View {
    let packageID: String
    let version: String
    let enabled: Bool
    let source: ProfileModSource
    let pinnedVersion: String?
    let ignoredVersion: String?
    let updateCandidate: ProfileModUpdateCandidate?
    let conflictCount: Int
    let missingDependencyCount: Int
    let disabledDependencyCount: Int
    let loadOrderPosition: Int?
    let canMoveUp: Bool
    let canMoveDown: Bool
    let isSelected: Bool
    let isInspected: Bool
    let profileID: String
    let profileRevision: UInt64
    let isPendingToggle: Bool
    let hasPendingModToggles: Bool
    let isRowBusy: Bool
    let isUpdating: Bool
    let onToggleSelection: () -> Void
    let onInspect: () -> Void
    let onSetEnabled: (Bool) -> Void
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onSetPin: (String?) -> Void
    let onSetIgnore: (String?) -> Void
    let onEditConfig: () -> Void
    let onUpdate: (ProfileModUpdateCandidate, String, UInt64) -> Void
    let onRemove: () -> Void

    @State private var versionEditKind: ModVersionEditKind = .pin
    @State private var showingVersionEditor = false
    @State private var versionText = ""
    @State private var showingRemoveConfirmation = false

    private var subtitleInfo: (text: String, isWarning: Bool) {
        if missingDependencyCount > 0 {
            return (waypointString("mods.subtitle_missing_deps", missingDependencyCount.formatted()), true)
        }
        if conflictCount > 0 {
            return (waypointString("mods.subtitle_conflicts", conflictCount.formatted()), true)
        }
        if disabledDependencyCount > 0 && enabled {
            return (waypointString("mods.subtitle_disabled_deps", disabledDependencyCount.formatted()), true)
        }
        return (profileModSourceLabel(source), false)
    }

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            // Leading checkbox strictly for multi-select
            Button(action: onToggleSelection) {
                Image(systemName: isSelected ? "checkmark.square.fill" : "square")
                    .font(.body)
                    .foregroundStyle(isSelected ? Color.accentColor : Color.secondary)
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(waypointString(
                isSelected ? "mods.deselect_row_accessibility" : "mods.select_row_accessibility",
                packageID
            ))

            // 2-line center (tappable to open trailing inspector)
            Button(action: onInspect) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(packageID)
                            .font(.body.weight(.semibold))
                            .lineLimit(1)
                            .foregroundStyle(enabled ? Color.primary : Color.secondary)
                        if let loadOrderPosition {
                            Text(verbatim: "#\(loadOrderPosition + 1)")
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.tertiary)
                        }
                    }
                    let info = subtitleInfo
                    Text(info.text)
                        .font(.caption)
                        .foregroundStyle(info.isWarning ? Color.red : Color.secondary)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            // Tabular version + tiny icon indicators + conditional Update pill
            HStack(spacing: 6) {
                if isUpdating, let candidateVersion = updateCandidate?.candidateVersion {
                    Label(waypointString("mods.update_progress_row", candidateVersion), systemImage: "arrow.down.circle")
                        .font(.caption2)
                        .foregroundStyle(Color.accentColor)
                } else if let candidate = updateCandidate,
                          candidate.status == .available,
                          let candidateVersion = candidate.candidateVersion {
                    Button {
                        onUpdate(candidate, profileID, profileRevision)
                    } label: {
                        Label(waypointString("mods.update_pill"), systemImage: "arrow.down.circle.fill")
                            .font(.caption2.weight(.semibold))
                    }
                    .buttonStyle(.glass)
                    .controlSize(.mini)
                    .disabled(isRowBusy || hasPendingModToggles)
                    .help(waypointString("mods.update_exact_version_help", candidateVersion))
                }

                if conflictCount > 0 {
                    HStack(spacing: 2) {
                        Image(systemName: "exclamationmark.triangle.fill")
                        Text(conflictCount.formatted())
                            .monospacedDigit()
                    }
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.orange)
                    .help(waypointString("mods.subtitle_conflicts", conflictCount.formatted()))
                }

                if let pinnedVersion {
                    Image(systemName: "pin.fill")
                        .font(.caption2)
                        .foregroundStyle(.orange)
                        .help(waypointString("mods.pin_status", pinnedVersion))
                }

                if let ignoredVersion {
                    Image(systemName: "bell.slash")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .help(waypointString("mods.ignore_status", ignoredVersion))
                }

                Text(verbatim: "v\(version)")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            // Trailing controls: optimistic switch + ellipsis menu
            HStack(spacing: 6) {
                if isPendingToggle {
                    ProgressView()
                        .controlSize(.mini)
                        .accessibilityHidden(true)
                }

                Toggle(
                    waypointString(
                        "mods.toggle_accessibility",
                        packageID,
                        waypointString(enabled ? "mods.package_enabled" : "mods.package_disabled")
                    ),
                    isOn: Binding(get: { enabled }, set: { onSetEnabled($0) })
                )
                .toggleStyle(.switch)
                .controlSize(.small)
                .labelsHidden()
                .disabled(isPendingToggle || isRowBusy)

                Menu {
                    Button(waypointString("mods.inspect_action"), systemImage: "sidebar.right", action: onInspect)
                    Divider()
                    Button(waypointString("mods.move_up"), systemImage: "arrow.up", action: onMoveUp)
                        .disabled(!canMoveUp || isRowBusy || hasPendingModToggles)
                    Button(waypointString("mods.move_down"), systemImage: "arrow.down", action: onMoveDown)
                        .disabled(!canMoveDown || isRowBusy || hasPendingModToggles)
                    Divider()
                    if pinnedVersion == nil {
                        Button(waypointString("mods.pin_version"), systemImage: "pin") {
                            versionEditKind = .pin
                            versionText = version
                            showingVersionEditor = true
                        }
                    } else {
                        Button(waypointString("mods.clear_pin"), systemImage: "pin.slash") { onSetPin(nil) }
                    }
                    if ignoredVersion == nil {
                        Button(waypointString("mods.ignore_version"), systemImage: "bell.slash") {
                            versionEditKind = .ignore
                            versionText = updateCandidate?.candidateVersion ?? version
                            showingVersionEditor = true
                        }
                    } else {
                        Button(waypointString("mods.clear_ignore"), systemImage: "bell") { onSetIgnore(nil) }
                    }
                    Button(waypointString("mods.edit_config"), systemImage: "slider.horizontal.3", action: onEditConfig)
                    Divider()
                    Button(waypointString("mods.remove_package"), systemImage: "trash", role: .destructive) {
                        showingRemoveConfirmation = true
                    }
                } label: {
                    Image(systemName: "ellipsis")
                        .frame(width: 24, height: 24)
                        .contentShape(Rectangle())
                }
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .fixedSize()
                .accessibilityLabel(waypointString("mods.mod_actions"))
                .help(waypointString("mods.mod_actions"))
                .disabled(isRowBusy || hasPendingModToggles)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background {
            ZStack {
                RoundedRectangle(cornerRadius: 10)
                    .fill(.background.secondary)
                if isInspected || isSelected {
                    RoundedRectangle(cornerRadius: 10)
                        .fill(Color.accentColor.opacity(0.08))
                }
            }
        }
        .overlay {
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(
                    isInspected
                        ? AnyShapeStyle(Color.accentColor)
                        : AnyShapeStyle(SeparatorShapeStyle.separator.opacity(0.45)),
                    lineWidth: isInspected ? 1.5 : 1
                )
                .allowsHitTesting(false)
        }
        .alert(versionEditorTitle, isPresented: $showingVersionEditor) {
            TextField(waypointString("mods.version_placeholder"), text: $versionText)
                .accessibilityLabel(waypointString("mods.version_placeholder"))
            Button(waypointString("mods.save_version")) {
                let selectedVersion = versionText.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !selectedVersion.isEmpty else { return }
                switch versionEditKind {
                case .pin: onSetPin(selectedVersion)
                case .ignore: onSetIgnore(selectedVersion)
                }
            }
            .disabled(versionText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isRowBusy || hasPendingModToggles)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.version_editor_message"))
        }
        .confirmationDialog(
            waypointString("mods.remove_package_title", packageID),
            isPresented: $showingRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("mods.confirm_remove_package"), role: .destructive, action: onRemove)
                .disabled(isRowBusy || hasPendingModToggles)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.remove_package_message"))
        }
    }

    private var versionEditorTitle: String {
        waypointString(versionEditKind == .pin ? "mods.version_editor_pin_title" : "mods.version_editor_ignore_title")
    }
}
