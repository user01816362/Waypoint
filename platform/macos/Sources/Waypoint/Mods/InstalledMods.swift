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
    case name
    case enabledFirst
    case version

    var id: String { rawValue }

    var label: String {
        switch self {
        case .name: waypointString("mods.sort_name")
        case .enabledFirst: waypointString("mods.sort_enabled_first")
        case .version: waypointString("mods.sort_version")
        }
    }
}

struct ProfileModsPanel: View {
    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    @State private var installedPackageSearch = ""
    @State private var filter: InstalledModFilter = .all
    @State private var sort: InstalledModSort = .name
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

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let profile = activeProfile {
                ProfileModsActionBar(
                    availableUpdateCount: availableUpdates.count,
                    canStartUpdates: model.canStartProfileModUpdates,
                    canImport: !model.profileUpdatePreviewIsRunning
                        && !model.profileUpdateIsRunning
                        && !model.localPackageReviewIsRunning
                        && !model.localPackageImportIsRunning,
                    canEnableAll: showsCurrentProfileMods && hasDisabledMods && !isBulkBusy && model.pendingModToggleIDs.isEmpty,
                    canDisableAll: showsCurrentProfileMods && hasEnabledMods && !isBulkBusy && model.pendingModToggleIDs.isEmpty,
                    isBusy: isBulkBusy || !model.pendingModToggleIDs.isEmpty,
                    onImport: onImportLocalPackage,
                    onUpdateAll: beginUpdateAllReview,
                    onEnableAll: { model.setAllProfileModsEnabled(true) },
                    onDisableAll: { model.setAllProfileModsEnabled(false) },
                    onRefresh: model.reloadProfileMods
                )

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
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 10) {
                            searchField
                            filterPicker
                            sortPicker
                        }
                        VStack(alignment: .leading, spacing: 8) {
                            searchField
                            HStack(spacing: 10) {
                                filterPicker
                                sortPicker
                            }
                        }
                    }

                    if hasComputedDisplayedMods && !model.profileMods.isEmpty && displayedMods.isEmpty && hasActiveFilterOrSearch {
                        ContentUnavailableView {
                            Label(waypointString("mods.no_matching_installed_packages"), systemImage: "magnifyingglass")
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    } else if !displayedMods.isEmpty {
                        LazyVStack(spacing: 8) {
                            ForEach(displayedMods) { mod in
                                ProfileModRow(
                                    packageID: mod.packageID,
                                    version: mod.version,
                                    enabled: mod.enabled,
                                    source: mod.source,
                                    dependencies: mod.dependencies,
                                    pinnedVersion: mod.pinnedVersion,
                                    ignoredVersion: mod.ignoredVersion,
                                    updateCandidate: mod.updateCandidate,
                                    loadOrderIndex: mod.loadOrderIndex,
                                    profileID: profile.id,
                                    profileRevision: model.profileModsRevision ?? profile.revision,
                                    isPendingToggle: model.pendingModToggleIDs.contains(mod.packageID),
                                    hasPendingModToggles: !model.pendingModToggleIDs.isEmpty,
                                    isRowBusy: isBulkBusy,
                                    isUpdating: model.profileUpdateIsRunning
                                        && model.profileUpdateProfileID == profile.id
                                        && model.profileUpdateCurrentPackageID == mod.packageID,
                                    onSetEnabled: { model.setProfileModEnabled(mod, enabled: $0) },
                                    onSetPin: { model.setProfileModPin(mod, version: $0) },
                                    onSetIgnore: { model.setProfileModIgnore(mod, version: $0) },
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

                        Text(waypointString("mods.load_order_unavailable"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.top, 4)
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
        .onChange(of: model.profileMods, initial: true) { _, _ in recomputeDisplayedMods() }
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
    }

    private var searchField: some View {
        TextField(waypointString("mods.search_installed_packages"), text: $installedPackageSearch)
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
        case .name:
            filtered.sort {
                $0.packageID.localizedStandardCompare($1.packageID) == .orderedAscending
            }
        case .enabledFirst:
            filtered.sort { left, right in
                if left.enabled != right.enabled { return left.enabled && !right.enabled }
                return left.packageID.localizedStandardCompare(right.packageID) == .orderedAscending
            }
        case .version:
            filtered.sort { left, right in
                let comparison = left.version.localizedStandardCompare(right.version)
                if comparison != .orderedSame { return comparison == .orderedDescending }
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

private struct ProfileModsActionBar: View {
    let availableUpdateCount: Int
    let canStartUpdates: Bool
    let canImport: Bool
    let canEnableAll: Bool
    let canDisableAll: Bool
    let isBusy: Bool
    let onImport: () -> Void
    let onUpdateAll: () -> Void
    let onEnableAll: () -> Void
    let onDisableAll: () -> Void
    let onRefresh: () -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                primaryButtons
                Spacer(minLength: 8)
                bulkButtons
                refreshButton
            }
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    primaryButtons
                    Spacer(minLength: 8)
                    refreshButton
                }
                HStack(spacing: 8) {
                    bulkButtons
                }
            }
        }
    }

    @ViewBuilder
    private var primaryButtons: some View {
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
    private var bulkButtons: some View {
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
            .disabled(isBusy)
            .help(waypointString("mods.refresh_packages_help"))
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
                    .font(.callout)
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
                    .font(.callout)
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
            } else if !modsStatusMessage.isEmpty {
                Label(modsStatusMessage, systemImage: "info.circle")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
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
    let dependencies: [String]
    let pinnedVersion: String?
    let ignoredVersion: String?
    let updateCandidate: ProfileModUpdateCandidate?
    let loadOrderIndex: UInt64?
    let profileID: String
    let profileRevision: UInt64
    let isPendingToggle: Bool
    let hasPendingModToggles: Bool
    let isRowBusy: Bool
    let isUpdating: Bool
    let onSetEnabled: (Bool) -> Void
    let onSetPin: (String?) -> Void
    let onSetIgnore: (String?) -> Void
    let onUpdate: (ProfileModUpdateCandidate, String, UInt64) -> Void
    let onRemove: () -> Void

    @State private var showingDetails = false
    @State private var versionEditKind: ModVersionEditKind = .pin
    @State private var showingVersionEditor = false
    @State private var versionText = ""
    @State private var showingRemoveConfirmation = false

    private var sourceBadgeLabel: String {
        switch source.kind {
        case "local": waypointString("mods.source_badge_local")
        case "catalog": waypointString("mods.source_badge_catalog")
        default: waypointString("mods.source_unknown")
        }
    }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 6) {
                Toggle(
                    waypointString(
                        "mods.toggle_accessibility",
                        packageID,
                        waypointString(enabled ? "mods.package_enabled" : "mods.package_disabled")
                    ),
                    isOn: Binding(get: { enabled }, set: { onSetEnabled($0) })
                )
                .toggleStyle(.switch)
                .labelsHidden()
                .disabled(isPendingToggle || isRowBusy)

                if isPendingToggle {
                    ProgressView()
                        .controlSize(.mini)
                        .accessibilityHidden(true)
                }
            }

            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .center, spacing: 6) {
                    Text(packageID)
                        .font(.headline)
                        .lineLimit(1)
                        .opacity(enabled ? 1.0 : 0.72)

                    Text(verbatim: "v\(version)")
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background {
                            Capsule().fill(.separator.opacity(0.18))
                        }

                    Label(sourceBadgeLabel, systemImage: source.kind == "local" ? "archivebox" : "shippingbox")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background {
                            Capsule().fill(.separator.opacity(0.14))
                        }

                    if let pinnedVersion {
                        Label(pinnedVersion, systemImage: "pin.fill")
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(.orange)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background {
                                Capsule().fill(Color.orange.opacity(0.14))
                            }
                    }

                    if let ignoredVersion {
                        Label(ignoredVersion, systemImage: "eye.slash")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background {
                                Capsule().fill(.separator.opacity(0.18))
                            }
                    }
                }

                if isUpdating, let candidateVersion = updateCandidate?.candidateVersion {
                    Label(waypointString("mods.update_progress_row", candidateVersion), systemImage: "arrow.down.circle")
                        .font(.caption)
                        .foregroundStyle(Color.accentColor)
                } else if let candidate = updateCandidate,
                          candidate.status == .available,
                          let candidateVersion = candidate.candidateVersion {
                    Button(
                        waypointString("mods.update_to_version", candidateVersion),
                        systemImage: "arrow.down.circle"
                    ) {
                        onUpdate(candidate, profileID, profileRevision)
                    }
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .disabled(isRowBusy || hasPendingModToggles)
                    .help(waypointString("mods.update_exact_version_help", candidateVersion))
                }
            }

            Spacer(minLength: 8)

            HStack(spacing: 4) {
                Button {
                    showingDetails.toggle()
                } label: {
                    Image(systemName: "info.circle")
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help(waypointString("mods.details_help"))
                .accessibilityLabel(waypointString("mods.details_heading"))
                .popover(isPresented: $showingDetails, arrowEdge: .trailing) {
                    ProfileModDetailsPopover(
                        packageID: packageID,
                        version: version,
                        source: source,
                        dependencies: dependencies,
                        pinnedVersion: pinnedVersion,
                        ignoredVersion: ignoredVersion,
                        loadOrderIndex: loadOrderIndex,
                        updateCandidate: updateCandidate,
                        profileID: profileID,
                        profileRevision: profileRevision,
                        isWorking: isRowBusy || hasPendingModToggles,
                        isUpdating: isUpdating,
                        onUpdate: onUpdate
                    )
                }

                Menu {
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
                        Button(waypointString("mods.ignore_version"), systemImage: "eye.slash") {
                            versionEditKind = .ignore
                            versionText = updateCandidate?.candidateVersion ?? version
                            showingVersionEditor = true
                        }
                    } else {
                        Button(waypointString("mods.clear_ignore"), systemImage: "eye") { onSetIgnore(nil) }
                    }
                    Divider()
                    Button(waypointString("mods.remove_package"), systemImage: "trash", role: .destructive) {
                        showingRemoveConfirmation = true
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .fixedSize()
                .accessibilityLabel(waypointString("mods.mod_actions"))
                .help(waypointString("mods.mod_actions"))
                .disabled(isRowBusy || hasPendingModToggles)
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

private struct ProfileModDetailsPopover: View {
    let packageID: String
    let version: String
    let source: ProfileModSource
    let dependencies: [String]
    let pinnedVersion: String?
    let ignoredVersion: String?
    let loadOrderIndex: UInt64?
    let updateCandidate: ProfileModUpdateCandidate?
    let profileID: String
    let profileRevision: UInt64
    let isWorking: Bool
    let isUpdating: Bool
    let onUpdate: (ProfileModUpdateCandidate, String, UInt64) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                Text(packageID)
                    .font(.headline)
                    .textSelection(.enabled)
                Text(waypointString("mods.package_version", version))
                    .font(.callout)
                    .foregroundStyle(.secondary)

                Divider()

                Label(
                    profileModSourceLabel(source),
                    systemImage: source.kind == "local" ? "archivebox" : "shippingbox"
                )
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

                if let sha256 = source.sha256 {
                    Text(waypointString("mods.source_sha256", sha256))
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if let orderIndex = loadOrderIndex {
                    Text(waypointString("mods.load_order_position", (orderIndex + 1).formatted()))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    Text(waypointString("mods.load_order_unset"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                Text(dependencies.isEmpty
                    ? waypointString("mods.dependencies_none")
                    : waypointString("mods.dependencies", dependencies.formatted()))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                if let pinnedVersion {
                    Text(waypointString("mods.pin_status", pinnedVersion))
                        .font(.callout)
                }
                if let ignoredVersion {
                    Text(waypointString("mods.ignore_status", ignoredVersion))
                        .font(.callout)
                }

                Divider()

                if let updateCandidate {
                    ProfileModUpdateControl(
                        candidate: updateCandidate,
                        profileID: profileID,
                        profileRevision: profileRevision,
                        isWorking: isWorking,
                        isUpdating: isUpdating,
                        onUpdate: onUpdate
                    )
                } else if source.kind == "local" {
                    Label(waypointString("mods.local_update_unavailable"), systemImage: "info.circle")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
        }
        .frame(minWidth: 400, maxWidth: 400, maxHeight: 420)
    }
}
