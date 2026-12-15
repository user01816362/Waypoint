import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum DesktopSection: String, CaseIterable, Hashable, Identifiable {
    case library
    case mods
    case profiles
    case configuration
    case settings

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library: waypointString("navigation.library")
        case .mods: waypointString("navigation.mods")
        case .profiles: waypointString("navigation.profiles")
        case .configuration: waypointString("navigation.configuration")
        case .settings: waypointString("navigation.settings")
        }
    }

    var symbol: String {
        switch self {
        case .library: "square.grid.2x2"
        case .mods: "shippingbox"
        case .profiles: "person.2"
        case .configuration: "slider.horizontal.3"
        case .settings: "gearshape"
        }
    }

    var isGameScoped: Bool {
        switch self {
        case .mods, .profiles, .configuration: true
        case .library, .settings: false
        }
    }
}

enum NavigationShortcutAction: String, CaseIterable, Identifiable {
    case library = "open-library"
    case mods = "open-mods"
    case profiles = "open-profiles"
    case configuration = "open-configuration"
    case activity = "open-activity"
    case settings = "open-settings"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library: waypointString("navigation.library")
        case .mods: waypointString("navigation.mods")
        case .profiles: waypointString("navigation.profiles")
        case .configuration: waypointString("navigation.configuration")
        case .activity: waypointString("settings.tab_diagnostics")
        case .settings: waypointString("navigation.settings")
        }
    }
}

func navigationShortcutTitle(_ action: String) -> String {
    NavigationShortcutAction(rawValue: action)?.title ?? action
}

func navigationShortcutModifiers(_ names: [String]) -> EventModifiers {
    var modifiers: EventModifiers = []
    for name in names {
        switch name {
        case "control": modifiers.insert(.control)
        case "alt": modifiers.insert(.option)
        case "shift": modifiers.insert(.shift)
        case "super": modifiers.insert(.command)
        default: break
        }
    }
    return modifiers
}

func navigationShortcutHint(_ shortcut: ShortcutPreference?) -> String {
    guard let shortcut else { return waypointString("settings.shortcuts.none") }
    let symbols = shortcut.modifiers.map { modifier in
        switch modifier {
        case "control": "⌃"
        case "alt": "⌥"
        case "shift": "⇧"
        case "super": "⌘"
        default: modifier
        }
    }
    return symbols.joined() + shortcut.key.uppercased()
}

private enum ProfilePickerPurpose {
    case archive
    case sync(ProfileSummary)

    var contentTypes: [UTType] {
        switch self {
        case .archive: [.json, .zip]
        case .sync: [.directory]
        }
    }
}

private enum PendingUnsavedConfigurationAction {
    case navigate(section: DesktopSection, settingsTab: SettingsTab?)
    case selectProfile(ProfileSummary)
}

struct ContentView: View {
    @Bindable var model: ShellModel
    @Binding var selection: DesktopSection?
    @State private var showProfileImporter = false
    @State private var showProfileExporter = false
    @State private var showDiagnosticExporter = false
    @State private var showLocalPackageImporter = false
    @State private var profileDocument = TextExportDocument(text: "")
    @State private var diagnosticDocument = TextExportDocument(text: "")
    @State private var exportName = ExportFileName.profileDefault
    @State private var profileToEdit: ProfileSummary?
    @State private var profileToDelete: ProfileSummary?
    @State private var profileHistory: ProfileSummary?
    @State private var profilePickerPurpose: ProfilePickerPurpose = .archive
    @State private var profileName = ""
    @State private var profileEditMode: ProfileEditMode = .rename
    @State private var showProfileEdit = false
    @State private var isExportingProfile = false
    @State private var pendingUnsavedConfigAction: PendingUnsavedConfigurationAction?

    private var activeSection: DesktopSection {
        selection ?? .library
    }

    private var hasInterruptedDeployment: Bool {
        model.deploymentStatus?.isInterrupted == true
    }

    private var interceptedSelection: Binding<DesktopSection?> {
        Binding(
            get: { selection },
            set: { next in
                guard next != selection else { return }
                if let next, model.configFileDraftIsDirty {
                    pendingUnsavedConfigAction = .navigate(section: next, settingsTab: nil)
                } else {
                    selection = next
                }
            }
        )
    }

