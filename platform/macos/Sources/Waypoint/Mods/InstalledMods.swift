import SwiftUI

struct ProfileModsPanel: View {
    @Bindable var model: ShellModel
    @State private var installedPackageSearch = ""

    private var activeProfile: ProfileSummary? { model.activeProfile }
    private var showsCurrentProfileMods: Bool {
        activeProfile?.id == model.profileModsProfileID
    }
    private var availableUpdates: [ProfileModSummary] { model.availableProfileModUpdates }
    private var visibleProfileMods: [ProfileModSummary] {
        let query = installedPackageSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return model.profileMods }
        return model.profileMods.filter { mod in
            mod.packageID.localizedStandardContains(query)
                || mod.version.localizedStandardContains(query)
                || mod.source.kind.localizedStandardContains(query)
                || (mod.source.catalogID ?? "").localizedStandardContains(query)
        }
    }

    var body: some View {
        GroupBox(waypointString("mods.profile_mods_heading")) {
            VStack(alignment: .leading, spacing: 12) {
                if let profile = activeProfile {
                    profileActions

                    if model.profileUpdatePreviewIsRunning || model.profileUpdateIsRunning {
                        ProgressView(model.profileUpdateStatusMessage)
                            .accessibilityLabel(model.profileUpdateStatusMessage)
                    } else if !model.profileUpdateStatusMessage.isEmpty {
                        Label(model.profileUpdateStatusMessage, systemImage: "checkmark.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let error = model.profileUpdateErrorMessage {
                        Label(error, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }

                    GroupBox(waypointString("mods.load_order_heading")) {
                        Text(waypointString("mods.load_order_unavailable"))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }

                    if model.profileModsIsLoading {
                        ProgressView(model.profileModsStatusMessage)
                    }
                    if !model.profileModsStatusMessage.isEmpty && !model.profileModsIsLoading {
                        Label(model.profileModsStatusMessage, systemImage: "info.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let error = model.profileModsErrorMessage {
                        Label(
                            waypointString("catalog.error_with_message", waypointString("catalog.error_status"), error),
                            systemImage: "exclamationmark.triangle"
                        )
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    if let error = model.profileModsOperationErrorMessage {
                        Label(
                            waypointString("catalog.error_with_message", waypointString("catalog.error_status"), error),
                            systemImage: "exclamationmark.triangle"
                        )
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    }

                    if !model.profileModsIsLoading && showsCurrentProfileMods && model.profileMods.isEmpty {
                        ContentUnavailableView {
                            Label(waypointString("mods.no_profile_packages"), systemImage: "shippingbox")
                        } description: {
                            Text(waypointString("mods.no_profile_packages_description"))
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    } else if showsCurrentProfileMods {
                        TextField(waypointString("mods.search_installed_packages"), text: $installedPackageSearch)
                            .textFieldStyle(.roundedBorder)
                            .accessibilityLabel(waypointString("mods.search_installed_packages"))

                        if visibleProfileMods.isEmpty {
                            ContentUnavailableView {
                                Label(waypointString("mods.no_matching_installed_packages"), systemImage: "magnifyingglass")
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            LazyVStack(spacing: 10) {
                                ForEach(visibleProfileMods) { mod in
                                ProfileModCard(
                                    mod: mod,
                                    profileID: profile.id,
                                    profileRevision: model.profileModsRevision ?? profile.revision,
                                    isWorking: model.profileModsIsLoading
                                        || model.profileModMutationIsRunning
                                        || model.profileUpdatePreviewIsRunning
                                        || model.profileUpdateIsRunning,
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
        }
        .sheet(item: $model.profileModUpdateReview) { review in
            ProfileModUpdateReviewSheet(
                review: review,
                onConfirm: { model.confirmProfileModUpdateReview(review) },
                onCancel: model.dismissProfileModUpdateReview
            )
            .frame(minWidth: 680, minHeight: 560)
        }
    }

    @ViewBuilder
    private var profileActions: some View {
        HStack(spacing: 8) {
            if !availableUpdates.isEmpty {
                Button(
                    waypointString("mods.update_all_count", availableUpdates.count.formatted()),
                    systemImage: "arrow.down.circle"
                ) {
                    beginUpdateAllReview()
                }
                .buttonStyle(.glassProminent)
                .disabled(!model.canStartProfileModUpdates)
                .help(waypointString(model.canStartProfileModUpdates
                    ? "mods.update_all_help"
                    : "mods.update_unavailable_help"))
            }
            Button(waypointString("mods.refresh_packages"), systemImage: "arrow.clockwise") {
                model.reloadProfileMods()
            }
            .disabled(
                model.profileModsIsLoading
                    || model.profileModMutationIsRunning
                    || model.profileUpdatePreviewIsRunning
                    || model.profileUpdateIsRunning
            )
            .help(waypointString("mods.refresh_packages_help"))
        }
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

private struct ProfileModCard: View {
    let mod: ProfileModSummary
    let profileID: String
    let profileRevision: UInt64
    let isWorking: Bool
    let isUpdating: Bool
    let onSetEnabled: (Bool) -> Void
    let onSetPin: (String?) -> Void
    let onSetIgnore: (String?) -> Void
    let onUpdate: (ProfileModUpdateCandidate, String, UInt64) -> Void
    let onRemove: () -> Void
    @State private var versionEditKind: ModVersionEditKind = .pin
    @State private var showingVersionEditor = false
    @State private var versionText = ""
    @State private var showingRemoveConfirmation = false

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline) {
                        packageHeading
                        Spacer(minLength: 8)
                        actionMenu
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        packageHeading
                        actionMenu
                    }
                }
                Text(waypointString("mods.package_version", mod.version))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                if let candidate = mod.updateCandidate {
                    ProfileModUpdateControl(
                        candidate: candidate,
                        profileID: profileID,
                        profileRevision: profileRevision,
                        isWorking: isWorking,
                        isUpdating: isUpdating,
                        onUpdate: onUpdate
                    )
                } else if mod.source.kind == "local" {
                    Label(waypointString("mods.local_update_unavailable"), systemImage: "info.circle")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                Label(
                    profileModSourceLabel(mod.source),
                    systemImage: mod.source.kind == "local" ? "archivebox" : "shippingbox"
                )
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                if let sha256 = mod.source.sha256 {
                    Text(waypointString("mods.source_sha256", sha256))
                        .font(.caption)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Toggle(waypointString(mod.enabled ? "mods.package_enabled" : "mods.package_disabled"),
                       isOn: Binding(get: { mod.enabled }, set: { onSetEnabled($0) }))
                    .toggleStyle(.switch)
                    .disabled(isWorking)
                if let orderIndex = mod.loadOrderIndex {
                    Text(waypointString("mods.load_order_position", (orderIndex + 1).formatted()))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    Text(waypointString("mods.load_order_unset"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Text(mod.dependencies.isEmpty
                    ? waypointString("mods.dependencies_none")
                    : waypointString("mods.dependencies", mod.dependencies.formatted()))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if let pinnedVersion = mod.pinnedVersion {
                    Text(waypointString("mods.pin_status", pinnedVersion))
                        .font(.callout)
                }
                if let ignoredVersion = mod.ignoredVersion {
                    Text(waypointString("mods.ignore_status", ignoredVersion))
                        .font(.callout)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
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
            .disabled(versionText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isWorking)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.version_editor_message"))
        }
        .confirmationDialog(
            waypointString("mods.remove_package_title", mod.packageID),
            isPresented: $showingRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("mods.confirm_remove_package"), role: .destructive, action: onRemove)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("mods.remove_package_message"))
        }
    }

    private var packageHeading: some View {
        Text(mod.packageID)
            .font(.headline)
            .textSelection(.enabled)
    }

    private var actionMenu: some View {
        Menu {
            if mod.pinnedVersion == nil {
                Button(waypointString("mods.pin_version"), systemImage: "pin") {
                    versionEditKind = .pin
                    versionText = ""
                    showingVersionEditor = true
                }
            } else {
                Button(waypointString("mods.clear_pin"), systemImage: "pin.slash") { onSetPin(nil) }
            }
            if mod.ignoredVersion == nil {
                Button(waypointString("mods.ignore_version"), systemImage: "eye.slash") {
                    versionEditKind = .ignore
                    versionText = ""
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
            Image(systemName: "ellipsis")
                .frame(width: 34, height: 30)
        }
        .accessibilityLabel(waypointString("mods.mod_actions"))
        .help(waypointString("mods.mod_actions"))
        .disabled(isWorking)
    }

    private var versionEditorTitle: String {
        waypointString(versionEditKind == .pin ? "mods.version_editor_pin_title" : "mods.version_editor_ignore_title")
    }
}
