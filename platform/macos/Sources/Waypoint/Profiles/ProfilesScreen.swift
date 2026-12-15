import SwiftUI

private enum PresetScopeFilter: String, CaseIterable, Identifiable {
    case activeGame
    case allGames

    var id: String { rawValue }
}

private struct PendingScopeChange {
    let profile: ProfileSummary
    let target: ProfileTarget
}

struct ProfilesScreen: View {
    @Bindable var model: ShellModel
    @State private var searchQuery = ""
    @State private var scopeFilter: PresetScopeFilter = .activeGame
    @State private var bundleProfile: ProfileSummary?
    @State private var pendingScopeChange: PendingScopeChange?
    @State private var showingShareCodeImport = false
    let onCreate: () -> Void
    let onImport: () -> Void
    let onEdit: (ProfileSummary, ProfileEditMode) -> Void
    let onHistory: (ProfileSummary) -> Void
    let onExport: (ProfileSummary) -> Void
    let onDelete: (ProfileSummary) -> Void
    let onSync: (ProfileSummary) -> Void

    private var hasSelectedGame: Bool {
        model.selectedInstallation != nil
    }

    private var effectiveScopeFilter: PresetScopeFilter {
        hasSelectedGame ? scopeFilter : .allGames
    }

    private var filteredProfiles: [ProfileSummary] {
        var result = model.profiles
        if effectiveScopeFilter == .activeGame {
            let target = model.selectedProfileTarget
            result = result.filter { $0.target == target }
        }
        let query = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return result }
        return result.filter { $0.name.localizedStandardContains(query) }
    }

    private var isImportBusy: Bool {
        model.profileUpdatePreviewIsRunning || model.profileUpdateIsRunning
    }

    private var hasFolderSyncState: Bool {
        !model.profileFolderSyncFolderPath.isEmpty
            || model.profileFolderSyncIsRunning
            || !model.profileFolderSyncStatus.isEmpty
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.profiles"), subtitle: waypointString("profile.subtitle")) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.glassProminent)
                    Button(waypointString("profile.import_share_code"), systemImage: "qrcode") {
                        showingShareCodeImport = true
                    }
                    .buttonStyle(.glass)
                    .disabled(isImportBusy)
                    Button(waypointString("profile.import_file"), systemImage: "square.and.arrow.down", action: onImport)
                        .buttonStyle(.glass)
                        .disabled(isImportBusy)
                        .help(waypointString(isImportBusy ? "profile.import_update_busy_help" : "profile.import_help"))
                    Spacer()
                    Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") { model.refresh() }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.glass)
                        .help(waypointString("profile.refresh_help"))
                }

                HStack(spacing: 8) {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.glassProminent)
                    Spacer()
                    Menu {
                        Button(waypointString("profile.import_share_code"), systemImage: "qrcode") {
                            showingShareCodeImport = true
                        }
                        .disabled(isImportBusy)
                        Button(waypointString("profile.import_file"), systemImage: "square.and.arrow.down", action: onImport)
                            .disabled(isImportBusy)
                        Divider()
                        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") { model.refresh() }
                    } label: {
                        Image(systemName: "ellipsis")
                            .frame(width: 32, height: 32)
                    }
                    .menuStyle(.button)
                    .buttonStyle(.glass)
                    .fixedSize()
                    .accessibilityLabel(waypointString("profile.more_actions"))
                    .help(waypointString("profile.more_actions"))
                }
            }

            if model.profiles.isEmpty {
                ContentUnavailableView {
                    Label(waypointString("profile.none"), systemImage: "person.2")
                } description: {
                    Text(waypointString("profile.empty_description"))
                }
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) {
                        TextField(waypointString("profile.search"), text: $searchQuery)
                            .textFieldStyle(.roundedBorder)
                            .accessibilityLabel(waypointString("profile.search"))
                        presetScopePicker
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        TextField(waypointString("profile.search"), text: $searchQuery)
                            .textFieldStyle(.roundedBorder)
                            .accessibilityLabel(waypointString("profile.search"))
                        presetScopePicker
                    }
                }

                if filteredProfiles.isEmpty {
                    if effectiveScopeFilter == .activeGame && searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        ContentUnavailableView {
                            Label(waypointString("profile.scope_filter_empty"), systemImage: "person.2")
                        } description: {
                            Text(waypointString("profile.scope_filter_empty_description"))
                        } actions: {
                            Button(waypointString("profile.show_all_games")) {
                                scopeFilter = .allGames
                            }
                            .buttonStyle(.glass)
                        }
                    } else {
                        ContentUnavailableView {
                            Label(waypointString("profile.search_empty"), systemImage: "magnifyingglass")
                        } description: {
                            Text(waypointString("profile.search_empty_description"))
                        }
                    }
                } else {
                    LazyVStack(spacing: 8) {
                        ForEach(filteredProfiles) { profile in
                            let actionsBusy = model.profileUpdatePreviewIsRunning
                                || (model.profileUpdateIsRunning && model.profileUpdateProfileID == profile.id)
                            let scopeLabel = model.profileScopeLabel(
                                profile.target,
                                displayName: profile.targetDisplayName
                            )
                            PresetRowCard(
                                profile: profile,
                                scopeLabel: scopeLabel,
                                actionsBusy: actionsBusy,
                                isFolderSyncRunning: model.profileFolderSyncIsRunning,
                                canMoveToSelectedScope: profile.target != model.selectedProfileTarget,
                                selectedScopeLabel: model.profileScopeLabel(model.selectedProfileTarget),
                                canMoveToUnassigned: profile.target != .unassigned && model.selectedProfileTarget != .unassigned,
                                onSelect: { model.selectProfile(profile) },
                                onCopyShareCode: { model.copyProfileShareCode(profile) },
                                onMoveToSelectedScope: {
                                    pendingScopeChange = PendingScopeChange(
                                        profile: profile,
                                        target: model.selectedProfileTarget
                                    )
                                },
                                onMoveToUnassigned: {
                                    pendingScopeChange = PendingScopeChange(
                                        profile: profile,
                                        target: .unassigned
                                    )
                                },
                                onDuplicate: { onEdit(profile, .duplicate) },
                                onRename: { onEdit(profile, .rename) },
                                onHistory: { onHistory(profile) },
                                onExport: { onExport(profile) },
                                onExportBundle: { bundleProfile = profile },
                                onSync: { onSync(profile) },
                                onDelete: { onDelete(profile) }
                            )
                        }
                    }
                }
            }

            if hasFolderSyncState {
                GroupBox(waypointString("profile.sync_heading")) {
                    VStack(alignment: .leading, spacing: 6) {
                        if !model.profileFolderSyncFolderPath.isEmpty {
                            LabeledContent(waypointString("profile.sync_selected_folder")) {
                                Text(model.profileFolderSyncFolderPath)
                                    .font(.caption.monospaced())
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            .textSelection(.enabled)
                        }
                        if model.profileFolderSyncIsRunning {
                            ProgressView(model.profileFolderSyncStatus)
                                .controlSize(.small)
                                .accessibilityLabel(model.profileFolderSyncStatus)
                        } else if !model.profileFolderSyncStatus.isEmpty {
                            Label(model.profileFolderSyncStatus, systemImage: "arrow.triangle.2.circlepath")
                                .font(.callout)
                                .textSelection(.enabled)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }

            if !model.statusMessage.isEmpty {
                Label(model.statusMessage, systemImage: "info.circle")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .sheet(isPresented: $showingShareCodeImport) {
            ImportShareCodeSheet(model: model)
        }
        .sheet(item: $bundleProfile) { profile in
            BundleExportView(model: model, profile: profile)
        }
        .confirmationDialog(
            waypointString("profile.scope_change_title", pendingScopeChange?.profile.name ?? ""),
            item: $pendingScopeChange,
            titleVisibility: .visible
        ) { change in
            Button(waypointString("profile.scope_change_confirm")) {
                model.setProfileTarget(change.profile, target: change.target)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { change in
            Text(waypointString(
                "profile.scope_change_message",
                model.profileScopeLabel(change.target),
                change.profile.name
            ))
        }
    }

    private var presetScopePicker: some View {
        Picker(waypointString("profile.scope_filter_label"), selection: $scopeFilter) {
            Text(waypointString("catalog.scope_active_game")).tag(PresetScopeFilter.activeGame)
            Text(waypointString("catalog.scope_all_games")).tag(PresetScopeFilter.allGames)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .disabled(!hasSelectedGame)
        .accessibilityLabel(waypointString("profile.scope_filter_label"))
    }
}

private struct PresetRowCard: View {
    let profile: ProfileSummary
    let scopeLabel: String
    let actionsBusy: Bool
    let isFolderSyncRunning: Bool
    let canMoveToSelectedScope: Bool
    let selectedScopeLabel: String
    let canMoveToUnassigned: Bool
    let onSelect: () -> Void
    let onCopyShareCode: () -> Void
    let onMoveToSelectedScope: () -> Void
    let onMoveToUnassigned: () -> Void
    let onDuplicate: () -> Void
    let onRename: () -> Void
    let onHistory: () -> Void
    let onExport: () -> Void
    let onExportBundle: () -> Void
    let onSync: () -> Void
    let onDelete: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(profile.name)
                        .font(.headline)
                        .lineLimit(1)
                    if profile.isActive {
                        Text(waypointString("profile.active"))
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.green)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background {
                                Capsule().fill(Color.green.opacity(0.16))
                            }
                    }
                }
                Text(waypointString(
                    "profile.compact_summary",
                    String(profile.enabledCount),
                    String(profile.installedCount),
                    String(profile.revision),
                    scopeLabel
                ))
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            HStack(spacing: 6) {
                if !profile.isActive {
                    Button(waypointString("profile.use"), action: onSelect)
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(actionsBusy)
                        .accessibilityLabel(waypointString("profile.use_named_in_scope", profile.name, scopeLabel))
                }

                Button(action: onCopyShareCode) {
                    Label(waypointString("profile.copy_share_code"), systemImage: "doc.on.doc")
                        .labelStyle(.iconOnly)
                }
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(actionsBusy)
                .help(waypointString("profile.copy_share_code"))

                Menu {
                    Button(waypointString("profile.copy_share_code"), systemImage: "doc.on.doc", action: onCopyShareCode)
                    Divider()
                    if canMoveToSelectedScope {
                        Button(
                            waypointString("profile.move_to_scope", selectedScopeLabel),
                            systemImage: "arrowshape.turn.up.right",
                            action: onMoveToSelectedScope
                        )
                    }
                    if canMoveToUnassigned {
                        Button(
                            waypointString("profile.move_to_unassigned"),
                            systemImage: "tray",
                            action: onMoveToUnassigned
                        )
                    }
                    if canMoveToSelectedScope || canMoveToUnassigned {
                        Divider()
                    }
                    Button(waypointString("action.duplicate"), systemImage: "plus.square.on.square", action: onDuplicate)
                    Button(waypointString("action.rename"), systemImage: "pencil", action: onRename)
                    Button(waypointString("action.history"), systemImage: "clock.arrow.circlepath", action: onHistory)
                    Divider()
                    Button(waypointString("action.export"), systemImage: "square.and.arrow.up", action: onExport)
                    Button(waypointString("bundle.export"), systemImage: "doc.zipper", action: onExportBundle)
                    Button(waypointString("profile.sync_choose_folder"), systemImage: "arrow.triangle.2.circlepath", action: onSync)
                        .disabled(isFolderSyncRunning)
                    Divider()
                    Button(waypointString("action.delete"), systemImage: "trash", role: .destructive, action: onDelete)
                } label: {
                    Image(systemName: "ellipsis")
                        .frame(width: 26, height: 26)
                        .contentShape(Rectangle())
                }
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .fixedSize()
                .accessibilityLabel(waypointString("profile.actions_for", profile.name))
                .disabled(actionsBusy)
                .help(actionsBusy
                    ? waypointString("profile.actions_update_busy_help")
                    : waypointString("profile.actions_for", profile.name))
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .background {
            ZStack {
                RoundedRectangle(cornerRadius: 12)
                    .fill(.background.secondary)
                if profile.isActive {
                    RoundedRectangle(cornerRadius: 12)
                        .fill(Color.accentColor.opacity(0.08))
                }
            }
        }
        .overlay {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(
                    profile.isActive
                        ? AnyShapeStyle(Color.accentColor)
                        : AnyShapeStyle(SeparatorShapeStyle.separator.opacity(0.45)),
                    lineWidth: profile.isActive ? 1.5 : 1
                )
                .allowsHitTesting(false)
        }
    }
}

struct ProfileFolderSyncReviewView: View {
    let review: ProfileFolderSyncReview
    @Bindable var model: ShellModel

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            VStack(alignment: .leading, spacing: 8) {
                Label(waypointString("profile.sync_conflict_title"), systemImage: "exclamationmark.arrow.triangle.2.circlepath")
                    .font(.title2.weight(.semibold))
                Text(waypointString("profile.sync_conflict_description", review.profileName))
                    .foregroundStyle(.secondary)
            }

            GroupBox(waypointString("profile.sync_copies_heading")) {
                VStack(alignment: .leading, spacing: 8) {
                    LabeledContent(waypointString("profile.sync_selected_folder")) {
                        Text(review.folderPath)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let sharedRevision = review.sharedRevision {
                        Text(waypointString("profile.sync_shared_revision", String(sharedRevision)))
                    }
                    LabeledContent(waypointString("profile.sync_local_copy")) {
                        Text(review.localCopyPath)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let sharedCopyPath = review.sharedCopyPath {
                        LabeledContent(waypointString("profile.sync_shared_copy")) {
                            Text(sharedCopyPath)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    } else {
                        Text(waypointString("profile.sync_shared_missing"))
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .textSelection(.enabled)
            }

            Text(waypointString("profile.sync_resolution_explanation"))
                .foregroundStyle(.secondary)

            if model.profileFolderSyncIsRunning {
                ProgressView(model.profileFolderSyncStatus)
            } else if model.profileFolderSyncStatus != waypointString("profile.sync_conflict", review.profileName) {
                Label(model.profileFolderSyncStatus, systemImage: "info.circle")
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }

            HStack {
                Button(waypointString("profile.sync_keep_for_later")) {
                    model.dismissProfileFolderSyncReview(review)
                }
                .buttonStyle(.glass)
                .disabled(model.profileFolderSyncIsRunning)
                Spacer()
                Button(waypointString("profile.sync_use_local"), systemImage: "arrow.up.doc") {
                    model.resolveProfileFolderSync(review, using: .useLocal)
                }
                .buttonStyle(.glass)
                .disabled(model.profileFolderSyncIsRunning)
                Button(waypointString("profile.sync_use_shared"), systemImage: "arrow.down.doc") {
                    model.resolveProfileFolderSync(review, using: .useShared)
                }
                .buttonStyle(.glassProminent)
                .disabled(model.profileFolderSyncIsRunning || review.sharedCopyPath == nil)
                .help(review.sharedCopyPath == nil ? waypointString("profile.sync_shared_unavailable_help") : waypointString("profile.sync_use_shared_help"))
            }
        }
        .padding(24)
        .interactiveDismissDisabled(model.profileFolderSyncIsRunning)
    }
}
