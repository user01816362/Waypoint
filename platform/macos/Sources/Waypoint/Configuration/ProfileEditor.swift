import AppKit
import SwiftUI

struct ConfigFieldItem: Identifiable, Equatable, Sendable {
    let path: String
    let kind: String
    var value: String

    var id: String { path }

    var boolValue: Bool {
        get { value == "true" }
        set { value = newValue ? "true" : "false" }
    }
}

extension ShellModel {
    func loadConfigFields(draft: String) async throws -> [ConfigFieldItem] {
        guard let bridge else { throw CoreBridgeError.unavailable }
        return try await Task.detached(priority: .userInitiated) {
            guard let result = try bridge.request([
                "type": "config-fields",
                "config_json": draft,
            ]) as? [String: Any],
            let rows = result["fields"] as? [[String: String]] else {
                throw CoreBridgeError.invalidResponse
            }
            return rows.compactMap { row in
                guard let path = row["name"],
                      let kind = row["kind"],
                      let value = row["value"] else {
                    return nil
                }
                return ConfigFieldItem(path: path, kind: kind, value: value)
            }
        }.value
    }

    func applyConfigFields(draft: String, values: [String]) async throws -> String {
        guard let bridge else { throw CoreBridgeError.unavailable }
        return try await Task.detached(priority: .userInitiated) {
            guard let result = try bridge.request([
                "type": "config-fields",
                "config_json": draft,
                "values": values,
            ]) as? [String: Any],
            let updated = result["config_json"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return updated
        }.value
    }
}

struct ProfileConfigurationEditor: View {
    let profileID: String
    let profileName: String
    let revision: UInt64
    let mod: ProfileModSummary
    @Bindable var model: ShellModel
    let onSaved: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var draft = ""
    @State private var baselineJSON = ""
    @State private var baselineRevision: UInt64 = 0
    @State private var hasOverride = false
    @State private var hasLoadedDraft = false
    @State private var validationMessage: String?
    @State private var showDiscardConfirmation = false
    @State private var showResetConfirmation = false
    @State private var showReloadConfirmation = false
    @State private var isSaving = false
    @State private var hasRecoveredLocalDraft = false
    @State private var fields: [ConfigFieldItem] = []
    @State private var fieldError = false
    @State private var editingFields = false
    @State private var isLoadingFields = false
    @State private var draftSaveTask: Task<Void, Never>?

    init(
        profileID: String,
        profileName: String,
        revision: UInt64,
        mod: ProfileModSummary,
        model: ShellModel,
        onSaved: @escaping () -> Void = {}
    ) {
        self.profileID = profileID
        self.profileName = profileName
        self.revision = revision
        self.mod = mod
        self.model = model
        self.onSaved = onSaved
    }

    private func replaceDraft(_ value: String) {
        guard hasLoadedDraft else { return }
        draft = value
        model.jsonConfigurationDraftIsDirty = value != baselineJSON
        hasRecoveredLocalDraft = false
        validationMessage = nil
        scheduleDraftSave(value)
    }

    private func scheduleDraftSave(_ value: String) {
        draftSaveTask?.cancel()
        let metadata = localDraftMetadata
        draftSaveTask = Task {
            try? await Task.sleep(for: .milliseconds(350))
            guard !Task.isCancelled else { return }
            await ConfigurationDraftRecovery.updateDraft(value, metadata: metadata)
        }
    }

    private func clearPersistedDraftAsync() {
        let previousTask = draftSaveTask
        previousTask?.cancel()
        draftSaveTask = nil
        let pid = profileID
        let pkgID = mod.packageID
        ConfigurationDraftRecovery.clearImmediately(profileID: pid, packageID: pkgID)
        Task {
            await previousTask?.value
            await ConfigurationDraftRecovery.clear(profileID: pid, packageID: pkgID)
        }
    }

    private func discardDraftForExternalClose() {
        draft = baselineJSON
        hasRecoveredLocalDraft = false
        validationMessage = nil
        model.jsonConfigurationDraftIsDirty = false
        clearPersistedDraftAsync()
    }

