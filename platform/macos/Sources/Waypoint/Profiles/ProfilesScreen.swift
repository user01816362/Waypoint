import SwiftUI

private struct PendingScopeChange {
    let profile: ProfileSummary
    let target: ProfileTarget
}

struct ProfilesScreen: View {
    @Bindable var model: ShellModel
    @State private var searchQuery = ""
    @State private var bundleProfile: ProfileSummary?
    @State private var pendingScopeChange: PendingScopeChange?
    let onCreate: () -> Void
    let onImport: () -> Void
    let onEdit: (ProfileSummary, ProfileEditMode) -> Void
    let onHistory: (ProfileSummary) -> Void
    let onExport: (ProfileSummary) -> Void
    let onDelete: (ProfileSummary) -> Void
    let onSync: (ProfileSummary) -> Void

    private var filteredProfiles: [ProfileSummary] {
        let query = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return model.profiles }
        return model.profiles.filter { $0.name.localizedStandardContains(query) }
    }

    private var isImportBusy: Bool {
        model.profileUpdatePreviewIsRunning || model.profileUpdateIsRunning
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.profiles"), subtitle: waypointString("profile.subtitle")) {
            ViewThatFits(in: .horizontal) {
                HStack {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.glassProminent)
                    Button(waypointString("action.import"), systemImage: "square.and.arrow.down", action: onImport)
                        .disabled(isImportBusy)
                        .help(waypointString(isImportBusy ? "profile.import_update_busy_help" : "profile.import_help"))
                    Spacer()
                    Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") { model.refresh() }
                        .help(waypointString("profile.refresh_help"))
                }

                HStack {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.glassProminent)
                    Spacer()
                    Menu {
                        Button(waypointString("action.import"), systemImage: "square.and.arrow.down", action: onImport)
                            .disabled(isImportBusy)
                        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") { model.refresh() }
                    } label: {
                        Image(systemName: "ellipsis")
                            .frame(width: 36, height: 36)
                    }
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
                TextField(waypointString("profile.search"), text: $searchQuery)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(waypointString("profile.search"))

                if filteredProfiles.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("profile.search_empty"), systemImage: "magnifyingglass")
                    } description: {
                        Text(waypointString("profile.search_empty_description"))
                    }
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(filteredProfiles) { profile in
                            let actionsBusy = model.profileUpdatePreviewIsRunning
                                || (model.profileUpdateIsRunning && model.profileUpdateProfileID == profile.id)
                            HStack(spacing: 12) {
                                if profile.isActive {
                                    ProfileSelectionLabel(
                                        profile: profile,
                                        scopeLabel: model.profileScopeLabel(
                                            profile.target,
                                            displayName: profile.targetDisplayName
                                        )
                                    )
                                    .accessibilityElement(children: .combine)
                                    .accessibilityLabel(waypointString(
                                        "profile.active_named_in_scope",
                                        profile.name,
                                        model.profileScopeLabel(profile.target, displayName: profile.targetDisplayName)
                                    ))
                                    .accessibilityHint(waypointString("profile.active_hint"))
                                } else {
                                    Button {
                                        model.selectProfile(profile)
                                    } label: {
                                        ProfileSelectionLabel(
                                            profile: profile,
                                            scopeLabel: model.profileScopeLabel(
                                                profile.target,
                                                displayName: profile.targetDisplayName
                                            )
                                        )
                                        .contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel(waypointString(
                                        "profile.use_named_in_scope",
                                        profile.name,
                                        model.profileScopeLabel(profile.target, displayName: profile.targetDisplayName)
                                    ))
                                    .accessibilityHint(waypointString("profile.select_hint"))
                                }

                                Menu {
                                    if profile.target != model.selectedProfileTarget {
                                        Button(
                                            waypointString(
                                                "profile.move_to_scope",
                                                model.profileScopeLabel(model.selectedProfileTarget)
                                            ),
                                            systemImage: "arrowshape.turn.up.right"
                                        ) {
                                            pendingScopeChange = PendingScopeChange(
                                                profile: profile,
                                                target: model.selectedProfileTarget
                                            )
                                        }
                                        Divider()
                                    }
                                    if profile.target != .unassigned,
                                       model.selectedProfileTarget != .unassigned {
                                        Button(
                                            waypointString("profile.move_to_unassigned"),
                                            systemImage: "tray"
                                        ) {
                                            pendingScopeChange = PendingScopeChange(
                                                profile: profile,
                                                target: .unassigned
                                            )
                                        }
                                        Divider()
                                    }
                                    Button(waypointString("action.duplicate")) { onEdit(profile, .duplicate) }
                                    Button(waypointString("action.rename")) { onEdit(profile, .rename) }
                                    Button(waypointString("action.history")) { onHistory(profile) }
                                    Button(waypointString("action.export")) { onExport(profile) }
                                    Button(waypointString("bundle.export")) { bundleProfile = profile }
                                    Button(waypointString("profile.sync_choose_folder"), systemImage: "arrow.triangle.2.circlepath") { onSync(profile) }
                                        .disabled(model.profileFolderSyncIsRunning)
                                    Divider()
                                    Button(waypointString("action.delete"), role: .destructive) { onDelete(profile) }
                                } label: {
                                    Image(systemName: "ellipsis")
                                        .font(.body.weight(.semibold))
                                        .frame(width: 36, height: 36)
                                        .contentShape(Rectangle())
                                }
                                .menuStyle(.button)
                                .buttonStyle(.borderless)
                                .accessibilityLabel(waypointString("profile.actions_for", profile.name))
                                .disabled(actionsBusy)
                                .help(actionsBusy
                                    ? waypointString("profile.actions_update_busy_help")
                                    : waypointString("profile.actions_for", profile.name))
                            }
                            .padding(14)
                            .background {
                                ZStack {
                                    RoundedRectangle(cornerRadius: 14)
                                        .fill(.background.secondary)
                                    if profile.isActive {
                                        RoundedRectangle(cornerRadius: 14)
                                            .fill(Color.accentColor.opacity(0.08))
                                    }
                                }
                            }
                            .overlay {
                                RoundedRectangle(cornerRadius: 14)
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
                }
            }

            GroupBox(waypointString("profile.sync_heading")) {
                VStack(alignment: .leading, spacing: 8) {
                    Text(waypointString("profile.sync_description"))
                        .foregroundStyle(.secondary)
                    if !model.profileFolderSyncFolderPath.isEmpty {
                        LabeledContent(waypointString("profile.sync_selected_folder")) {
                            Text(model.profileFolderSyncFolderPath)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .textSelection(.enabled)
                    }
                    if model.profileFolderSyncIsRunning {
                        ProgressView(model.profileFolderSyncStatus)
                            .accessibilityLabel(model.profileFolderSyncStatus)
                    } else if !model.profileFolderSyncStatus.isEmpty {
                        Label(model.profileFolderSyncStatus, systemImage: "arrow.triangle.2.circlepath")
                            .textSelection(.enabled)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            if !model.statusMessage.isEmpty {
                Label(model.statusMessage, systemImage: "info.circle")
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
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
                .disabled(model.profileFolderSyncIsRunning)
                Spacer()
                Button(waypointString("profile.sync_use_local"), systemImage: "arrow.up.doc") {
                    model.resolveProfileFolderSync(review, using: .useLocal)
                }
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

private struct ProfileSelectionLabel: View {
    let profile: ProfileSummary
    let scopeLabel: String

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: profile.isActive ? "checkmark.circle.fill" : "person.crop.circle")
                .font(.title3)
                .foregroundStyle(profile.isActive ? Color.accentColor : Color.secondary)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 4) {
                Text(profile.name)
                    .fontWeight(profile.isActive ? .semibold : .regular)
                Text(waypointString("profile.row_summary", String(profile.revision), String(profile.enabledCount), String(profile.installedCount)))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Text(scopeLabel)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            if profile.isActive {
                Label(waypointString("profile.active"), systemImage: "checkmark.circle.fill")
                    .foregroundStyle(.green)
                    .labelStyle(.titleAndIcon)
            } else {
                Text(waypointString("profile.use"))
                    .font(.callout.weight(.medium))
                    .foregroundStyle(Color.accentColor)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
    }
}