    var body: some View {
        NavigationSplitView {
            List(selection: interceptedSelection) {
                Section {
                    NavigationLink(value: DesktopSection.library) {
                        Label(DesktopSection.library.title, systemImage: DesktopSection.library.symbol)
                    }
                }

                Section(model.selectedInstallation?.displayName ?? waypointString("navigation.selected_game")) {
                    ForEach([DesktopSection.mods, .profiles, .configuration]) { section in
                        NavigationLink(value: section) {
                            Label(section.title, systemImage: section.symbol)
                        }
                    }
                }

                Section {
                    NavigationLink(value: DesktopSection.settings) {
                        HStack {
                            Label(DesktopSection.settings.title, systemImage: DesktopSection.settings.symbol)
                            if !model.packageRecoveryOperations.isEmpty {
                                Spacer()
                                Image(systemName: "exclamationmark.triangle.fill")
                                    .font(.caption)
                                    .foregroundStyle(.orange)
                                    .accessibilityHidden(true)
                            }
                        }
                    }
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 170, ideal: 215, max: 260)
        } detail: {
            VStack(spacing: 0) {
                if !model.packageRecoveryOperations.isEmpty || hasInterruptedDeployment {
                    GlobalRecoveryBanner(
                        packageRecoveryCount: model.packageRecoveryOperations.count,
                        hasInterruptedDeployment: hasInterruptedDeployment,
                        onOpenDiagnostics: {
                            requestSectionChange(to: .settings, settingsTab: .diagnostics)
                        },
                        onOpenModsForDeploymentRecovery: {
                            requestSectionChange(to: .mods)
                        }
                    )
                    Divider()
                }

                Group {
                    switch activeSection {
                    case .library:
                        LibraryScreen(
                            model: model,
                            onManageMods: { requestSectionChange(to: .mods) }
                        )
                    case .mods:
                        ModsScreen(
                            model: model,
                            onImportLocalPackage: beginLocalPackageImport,
                            onOpenConfiguration: { requestSectionChange(to: .configuration) }
                        )
                    case .profiles:
                        ProfilesScreen(
                            model: model,
                            onCreate: beginProfileCreation,
                            onImport: {
                                profilePickerPurpose = .archive
                                showProfileImporter = true
                            },
                            onEdit: edit,
                            onHistory: showHistory,
                            onExport: export,
                            onDelete: confirmDelete,
                            onSync: beginProfileFolderSync
                        )
                    case .configuration:
                        ConfigurationScreen(model: model)
                    case .settings:
                        SettingsScreen(
                            model: model,
                            onPreviewDiagnostics: model.previewDiagnostics,
                            onSaveDiagnostics: saveDiagnosticPreview
                        )
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .toolbar {
                if activeSection.isGameScoped {
                    ToolbarItem(placement: .navigation) {
                        Button {
                            requestSectionChange(to: .library)
                        } label: {
                            Label(waypointString("navigation.library"), systemImage: "chevron.left")
                        }
                        .help(waypointString("toolbar.back_to_library_help"))
                    }
                }

                if !model.downloads.isEmpty {
                    ToolbarItem(placement: .primaryAction) {
                        ActiveDownloadsToolbarButton(
                            downloads: model.downloads,
                            onCancel: { model.refreshDownloads(cancel: $0) }
                        )
                    }
                    .visibilityPriority(.high)
                }

                ToolbarItem(placement: .primaryAction) {
                    ActiveWorkspaceToolbar(
                        gameIcon: model.selectedInstallation.flatMap { model.installationIcon(for: $0) },
                        activeGameName: model.selectedInstallation?.displayName,
                        profiles: model.profiles.filter { $0.target == model.selectedProfileTarget },
                        onSelect: requestProfileSelection,
                        onCreate: beginProfileCreation,
                        onManage: { requestSectionChange(to: .profiles) },
                        onOpenLibrary: { requestSectionChange(to: .library) }
                    )
                }
                .visibilityPriority(.high)

                if activeSection != .library && model.canPlaySelectedInstallation {
                    ToolbarItem(placement: .primaryAction) {
                        if model.isSelectedInstallationRunning {
                            Label(waypointString("library.running"), systemImage: "play.circle.fill")
                                .foregroundStyle(.green)
                                .font(.callout.weight(.medium))
                        } else {
                            Button {
                                model.playSelectedInstallation()
                            } label: {
                                Label(
                                    waypointString(model.isSelectedInstallationOpening ? "library.starting" : "library.play"),
                                    systemImage: "play.fill"
                                )
                            }
                            .buttonStyle(.glassProminent)
                            .disabled(model.gameLibraryIsOperating || model.isSelectedInstallationOpening)
                        }
                    }
                    .visibilityPriority(.high)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
        .modifier(DownloadsPollingModifier(model: model))
        .onChange(of: model.pendingNavigationRequest) { _, requested in
            guard let requested else { return }
            let desiredTab = model.pendingSettingsTabAfterNavigation
            model.pendingNavigationRequest = nil
            model.pendingSettingsTabAfterNavigation = nil
            requestSectionChange(to: requested, settingsTab: desiredTab)
        }
        .confirmationDialog(
            waypointString("configuration.unsaved_file_title"),
            item: $pendingUnsavedConfigAction,
            titleVisibility: .visible
        ) { action in
            Button(waypointString("action.save")) {
                Task {
                    let saved: Bool
                    if let saveHandler = model.pendingSaveConfigFileHandler {
                        saved = await saveHandler()
                    } else {
                        saved = true
                    }
                    if saved {
                        performPendingUnsavedConfigAction(action)
                    }
                }
            }
            Button(waypointString("configuration.discard_changes"), role: .destructive) {
                model.pendingDiscardConfigFileHandler?()
                model.configFileDraftIsDirty = false
                performPendingUnsavedConfigAction(action)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
            Text(waypointString("configuration.unsaved_file_message"))
        }
        .alert(profileEditMode.title, isPresented: $showProfileEdit) {
            TextField(waypointString("profile.name_placeholder"), text: $profileName)
                .accessibilityLabel(waypointString("profile.name_placeholder"))
            Button(profileEditMode.actionTitle) {
                switch profileEditMode {
                case .create:
                    model.createProfile(name: profileName)
                case .rename:
                    if let profileToEdit { model.renameProfile(profileToEdit, name: profileName) }
                case .duplicate:
                    if let profileToEdit { model.cloneProfile(profileToEdit, name: profileName) }
                }
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(profileEditMode.message)
        }
        .confirmationDialog(
            waypointString("profile.delete_confirmation_title", profileToDelete?.name ?? waypointString("profile.generic_name")),
            item: $profileToDelete,
            titleVisibility: .visible
        ) { profile in
            Button(waypointString("profile.delete"), role: .destructive) {
                model.deleteProfile(profile)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
            Text(waypointString("profile.delete_confirmation_message"))
        }
        .fileImporter(isPresented: $showProfileImporter, allowedContentTypes: profilePickerPurpose.contentTypes) { result in
            switch result {
            case .success(let url):
                switch profilePickerPurpose {
                case .archive:
                    Task {
                        if url.pathExtension.lowercased() == "zip" {
                            await model.previewBundle(url)
                        } else {
                            await model.previewImport(url)
                        }
                    }
                case .sync(let profile):
                    model.syncProfileFolder(profile, folderURL: url)
                }
            case .failure(let error):
                switch profilePickerPurpose {
                case .archive: model.statusMessage = error.localizedDescription
                case .sync: model.profileFolderSyncStatus = error.localizedDescription
                }
            }
        }
        .fileImporter(
            isPresented: $showLocalPackageImporter,
            allowedContentTypes: [.zip] + ["dll", "dylib", "so"].compactMap { UTType(filenameExtension: $0) },
            allowsMultipleSelection: false
        ) { result in
            switch result {
            case .success(let urls):
                guard let url = urls.first, let profile = model.activeProfile else {
                    model.reportLocalPackageError(waypointString("mods.local_package_profile_required"))
                    return
                }
                model.reviewLocalPackage(at: url, for: profile)
            case .failure(let error):
                model.reportLocalPackageError(error.localizedDescription)
            }
        }
        .sheet(item: $model.localPackageReview) { review in
            LocalPackageReviewSheet(model: model, reviewID: review.review.reviewID)
                .frame(minWidth: 640, minHeight: 520)
        }
        .sheet(item: $model.profileFolderSyncReview) { review in
            ProfileFolderSyncReviewView(review: review, model: model)
                .frame(minWidth: 520, minHeight: 420)
        }
        .sheet(item: $model.importReview) { review in
            ProfileImportReviewView(review: review, model: model)
                .frame(minWidth: 440, minHeight: 320)
        }
        .sheet(item: $profileHistory) { profile in
            ProfileHistoryView(profile: profile, model: model)
                .frame(minWidth: 440, minHeight: 360)
        }
        .sheet(item: $model.launchOptionsInstallation) { installation in
            LaunchOptionsSheet(model: model, installation: installation)
        }
        .fileExporter(
            isPresented: $showProfileExporter,
            document: profileDocument,
            contentType: .json,
            defaultFilename: exportName
        ) { result in
            switch result {
            case .success(let url): model.statusMessage = waypointString("status.profile_exported", url.lastPathComponent)
            case .failure(let error): model.statusMessage = error.localizedDescription
            }
        }
        .fileExporter(
            isPresented: $showDiagnosticExporter,
            document: diagnosticDocument,
            contentType: .json,
            defaultFilename: ExportFileName.supportBundle
        ) { result in
            switch result {
            case .success(let url): model.statusMessage = waypointString("status.support_bundle_saved", url.lastPathComponent)
            case .failure(let error): model.statusMessage = error.localizedDescription
            }
        }
    }

    private func requestSectionChange(to target: DesktopSection, settingsTab: SettingsTab? = nil) {
        if target != selection && model.configFileDraftIsDirty {
            pendingUnsavedConfigAction = .navigate(section: target, settingsTab: settingsTab)
            return
        }
        if let settingsTab {
            model.selectedSettingsTab = settingsTab
        }
        selection = target
    }

    private func requestProfileSelection(_ profile: ProfileSummary) {
        if profile.id != model.activeProfile?.id && model.configFileDraftIsDirty {
            pendingUnsavedConfigAction = .selectProfile(profile)
            return
        }
        model.selectProfile(profile)
    }

    private func performPendingUnsavedConfigAction(_ action: PendingUnsavedConfigurationAction) {
        switch action {
        case .navigate(let target, let desiredTab):
            if let desiredTab {
                model.selectedSettingsTab = desiredTab
            }
            selection = target
        case .selectProfile(let profile):
            model.selectProfile(profile)
        }
    }

    private func beginProfileCreation() {
        profileToEdit = nil
        profileName = ""
        profileEditMode = .create
        showProfileEdit = true
    }

    private func showHistory(for profile: ProfileSummary) {
        profileHistory = profile
    }

    private func confirmDelete(_ profile: ProfileSummary) {
        profileToDelete = profile
    }

    private func saveDiagnosticPreview() {
        guard let preview = model.diagnosticPreview else { return }
        diagnosticDocument = TextExportDocument(text: preview)
        showDiagnosticExporter = true
    }

    private func beginProfileFolderSync(_ profile: ProfileSummary) {
        guard !model.profileFolderSyncIsRunning else { return }
        profilePickerPurpose = .sync(profile)
        showProfileImporter = true
    }

    private func beginLocalPackageImport() {
        guard model.activeProfile != nil else {
            model.reportLocalPackageError(waypointString("mods.local_package_profile_required"))
            return
        }
        guard !model.localPackageReviewIsRunning, !model.localPackageImportIsRunning else { return }
        model.localPackageErrorMessage = nil
        showLocalPackageImporter = true
    }

    private func edit(_ profile: ProfileSummary, mode: ProfileEditMode) {
        profileToEdit = profile
        profileName = mode == .duplicate ? waypointString("profile.copy_name", profile.name) : profile.name
        profileEditMode = mode
        showProfileEdit = true
    }

    private func export(_ profile: ProfileSummary) {
        guard !isExportingProfile else { return }
        isExportingProfile = true
        Task {
            defer { isExportingProfile = false }
            guard let data = await model.exportProfileAsync(profile),
                  let text = String(data: data, encoding: .utf8) else { return }
            profileDocument = TextExportDocument(text: text)
            exportName = ExportFileName.profilePrefix + profile.name.replacingOccurrences(of: " ", with: "-") + ExportFileName.jsonExtension
            showProfileExporter = true
        }
    }
}

private struct GlobalRecoveryBanner: View {
    let packageRecoveryCount: Int
    let hasInterruptedDeployment: Bool
    let onOpenDiagnostics: () -> Void
    let onOpenModsForDeploymentRecovery: () -> Void

    private var message: String {
        if hasInterruptedDeployment && packageRecoveryCount > 0 {
            return waypointString("recovery.banner_combined_message", packageRecoveryCount.formatted())
        }
        if hasInterruptedDeployment {
            return waypointString("deploy.interrupted_banner_message")
        }
        return waypointString("recovery.banner_message", packageRecoveryCount.formatted())
    }

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
                .accessibilityHidden(true)
            Text(message)
                .font(.callout.weight(.medium))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            if hasInterruptedDeployment {
                Button(waypointString("deploy.interrupted_banner_action"), action: onOpenModsForDeploymentRecovery)
                    .buttonStyle(.glass)
                    .controlSize(.small)
            }
            if packageRecoveryCount > 0 {
                Button(waypointString("recovery.banner_action"), action: onOpenDiagnostics)
                    .buttonStyle(.glass)
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background {
            Rectangle().fill(Color.orange.opacity(0.12))
        }
    }
}

private struct DownloadsPollingModifier: ViewModifier {
    let model: ShellModel

    func body(content: Content) -> some View {
        content
            .task(id: model.shouldPollDownloads) {
                guard model.shouldPollDownloads else { return }
                while !Task.isCancelled && model.shouldPollDownloads {
                    await model.refreshDownloadsAsync()
                    try? await Task.sleep(for: .milliseconds(600))
                }
            }
    }
}

private struct ActiveDownloadsToolbarButton: View {
    let downloads: [ShellModel.Download]
    let onCancel: (UInt64) -> Void
    @State private var showingPopover = false

    var body: some View {
        Button {
            showingPopover.toggle()
        } label: {
            Label(
                downloads.count.formatted(),
                systemImage: "arrow.down.circle"
            )
        }
        .help(waypointString("toolbar.downloads_help"))
        .accessibilityLabel(waypointString("toolbar.downloads"))
        .popover(isPresented: $showingPopover, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("toolbar.downloads_heading"))
                    .font(.headline)
                if downloads.isEmpty {
                    Text(waypointString("toolbar.no_downloads"))
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(downloads) { download in
                        DownloadProgressRow(
                            download: download,
                            onCancel: { onCancel(download.id) }
                        )
                    }
                }
            }
            .padding(16)
            .frame(minWidth: 320, maxWidth: 420)
        }
    }
}

private struct ActiveWorkspaceToolbar: View {
    let gameIcon: NSImage?
    let activeGameName: String?
    let profiles: [ProfileSummary]
    let onSelect: (ProfileSummary) -> Void
    let onCreate: () -> Void
    let onManage: () -> Void
    let onOpenLibrary: () -> Void

    private var workspaceTitle: String {
        let gameLabel = activeGameName ?? waypointString("toolbar.no_game_selected")
        let profileLabel = profiles.first(where: \.isActive)?.name ?? waypointString("toolbar.select_profile")
        return "\(gameLabel) · \(profileLabel)"
    }

    var body: some View {
        Menu {
            if let activeGameName {
                Section(activeGameName) {
                    profileMenuItems
                }
            } else {
                profileMenuItems
            }
            Divider()
            Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
            Button(waypointString("library.manage_profiles"), systemImage: "person.2", action: onManage)
            Button(waypointString("navigation.library"), systemImage: "square.grid.2x2", action: onOpenLibrary)
        } label: {
            HStack(spacing: 6) {
                if let gameIcon {
                    Image(nsImage: gameIcon)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 16, height: 16)
                        .accessibilityHidden(true)
                } else {
                    Image(systemName: activeGameName != nil ? "gamecontroller" : "person.crop.square")
                        .accessibilityHidden(true)
                }
                Text(workspaceTitle)
                    .lineLimit(1)
            }
        }
        .help(waypointString("toolbar.profile_help"))
    }

    @ViewBuilder
    private var profileMenuItems: some View {
        if profiles.isEmpty {
            Text(waypointString("toolbar.no_profiles"))
        } else {
            ForEach(profiles) { profile in
                Button {
                    onSelect(profile)
                } label: {
                    if profile.isActive {
                        Label(profile.name, systemImage: "checkmark")
                    } else {
                        Text(profile.name)
                    }
                }
            }
        }
    }
}
