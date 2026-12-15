import SwiftUI

private struct ConfigurationSelection: Identifiable {
    let profileID: String
    let profileName: String
    let revision: UInt64
    let mod: ProfileModSummary

    var id: String { "\(profileID):\(mod.packageID)" }
}

private enum ConfigFileEditorMode: String, CaseIterable, Identifiable {
    case form
    case rawText

    var id: String { rawValue }
}

private struct ConfigFileSectionGroup: Identifiable {
    let name: String
    let entries: [ProfileConfigFileEntry]

    var id: String { name }
}

struct ConfigurationScreen: View {
    @Bindable var model: ShellModel
    @State private var selectedConfiguration: ConfigurationSelection?
    @State private var selectedPackageID = ""
    @State private var configFiles: [ProfileConfigFile] = []
    @State private var configFilesRevision: UInt64 = 0
    @State private var isLoadingConfigFiles = false
    @State private var configFilesLoadToken = UUID()
    @State private var configReloadToken: UInt64 = 0
    @State private var shouldReloadAfterJSONSheet = false
    @State private var configFilesError: String?
    @State private var selectedFilePath = ""
    @State private var editorMode: ConfigFileEditorMode = .form
    @State private var editedValues: [String: String] = [:]
    @State private var rawTextDraft = ""
    @State private var isSavingConfigFile = false
    @State private var configSaveError: String?
    @State private var configSaveStatus: String?
    @State private var showResetConfirmation = false

    private var activeProfile: ProfileSummary? { model.activeProfile }

    private var selectedMod: ProfileModSummary? {
        model.profileMods.first { $0.packageID == selectedPackageID }
    }

    private var selectedFile: ProfileConfigFile? {
        configFiles.first { $0.relativePath == selectedFilePath } ?? configFiles.first
    }

    private var pendingFormEdits: [String: String] {
        guard let file = selectedFile else { return [:] }
        var edits: [String: String] = [:]
        for entry in deduplicatedEntries(from: file.entries) {
            if let edited = editedValues[entry.compositeKey], edited != entry.value {
                edits[entry.compositeKey] = edited
            }
        }
        return edits
    }

    private var isConfigFileDirty: Bool {
        guard let file = selectedFile else { return false }
        switch editorMode {
        case .form:
            return !pendingFormEdits.isEmpty
        case .rawText:
            return rawTextDraft != file.rawText
        }
    }

    private var isWorkspaceBusy: Bool {
        model.profileModMutationIsRunning
            || model.profileUpdatePreviewIsRunning
            || model.profileUpdateIsRunning
            || !model.pendingModToggleIDs.isEmpty
            || isSavingConfigFile
    }

