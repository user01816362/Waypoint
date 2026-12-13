import AppKit
import SwiftUI

struct ProfileConfigurationEditor: View {
    let profileID: String
    let profileName: String
    let revision: UInt64
    let mod: ProfileModSummary
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss
    @State private var draft: String
    @State private var baselineJSON: String
    @State private var baselineRevision: UInt64
    @State private var hasOverride: Bool
    @State private var validationMessage: String?
    @State private var showDiscardConfirmation = false
    @State private var showResetConfirmation = false
    @State private var showReloadConfirmation = false
    @State private var isSaving = false
    @State private var hasRecoveredLocalDraft: Bool
    @State private var fields: [[String: String]] = []
    @State private var fieldError = false
    @State private var editingFields = false

    private func replaceDraft(_ value: String) {
        draft = value
        model.configurationDraftIsDirty = value != baselineJSON
        ConfigurationDraftRecovery.updateDraft(value, metadata: localDraftMetadata)
        hasRecoveredLocalDraft = false
        validationMessage = nil
    }

    private var fieldEditor: some View {
        VStack {
            Form {
                ForEach(fields.indices, id: \.self) { index in
                    let field = fields[index]
                    let name = field["name"] ?? ""
                    if field["kind"] == "boolean" {
                        Toggle(name, isOn: Binding(
                            get: { fields[index]["value"] == "true" },
                            set: { fields[index]["value"] = $0 ? "true" : "false" }
                        ))
                    } else {
                        TextField(name, text: Binding(
                            get: { fields[index]["value"] ?? "" },
                            set: { fields[index]["value"] = $0 }
                        ))
                    }
                }
            }.formStyle(.grouped)
            if fieldError { Text(waypointString("configuration.fields_error")) }
            HStack {
                Button(waypointString("action.cancel")) { editingFields = false }
                Button(waypointString("configuration.apply_fields")) {
                    let values = fields.map { $0["value"] ?? "" }
                    guard let response = try? model.editFields(draft, values: values),
                          let result = response["config_json"] as? String else {
                        fieldError = true
                        return
                    }
                    replaceDraft(result)
                    editingFields = false
                }
            }
        }
        .padding()
        .frame(minWidth: 440, minHeight: 360)
        .interactiveDismissDisabled()
    }

    init(profileID: String, profileName: String, revision: UInt64, mod: ProfileModSummary, model: ShellModel) {
        self.profileID = profileID
        self.profileName = profileName
        self.revision = revision
        self.mod = mod
        self.model = model
        let recovered = ConfigurationDraftRecovery.load(profileID: profileID, packageID: mod.packageID)
        let metadata = recovered?.0 ?? PersistedConfigurationDraftMetadata(
            schemaVersion: 1,
            profileID: profileID,
            packageID: mod.packageID,
            baselineRevision: revision,
            baselineJSON: mod.configurationJSON,
            hasOverride: mod.hasConfigurationOverride
        )
        self.draft = recovered?.1 ?? mod.configurationJSON
        self.baselineJSON = metadata.baselineJSON
        self.baselineRevision = metadata.baselineRevision
        self.hasOverride = metadata.hasOverride
        self._hasRecoveredLocalDraft = State(initialValue: recovered != nil)
    }

