import SwiftUI

private struct ConfigurationSelection: Identifiable {
    let profileID: String
    let profileName: String
    let revision: UInt64
    let mod: ProfileModSummary

    var id: String { "\(profileID):\(mod.packageID)" }
}

private enum PendingConfigExitAction {
    case switchMod(String)
    case switchFile(String)
    case switchMode(ConfigFileEditorMode)
    case reloadFiles
    case openJSONEditor(ProfileModSummary, ProfileSummary)
}

struct ConfigurationScreen: View {
    @Bindable var model: ShellModel
    @State private var selectedConfiguration: ConfigurationSelection?
    @State private var selectedPackageID = ""
    @State private var configFiles: [ProfileConfigFile] = []
    @State private var configFolders: [ProfileConfigFolder] = []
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
    @State private var syncToGameFolder = false
    @State private var isSavingConfigFile = false
    @State private var configSaveError: String?
    @State private var configSaveStatus: String?
    @State private var showResetConfirmation = false
    @State private var pendingExitAction: PendingConfigExitAction?

    private var activeProfile: ProfileSummary? { model.activeProfile }

    private var selectedMod: ProfileModSummary? {
        model.profileMods.first { $0.packageID == selectedPackageID }
    }

    private var selectedFile: ProfileConfigFile? {
        configFiles.first { $0.relativePath == selectedFilePath } ?? configFiles.first
    }

    private var hasTargetInstallationForConfig: Bool {
        !configFolders.isEmpty
    }