    private var fieldEditor: some View {
        VStack {
            Form {
                ForEach($fields) { $field in
                    if field.kind == "boolean" {
                        Toggle(field.path, isOn: $field.boolValue)
                    } else {
                        TextField(field.path, text: $field.value)
                    }
                }
            }
            .formStyle(.grouped)
            .disabled(!hasLoadedDraft || isLoadingFields || isSaving)
            if fieldError {
                Text(waypointString("configuration.fields_error"))
                    .foregroundStyle(.red)
            }
            HStack {
                Button(waypointString("action.cancel")) { editingFields = false }
                Spacer()
                Button(waypointString("configuration.apply_fields")) {
                    let currentDraft = draft
                    let values = fields.map(\.value)
                    isLoadingFields = true
                    Task {
                        defer { isLoadingFields = false }
                        do {
                            let updated = try await model.applyConfigFields(draft: currentDraft, values: values)
                            replaceDraft(updated)
                            editingFields = false
                        } catch {
                            fieldError = true
                        }
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled(!hasLoadedDraft || isLoadingFields || isSaving)
            }
        }
        .padding()
        .frame(minWidth: 440, minHeight: 360)
        .interactiveDismissDisabled()
    }

    private var isDirty: Bool { hasLoadedDraft && draft != baselineJSON }
    private var isRevisionCurrent: Bool {
        hasLoadedDraft
            && model.profileModsProfileID == profileID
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
                Text(waypointString("configuration.editor_subtitle", profileName, String(hasLoadedDraft ? baselineRevision : revision)))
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
            } else if hasLoadedDraft && !isRevisionCurrent {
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
                let currentDraft = draft
                isLoadingFields = true
                Task {
                    defer { isLoadingFields = false }
                    do {
                        let loadedFields = try await model.loadConfigFields(draft: currentDraft)
                        fields = loadedFields
                        fieldError = false
                        editingFields = true
                    } catch {
                        validationMessage = waypointString("configuration.fields_error")
                    }
                }
            }
            .disabled(isSaving || isLoadingFields || !isRevisionCurrent)
            .sheet(isPresented: $editingFields) { fieldEditor }

            TextEditor(text: Binding(get: { draft }, set: replaceDraft))
                .font(.body.monospaced())
                .disabled(!hasLoadedDraft || isSaving)
                .accessibilityLabel(waypointString("configuration.json_editor_accessibility", mod.packageID))
                .frame(minHeight: 260)
                .overlay {
                    RoundedRectangle(cornerRadius: 8)
                        .strokeBorder(.separator.opacity(0.6), lineWidth: 1)
                        .allowsHitTesting(false)
                }

            if let validationMessage {
                Label(validationMessage, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            } else if draft.utf8.count > 1_048_576 {
                Label(waypointString("configuration.too_large"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            } else if hasLoadedDraft && !hasValidJSON {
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
        .onAppear {
            model.pendingDiscardJSONDraftHandler = {
                discardDraftForExternalClose()
            }
        }
        .task(id: "\(profileID):\(mod.packageID)") {
            model.pendingDiscardJSONDraftHandler = {
                discardDraftForExternalClose()
            }
            hasLoadedDraft = false
            baselineJSON = mod.configurationJSON
            baselineRevision = revision
            hasOverride = mod.hasConfigurationOverride
            draft = mod.configurationJSON
            let pid = profileID
            let pkgID = mod.packageID
            let recovered = await ConfigurationDraftRecovery.load(profileID: pid, packageID: pkgID)
            guard !Task.isCancelled else { return }
            if let (metadata, recoveredDraft) = recovered {
                baselineJSON = metadata.baselineJSON
                baselineRevision = metadata.baselineRevision
                hasOverride = metadata.hasOverride
                draft = recoveredDraft
                hasRecoveredLocalDraft = true
            } else {
                hasRecoveredLocalDraft = false
            }
            hasLoadedDraft = true
            model.jsonConfigurationDraftIsDirty = draft != baselineJSON
        }
        .onChange(of: isDirty) { _, dirty in
            model.jsonConfigurationDraftIsDirty = dirty
            model.pendingDiscardJSONDraftHandler = {
                discardDraftForExternalClose()
            }
        }
        .onDisappear {
            model.pendingDiscardJSONDraftHandler = nil
            let previousTask = draftSaveTask
            previousTask?.cancel()
            draftSaveTask = nil
            if isDirty {
                let currentDraft = draft
                let metadata = localDraftMetadata
                Task {
                    await previousTask?.value
                    await ConfigurationDraftRecovery.updateDraft(currentDraft, metadata: metadata)
                }
            }
            model.jsonConfigurationDraftIsDirty = false
        }
        .confirmationDialog(
            waypointString("configuration.discard_title"),
            isPresented: $showDiscardConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("configuration.discard_changes"), role: .destructive) {
                discardDraftForExternalClose()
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
        model.jsonConfigurationDraftIsDirty = false
        baselineRevision = revision
        hasOverride = latest.hasConfigurationOverride
        hasRecoveredLocalDraft = false
        clearPersistedDraftAsync()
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
                draft = baselineJSON
                clearPersistedDraftAsync()
                model.jsonConfigurationDraftIsDirty = false
                onSaved()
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
