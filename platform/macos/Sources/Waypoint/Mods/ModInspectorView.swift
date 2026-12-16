import AppKit
import SwiftUI

struct ProfileModInspectorView: View {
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
    @State private var showingTechnicalDetails = false
    @State private var didCopySHA256 = false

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
                        DisclosureGroup(
                            waypointString("catalog.technical_details"),
                            isExpanded: $showingTechnicalDetails
                        ) {
                            VStack(alignment: .leading, spacing: 6) {
                                Text(waypointString("mods.source_sha256", sha256))
                                    .font(.caption2.monospaced())
                                    .foregroundStyle(.secondary)
                                    .textSelection(.enabled)
                                    .fixedSize(horizontal: false, vertical: true)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                Button(
                                    waypointString(didCopySHA256 ? "action.copied" : "action.copy"),
                                    systemImage: didCopySHA256 ? "checkmark" : "doc.on.doc"
                                ) {
                                    NSPasteboard.general.clearContents()
                                    NSPasteboard.general.setString(sha256, forType: .string)
                                    didCopySHA256 = true
                                }
                                .buttonStyle(.glass)
                                .controlSize(.small)
                            }
                            .padding(.top, 4)
                        }
                        .font(.caption)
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
        .onChange(of: mod.packageID) { _, _ in
            showingTechnicalDetails = false
            didCopySHA256 = false
        }
        .onChange(of: mod.source.sha256) { _, _ in
            didCopySHA256 = false
        }
    }
}
