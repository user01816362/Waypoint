import SwiftUI

private struct ConfigurationSelection: Identifiable {
    let profileID: String
    let profileName: String
    let revision: UInt64
    let mod: ProfileModSummary

    var id: String { "\(profileID):\(mod.packageID)" }
}

struct ConfigurationScreen: View {
    @Bindable var model: ShellModel
    @State private var selectedConfiguration: ConfigurationSelection?

    var body: some View {
        PageScaffold(title: waypointString("navigation.configuration"), subtitle: waypointString("configuration.subtitle")) {
            GroupBox {
                VStack(alignment: .leading, spacing: 8) {
                    Label(waypointString("configuration.profile_only_title"), systemImage: "info.circle")
                        .font(.headline)
                    Text(waypointString("configuration.profile_only_description"))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            if let profile = model.activeProfile {
                GroupBox(waypointString("configuration.profile_heading", profile.name)) {
                    VStack(alignment: .leading, spacing: 12) {
                        if model.profileModsIsLoading {
                            ProgressView(model.profileModsStatusMessage)
                        } else if model.profileModsProfileID != profile.id {
                            Button(waypointString("mods.refresh_packages"), systemImage: "arrow.clockwise") {
                                model.reloadProfileMods()
                            }
                        } else if model.profileMods.isEmpty {
                            ContentUnavailableView {
                                Label(waypointString("configuration.no_profile_mods"), systemImage: "shippingbox")
                            } description: {
                                Text(waypointString("configuration.no_profile_mods_description"))
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            LazyVStack(spacing: 10) {
                                ForEach(model.profileMods) { mod in
                                    ConfigurationModRow(
                                        packageID: mod.packageID,
                                        version: mod.version,
                                        hasConfigurationOverride: mod.hasConfigurationOverride,
                                        isWorking: model.profileModMutationIsRunning
                                            || model.profileUpdatePreviewIsRunning
                                            || model.profileUpdateIsRunning
                                            || !model.pendingModToggleIDs.isEmpty,
                                        onEdit: {
                                            guard model.profileModsProfileID == profile.id,
                                                  let revision = model.profileModsRevision else {
                                                return
                                            }
                                            selectedConfiguration = ConfigurationSelection(
                                                profileID: profile.id,
                                                profileName: profile.name,
                                                revision: revision,
                                                mod: mod
                                            )
                                        }
                                    )
                                }
                            }
                        }

                        if !model.profileModsStatusMessage.isEmpty {
                            Label(model.profileModsStatusMessage, systemImage: "info.circle")
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if let error = model.profileModsOperationErrorMessage {
                            Label(error, systemImage: "exclamationmark.triangle")
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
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
        .task {
            model.openMods()
        }
        .sheet(item: $selectedConfiguration) { selection in
            ProfileConfigurationEditor(
                profileID: selection.profileID,
                profileName: selection.profileName,
                revision: selection.revision,
                mod: selection.mod,
                model: model
            )
            .frame(minWidth: 620, minHeight: 480)
        }
    }
}

private struct ConfigurationModRow: View {
    let packageID: String
    let version: String
    let hasConfigurationOverride: Bool
    let isWorking: Bool
    let onEdit: () -> Void

    var body: some View {
        GroupBox {
            ViewThatFits(in: .horizontal) {
                HStack {
                    details
                    Spacer(minLength: 12)
                    Button(waypointString("configuration.edit_json"), systemImage: "curlybraces", action: onEdit)
                        .disabled(isWorking)
                }
                VStack(alignment: .leading, spacing: 10) {
                    details
                    Button(waypointString("configuration.edit_json"), systemImage: "curlybraces", action: onEdit)
                        .disabled(isWorking)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(packageID).font(.headline)
            Text(waypointString("mods.package_version", version))
                .font(.callout)
                .foregroundStyle(.secondary)
            Label(
                waypointString(hasConfigurationOverride
                    ? "configuration.override_saved"
                    : "configuration.using_mod_defaults"),
                systemImage: hasConfigurationOverride ? "doc.badge.gearshape" : "doc.text"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }
}

struct PersistedConfigurationDraftMetadata: Codable, Equatable, Sendable {
    let schemaVersion: Int
    let profileID: String
    let packageID: String
    let baselineRevision: UInt64
    let baselineJSON: String
    let hasOverride: Bool
}

actor ConfigurationDraftStore {
    static let shared = ConfigurationDraftStore()

    private let keyPrefix = "com.waypoint.manager.configuration-draft.v1"
    private let maximumDraftBytes = 1_048_576
    private let maximumMetadataBytes = 1_048_576 * 6 + 4_096

    private var defaults: UserDefaults { .standard }

    func load(profileID: String, packageID: String) -> (PersistedConfigurationDraftMetadata, String)? {
        let keys = keys(profileID: profileID, packageID: packageID)
        guard let metadataData = defaults.data(forKey: keys.metadata),
              metadataData.count <= maximumMetadataBytes,
              let metadata = try? JSONDecoder().decode(PersistedConfigurationDraftMetadata.self, from: metadataData),
              metadata.schemaVersion == 1,
              metadata.profileID == profileID,
              metadata.packageID == packageID,
              metadata.baselineJSON.utf8.count <= maximumDraftBytes,
              let draft = defaults.string(forKey: keys.draft),
              draft.utf8.count <= maximumDraftBytes,
              draft != metadata.baselineJSON else {
            return nil
        }
        return (metadata, draft)
    }

    func updateDraft(_ draft: String, metadata: PersistedConfigurationDraftMetadata) {
        let keys = keys(profileID: metadata.profileID, packageID: metadata.packageID)
        guard draft != metadata.baselineJSON, draft.utf8.count <= maximumDraftBytes else {
            defaults.removeObject(forKey: keys.draft)
            return
        }
        if !defaults.bool(forKey: keys.prepared) {
            guard let data = try? JSONEncoder().encode(metadata), data.count <= maximumMetadataBytes else { return }
            defaults.set(data, forKey: keys.metadata)
            defaults.set(true, forKey: keys.prepared)
        }
        defaults.set(draft, forKey: keys.draft)
    }

    func clear(profileID: String, packageID: String) {
        let keys = keys(profileID: profileID, packageID: packageID)
        defaults.removeObject(forKey: keys.metadata)
        defaults.removeObject(forKey: keys.draft)
        defaults.removeObject(forKey: keys.prepared)
    }

    private func keys(profileID: String, packageID: String) -> (metadata: String, draft: String, prepared: String) {
        let profileToken = Data(profileID.utf8).base64EncodedString()
        let packageToken = Data(packageID.utf8).base64EncodedString()
        let identity = "\(keyPrefix).\(profileToken).\(packageToken)"
        return ("\(identity).metadata", "\(identity).text", "\(identity).prepared")
    }
}

enum ConfigurationDraftRecovery {
    static func load(profileID: String, packageID: String) async -> (PersistedConfigurationDraftMetadata, String)? {
        await ConfigurationDraftStore.shared.load(profileID: profileID, packageID: packageID)
    }

    static func updateDraft(_ draft: String, metadata: PersistedConfigurationDraftMetadata) async {
        await ConfigurationDraftStore.shared.updateDraft(draft, metadata: metadata)
    }

    static func clear(profileID: String, packageID: String) async {
        await ConfigurationDraftStore.shared.clear(profileID: profileID, packageID: packageID)
    }
}