    private var configLoadKey: String {
        let profileID = activeProfile?.id ?? ""
        let modAvailability: String
        if model.profileModsProfileID != profileID {
            modAvailability = "loading"
        } else if selectedMod != nil {
            modAvailability = "ready"
        } else {
            modAvailability = "missing"
        }
        return "\(profileID):\(modAvailability):\(selectedPackageID):\(configReloadToken)"
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.configuration"), subtitle: waypointString("configuration.subtitle")) {
            if let profile = activeProfile {
                if model.profileModsIsLoading && model.profileMods.isEmpty {
                    ProgressView(model.profileModsStatusMessage)
                } else if model.profileModsProfileID != profile.id {
                    Button(waypointString("mods.refresh_packages"), systemImage: "arrow.clockwise") {
                        model.reloadProfileMods()
                    }
                    .buttonStyle(.glass)
                } else if model.profileMods.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("configuration.no_profile_mods"), systemImage: "shippingbox")
                    } description: {
                        Text(waypointString("configuration.no_profile_mods_description"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    VStack(alignment: .leading, spacing: 16) {
                        // Package Selector Bar
                        HStack(spacing: 12) {
                            Picker(waypointString("configuration.package_picker"), selection: $selectedPackageID) {
                                ForEach(model.profileMods) { mod in
                                    Text(mod.hasConfigurationOverride ? "\(mod.packageID) •" : mod.packageID)
                                        .tag(mod.packageID)
                                }
                            }
                            .pickerStyle(.menu)
                            .frame(maxWidth: 320, alignment: .leading)
                            .disabled(isSavingConfigFile)

                            if let mod = selectedMod {
                                Text(verbatim: "v\(mod.version)")
                                    .font(.caption.monospacedDigit())
                                    .foregroundStyle(.secondary)
                            }

                            Spacer(minLength: 8)

                            Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") {
                                reloadConfigFiles()
                            }
                            .labelStyle(.iconOnly)
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(isLoadingConfigFiles || isWorkspaceBusy)
                            .help(waypointString("action.refresh"))
                            .accessibilityLabel(waypointString("action.refresh"))

                            if let mod = selectedMod {
                                Button(waypointString("configuration.edit_json"), systemImage: "curlybraces") {
                                    openJSONEditor(for: mod, in: profile)
                                }
                                .buttonStyle(.glass)
                                .controlSize(.small)
                                .disabled(isWorkspaceBusy)
                            }
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 10)
                        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
                        .overlay {
                            RoundedRectangle(cornerRadius: 12)
                                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                                .allowsHitTesting(false)
                        }

                        if isLoadingConfigFiles {
                            ProgressView(waypointString("configuration.loading_files"))
                                .frame(maxWidth: .infinity, alignment: .leading)
                        } else if let configFilesError {
                            Label(configFilesError, systemImage: "exclamationmark.triangle")
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        } else if let file = selectedFile, let mod = selectedMod {
                            cfgIniEditorSection(file: file, mod: mod, profile: profile)
                        } else if let mod = selectedMod {
                            // Smooth fallback to JSON override editor when package has no .cfg/.ini files
                            jsonFallbackCard(mod: mod, profile: profile)
                        }

                        if let configSaveStatus {
                            Label(configSaveStatus, systemImage: "checkmark.circle")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        if let configSaveError {
                            Label(configSaveError, systemImage: "exclamationmark.triangle")
                                .font(.callout)
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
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
        .task {
            model.openMods()
            syncSelectedPackageFromModel()
        }
        .onChange(of: model.selectedConfigurationPackageID) { _, requested in
            if let requested, !requested.isEmpty {
                selectedPackageID = requested
                model.selectedConfigurationPackageID = nil
            }
        }
        .onChange(of: model.profileMods, initial: true) { _, _ in
            syncSelectedPackageFromModel()
        }
        .task(id: configLoadKey) {
            await loadConfigFilesForSelectedPackage()
        }
        .onChange(of: selectedFilePath) { _, _ in
            if let file = selectedFile {
                hydrateDrafts(from: file)
            }
        }
        .onChange(of: isConfigFileDirty, initial: true) { _, dirty in
            model.configFileDraftIsDirty = dirty
        }
        .onDisappear {
            model.configFileDraftIsDirty = false
        }
        .sheet(item: $selectedConfiguration, onDismiss: {
            if shouldReloadAfterJSONSheet {
                shouldReloadAfterJSONSheet = false
                configReloadToken &+= 1
            }
        }) { selection in
            ProfileConfigurationEditor(
                profileID: selection.profileID,
                profileName: selection.profileName,
                revision: selection.revision,
                mod: selection.mod,
                model: model,
                onSaved: {
                    shouldReloadAfterJSONSheet = true
                }
            )
            .frame(minWidth: 620, minHeight: 480)
        }
        .confirmationDialog(
            waypointString("configuration.reset_file_title", selectedFile?.relativePath ?? ""),
            isPresented: $showResetConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("configuration.reset_to_default"), role: .destructive) {
                resetSelectedConfigFile()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("configuration.reset_file_message"))
        }
    }

    @ViewBuilder
    private func cfgIniEditorSection(
        file: ProfileConfigFile,
        mod: ProfileModSummary,
        profile: ProfileSummary
    ) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            // File selector + Form / Raw Text mode switch
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    fileHeaderSelector(file: file)
                    Spacer(minLength: 8)
                    modePicker
                }
                VStack(alignment: .leading, spacing: 8) {
                    fileHeaderSelector(file: file)
                    modePicker
                }
            }

            switch editorMode {
            case .form:
                if file.entries.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("configuration.no_parsed_entries"), systemImage: "doc.text")
                    } description: {
                        Text(waypointString("configuration.use_raw_text_hint"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    let sections = groupedSections(from: file.entries)
                    ForEach(sections) { section in
                        GroupBox(section.name.isEmpty ? waypointString("configuration.section_general") : section.name) {
                            VStack(alignment: .leading, spacing: 12) {
                                ForEach(section.entries) { entry in
                                    configEntryControl(entry: entry)
                                    if entry.id != section.entries.last?.id {
                                        Divider()
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 4)
                        }
                    }
                }
            case .rawText:
                TextEditor(text: $rawTextDraft)
                    .font(.body.monospaced())
                    .disabled(isSavingConfigFile)
                    .frame(minHeight: 300)
                    .overlay {
                        RoundedRectangle(cornerRadius: 8)
                            .strokeBorder(.separator.opacity(0.6), lineWidth: 1)
                            .allowsHitTesting(false)
                    }
                    .accessibilityLabel(file.relativePath)
            }

            // Save / Reset action bar
            HStack(spacing: 10) {
                if file.hasOverride {
                    Button(waypointString("configuration.reset_to_default"), systemImage: "arrow.uturn.backward", role: .destructive) {
                        showResetConfirmation = true
                    }
                    .buttonStyle(.glass)
                    .disabled(isWorkspaceBusy)
                }

                if isConfigFileDirty {
                    Button(waypointString("configuration.revert_unsaved")) {
                        hydrateDrafts(from: file)
                    }
                    .buttonStyle(.glass)
                    .disabled(isSavingConfigFile)
                }

                Spacer(minLength: 8)

                if isSavingConfigFile {
                    ProgressView()
                        .controlSize(.small)
                }

                Button(waypointString("action.save"), systemImage: "square.and.arrow.down") {
                    saveSelectedConfigFile(file: file, mod: mod, profile: profile)
                }
                .buttonStyle(.glassProminent)
                .disabled(!isConfigFileDirty || isWorkspaceBusy)
            }
        }
    }

    @ViewBuilder
    private func fileHeaderSelector(file: ProfileConfigFile) -> some View {
        HStack(spacing: 8) {
            if configFiles.count > 1 {
                Picker(waypointString("configuration.file_picker"), selection: $selectedFilePath) {
                    ForEach(configFiles) { item in
                        Text(item.hasOverride ? "\(item.relativePath) •" : item.relativePath)
                            .tag(item.relativePath)
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .disabled(isSavingConfigFile)
            } else {
                Label(file.relativePath, systemImage: "doc.text")
                    .font(.callout.monospaced().weight(.medium))
            }

            Text(file.format.uppercased())
                .font(.caption2.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background {
                    Capsule().fill(.separator.opacity(0.2))
                }

            if file.hasOverride {
                Text(waypointString("configuration.override_badge"))
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background {
                        Capsule().fill(Color.accentColor.opacity(0.14))
                    }
            }
        }
    }

    private var modePicker: some View {
        Picker(waypointString("configuration.editor_mode"), selection: $editorMode) {
            Text(waypointString("configuration.mode_form")).tag(ConfigFileEditorMode.form)
            Text(waypointString("configuration.mode_raw")).tag(ConfigFileEditorMode.rawText)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .disabled(isSavingConfigFile)
    }

    @ViewBuilder
    private func configEntryControl(entry: ProfileConfigFileEntry) -> some View {
        let currentValue = editedValues[entry.compositeKey] ?? entry.value
        let isModified = currentValue != entry.value
        let differsFromDefault = entry.defaultValue.map { $0 != currentValue } ?? false

        VStack(alignment: .leading, spacing: 5) {
            switch entry.valueKind {
            case .boolean:
                HStack(spacing: 8) {
                    Text(entry.key)
                        .font(.body.weight(.medium))
                    if isModified {
                        modifiedDot
                    }
                    Spacer(minLength: 12)
                    Toggle(
                        entry.key,
                        isOn: Binding(
                            get: { (editedValues[entry.compositeKey] ?? entry.value).lowercased() == "true" },
                            set: { editedValues[entry.compositeKey] = $0 ? "true" : "false" }
                        )
                    )
                    .toggleStyle(.switch)
                    .labelsHidden()
                    .disabled(isSavingConfigFile)
                }

            case .enumValue:
                let options = entry.acceptableValues.contains(currentValue)
                    ? entry.acceptableValues
                    : [currentValue] + entry.acceptableValues
                HStack(spacing: 8) {
                    Text(entry.key)
                        .font(.body.weight(.medium))
                    if isModified {
                        modifiedDot
                    }
                    Spacer(minLength: 12)
                    Picker(
                        entry.key,
                        selection: Binding(
                            get: { editedValues[entry.compositeKey] ?? entry.value },
                            set: { editedValues[entry.compositeKey] = $0 }
                        )
                    ) {
                        ForEach(options, id: \.self) { option in
                            Text(option).tag(option)
                        }
                    }
                    .pickerStyle(.menu)
                    .labelsHidden()
                    .fixedSize()
                    .disabled(isSavingConfigFile)
                }

            case .integer, .float, .string:
                HStack(spacing: 8) {
                    Text(entry.key)
                        .font(.body.weight(.medium))
                    if isModified {
                        modifiedDot
                    }
                    Spacer(minLength: 12)
                    TextField(
                        entry.key,
                        text: Binding(
                            get: { editedValues[entry.compositeKey] ?? entry.value },
                            set: { editedValues[entry.compositeKey] = $0 }
                        )
                    )
                    .textFieldStyle(.roundedBorder)
                    .font(entry.valueKind == .string ? Font.body : Font.body.monospacedDigit())
                    .frame(minWidth: 140, maxWidth: 260)
                    .disabled(isSavingConfigFile)
                }
            }

            if !entry.description.isEmpty {
                Text(entry.description)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: 10) {
                if let rangeText = rangeHint(for: entry) {
                    Text(rangeText)
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                if let defaultValue = entry.defaultValue {
                    Text(waypointString("configuration.default_value_hint", defaultValue))
                        .font(.caption2)
                        .foregroundStyle(differsFromDefault ? Color.orange : Color.secondary)
                }
            }
        }
    }

    private var modifiedDot: some View {
        Circle()
            .fill(Color.accentColor)
            .frame(width: 6, height: 6)
            .accessibilityHidden(true)
    }

    private func jsonFallbackCard(mod: ProfileModSummary, profile: ProfileSummary) -> some View {
        GroupBox {
            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(waypointString("configuration.no_cfg_files_title"))
                        .font(.headline)
                    Label(
                        waypointString(mod.hasConfigurationOverride
                            ? "configuration.override_saved"
                            : "configuration.using_mod_defaults"),
                        systemImage: mod.hasConfigurationOverride ? "doc.badge.gearshape" : "doc.text"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                Spacer(minLength: 12)
                Button(waypointString("configuration.edit_json"), systemImage: "curlybraces") {
                    openJSONEditor(for: mod, in: profile)
                }
                .buttonStyle(.glassProminent)
                .disabled(isWorkspaceBusy)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 4)
        }
    }

    private func openJSONEditor(for mod: ProfileModSummary, in profile: ProfileSummary) {
        guard model.profileModsProfileID == profile.id,
              let revision = model.profileModsRevision else {
            return
        }
        shouldReloadAfterJSONSheet = false
        selectedConfiguration = ConfigurationSelection(
            profileID: profile.id,
            profileName: profile.name,
            revision: revision,
            mod: mod
        )
    }

    private func syncSelectedPackageFromModel() {
        if let requested = model.selectedConfigurationPackageID,
           model.profileMods.contains(where: { $0.packageID == requested }) {
            selectedPackageID = requested
            model.selectedConfigurationPackageID = nil
            return
        }
        if !model.profileMods.contains(where: { $0.packageID == selectedPackageID }) {
            selectedPackageID = model.profileMods.first?.packageID ?? ""
        }
    }

    private func reloadConfigFiles() {
        model.reloadProfileMods()
        configReloadToken &+= 1
    }

    private func loadConfigFilesForSelectedPackage() async {
        let loadToken = UUID()
        configFilesLoadToken = loadToken
        guard let profile = activeProfile,
              !selectedPackageID.isEmpty,
              model.profileMods.contains(where: { $0.packageID == selectedPackageID }) else {
            isLoadingConfigFiles = false
            configFiles = []
            configFilesError = nil
            selectedFilePath = ""
            editedValues = [:]
            rawTextDraft = ""
            return
        }
        let packageID = selectedPackageID
        isLoadingConfigFiles = true
        configFilesError = nil
        configSaveError = nil
        configSaveStatus = nil
        defer {
            if configFilesLoadToken == loadToken {
                isLoadingConfigFiles = false
            }
        }
        do {
            let snapshot = try await model.listProfileConfigFiles(
                profileID: profile.id,
                packageID: packageID
            )
            guard !Task.isCancelled, configFilesLoadToken == loadToken else { return }
            configFiles = snapshot.files
            configFilesRevision = snapshot.revision
            if !snapshot.files.contains(where: { $0.relativePath == selectedFilePath }) {
                selectedFilePath = snapshot.files.first?.relativePath ?? ""
            }
            if let file = selectedFile {
                hydrateDrafts(from: file)
            } else {
                editedValues = [:]
                rawTextDraft = ""
            }
        } catch {
            guard !Task.isCancelled, configFilesLoadToken == loadToken else { return }
            configFiles = []
            configFilesError = error.localizedDescription
        }
    }

    private func hydrateDrafts(from file: ProfileConfigFile) {
        editedValues = Dictionary(
            file.entries.map { ($0.compositeKey, $0.value) },
            uniquingKeysWith: { _, latest in latest }
        )
        rawTextDraft = file.rawText
        configSaveError = nil
    }

    private func saveSelectedConfigFile(
        file: ProfileConfigFile,
        mod: ProfileModSummary,
        profile: ProfileSummary
    ) {
        guard !isSavingConfigFile else { return }
        let revision = (model.profileModsProfileID == profile.id ? model.profileModsRevision : nil)
            .map { max($0, configFilesRevision) } ?? configFilesRevision
        let edits = editorMode == .form ? pendingFormEdits : [:]
        let rawText: String? = editorMode == .rawText ? rawTextDraft : nil
        isSavingConfigFile = true
        configSaveError = nil
        configSaveStatus = nil

        Task {
            defer { isSavingConfigFile = false }
            do {
                let saved = try await model.saveProfileConfigFile(
                    profileID: profile.id,
                    packageID: mod.packageID,
                    relativePath: file.relativePath,
                    edits: edits,
                    rawText: rawText,
                    expectedRevision: revision
                )
                guard activeProfile?.id == profile.id, selectedPackageID == mod.packageID else { return }
                configFilesRevision = saved.revision
                if let idx = configFiles.firstIndex(where: { $0.relativePath == saved.file.relativePath }) {
                    configFiles[idx] = saved.file
                }
                hydrateDrafts(from: saved.file)
                configSaveStatus = waypointString("configuration.saved")
            } catch {
                guard activeProfile?.id == profile.id, selectedPackageID == mod.packageID else { return }
                configSaveError = error.localizedDescription
            }
        }
    }

    private func resetSelectedConfigFile() {
        guard !isSavingConfigFile,
              let file = selectedFile,
              let mod = selectedMod,
              let profile = activeProfile else { return }
        let revision = (model.profileModsProfileID == profile.id ? model.profileModsRevision : nil)
            .map { max($0, configFilesRevision) } ?? configFilesRevision
        isSavingConfigFile = true
        configSaveError = nil
        configSaveStatus = nil

        Task {
            defer { isSavingConfigFile = false }
            do {
                let reset = try await model.resetProfileConfigFile(
                    profileID: profile.id,
                    packageID: mod.packageID,
                    relativePath: file.relativePath,
                    expectedRevision: revision
                )
                guard activeProfile?.id == profile.id, selectedPackageID == mod.packageID else { return }
                configFilesRevision = reset.revision
                if let idx = configFiles.firstIndex(where: { $0.relativePath == reset.file.relativePath }) {
                    configFiles[idx] = reset.file
                }
                hydrateDrafts(from: reset.file)
                configSaveStatus = waypointString("configuration.override_cleared")
            } catch {
                guard activeProfile?.id == profile.id, selectedPackageID == mod.packageID else { return }
                configSaveError = error.localizedDescription
            }
        }
    }

    private func deduplicatedEntries(from entries: [ProfileConfigFileEntry]) -> [ProfileConfigFileEntry] {
        var result: [ProfileConfigFileEntry] = []
        var indexByKey: [String: Int] = [:]
        result.reserveCapacity(entries.count)
        for entry in entries {
            if let existingIndex = indexByKey[entry.compositeKey] {
                result[existingIndex] = entry
            } else {
                indexByKey[entry.compositeKey] = result.count
                result.append(entry)
            }
        }
        return result
    }

    private func groupedSections(from entries: [ProfileConfigFileEntry]) -> [ConfigFileSectionGroup] {
        var order: [String] = []
        var grouped: [String: [ProfileConfigFileEntry]] = [:]
        for entry in deduplicatedEntries(from: entries) {
            if grouped[entry.section] == nil {
                order.append(entry.section)
            }
            grouped[entry.section, default: []].append(entry)
        }
        return order.map { ConfigFileSectionGroup(name: $0, entries: grouped[$0] ?? []) }
    }

    private func rangeHint(for entry: ProfileConfigFileEntry) -> String? {
        guard entry.minValue != nil || entry.maxValue != nil else { return nil }
        let formatBound: (Double) -> String = { value in
            if let exact = Int64(exactly: value) {
                return String(exact)
            }
            return value.formatted()
        }
        switch (entry.minValue, entry.maxValue) {
        case let (min?, max?):
            return waypointString("configuration.range_min_max", formatBound(min), formatBound(max))
        case let (min?, nil):
            return waypointString("configuration.range_min", formatBound(min))
        case let (nil, max?):
            return waypointString("configuration.range_max", formatBound(max))
        case (nil, nil):
            return nil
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