    private var canSyncSelectedFileToInstallation: Bool {
        guard hasTargetInstallationForConfig, let file = selectedFile else { return false }
        let loweredPath = file.relativePath.lowercased()
        return configFolders.contains { folder in
            loweredPath.hasPrefix(folder.relativePath.lowercased() + "/")
        }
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

    private var canSaveSelectedFile: Bool {
        if isConfigFileDirty { return true }
        guard let file = selectedFile else { return false }
        return syncToGameFolder && canSyncSelectedFileToInstallation && file.syncedWithInstallation != true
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

    private var interceptedPackageBinding: Binding<String> {
        Binding(
            get: { selectedPackageID },
            set: { nextPackageID in
                guard nextPackageID != selectedPackageID else { return }
                if isConfigFileDirty {
                    pendingExitAction = .switchMod(nextPackageID)
                } else {
                    selectedPackageID = nextPackageID
                }
            }
        )
    }

    private var interceptedFilePathBinding: Binding<String> {
        Binding(
            get: { selectedFilePath },
            set: { nextPath in
                guard nextPath != selectedFilePath else { return }
                if isConfigFileDirty {
                    pendingExitAction = .switchFile(nextPath)
                } else {
                    selectedFilePath = nextPath
                }
            }
        )
    }

    private var interceptedModeBinding: Binding<ConfigFileEditorMode> {
        Binding(
            get: { editorMode },
            set: { nextMode in
                guard nextMode != editorMode else { return }
                if isConfigFileDirty {
                    pendingExitAction = .switchMode(nextMode)
                } else {
                    editorMode = nextMode
                }
            }
        )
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
                        headerBar(profile: profile)

                        if isLoadingConfigFiles {
                            ProgressView(waypointString("configuration.loading_files"))
                                .frame(maxWidth: .infinity, alignment: .leading)
                        } else if let configFilesError {
                            Label(configFilesError, systemImage: "exclamationmark.triangle")
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        } else if let file = selectedFile, selectedMod != nil {
                            ConfigFileFormView(
                                files: configFiles,
                                file: file,
                                selectedFilePath: interceptedFilePathBinding,
                                editorMode: interceptedModeBinding,
                                editedValues: $editedValues,
                                rawTextDraft: $rawTextDraft,
                                isDirty: isConfigFileDirty,
                                canSave: canSaveSelectedFile,
                                isSaving: isSavingConfigFile,
                                isWorkspaceBusy: isWorkspaceBusy,
                                onRevert: { hydrateDrafts(from: file) },
                                onSave: {
                                    Task {
                                        _ = await saveSelectedConfigFileAsync()
                                    }
                                },
                                onRequestReset: { showResetConfirmation = true }
                            )
                        } else if let mod = selectedMod {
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
            registerExternalDraftHandlers()
        }
        .onChange(of: model.selectedConfigurationPackageID) { _, requested in
            if let requested, !requested.isEmpty {
                if isConfigFileDirty && requested != selectedPackageID {
                    pendingExitAction = .switchMod(requested)
                } else {
                    selectedPackageID = requested
                }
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
            registerExternalDraftHandlers()
        }
        .onDisappear {
            model.configFileDraftIsDirty = false
            model.pendingSaveConfigFileHandler = nil
            model.pendingDiscardConfigFileHandler = nil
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
        .confirmationDialog(
            waypointString("configuration.unsaved_file_title"),
            item: $pendingExitAction,
            titleVisibility: .visible
        ) { action in
            Button(waypointString("action.save")) {
                Task {
                    if await saveSelectedConfigFileAsync() {
                        performExitAction(action)
                    }
                }
            }
            .disabled(isSavingConfigFile)
            Button(waypointString("configuration.discard_changes"), role: .destructive) {
                discardCurrentDraft()
                performExitAction(action)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
            Text(waypointString("configuration.unsaved_file_message"))
        }
    }

    private func headerBar(profile: ProfileSummary) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    modPickerControls
                    Spacer(minLength: 8)
                    headerActions(profile: profile)
                }
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 12) {
                        modPickerControls
                        Spacer(minLength: 0)
                    }
                    HStack(spacing: 8) {
                        headerActions(profile: profile)
                        Spacer(minLength: 0)
                    }
                }
            }

            if hasTargetInstallationForConfig || model.selectedInstallation != nil {
                Divider()
                HStack(spacing: 12) {
                    Text(waypointString("configuration.profile_heading", profile.name))
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                    Spacer(minLength: 8)
                    if hasTargetInstallationForConfig {
                        Toggle(waypointString("configuration.sync_to_game_folder"), isOn: $syncToGameFolder)
                            .toggleStyle(.checkbox)
                            .controlSize(.small)
                            .disabled(!canSyncSelectedFileToInstallation || isSavingConfigFile)
                            .help(waypointString(
                                canSyncSelectedFileToInstallation
                                    ? "configuration.sync_to_game_folder_help"
                                    : "configuration.sync_to_game_folder_unavailable_help"
                            ))
                    }
                }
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
    }

    @ViewBuilder
    private var modPickerControls: some View {
        Picker(waypointString("configuration.package_picker"), selection: interceptedPackageBinding) {
            ForEach(model.profileMods) { mod in
                Text(mod.hasConfigurationOverride ? "\(mod.packageID) •" : mod.packageID)
                    .tag(mod.packageID)
            }
        }
        .pickerStyle(.menu)
        .frame(maxWidth: 300, alignment: .leading)
        .disabled(isSavingConfigFile)

        if let mod = selectedMod {
            Text(verbatim: "v\(mod.version)")
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private func headerActions(profile: ProfileSummary) -> some View {
        if model.selectedInstallation != nil {
            Button(waypointString("configuration.open_config_folder"), systemImage: "folder") {
                model.openConfigFolderForSelectedInstallation()
            }
            .buttonStyle(.glass)
            .controlSize(.small)
            .help(waypointString("configuration.open_config_folder_help"))
        }

        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") {
            if isConfigFileDirty {
                pendingExitAction = .reloadFiles
            } else {
                reloadConfigFiles()
            }
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.glass)
        .controlSize(.small)
        .disabled(isLoadingConfigFiles || isWorkspaceBusy)
        .help(waypointString("action.refresh"))
        .accessibilityLabel(waypointString("action.refresh"))

        if let mod = selectedMod {
            Button(waypointString("configuration.edit_json"), systemImage: "curlybraces") {
                requestOpenJSONEditor(for: mod, in: profile)
            }
            .buttonStyle(.glass)
            .controlSize(.small)
            .disabled(isWorkspaceBusy)
        }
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
                    requestOpenJSONEditor(for: mod, in: profile)
                }
                .buttonStyle(.glassProminent)
                .disabled(isWorkspaceBusy)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 4)
        }
    }

    private func registerExternalDraftHandlers() {
        model.pendingSaveConfigFileHandler = {
            await saveSelectedConfigFileAsync()
        }
        model.pendingDiscardConfigFileHandler = {
            discardCurrentDraft()
        }
    }

    private func discardCurrentDraft() {
        if let file = selectedFile {
            hydrateDrafts(from: file)
        } else {
            editedValues = [:]
            rawTextDraft = ""
        }
        model.configFileDraftIsDirty = false
    }

    private func performExitAction(_ action: PendingConfigExitAction) {
        switch action {
        case .switchMod(let nextID):
            selectedPackageID = nextID
        case .switchFile(let nextPath):
            selectedFilePath = nextPath
        case .switchMode(let nextMode):
            editorMode = nextMode
        case .reloadFiles:
            reloadConfigFiles()
        case .openJSONEditor(let mod, let profile):
            openJSONEditor(for: mod, in: profile)
        }
    }

    private func requestOpenJSONEditor(for mod: ProfileModSummary, in profile: ProfileSummary) {
        if isConfigFileDirty {
            pendingExitAction = .openJSONEditor(mod, profile)
        } else {
            openJSONEditor(for: mod, in: profile)
        }
    }

    private func openJSONEditor(for mod: ProfileModSummary, in profile: ProfileSummary) {
        guard model.profileModsProfileID == profile.id,
              let revision = model.profileModsRevision else {
            return
        }
        let currentMod = model.profileMods.first { $0.packageID == mod.packageID } ?? mod
        let currentProfile = model.activeProfile?.id == profile.id ? (model.activeProfile ?? profile) : profile
        shouldReloadAfterJSONSheet = false
        selectedConfiguration = ConfigurationSelection(
            profileID: currentProfile.id,
            profileName: currentProfile.name,
            revision: revision,
            mod: currentMod
        )
    }

    private func syncSelectedPackageFromModel() {
        if let requested = model.selectedConfigurationPackageID,
           model.profileMods.contains(where: { $0.packageID == requested }) {
            if !isConfigFileDirty {
                selectedPackageID = requested
                model.selectedConfigurationPackageID = nil
            }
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
            configFolders = []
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
                packageID: packageID,
                includeInstallationConfigs: true
            )
            guard !Task.isCancelled, configFilesLoadToken == loadToken else { return }
            configFiles = snapshot.files
            configFolders = snapshot.configFolders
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
            configFolders = []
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

    @discardableResult
    private func saveSelectedConfigFileAsync() async -> Bool {
        guard !isSavingConfigFile,
              let file = selectedFile,
              let mod = selectedMod,
              let profile = activeProfile else {
            return false
        }
        let revision = (model.profileModsProfileID == profile.id ? model.profileModsRevision : nil)
            .map { max($0, configFilesRevision) } ?? configFilesRevision
        let edits = editorMode == .form ? pendingFormEdits : [:]
        let rawText: String? = editorMode == .rawText ? rawTextDraft : nil
        let shouldSync = syncToGameFolder && canSyncSelectedFileToInstallation
        isSavingConfigFile = true
        configSaveError = nil
        configSaveStatus = nil
        defer { isSavingConfigFile = false }

        do {
            let saved = try await model.saveProfileConfigFile(
                profileID: profile.id,
                packageID: mod.packageID,
                relativePath: file.relativePath,
                edits: edits,
                rawText: rawText,
                expectedRevision: revision,
                syncToInstallation: shouldSync
            )
            guard activeProfile?.id == profile.id, selectedPackageID == mod.packageID else { return true }
            configFilesRevision = saved.revision
            if let idx = configFiles.firstIndex(where: { $0.relativePath == saved.file.relativePath }) {
                configFiles[idx] = saved.file
            }
            hydrateDrafts(from: saved.file)
            model.configFileDraftIsDirty = false
            configSaveStatus = waypointString(
                saved.syncedToInstallation ? "configuration.saved_and_synced" : "configuration.saved"
            )
            return true
        } catch {
            if activeProfile?.id == profile.id, selectedPackageID == mod.packageID {
                configSaveError = error.localizedDescription
            }
            return false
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
}