    private var isDirty: Bool { draft != baselineJSON }
    private var isRevisionCurrent: Bool {
        model.profileModsProfileID == profileID
            && model.profileModsRevision == baselineRevision
            && !model.profileModsIsLoading
    }
    private var canReload: Bool {
        model.activeProfile?.id == profileID
            && model.profileModsProfileID == profileID
            && model.profileModsRevision != nil
            && !model.profileModsIsLoading
            && !model.profileModMutationIsRunning
    }
    private var hasValidJSON: Bool {
        guard let data = draft.data(using: .utf8) else { return false }
        return (try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])) != nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 5) {
                Text(waypointString("configuration.editor_title", mod.packageID))
                    .font(.title2.weight(.semibold))
                Text(waypointString("configuration.editor_subtitle", profileName, String(baselineRevision)))
                    .foregroundStyle(.secondary)
            }

            if model.activeProfile?.id != profileID {
                Label(
                    waypointString("configuration.profile_not_active", profileName),
                    systemImage: "person.crop.square"
                )
                .foregroundStyle(.orange)
                .fixedSize(horizontal: false, vertical: true)
            } else if model.profileModsIsLoading {
                ProgressView(waypointString("configuration.refreshing_profile"))
            } else if !isRevisionCurrent {
                Label(waypointString("configuration.profile_revision_changed"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
                Button(waypointString("configuration.reload_latest"), systemImage: "arrow.clockwise") {
                    if isDirty {
                        showReloadConfirmation = true
                    } else {
                        reloadLatestConfiguration()
                    }
                }
                .disabled(!canReload || isSaving)
            }

            if hasRecoveredLocalDraft {
                Label(waypointString("configuration.local_draft_restored"), systemImage: "clock.arrow.circlepath")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Text(waypointString("configuration.local_draft_help"))
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            Button(waypointString("configuration.edit_fields")) {
                guard let response = try? model.editFields(draft),
                      let rows = response["fields"] as? [[String: String]] else {
                    validationMessage = waypointString("configuration.fields_error")
                    return
                }
                fields = rows
                fieldError = false
                editingFields = true
            }
            .disabled(isSaving || !isRevisionCurrent)
            .sheet(isPresented: $editingFields) { fieldEditor }

            TextEditor(text: Binding(get: { draft }, set: replaceDraft))
                .font(.system(.body, design: .monospaced))
                .accessibilityLabel(waypointString("configuration.json_editor_accessibility", mod.packageID))
                .frame(minHeight: 260)
                .overlay {
                    RoundedRectangle(cornerRadius: 8)
                        .strokeBorder(.quaternary, lineWidth: 1)
                        .allowsHitTesting(false)
                }

            if let validationMessage {
                Label(validationMessage, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            } else if draft.utf8.count > 1_048_576 {
                Label(waypointString("configuration.too_large"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            } else if !hasValidJSON {
                Label(waypointString("configuration.invalid_json"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            }

            HStack {
                if hasOverride {
                    Button(waypointString("configuration.clear_override"), role: .destructive) {
                        showResetConfirmation = true
                    }
                    .disabled(isSaving || model.profileModMutationIsRunning || !isRevisionCurrent)
                }
                Button(waypointString("action.cancel"), role: .cancel) {
                    if isDirty {
                        showDiscardConfirmation = true
                    } else {
                        dismiss()
                    }
                }
                Spacer()
                Button(waypointString("configuration.save"), systemImage: "square.and.arrow.down") {
                    save(configurationJSON: draft)
                }
                .buttonStyle(.glassProminent)
                .disabled(!isRevisionCurrent || !isDirty || !hasValidJSON || draft.utf8.count > 1_048_576 || isSaving || model.profileModMutationIsRunning)
            }
            .disabled(isSaving)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .interactiveDismissDisabled(isDirty || isSaving)
        .onAppear { model.configurationDraftIsDirty = isDirty }
        .onChange(of: isDirty) { _, isDirty in
            model.configurationDraftIsDirty = isDirty
        }
        .onDisappear { model.configurationDraftIsDirty = false }
        .confirmationDialog(
            waypointString("configuration.discard_title"),
            isPresented: $showDiscardConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("configuration.discard_changes"), role: .destructive) {
                ConfigurationDraftRecovery.clear(profileID: profileID, packageID: mod.packageID)
                dismiss()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("configuration.discard_message"))
        }
        .confirmationDialog(
            waypointString("configuration.clear_confirmation_title"),
            isPresented: $showResetConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("configuration.clear_override"), role: .destructive) {
                save(configurationJSON: nil)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString(isDirty
                ? "configuration.clear_confirmation_message_with_draft"
                : "configuration.clear_confirmation_message"))
        }
        .confirmationDialog(
            waypointString("configuration.reload_confirmation_title"),
            isPresented: $showReloadConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("configuration.reload_latest"), role: .destructive) {
                reloadLatestConfiguration()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("configuration.reload_confirmation_message"))
        }
    }

    private func reloadLatestConfiguration() {
        guard canReload,
              let revision = model.profileModsRevision,
              let latest = model.profileMods.first(where: { $0.packageID == mod.packageID }) else {
            validationMessage = waypointString("configuration.reload_failed")
            return
        }
        baselineJSON = latest.configurationJSON
        draft = latest.configurationJSON
        model.configurationDraftIsDirty = false
        baselineRevision = revision
        hasOverride = latest.hasConfigurationOverride
        hasRecoveredLocalDraft = false
        ConfigurationDraftRecovery.clear(profileID: profileID, packageID: mod.packageID)
        validationMessage = nil
    }

    private func save(configurationJSON: String?) {
        guard isRevisionCurrent, !isSaving, !model.profileModMutationIsRunning else {
            validationMessage = waypointString("configuration.profile_revision_changed")
            return
        }
        validationMessage = nil
        isSaving = true
        model.setProfileModConfiguration(
            profileID: profileID,
            expectedRevision: baselineRevision,
            mod,
            configurationJSON: configurationJSON
        ) { saved in
            isSaving = false
            if saved {
                ConfigurationDraftRecovery.clear(profileID: profileID, packageID: mod.packageID)
                model.configurationDraftIsDirty = false
                dismiss()
            } else {
                validationMessage = isRevisionCurrent
                    ? waypointString("configuration.save_failed")
                    : waypointString("configuration.profile_revision_changed")
            }
        }
    }

    private var localDraftMetadata: PersistedConfigurationDraftMetadata {
        PersistedConfigurationDraftMetadata(
            schemaVersion: 1,
            profileID: profileID,
            packageID: mod.packageID,
            baselineRevision: baselineRevision,
            baselineJSON: baselineJSON,
            hasOverride: hasOverride
        )
    }
}
