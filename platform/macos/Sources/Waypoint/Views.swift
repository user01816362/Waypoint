import AppKit
import Foundation
import SwiftUI
import UniformTypeIdentifiers

enum DesktopSection: String, CaseIterable, Hashable, Identifiable {
    case library
    case profiles
    case mods
    case configuration
    case activity
    case settings

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library: waypointString("navigation.library")
        case .profiles: waypointString("navigation.profiles")
        case .mods: waypointString("navigation.mods")
        case .configuration: waypointString("navigation.configuration")
        case .activity: waypointString("navigation.activity")
        case .settings: waypointString("navigation.settings")
        }
    }

    var symbol: String {
        switch self {
        case .library: "square.grid.2x2"
        case .profiles: "person.2"
        case .mods: "shippingbox"
        case .configuration: "slider.horizontal.3"
        case .activity: "list.bullet.rectangle"
        case .settings: "gearshape"
        }
    }
}

enum NavigationShortcutAction: String, CaseIterable, Identifiable {
    case library = "open-library"
    case profiles = "open-profiles"
    case mods = "open-mods"
    case configuration = "open-configuration"
    case activity = "open-activity"
    case settings = "open-settings"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library: waypointString("navigation.library")
        case .profiles: waypointString("navigation.profiles")
        case .mods: waypointString("navigation.mods")
        case .configuration: waypointString("navigation.configuration")
        case .activity: waypointString("navigation.activity")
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
    @State private var showDeleteConfirmation = false
    @State private var showSetupResetConfirmation = false
    @State private var showImportReview = false

    var body: some View {
        NavigationSplitView {
            List(DesktopSection.allCases, id: \.self, selection: $selection) { section in
                NavigationLink(value: section) {
                    Label(section.title, systemImage: section.symbol)
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 160, ideal: 210, max: 260)
        } detail: {
            Group {
                switch selection ?? .library {
                case .library:
                    LibraryScreen(
                        model: model,
                        onManageProfiles: { selection = .profiles },
                        onResetSetup: { showSetupResetConfirmation = true }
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
                case .mods:
                    ModsScreen(model: model, onImportLocalPackage: beginLocalPackageImport)
                case .configuration:
                    ConfigurationScreen(model: model)
                case .activity:
                    ActivityScreen(
                        model: model,
                        onPreview: model.previewDiagnostics,
                        onSave: saveDiagnosticPreview
                    )
                case .settings:
                    SettingsScreen(model: model)
                }
            }
            .toolbar {
                ToolbarItem(placement: .principal) {
                    ActiveProfileToolbar(
                        profiles: model.profiles.filter { $0.target == model.selectedProfileTarget },
                        onSelect: model.selectProfile
                    )
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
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
            isPresented: $showDeleteConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.delete"), role: .destructive) {
                if let profileToDelete {
                    model.deleteProfile(profileToDelete)
                }
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("profile.delete_confirmation_message"))
        }
        .confirmationDialog(
            waypointString("setup.reset_confirmation_title"),
            isPresented: $showSetupResetConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("setup.reset"), role: .destructive) {
                model.resetSetup()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("setup.reset_confirmation_message"))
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
                            model.previewImport(url)
                        }
                        showImportReview = model.importReview != nil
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
            allowedContentTypes: [.zip],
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
        .sheet(isPresented: $showImportReview) {
            if let review = model.importReview {
                ProfileImportReviewView(review: review, model: model)
                    .frame(minWidth: 440, minHeight: 320)
            }
        }
        .sheet(item: $profileHistory) { profile in
            ProfileHistoryView(profile: profile, model: model)
                .frame(minWidth: 440, minHeight: 360)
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
        showDeleteConfirmation = true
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
        guard let data = model.exportProfile(profile),
              let text = String(data: data, encoding: .utf8) else { return }
        profileDocument = TextExportDocument(text: text)
        exportName = ExportFileName.profilePrefix + profile.name.replacingOccurrences(of: " ", with: "-") + ExportFileName.jsonExtension
        showProfileExporter = true
    }
}

private struct ActiveProfileToolbar: View {
    let profiles: [ProfileSummary]
    let onSelect: (ProfileSummary) -> Void

    var body: some View {
        if profiles.isEmpty {
            Label(waypointString("toolbar.no_profiles"), systemImage: "person.crop.square")
                .foregroundStyle(.secondary)
        } else {
            Menu {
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
            } label: {
                Label(
                    profiles.first(where: \.isActive)?.name ?? waypointString("toolbar.select_profile"),
                    systemImage: "person.crop.square"
                )
            }
            .help(waypointString("toolbar.profile_help"))
            .buttonStyle(.glass)
        }
    }
}

private struct LibraryScreen: View {
    @Bindable var model: ShellModel
    let onManageProfiles: () -> Void
    let onResetSetup: () -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.library"), subtitle: waypointString("library.subtitle")) {
            GameInstallationsSection(model: model, onManageProfiles: onManageProfiles)

            GroupBox(waypointString("setup.heading")) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(waypointString(
                        "setup.status",
                        setupStatusLabel(model.onboardingStatus),
                        setupStepLabel(model.onboardingStep)
                    ))
                    .font(.headline)
                    Text(waypointString(setupDescriptionKey))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)

                    if model.onboardingStatus == "in-progress" {
                        switch model.onboardingStep {
                        case "game-selection":
                            if setupGames.isEmpty {
                                Text(waypointString("setup.no_present_installations"))
                                    .foregroundStyle(.secondary)
                                Button(waypointString("setup.refresh_game_list"), action: model.refreshGameInstallations)
                                    .disabled(model.gameInstallationsIsLoading)
                            } else {
                                Picker(waypointString("setup.installation_picker"), selection: $model.onboardingSelectedInstallationID) {
                                    Text(waypointString("setup.choose_installation_placeholder")).tag("")
                                    ForEach(setupInstallations) { installation in
                                        Text(installation.displayName).tag(installation.id)
                                    }
                                }
                                .accessibilityLabel(waypointString("setup.installation_picker"))
                                Button(waypointString("setup.use_selected_installation"), action: model.chooseOnboardingInstallation)
                                    .disabled(!setupInstallations.contains { $0.id == model.onboardingSelectedInstallationID })
                            }
                        case "review":
                            Text(waypointString("setup.no_changes_review"))
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                            if model.onboardingSetupReviewed {
                                Label(waypointString("setup.review_confirmed"), systemImage: "checkmark.circle")
                                    .foregroundStyle(.secondary)
                            } else {
                                Button(waypointString("setup.confirm_review"), action: model.markSetupReviewed)
                            }
                        case "ready":
                            Text(waypointString("setup.manager_complete_not_game_ready"))
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        default:
                            EmptyView()
                        }

                        if model.onboardingStep == "profile-selection" {
                            if model.onboardingProfileCandidates.isEmpty {
                                Text(waypointString("setup.no_profiles"))
                                    .foregroundStyle(.secondary)
                                Button(waypointString("profile.create"), action: onManageProfiles)
                            } else {
                                Picker(waypointString("setup.profile_picker"), selection: $model.onboardingSelectedProfileID) {
                                    Text(waypointString("setup.choose_profile_placeholder")).tag("")
                                    ForEach(model.onboardingProfileCandidates) { profile in
                                        Text("\(profile.name) · \(model.profileScopeLabel(profile.target, displayName: profile.targetDisplayName))")
                                            .tag(profile.id)
                                    }
                                }
                                .accessibilityLabel(waypointString("setup.profile_picker"))
                                Button(waypointString("setup.use_selected_profile"), action: model.chooseOnboardingProfile)
                                    .disabled(!model.onboardingProfileCandidates.contains { $0.id == model.onboardingSelectedProfileID })
                            }
                        }
                    } else if model.onboardingStatus == "complete" {
                        Text(waypointString("setup.manager_complete_not_game_ready"))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    ViewThatFits(in: .horizontal) {
                        HStack {
                            setupStartButton
                            setupContinueButton
                            setupSkipButton
                            setupResetButton
                        }
                        VStack(alignment: .leading) {
                            setupStartButton
                            HStack {
                                setupContinueButton
                                setupSkipButton
                                setupResetButton
                            }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            Label(
                waypointString("library.verified_support_count", String(model.runtimeVerifiedCellCount)),
                systemImage: model.runtimeVerifiedCellCount == 0 ? "shield.lefthalf.filled" : "checkmark.shield"
            )
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)

            Label(
                waypointString(model.moddedLaunchAvailable
                    ? "library.modded_launch_available"
                    : "library.modded_launch_unavailable"),
                systemImage: model.moddedLaunchAvailable ? "checkmark.circle" : "minus.circle"
            )
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
        }
    }

    private var setupStartButton: some View {
        Button(waypointString("setup.start_or_resume"), systemImage: "play", action: model.beginSetup)
            .buttonStyle(.glassProminent)
            .disabled(model.onboardingStatus == "complete")
    }

    private var setupContinueButton: some View {
        Button(waypointString(model.onboardingStep == "ready" ? "setup.finish" : "setup.continue"), systemImage: "arrow.right", action: model.advanceSetup)
            .disabled(!canAdvanceSetup)
            .help(waypointString(setupContinueHintKey))
            .accessibilityHint(waypointString(setupContinueHintKey))
    }

    private var setupContinueHintKey: String {
        canAdvanceSetup ? "setup.continue_hint" : "setup.continue_unavailable_hint"
    }

    private var setupDescriptionKey: String {
        return switch model.onboardingStep {
        case "game-selection": "setup.game_selection_description"
        case "compatibility": "setup.compatibility_description"
        case "profile-selection": "setup.profile_selection_description"
        case "review": "setup.review_description"
        case "ready": "setup.ready_description"
        default: "setup.welcome_description"
        }
    }

    private var setupInstallations: [GameInstallation] {
        model.gameInstallations.filter(\.present)
    }

    private var canAdvanceSetup: Bool {
        guard model.onboardingStatus == "in-progress" else { return false }
        return switch model.onboardingStep {
        case "welcome", "compatibility": true
        case "game-selection": setupInstallations.contains { $0.id == model.onboardingSelectedInstallationID }
        case "profile-selection": model.onboardingProfileCandidates.contains { $0.id == model.onboardingSelectedProfileID }
        case "review": model.onboardingSetupReviewed
        case "ready": true
        default: false
        }
    }

    private var setupSkipButton: some View {
        Button(waypointString("setup.skip"), action: model.skipSetup)
            .disabled(model.onboardingStatus == "complete")
    }

    private var setupResetButton: some View {
        Button(waypointString("setup.reset"), role: .destructive, action: onResetSetup)
    }
}

private struct GameInstallationsSection: View {
    @Bindable var model: ShellModel
    let onManageProfiles: () -> Void

    @State private var isChoosingGameFolder = false
    @State private var installationPendingRemoval: GameInstallation?
    @State private var isShowingRemoveConfirmation = false

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 16) {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) {
                        discoverButton
                        chooseFolderButton
                        refreshButton
                        Spacer(minLength: 0)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 8) {
                            discoverButton
                            chooseFolderButton
                        }
                        HStack {
                            refreshButton
                            Spacer()
                        }
                    }
                }

                if model.gameInstallationsIsLoading {
                    ProgressView(waypointString("library.loading_installations"))
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else if model.gameInstallations.isEmpty {
                    EmptyGameLibrary(onManageProfiles: onManageProfiles)
                } else {
                    List {
                        ForEach(model.gameInstallations) { installation in
                            GameInstallationRow(
                                installation: installation,
                                isBusy: model.gameLibraryIsOperating,
                                onSelect: { model.selectGameInstallation(installation) },
                                onLaunchStandard: { model.launchStandardGame(installation) },
                                onRemove: {
                                    installationPendingRemoval = installation
                                    isShowingRemoveConfirmation = true
                                }
                            )
                            .listRowSeparator(.visible)
                        }
                    }
                    .listStyle(.inset)
                    .frame(minHeight: 132, idealHeight: 280, maxHeight: 420)
                    .accessibilityLabel(waypointString("library.installations_accessibility"))
                }

                if model.gameLibraryIsOperating {
                    ProgressView(model.gameLibraryStatusMessage)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else if !model.gameLibraryStatusMessage.isEmpty {
                    Label(model.gameLibraryStatusMessage, systemImage: "checkmark.circle")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .accessibilityAddTraits(.updatesFrequently)
                }

                if let error = model.gameLibraryErrorMessage {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.updatesFrequently)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } label: {
            Label(waypointString("library.installations_heading"), systemImage: "gamecontroller")
        }
        .task {
            model.refreshGameInstallations()
        }
        .fileImporter(
            isPresented: $isChoosingGameFolder,
            allowedContentTypes: [.directory],
            allowsMultipleSelection: false
        ) { result in
            switch result {
            case .success(let urls):
                guard let url = urls.first else { return }
                model.addGameInstallation(at: url)
            case .failure(let error) where (error as? CocoaError)?.code == .userCancelled:
                break
            case .failure(let error):
                model.reportGameLibraryError(error.localizedDescription)
            }
        }
        .confirmationDialog(
            waypointString("library.remove_confirmation_title", installationPendingRemoval?.displayName ?? ""),
            isPresented: $isShowingRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("library.remove_from_library"), role: .destructive) {
                if let installationPendingRemoval {
                    model.removeGameInstallation(installationPendingRemoval)
                }
                installationPendingRemoval = nil
            }
            Button(waypointString("action.cancel"), role: .cancel) {
                installationPendingRemoval = nil
            }
        } message: {
            Text(waypointString("library.remove_confirmation_message"))
        }
    }

    private var discoverButton: some View {
        Button(waypointString("library.discover_available"), systemImage: "magnifyingglass") {
            model.discoverGamesFromStores()
        }
        .buttonStyle(.glassProminent)
        .disabled(model.gameLibraryIsOperating || model.gameInstallationsIsLoading)
        .accessibilityHint(waypointString("library.discover_available_hint"))
    }

    private var chooseFolderButton: some View {
        Button(waypointString("library.choose_game_folder"), systemImage: "folder") {
            isChoosingGameFolder = true
        }
        .disabled(model.gameLibraryIsOperating || model.gameInstallationsIsLoading)
        .accessibilityHint(waypointString("library.choose_game_folder_hint"))
    }

    private var refreshButton: some View {
        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") {
            model.refreshGameInstallations()
        }
        .disabled(model.gameLibraryIsOperating || model.gameInstallationsIsLoading)
        .help(waypointString("library.refresh_installations_help"))
    }
}

private struct EmptyGameLibrary: View {
    let onManageProfiles: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(waypointString("library.empty_title"), systemImage: "gamecontroller")
                .font(.title3.weight(.semibold))
            Text(waypointString("library.empty_description"))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Button(waypointString("library.manage_profiles"), systemImage: "person.2", action: onManageProfiles)
                .buttonStyle(.glass)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 8)
    }
}

private struct GameInstallationRow: View {
    let installation: GameInstallation
    let isBusy: Bool
    let onSelect: () -> Void
    let onLaunchStandard: () -> Void
    let onRemove: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text(installation.displayName)
                    .font(.headline)
                    .lineLimit(2)
                Spacer(minLength: 8)
                if installation.isSelected {
                    Label(waypointString("library.selected_installation"), systemImage: "checkmark.circle.fill")
                        .foregroundStyle(.secondary)
                        .labelStyle(.titleAndIcon)
                }
            }

            Text(installation.path)
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .lineLimit(2)
                .truncationMode(.middle)
                .accessibilityLabel(waypointString("library.installation_path", installation.path))

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    installationFacts
                }
                VStack(alignment: .leading, spacing: 5) {
                    installationFacts
                }
            }

            Text(waypointString("library.identity_evidence", evidenceSummary))
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    selectionButton
                    launchButtonOrStatus
                    removeButton
                }
                VStack(alignment: .leading, spacing: 8) {
                    selectionButton
                    HStack(spacing: 8) {
                        launchButtonOrStatus
                        removeButton
                    }
                }
            }
        }
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder
    private var installationFacts: some View {
        Label(
            waypointString(installation.present ? "library.installation_present" : "library.installation_missing"),
            systemImage: installation.present ? "checkmark.circle" : "exclamationmark.circle"
        )
        .foregroundStyle(.secondary)

        Label(waypointString(sourceLocalizationKey), systemImage: "shippingbox")
            .foregroundStyle(.secondary)

        if let productID = installation.providerProductID {
            Label(waypointString("library.provider_product_id", productID), systemImage: "number")
                .foregroundStyle(.secondary)
        }

        if let build = installation.providerBuildID, !build.isEmpty {
            Label(waypointString("library.build_id", build), systemImage: "number")
                .foregroundStyle(.secondary)
        }

        Label(waypointString(identityStatusLocalizationKey), systemImage: "info.circle")
            .foregroundStyle(.secondary)

        Label(waypointString(compatibilityLocalizationKey), systemImage: "shield.lefthalf.filled")
            .foregroundStyle(.secondary)
    }

    private var selectionButton: some View {
        Button(
            waypointString(installation.isSelected ? "library.selected_installation" : "library.use_installation"),
            systemImage: installation.isSelected ? "checkmark" : "arrow.right.circle"
        ) {
            onSelect()
        }
        .buttonStyle(.glass)
        .disabled(isBusy || installation.isSelected || !installation.present)
        .accessibilityHint(waypointString("library.use_installation_hint", installation.displayName))
        .help(waypointString(installation.present ? "library.use_installation_hint_plain" : "library.installation_missing_select_help"))
    }

    @ViewBuilder
    private var launchButtonOrStatus: some View {
        if installation.present && installation.standardLaunchAvailable && installation.isSelected {
            Button(waypointString("library.standard_launch"), systemImage: "play.fill", action: onLaunchStandard)
                .buttonStyle(.glass)
                .disabled(isBusy)
                .accessibilityHint(waypointString("library.standard_launch_hint"))
        } else if installation.present && installation.standardLaunchAvailable {
            Label(waypointString("library.standard_launch_requires_active"), systemImage: "arrow.right.circle")
                .foregroundStyle(.secondary)
        } else if installation.standardLaunchUnavailableReason == "multiple-steam-installations" {
            Label(waypointString("library.standard_launch_ambiguous"), systemImage: "exclamationmark.triangle")
                .foregroundStyle(.secondary)
        } else if installation.standardLaunchUnavailableReason == "launcher-route-unavailable" {
            Label(waypointString("library.standard_launch_route_unavailable"), systemImage: "minus.circle")
                .foregroundStyle(.secondary)
        } else {
            Label(waypointString("library.standard_launch_unavailable"), systemImage: "minus.circle")
                .foregroundStyle(.secondary)
                .accessibilityLabel(waypointString("library.standard_launch_unavailable_accessibility"))
        }
    }

    private var removeButton: some View {
        Button(waypointString("library.remove_from_library"), systemImage: "trash", role: .destructive, action: onRemove)
            .disabled(isBusy)
            .accessibilityHint(waypointString("library.remove_from_library_hint"))
    }

    private var sourceLocalizationKey: String {
        switch installation.source {
        case "steam": "library.source_steam"
        case "heroic-epic": "library.source_heroic_epic"
        case "heroic-gog": "library.source_heroic_gog"
        case "epic-launcher": "library.source_epic_launcher"
        case "manual": "library.source_manual"
        default: "library.source_provider"
        }
    }

    private var compatibilityLocalizationKey: String {
        switch installation.compatibilityStatus {
        case "runtime-verified": "library.compatibility_runtime_verified"
        case "unsupported": "library.compatibility_unsupported"
        default: "library.compatibility_unverified"
        }
    }

    private var identityStatusLocalizationKey: String {
        switch installation.identityStatus {
        case "provider-reported": "library.identity_provider_reported"
        case "game-validated": "library.identity_game_validated"
        default: "library.identity_unidentified"
        }
    }

    private var evidenceSummary: String {
        installation.identityEvidence.map { evidence in
            let key: String
            switch evidence {
            case "provider-product-id": key = "library.evidence_provider_product_id"
            case "provider-display-name": key = "library.evidence_provider_display_name"
            case "user-selected-folder": key = "library.evidence_user_selected_folder"
            case "game-adapter-match": key = "library.evidence_game_adapter_match"
            default: return evidence
            }
            return waypointString(key)
        }
        .formatted(.list(type: .and))
    }
}

private func setupStatusLabel(_ status: String) -> String {
    switch status {
    case "in-progress": waypointString("setup.status_in_progress")
    case "skipped": waypointString("setup.status_skipped")
    case "complete": waypointString("setup.status_complete")
    default: waypointString("setup.status_not_started")
    }
}

private func setupStepLabel(_ step: String) -> String {
    switch step {
    case "game-selection": waypointString("setup.step_game_selection")
    case "compatibility": waypointString("setup.step_compatibility")
    case "profile-selection": waypointString("setup.step_profile_selection")
    case "review": waypointString("setup.step_review")
    case "ready": waypointString("setup.step_ready")
    default: waypointString("setup.step_welcome")
    }
}

private struct ProfilesScreen: View {
    @Bindable var model: ShellModel
    @State private var searchQuery = ""
    @State private var bundleProfile: ProfileSummary?
    @State private var profilePendingScopeChange: ProfileSummary?
    @State private var targetPendingScopeChange: ProfileTarget?
    @State private var showScopeChangeConfirmation = false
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

    var body: some View {
        Group { profilesContent }
            .sheet(item: $bundleProfile) { profile in
                BundleExportView(model: model, profile: profile)
            }
    }

    private var profilesContent: some View {
        PageScaffold(title: waypointString("navigation.profiles"), subtitle: waypointString("profile.subtitle")) {
            ViewThatFits(in: .horizontal) {
                HStack {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.glassProminent)
                    Button(waypointString("action.import"), systemImage: "square.and.arrow.down", action: onImport)
                        .disabled(model.profileUpdatePreviewIsRunning || model.profileUpdateIsRunning)
                        .help(waypointString("profile.import_update_busy_help"))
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
                            .disabled(model.profileUpdatePreviewIsRunning || model.profileUpdateIsRunning)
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
                } actions: {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.glassProminent)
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
                                        profilePendingScopeChange = profile
                                        targetPendingScopeChange = model.selectedProfileTarget
                                        showScopeChangeConfirmation = true
                                    }
                                    Divider()
                                }
                                if profile.target != .unassigned,
                                   model.selectedProfileTarget != .unassigned {
                                    Button(
                                        waypointString("profile.move_to_unassigned"),
                                        systemImage: "tray"
                                    ) {
                                        profilePendingScopeChange = profile
                                        targetPendingScopeChange = .unassigned
                                        showScopeChangeConfirmation = true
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
                            .menuStyle(.borderlessButton)
                            .accessibilityLabel(waypointString("profile.actions_for", profile.name))
                            .disabled(model.profileUpdatePreviewIsRunning
                                || (model.profileUpdateIsRunning && model.profileUpdateProfileID == profile.id))
                            .help(waypointString("profile.actions_update_busy_help"))
                        }
                        .padding(12)
                        .background {
                            if profile.isActive {
                                RoundedRectangle(cornerRadius: 10)
                                    .fill(Color.accentColor.opacity(0.10))
                            }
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
        .confirmationDialog(
            waypointString("profile.scope_change_title", profilePendingScopeChange?.name ?? ""),
            isPresented: $showScopeChangeConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.scope_change_confirm")) {
                guard let profile = profilePendingScopeChange,
                      let target = targetPendingScopeChange else { return }
                model.setProfileTarget(profile, target: target)
                profilePendingScopeChange = nil
                targetPendingScopeChange = nil
            }
            Button(waypointString("action.cancel"), role: .cancel) {
                profilePendingScopeChange = nil
                targetPendingScopeChange = nil
            }
        } message: {
            if let target = targetPendingScopeChange {
                Text(waypointString(
                    "profile.scope_change_message",
                    model.profileScopeLabel(target),
                    profilePendingScopeChange?.name ?? ""
                ))
            }
        }
    }
}

private struct ProfileFolderSyncReviewView: View {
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

private struct ModsScreen: View {
    @Bindable var model: ShellModel
    let onImportLocalPackage: () -> Void
    @State private var showingAddCatalog = false
    @State private var catalogToRemove: CatalogSummary?
    @State private var showingRemoveConfirmation = false

    var body: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            VStack(alignment: .leading, spacing: 18) {
                CatalogStatusMessage(
                    message: model.catalogOperationMessage,
                    error: model.catalogErrorMessage,
                    isWorking: model.catalogMutationIsRunning || model.catalogListIsLoading
                )

                GroupBox(waypointString("catalog.sources_heading")) {
                    VStack(alignment: .leading, spacing: 14) {
                        Text(waypointString("catalog.sources_description"))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                        ViewThatFits(in: .horizontal) {
                            HStack {
                                Button(waypointString("catalog.add_source"), systemImage: "plus") {
                                    showingAddCatalog = true
                                }
                                .buttonStyle(.glassProminent)
                                .disabled(model.catalogMutationIsRunning || model.catalogListIsLoading)
                                Button(waypointString("catalog.refresh_sources"), systemImage: "arrow.clockwise") {
                                    model.refreshCatalogs()
                                }
                                .disabled(model.catalogListIsLoading || model.catalogMutationIsRunning)
                                Spacer(minLength: 0)
                            }
                            VStack(alignment: .leading) {
                                Button(waypointString("catalog.add_source"), systemImage: "plus") {
                                    showingAddCatalog = true
                                }
                                .buttonStyle(.glassProminent)
                                .disabled(model.catalogMutationIsRunning || model.catalogListIsLoading)
                                Button(waypointString("catalog.refresh_sources"), systemImage: "arrow.clockwise") {
                                    model.refreshCatalogs()
                                }
                                .disabled(model.catalogListIsLoading || model.catalogMutationIsRunning)
                            }
                        }

                        if model.catalogListIsLoading && model.catalogs.isEmpty {
                            ProgressView(waypointString("catalog.loading_sources"))
                        } else if model.catalogs.isEmpty {
                            ContentUnavailableView {
                                Label(waypointString("catalog.no_sources"), systemImage: "shippingbox")
                            } description: {
                                Text(waypointString("catalog.no_sources_description"))
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            LazyVStack(spacing: 10) {
                                ForEach(model.catalogs) { catalog in
                                    CatalogSourceCard(
                                        name: catalog.name,
                                        origin: catalog.origin,
                                        enabled: catalog.enabled,
                                        indexURL: catalog.indexURL,
                                        cachedPackageCount: catalog.cachedPackageCount,
                                        fetchedAtUnixSeconds: catalog.fetchedAtUnixSeconds,
                                        freshness: catalog.freshness,
                                        lastRefreshStatus: catalog.lastRefreshStatus,
                                        lastRefreshAttemptAtUnixSeconds: catalog.lastRefreshAttemptAtUnixSeconds,
                                        lastRefreshErrorCode: catalog.lastRefreshErrorCode,
                                        isWorking: model.catalogMutationIsRunning || model.catalogListIsLoading,
                                        onSetEnabled: { enabled in model.setCatalog(catalog, enabled: enabled) },
                                        onRefresh: { model.refreshCatalog(catalog) },
                                        onRemove: {
                                            catalogToRemove = catalog
                                            showingRemoveConfirmation = true
                                        }
                                    )
                                }
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                CatalogSearchPanel(
                    query: $model.catalogSearchQuery,
                    sourceFilterID: $model.catalogSourceFilterID,
                    installedFilter: $model.catalogInstalledFilter,
                    catalogs: model.enabledCatalogOptions,
                    results: model.catalogSearchResults,
                    hasSearched: model.catalogHasSearched,
                    searchHasError: model.catalogSearchHasError,
                    isLoading: model.catalogSearchIsLoading,
                    isMutationRunning: model.catalogMutationIsRunning || model.catalogListIsLoading,
                    isTruncated: model.catalogResultsTruncated,
                    onSearch: model.searchCatalogPackages,
                    onSelectPackage: model.openCatalogPackage
                )

                LocalPackageImportPanel(model: model, onImport: onImportLocalPackage)
                ProfileModsPanel(model: model)
            }
        }
        .task {
            model.loadCatalogsIfNeeded()
            model.loadProfileModsIfNeeded()
        }
        .sheet(isPresented: $showingAddCatalog) {
            AddCatalogSheet(
                isWorking: model.catalogMutationIsRunning,
                onAdd: model.addCustomCatalog
            )
        }
        .sheet(item: $model.selectedCatalogPackage) { _ in
            CatalogPackageDetailSheet(model: model)
                .frame(minWidth: 620, minHeight: 520)
        }
        .confirmationDialog(
            waypointString("catalog.remove_confirmation_title", catalogToRemove?.name ?? ""),
            isPresented: $showingRemoveConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("catalog.confirm_remove"), role: .destructive) {
                if let catalogToRemove { model.removeCustomCatalog(catalogToRemove) }
                catalogToRemove = nil
            }
            Button(waypointString("action.cancel"), role: .cancel) { catalogToRemove = nil }
        } message: {
            Text(waypointString("catalog.remove_confirmation_message"))
        }
    }
}

private struct CatalogStatusMessage: View {
    let message: String
    let error: String?
    let isWorking: Bool

    var body: some View {
        if !message.isEmpty || error != nil {
            VStack(alignment: .leading, spacing: 6) {
                if !message.isEmpty {
                    HStack {
                        Label(message, systemImage: "info.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 8)
                        if isWorking {
                            ProgressView()
                                .accessibilityLabel(message)
                        }
                    }
                }
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityLabel(waypointString("catalog.error_with_message", waypointString("catalog.error_status"), error))
                }
            }
        }
    }
}

private struct CatalogSourceCard: View {
    let name: String
    let origin: String
    let enabled: Bool
    let indexURL: String
    let cachedPackageCount: Int?
    let fetchedAtUnixSeconds: UInt64?
    let freshness: String
    let lastRefreshStatus: String
    let lastRefreshAttemptAtUnixSeconds: UInt64?
    let lastRefreshErrorCode: String?
    let isWorking: Bool
    let onSetEnabled: (Bool) -> Void
    let onRefresh: () -> Void
    let onRemove: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(name).font(.headline)
                        Text(catalogOriginLabel(origin)).font(.caption).foregroundStyle(.secondary)
                        Spacer(minLength: 8)
                        stateLabel
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        Text(name).font(.headline)
                        Text(catalogOriginLabel(origin)).font(.caption).foregroundStyle(.secondary)
                        stateLabel
                    }
                }
                Text(verbatim: indexURL)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Label(catalogFreshnessLabel(freshness), systemImage: "clock")
                    Text(catalogCacheCountLabel(cachedPackageCount))
                    if let fetched = fetchedAtUnixSeconds {
                        Text(waypointString(
                            "catalog.fetched_at",
                            Date(timeIntervalSince1970: TimeInterval(fetched)).formatted(date: .abbreviated, time: .shortened)
                        ))
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Label(waypointString("catalog.last_refresh_this_session"), systemImage: "arrow.clockwise")
                    Text(catalogRefreshSessionStatus(lastRefreshStatus))
                    if let lastRefreshErrorCode {
                        Text(verbatim: "· \(lastRefreshErrorCode)")
                    }
                    if let attempted = lastRefreshAttemptAtUnixSeconds {
                        Text(Date(timeIntervalSince1970: TimeInterval(attempted)).formatted(date: .abbreviated, time: .shortened))
                    }
                }
                .font(.caption)
                .foregroundStyle(lastRefreshStatus == "failed" ? .orange : .secondary)
                ViewThatFits(in: .horizontal) {
                    HStack {
                        Button(
                            waypointString(enabled ? "catalog.source_disable" : "catalog.source_enable"),
                            systemImage: enabled ? "pause.circle" : "checkmark.circle"
                        ) {
                            onSetEnabled(!enabled)
                        }
                        .help(waypointString(enabled ? "catalog.source_disable_help" : "catalog.source_enable_help"))
                        .disabled(isWorking)
                        Button(waypointString("catalog.source_refresh"), systemImage: "arrow.clockwise", action: onRefresh)
                            .disabled(isWorking)
                        if origin == "user-added" {
                            Button(waypointString("catalog.source_remove"), systemImage: "trash", role: .destructive, action: onRemove)
                                .help(waypointString("catalog.source_remove_help"))
                                .disabled(isWorking)
                        }
                        Spacer(minLength: 0)
                    }
                    VStack(alignment: .leading) {
                        Button(
                            waypointString(enabled ? "catalog.source_disable" : "catalog.source_enable"),
                            systemImage: enabled ? "pause.circle" : "checkmark.circle"
                        ) {
                            onSetEnabled(!enabled)
                        }
                        .help(waypointString(enabled ? "catalog.source_disable_help" : "catalog.source_enable_help"))
                        .disabled(isWorking)
                        Button(waypointString("catalog.source_refresh"), systemImage: "arrow.clockwise", action: onRefresh)
                            .disabled(isWorking)
                        if origin == "user-added" {
                            Button(waypointString("catalog.source_remove"), systemImage: "trash", role: .destructive, action: onRemove)
                                .help(waypointString("catalog.source_remove_help"))
                                .disabled(isWorking)
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .contain)
    }

    private var stateLabel: some View {
        Label(
            waypointString(enabled ? "catalog.source_enabled" : "catalog.source_disabled"),
            systemImage: enabled ? "checkmark.circle" : "pause.circle"
        )
        .foregroundStyle(enabled ? Color.primary : Color.secondary)
    }
}

private func catalogRefreshSessionStatus(_ status: String) -> String {
    switch status {
    case "running": waypointString("catalog.refresh_session_running")
    case "succeeded": waypointString("catalog.refresh_session_succeeded")
    case "failed": waypointString("catalog.refresh_session_failed")
    default: waypointString("catalog.refresh_session_not_checked")
    }
}

private struct CatalogSearchPanel: View {
    @Binding var query: String
    @Binding var sourceFilterID: String
    @Binding var installedFilter: CatalogProfileFilter
    let catalogs: [CatalogFilterOption]
    let results: [CatalogSearchHit]
    let hasSearched: Bool
    let searchHasError: Bool
    let isLoading: Bool
    let isMutationRunning: Bool
    let isTruncated: Bool
    let onSearch: () -> Void
    let onSelectPackage: (CatalogSearchHit) -> Void

    var body: some View {
        GroupBox(waypointString("catalog.search_heading")) {
            VStack(alignment: .leading, spacing: 14) {
                Text(waypointString("catalog.search_description"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                TextField(waypointString("catalog.search_placeholder"), text: $query)
                    .disabled(isLoading)
                    .accessibilityLabel(waypointString("catalog.search_placeholder"))
                ViewThatFits(in: .horizontal) {
                    searchFilters
                    VStack(alignment: .leading, spacing: 10) {
                        sourcePicker
                        installedPicker
                    }
                }
                HStack {
                    Button(waypointString("catalog.search"), systemImage: "magnifyingglass", action: onSearch)
                        .buttonStyle(.glassProminent)
                        .disabled(isLoading || isMutationRunning)
                    if isLoading {
                        ProgressView(waypointString("catalog.searching"))
                    }
                    Spacer(minLength: 0)
                }
                if isTruncated {
                    Label(waypointString("catalog.search_more_results"), systemImage: "info.circle")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if hasSearched && !searchHasError && !isLoading && results.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("catalog.search_empty"), systemImage: "magnifyingglass")
                    } description: {
                        Text(waypointString("catalog.search_empty_description"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        ForEach(results) { hit in
                            CatalogPackageResultCard(
                                name: hit.package.name,
                                author: hit.package.author,
                                description: hit.package.description,
                                catalogName: hit.catalogName,
                                origin: hit.origin,
                                freshness: hit.freshness
                            ) {
                                onSelectPackage(hit)
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var searchFilters: some View {
        HStack(alignment: .center, spacing: 10) {
            sourcePicker
            installedPicker
        }
    }

    private var sourcePicker: some View {
        Picker(waypointString("catalog.source_filter"), selection: $sourceFilterID) {
            Text(waypointString("catalog.all_sources")).tag("")
            ForEach(catalogs) { catalog in
                Text(catalog.name).tag(catalog.id)
            }
        }
        .disabled(isLoading || isMutationRunning)
        .accessibilityLabel(waypointString("catalog.source_filter"))
    }

    private var installedPicker: some View {
        Picker(waypointString("catalog.installed_filter"), selection: $installedFilter) {
            Text(waypointString("catalog.filter_all")).tag(CatalogProfileFilter.all)
            Text(waypointString("catalog.filter_installed")).tag(CatalogProfileFilter.activeProfile)
            Text(waypointString("catalog.filter_available")).tag(CatalogProfileFilter.notInActiveProfile)
        }
        .disabled(isLoading || isMutationRunning)
        .accessibilityLabel(waypointString("catalog.installed_filter"))
    }
}

private struct CatalogPackageResultCard: View {
    let name: String
    let author: String
    let description: String
    let catalogName: String
    let origin: String
    let freshness: String
    let onSelect: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 6) {
                Text(name).font(.headline)
                Text(waypointString("catalog.package_by_author", author))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Text(description)
                    .foregroundStyle(.secondary)
                    .lineLimit(3)
                    .multilineTextAlignment(.leading)
                HStack {
                    Text(waypointString("catalog.package_source", catalogName))
                    Text(catalogOriginLabel(origin))
                    Text(catalogFreshnessLabel(freshness))
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                Button(waypointString("catalog.package_details"), systemImage: "chevron.right", action: onSelect)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct AddCatalogSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var catalogID = ""
    @State private var catalogName = ""
    @State private var indexURL = ""
    @State private var validationError: String?
    @State private var showingConfirmation = false
    let isWorking: Bool
    let onAdd: (String, String, String) -> Void

    private var canReview: Bool {
        !catalogID.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !catalogName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && isHTTPSIndexURL
    }

    private var isHTTPSIndexURL: Bool {
        guard let components = URLComponents(string: indexURL.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            return false
        }
        return components.scheme?.lowercased() == "https" && components.host != nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("catalog.add_title")).font(.title2.weight(.semibold))
            Text(waypointString("catalog.add_description"))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Form {
                TextField(waypointString("catalog.source_id"), text: $catalogID)
                    .accessibilityLabel(waypointString("catalog.source_id"))
                TextField(waypointString("catalog.source_name"), text: $catalogName)
                    .accessibilityLabel(waypointString("catalog.source_name"))
                TextField(waypointString("catalog.index_url"), text: $indexURL)
                    .accessibilityLabel(waypointString("catalog.index_url"))
            }
            if let validationError {
                Label(validationError, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button(waypointString("action.cancel")) { dismiss() }
                Spacer()
                Button(waypointString("catalog.review_add"), systemImage: "plus") {
                    guard canReview else {
                        validationError = waypointString("catalog.add_source_invalid")
                        return
                    }
                    validationError = nil
                    showingConfirmation = true
                }
                .buttonStyle(.glassProminent)
                .disabled(isWorking)
            }
        }
        .padding(22)
        .frame(minWidth: 460, minHeight: 360)
        .confirmationDialog(
            waypointString("catalog.add_confirmation_title", catalogName.trimmingCharacters(in: .whitespacesAndNewlines)),
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("catalog.confirm_add")) {
                onAdd(
                    catalogID.trimmingCharacters(in: .whitespacesAndNewlines),
                    catalogName.trimmingCharacters(in: .whitespacesAndNewlines),
                    indexURL.trimmingCharacters(in: .whitespacesAndNewlines)
                )
                dismiss()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("catalog.add_confirmation_message"))
        }
    }
}

private struct CatalogPackageDetailSheet: View {
    @Bindable var model: ShellModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(waypointString("catalog.package_details")).font(.title2.weight(.semibold))
                Spacer()
                Button(waypointString("catalog.close_details"), systemImage: "xmark") {
                    model.selectedCatalogPackage = nil
                }
                .labelStyle(.iconOnly)
                .help(waypointString("catalog.close_details"))
            }
            if model.catalogPackageIsLoading {
                ProgressView(waypointString("catalog.package_loading"))
            }
            if let error = model.catalogPackageErrorMessage {
                Label(
                    waypointString("catalog.error_with_message", waypointString("catalog.package_detail_failed"), error),
                    systemImage: "exclamationmark.triangle"
                )
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let detail = model.selectedCatalogPackage {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        CatalogPackageOverview(
                            packageName: detail.package.name,
                            author: detail.package.author,
                            description: detail.package.description,
                            readmeURL: detail.package.readmeURL,
                            catalogName: detail.catalogName,
                            origin: detail.origin,
                            freshness: detail.freshness,
                            sourceURL: model.catalogs.first(where: { $0.id == detail.catalogID })?.indexURL
                        )
                        if model.catalogPackageDetailsLoaded {
                            CatalogReleaseList(model: model, detail: detail)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 2)
                }
                VStack(alignment: .leading, spacing: 8) {
                    if let review = model.catalogPackageInstallReview {
                        CatalogPackageInstallReviewPanel(
                            review: review,
                            isWorking: model.catalogPackageDownloadIsRunning,
                            onConfirm: { model.confirmCatalogPackageInstallReview(id: review.id) },
                            onCancel: { model.cancelCatalogPackageInstallReview(id: review.id) }
                        )
                    }
                    if model.catalogPackageDownloadIsRunning {
                        ProgressView(model.catalogPackageDownloadStatusMessage)
                    } else if !model.catalogPackageDownloadStatusMessage.isEmpty {
                        Label(model.catalogPackageDownloadStatusMessage, systemImage: "checkmark.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let error = model.catalogPackageDownloadErrorMessage {
                        Label(
                            waypointString("catalog.error_with_message", waypointString("catalog.download_failed"), error),
                            systemImage: "exclamationmark.triangle"
                        )
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    if model.activeProfile == nil {
                        Label(waypointString("catalog.download_profile_required"), systemImage: "person.crop.circle.badge.exclamationmark")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    } else if model.profileModsIsLoading || model.profileModsRevision != model.activeProfile?.revision {
                        Label(waypointString("catalog.download_profile_loading"), systemImage: "arrow.triangle.2.circlepath")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Label(waypointString("catalog.storage_only_notice"), systemImage: "externaldrive")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .padding(20)
    }
}

private struct CatalogPackageOverview: View {
    let packageName: String
    let author: String
    let description: String
    let readmeURL: String?
    let catalogName: String
    let origin: String
    let freshness: String
    let sourceURL: String?

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 8) {
                Text(packageName).font(.title3.weight(.semibold))
                Text(waypointString("catalog.package_by_author", author))
                    .foregroundStyle(.secondary)
                Text(description)
                    .fixedSize(horizontal: false, vertical: true)
                Text(waypointString("catalog.package_source", catalogName))
                    .font(.callout)
                LabeledContent(
                    waypointString("catalog.source_provenance"),
                    value: catalogOriginLabel(origin)
                )
                if let sourceURL {
                    LabeledContent(waypointString("catalog.source_index_url")) {
                        Text(verbatim: sourceURL)
                            .textSelection(.enabled)
                            .multilineTextAlignment(.trailing)
                    }
                }
                Label(catalogFreshnessLabel(freshness), systemImage: "clock")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                if let readmeURL {
                    LabeledContent(waypointString("catalog.readme")) {
                        Text(verbatim: readmeURL)
                            .textSelection(.enabled)
                            .multilineTextAlignment(.trailing)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct CatalogReleaseList: View {
    @Bindable var model: ShellModel
    let detail: CatalogPackageDetail

    var body: some View {
        GroupBox(waypointString("catalog.package_releases")) {
            if detail.package.releases.isEmpty {
                Text(waypointString("catalog.package_no_releases"))
                    .foregroundStyle(.secondary)
            } else {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(detail.package.releases) { release in
                        CatalogReleaseCard(
                            release: release,
                            canDownload: model.canDownloadCatalogRelease(release),
                            isDownloading: model.catalogPackageDownloadIsRunning
                        ) {
                            model.previewCatalogPackageInstall(detail, release: release)
                        }
                    }
                }
            }
        }
    }
}

private struct CatalogReleaseCard: View {
    let release: CatalogRelease
    let canDownload: Bool
    let isDownloading: Bool
    let onDownload: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("catalog.release_version", release.version))
                    .font(.headline)
                CatalogReleaseSection(
                    title: waypointString("catalog.release_notes"),
                    emptyMessage: waypointString("catalog.no_release_notes"),
                    values: release.releaseNotes.isEmpty ? [] : [release.releaseNotes]
                )
                if let preview = release.resolutionPreview {
                    CatalogReleaseSection(
                        title: waypointString("catalog.resolution_preview"),
                        emptyMessage: waypointString("catalog.resolution_unavailable"),
                        values: resolutionPreviewLines(preview)
                    )
                }
                CatalogReleaseSection(
                    title: waypointString("catalog.dependencies"),
                    emptyMessage: waypointString("catalog.no_dependencies"),
                    values: release.dependencies.map {
                        waypointString("catalog.dependency_detail", $0.packageID, $0.versionRequirement)
                    }
                )
                CatalogReleaseSection(
                    title: waypointString("catalog.conflicts"),
                    emptyMessage: waypointString("catalog.no_conflicts"),
                    values: release.conflicts
                )
                CatalogReleaseSection(
                    title: waypointString("catalog.targets"),
                    emptyMessage: waypointString("catalog.no_targets"),
                    values: release.targets.map {
                        waypointString(
                            "catalog.target_detail",
                            $0.gameID,
                            $0.gameBuilds.formatted(),
                            $0.runtimes.formatted(),
                            $0.operatingSystem,
                            $0.architecture
                        )
                    }
                )
                CatalogReleaseSection(
                    title: waypointString("catalog.artifacts"),
                    emptyMessage: waypointString("catalog.no_artifacts"),
                    values: release.artifacts.flatMap { artifact in
                        [
                            waypointString(
                                "catalog.artifact_detail",
                                artifact.filename,
                                String(artifact.sizeBytes),
                                artifact.operatingSystem,
                                artifact.architecture
                            ),
                            waypointString("catalog.artifact_integrity", artifact.sha256),
                            artifact.downloadURL,
                        ]
                    }
                )
                if release.resolutionPreview?.status == "ready" {
                    if release.hasArtifactForCurrentMacBuild {
                        Button(
                            waypointString("catalog.review_install_plan"),
                            systemImage: "arrow.down.circle"
                        ) {
                            onDownload()
                        }
                        .buttonStyle(.glassProminent)
                        .disabled(!canDownload || isDownloading)
                        .help(waypointString("catalog.review_install_plan_help"))
                    } else {
                        Label(waypointString("catalog.download_artifact_unavailable"), systemImage: "xmark.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct CatalogPackageInstallReviewPanel: View {
    let review: CatalogPackageInstallReview
    let isWorking: Bool
    let onConfirm: () -> Void
    let onCancel: () -> Void

    var body: some View {
        GroupBox(waypointString("catalog.install_plan_title")) {
            VStack(alignment: .leading, spacing: 10) {
                Text(waypointString(
                    "catalog.install_plan_summary",
                    review.packageName,
                    review.version,
                    review.profileName,
                    review.revision.formatted()
                ))
                    .fixedSize(horizontal: false, vertical: true)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(review.packages) { package in
                            VStack(alignment: .leading, spacing: 3) {
                                Text("\(package.packageID) · \(package.version) · \(catalogInstallActionLabel(package.action))")
                                    .font(.callout.weight(.medium))
                                if let previousVersion = package.previousVersion {
                                    Text(waypointString("catalog.install_plan_previous_version", previousVersion))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Text(waypointString(
                                    "catalog.install_plan_enabled",
                                    waypointString(package.enabled ? "catalog.install_plan_enabled_yes" : "catalog.install_plan_enabled_no")
                                ))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                if !package.dependencies.isEmpty {
                                    Text(waypointString("catalog.install_plan_dependencies", package.dependencies.joined(separator: ", ")))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Text(waypointString("catalog.install_plan_artifact", package.artifact.filename, String(package.artifact.sizeBytes), package.artifact.sha256))
                                    .font(.caption.monospaced())
                                    .textSelection(.enabled)
                                    .foregroundStyle(.secondary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 4)
                            if package.id != review.packages.last?.id {
                                Divider()
                            }
                        }
                    }
                }
                .frame(maxHeight: 280)
                LabeledContent(waypointString("catalog.install_plan_fingerprint")) {
                    Text(review.planSHA256)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .multilineTextAlignment(.trailing)
                }
                HStack {
                    Button(waypointString("action.cancel"), role: .cancel, action: onCancel)
                    Spacer()
                    Button(waypointString("catalog.download_confirm"), systemImage: "arrow.down.circle", action: onConfirm)
                        .buttonStyle(.glassProminent)
                        .disabled(isWorking)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private func catalogInstallActionLabel(_ action: ProfileModUpdatePlanAction) -> String {
    switch action {
    case .add: waypointString("catalog.install_plan_action_add")
    case .update: waypointString("catalog.install_plan_action_update")
    case .keep: waypointString("catalog.install_plan_action_keep")
    }
}

private func resolutionPreviewLines(_ preview: CatalogResolutionPreview) -> [String] {
    let status: String
    switch preview.status {
    case "ready": status = waypointString("catalog.resolution_ready")
    case "blocked": status = waypointString("catalog.resolution_blocked")
    default: status = waypointString("catalog.resolution_not_evaluated")
    }
    var lines = [status]
    if !preview.packages.isEmpty {
        lines.append(preview.packages.joined(separator: " · "))
    }
    if let error = resolutionPreviewErrorLine(preview) {
        lines.append(error)
    }
    lines.append(waypointString("catalog.resolution_scope_notice"))
    return lines
}

private func resolutionPreviewErrorLine(_ preview: CatalogResolutionPreview) -> String? {
    switch preview.errorCode {
    case "catalog-invalid":
        return waypointString("catalog.resolution_error_catalog_invalid")
    case "catalog-unavailable":
        return waypointString("catalog.resolution_error_catalog_unavailable")
    case "package-not-found", "version-not-found":
        return waypointString("catalog.resolution_error_package_unavailable")
    case "dependency-missing":
        return waypointString("catalog.resolution_error_dependency_missing", preview.packageID ?? "")
    case "dependency-version-unavailable":
        return waypointString("catalog.resolution_error_dependency_version", preview.packageID ?? "")
    case "dependency-source-ambiguous":
        return waypointString("catalog.resolution_error_ambiguous_source", preview.packageID ?? "")
    case "package-conflict":
        return waypointString(
            "catalog.resolution_error_conflict",
            preview.packageID ?? "",
            preview.conflictingPackageID ?? ""
        )
    case "dependency-cycle":
        return waypointString("catalog.resolution_error_cycle", preview.packageID ?? "")
    case "search-limit":
        return waypointString("catalog.resolution_error_search_limit")
    case "preview-limit":
        return waypointString("catalog.resolution_error_preview_limit")
    default:
        return nil
    }
}

private struct CatalogReleaseSection: View {
    let title: String
    let emptyMessage: String
    let values: [String]

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.subheadline.weight(.semibold))
            if values.isEmpty {
                Text(emptyMessage).foregroundStyle(.secondary)
            } else {
                ForEach(Array(values.enumerated()), id: \.offset) { entry in
                    Text(entry.element)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }
}

private func catalogFreshnessLabel(_ freshness: String) -> String {
    switch freshness {
    case "fresh": waypointString("catalog.freshness_fresh")
    case "stale": waypointString("catalog.freshness_stale")
    case "clock-skew": waypointString("catalog.freshness_clock_skew")
    case "missing": waypointString("catalog.freshness_missing")
    default: waypointString("catalog.freshness_unknown")
    }
}

private func catalogOriginLabel(_ origin: String) -> String {
    switch origin {
    case "included": waypointString("catalog.source_origin_included")
    case "user-added": waypointString("catalog.source_origin_user_added")
    default: waypointString("catalog.source_origin_unknown")
    }
}

private func catalogCacheCountLabel(_ count: Int?) -> String {
    guard let count else { return waypointString("catalog.cache_missing") }
    return waypointString("catalog.cache_count", String(count))
}

private struct LocalPackageImportPanel: View {
    @Bindable var model: ShellModel
    let onImport: () -> Void

    var body: some View {
        GroupBox(waypointString("mods.local_package_heading")) {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("mods.local_package_description"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Button(waypointString("mods.local_package_import"), systemImage: "archivebox", action: onImport)
                    .buttonStyle(.glassProminent)
                    .disabled(model.profileUpdatePreviewIsRunning
                        || model.profileUpdateIsRunning
                        || model.localPackageReviewIsRunning
                        || model.localPackageImportIsRunning)
                    .disabled(
                        model.activeProfile == nil
                            || model.localPackageReviewIsRunning
                            || model.localPackageImportIsRunning
                    )
                    .help(model.activeProfile == nil
                        ? waypointString("mods.local_package_profile_required")
                        : waypointString("mods.local_package_description"))
                if model.localPackageReviewIsRunning || model.localPackageImportIsRunning {
                    ProgressView(model.localPackageStatusMessage)
                        .accessibilityLabel(model.localPackageStatusMessage)
                } else if !model.localPackageStatusMessage.isEmpty {
                    Label(model.localPackageStatusMessage, systemImage: "info.circle")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let error = model.localPackageErrorMessage {
                    Label(
                        waypointString("catalog.error_with_message", waypointString("catalog.error_status"), error),
                        systemImage: "exclamationmark.triangle"
                    )
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct LocalPackageReviewSheet: View {
    @Bindable var model: ShellModel
    let reviewID: String
    @State private var packageID = ""
    @State private var version = ""
    @State private var showingConfirmation = false

    private var canImport: Bool {
        !packageID.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !version.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let review = model.localPackageReview {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(waypointString("mods.local_package_review_title"))
                            .font(.title2.weight(.semibold))
                        Text(waypointString("mods.local_package_review_description"))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 8)
                    Button(waypointString("action.cancel"), systemImage: "xmark") {
                        model.cancelLocalPackageReview(reviewID: reviewID)
                    }
                    .labelStyle(.iconOnly)
                    .help(waypointString("action.cancel"))
                    .disabled(model.localPackageImportIsRunning)
                }

                GroupBox(waypointString("mods.local_package_archive")) {
                    VStack(alignment: .leading, spacing: 8) {
                        LabeledContent(waypointString("common.name"), value: review.review.fileName)
                        Text(waypointString("profile.active_named", review.profileName))
                        Text(waypointString("profile.revision", String(review.expectedRevision)))
                        LabeledContent(
                            waypointString("mods.local_package_archive_size"),
                            value: formattedByteCount(review.review.archiveBytes)
                        )
                        LabeledContent(
                            waypointString("mods.local_package_uncompressed_size"),
                            value: formattedByteCount(review.review.uncompressedBytes)
                        )
                        Text(waypointString("mods.local_package_entry_count", review.review.entries.count.formatted()))
                        if review.review.entries.count > 200 {
                            Text(waypointString("mods.local_package_preview_truncated"))
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        LabeledContent(waypointString("mods.local_package_sha256")) {
                            Text(review.review.archiveSHA256)
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                GroupBox(waypointString("mods.local_package_entries")) {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 6) {
                            ForEach(review.review.entries.prefix(200)) { entry in
                                HStack(alignment: .firstTextBaseline, spacing: 8) {
                                    Image(systemName: entry.isDirectory ? "folder" : "doc")
                                        .foregroundStyle(.secondary)
                                        .accessibilityHidden(true)
                                    Text(entry.relativePath)
                                        .textSelection(.enabled)
                                        .fixedSize(horizontal: false, vertical: true)
                                    Spacer(minLength: 8)
                                    Text(formattedByteCount(entry.uncompressedBytes))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .accessibilityElement(children: .combine)
                                .accessibilityLabel(waypointString(
                                    entry.isDirectory ? "mods.local_package_entry_directory" : "mods.local_package_entry_file",
                                    entry.relativePath
                                ))
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .frame(maxHeight: 190)
                }

                Form {
                    TextField(waypointString("mods.local_package_id"), text: $packageID)
                        .accessibilityLabel(waypointString("mods.local_package_id"))
                    TextField(waypointString("mods.local_package_version"), text: $version)
                        .accessibilityLabel(waypointString("mods.local_package_version"))
                }

                Label(
                    waypointString("mods.local_package_import_to_profile", review.profileName),
                    systemImage: "externaldrive"
                )
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

                HStack {
                    Spacer()
                    Button(waypointString("mods.confirm_import"), systemImage: "square.and.arrow.down") {
                        showingConfirmation = true
                    }
                    .buttonStyle(.glassProminent)
                    .disabled(!canImport || model.localPackageImportIsRunning)
                }
            }
        }
        .padding(22)
        .onDisappear {
            model.cancelLocalPackageReview(reviewID: reviewID)
        }
        .confirmationDialog(
            waypointString(
                "mods.local_package_confirm_title",
                packageID.trimmingCharacters(in: .whitespacesAndNewlines),
                version.trimmingCharacters(in: .whitespacesAndNewlines)
            ),
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("mods.confirm_import")) {
                model.importLocalPackage(packageID: packageID, version: version)
            }
            .disabled(model.localPackageImportIsRunning)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString(
                "mods.local_package_confirm_message",
                model.localPackageReview?.profileName ?? ""
            ))
        }
        .interactiveDismissDisabled(model.localPackageImportIsRunning)
    }
}

private struct ProfileModsPanel: View {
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
                Text(waypointString("mods.profile_mods_description"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Text(waypointString("mods.update_private_store_notice"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if let profile = activeProfile {
                    ViewThatFits(in: .horizontal) {
                        HStack {
                            Label(profile.name, systemImage: "person.crop.square")
                                .font(.headline)
                            Spacer(minLength: 10)
                            profileActions
                        }
                        VStack(alignment: .leading, spacing: 8) {
                            Label(profile.name, systemImage: "person.crop.square")
                                .font(.headline)
                            profileActions
                        }
                    }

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
                Label(
                    waypointString(mod.enabled ? "mods.package_enabled" : "mods.package_disabled"),
                    systemImage: mod.enabled ? "checkmark.circle" : "circle"
                )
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
            Button(
                waypointString(mod.enabled ? "mods.disable_package" : "mods.enable_package"),
                systemImage: mod.enabled ? "pause.circle" : "checkmark.circle"
            ) {
                onSetEnabled(!mod.enabled)
            }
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

private struct ProfileModUpdateControl: View {
    let candidate: ProfileModUpdateCandidate
    let profileID: String
    let profileRevision: UInt64
    let isWorking: Bool
    let isUpdating: Bool
    let onUpdate: (ProfileModUpdateCandidate, String, UInt64) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ViewThatFits(in: .horizontal) {
                HStack {
                    statusLabel
                    Spacer(minLength: 8)
                    updateAction
                }
                VStack(alignment: .leading, spacing: 6) {
                    statusLabel
                    updateAction
                }
            }
            if let reasonCode = candidate.reasonCode {
                Text(reasonCode.localizedDescription)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if candidate.status == .available {
                Text(waypointString(
                    "mods.update_candidate_details",
                    (candidate.dependencyCount ?? 0).formatted(),
                    catalogFreshnessLabel(candidate.cacheFreshness)
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
            } else {
                Text(waypointString(
                    "mods.update_candidate_freshness",
                    catalogFreshnessLabel(candidate.cacheFreshness)
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            if let artifact = candidate.artifact {
                Text(waypointString(
                    "mods.update_artifact_summary",
                    artifact.filename,
                    formattedByteCount(artifact.sizeBytes),
                    artifact.sha256
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    @ViewBuilder
    private var statusLabel: some View {
        if isUpdating {
            Label(
                waypointString("mods.update_progress_row", candidate.candidateVersion ?? ""),
                systemImage: "arrow.down.circle"
            )
            .foregroundStyle(.secondary)
        } else {
            Label(updateStatusTitle, systemImage: updateStatusSymbol)
                .foregroundStyle(candidate.status == .available ? Color.accentColor : Color.secondary)
        }
    }

    @ViewBuilder
    private var updateAction: some View {
        if candidate.status == .available, let version = candidate.candidateVersion {
            Button(waypointString("mods.update_to_version", version), systemImage: "arrow.down.circle") {
                onUpdate(candidate, profileID, profileRevision)
            }
            .buttonStyle(.glass)
            .disabled(isWorking)
            .help(waypointString("mods.update_exact_version_help", version))
            .accessibilityHint(waypointString("mods.update_exact_version_help", version))
        }
    }

    private var updateStatusTitle: String {
        switch candidate.status {
        case .available:
            waypointString("mods.update_candidate_available", candidate.candidateVersion ?? "")
        case .upToDate:
            waypointString("mods.update_candidate_up_to_date")
        case .ignored:
            waypointString("mods.update_candidate_ignored")
        case .pinned:
            waypointString("mods.update_candidate_pinned")
        case .blocked:
            waypointString("mods.update_candidate_blocked")
        case .metadataUnavailable:
            waypointString("mods.update_candidate_metadata_unavailable")
        }
    }

    private var updateStatusSymbol: String {
        switch candidate.status {
        case .available: "arrow.down.circle"
        case .upToDate: "checkmark.circle"
        case .ignored: "eye.slash"
        case .pinned: "pin"
        case .blocked: "hand.raised"
        case .metadataUnavailable: "questionmark.circle"
        }
    }

}

private struct ProfileModUpdateReviewSheet: View {
    let review: ProfileModUpdateReview
    let onConfirm: () -> Void
    let onCancel: () -> Void

    private var title: String {
        if review.isBatch {
            waypointString("mods.update_all_confirmation_title", review.updates.count.formatted())
        } else if let update = review.updates.first {
            waypointString(
                "mods.update_confirmation_title",
                update.packageID,
                update.candidateVersion
            )
        } else {
            waypointString("mods.update_review_title")
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text(title)
                    .font(.title2.weight(.semibold))
                Text(waypointString(
                    "mods.update_review_profile_revision",
                    review.profileName,
                    review.revision.formatted()
                ))
                .foregroundStyle(.secondary)
                Text(waypointString("mods.update_private_store_notice"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(review.updates) { update in
                        ProfileModUpdatePlanSection(update: update)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityLabel(waypointString("mods.update_review_plan_list"))

            HStack {
                Spacer()
                Button(waypointString("action.cancel"), role: .cancel, action: onCancel)
                    .keyboardShortcut(.cancelAction)
                Button(waypointString("mods.update_review_confirm"), systemImage: "arrow.down.circle", action: onConfirm)
                    .buttonStyle(.glassProminent)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(minWidth: 680, minHeight: 560)
    }
}

private struct ProfileModUpdatePlanSection: View {
    let update: ProfileModUpdatePreview

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                if update.status == .includedInUpdatePlan {
                    Label(
                        waypointString("mods.update_review_included"),
                        systemImage: "arrow.triangle.branch"
                    )
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text(waypointString(
                        "mods.update_review_entry",
                        update.packageID,
                        update.previousVersion ?? update.currentVersion,
                        update.candidateVersion,
                        max(0, update.planPackages.count - 1).formatted(),
                        catalogFreshnessLabel(update.cacheFreshness)
                    ))
                    .font(.headline)
                    .fixedSize(horizontal: false, vertical: true)
                    if let planSHA256 = update.planSHA256 {
                        LabeledContent(waypointString("mods.update_plan_sha256")) {
                            Text(planSHA256)
                                .font(.caption.monospaced())
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    ForEach(update.planPackages) { package in
                        ProfileModUpdatePlanPackageRow(package: package)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } label: {
            Text(update.packageID)
                .font(.headline)
                .textSelection(.enabled)
        }
    }
}

private struct ProfileModUpdatePlanPackageRow: View {
    let package: ProfileModUpdatePlanPackage

    var body: some View {
        GroupBox(waypointString("mods.update_plan_package_heading", package.packageID, package.version)) {
            VStack(alignment: .leading, spacing: 7) {
                LabeledContent(
                    waypointString("mods.update_plan_catalog"),
                    value: package.catalogID
                )
                LabeledContent(
                    waypointString("mods.update_plan_action"),
                    value: actionLabel
                )
                LabeledContent(
                    waypointString("mods.update_plan_previous_version"),
                    value: package.previousVersion ?? waypointString("mods.update_plan_new_package")
                )
                LabeledContent(
                    waypointString("mods.update_plan_enabled"),
                    value: waypointString(package.enabled
                        ? "mods.update_plan_enabled_yes"
                        : "mods.update_plan_enabled_no")
                )
                if !package.dependencies.isEmpty {
                    Text(waypointString("mods.dependencies", package.dependencies.formatted()))
                        .fixedSize(horizontal: false, vertical: true)
                }
                Text(waypointString(
                    "mods.update_artifact_summary",
                    package.artifact.filename,
                    formattedByteCount(package.artifact.sizeBytes),
                    package.artifact.sha256
                ))
                .font(.caption)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var actionLabel: String {
        switch package.action {
        case .add: waypointString("mods.update_plan_action_add")
        case .update: waypointString("mods.update_plan_action_update")
        case .keep: waypointString("mods.update_plan_action_keep")
        }
    }
}

private enum ModVersionEditKind {
    case pin
    case ignore
}

private func profileModSourceLabel(_ source: ProfileModSource) -> String {
    switch source.kind {
    case "local":
        waypointString("mods.source_local", source.originalFilename ?? "")
    case "catalog":
        waypointString("mods.source_catalog", source.catalogID ?? "")
    default:
        waypointString("mods.source_unknown")
    }
}

private func formattedByteCount(_ value: UInt64) -> String {
    waypointString("mods.byte_count", value.formatted())
}

private struct ConfigurationSelection: Identifiable {
    let profileID: String
    let profileName: String
    let revision: UInt64
    let mod: ProfileModSummary

    var id: String { "\(profileID):\(mod.packageID)" }
}

private struct ConfigurationScreen: View {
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
                                        mod: mod,
                                        isWorking: model.profileModMutationIsRunning
                                            || model.profileUpdatePreviewIsRunning
                                            || model.profileUpdateIsRunning,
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
    let mod: ProfileModSummary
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
            Text(mod.packageID).font(.headline)
            Text(waypointString("mods.package_version", mod.version))
                .font(.callout)
                .foregroundStyle(.secondary)
            Label(
                waypointString(mod.hasConfigurationOverride
                    ? "configuration.override_saved"
                    : "configuration.using_mod_defaults"),
                systemImage: mod.hasConfigurationOverride ? "doc.badge.gearshape" : "doc.text"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }
}

private struct PersistedConfigurationDraftMetadata: Codable {
    let schemaVersion: Int
    let profileID: String
    let packageID: String
    let baselineRevision: UInt64
    let baselineJSON: String
    let hasOverride: Bool
}

private enum ConfigurationDraftRecovery {
    private static let defaults = UserDefaults.standard
    private static let keyPrefix = "com.waypoint.manager.configuration-draft.v1"
    private static let maximumDraftBytes = 1_048_576
    private static let maximumMetadataBytes = maximumDraftBytes * 6 + 4_096

    static func load(profileID: String, packageID: String) -> (PersistedConfigurationDraftMetadata, String)? {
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

    static func updateDraft(_ draft: String, metadata: PersistedConfigurationDraftMetadata) {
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

    static func clear(profileID: String, packageID: String) {
        let keys = keys(profileID: profileID, packageID: packageID)
        defaults.removeObject(forKey: keys.metadata)
        defaults.removeObject(forKey: keys.draft)
        defaults.removeObject(forKey: keys.prepared)
    }

    private static func keys(profileID: String, packageID: String) -> (metadata: String, draft: String, prepared: String) {
        let profileToken = Data(profileID.utf8).base64EncodedString()
        let packageToken = Data(packageID.utf8).base64EncodedString()
        let identity = "\(keyPrefix).\(profileToken).\(packageToken)"
        return ("\(identity).metadata", "\(identity).text", "\(identity).prepared")
    }
}

private struct ProfileConfigurationEditor: View {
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

private struct CapabilityEmptyState: View {
    let title: String
    let description: String
    let symbol: String

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
        } description: {
            Text(description)
        }
        .frame(maxWidth: 720, alignment: .leading)
    }
}

private struct ActivityScreen: View {
    @Bindable var model: ShellModel
    let onPreview: () -> Void
    let onSave: () -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.activity"), subtitle: waypointString("activity.subtitle")) {
            ForEach(model.downloads) { download in
                HStack {
                    ProgressView(value: Double(download.completed), total: Double(max(1, download.total))) {
                        Text(download.manager ? "Waypoint" : waypointString("navigation.mods"))
                    } currentValueLabel: {
                        Text(verbatim: download.completed.formatted(.byteCount(style: .file)) + " / " +
                             download.total.formatted(.byteCount(style: .file)))
                    }
                    Button(waypointString("download.cancel")) { model.refreshDownloads(cancel: download.id) }
                        .disabled(download.cancelling)
                }
            }
            PackageRecoverySection(model: model)
                .task {
                    while !Task.isCancelled {
                        model.refreshDownloads()
                        try? await Task.sleep(for: .milliseconds(750))
                    }
                }

            GroupBox {
                VStack(alignment: .leading, spacing: 14) {
                    HStack {
                        Text(waypointString("activity.recent_heading"))
                            .font(.headline)
                        Spacer()
                        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise", action: model.refreshActivity)
                    }

                    if model.recentActivity.isEmpty {
                        ContentUnavailableView {
                            Label(waypointString("activity.no_recent_operations"), systemImage: "clock")
                        } description: {
                            Text(waypointString("activity.no_activity_description"))
                        }
                        .frame(maxWidth: .infinity, minHeight: 100)
                    } else {
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: 0) {
                                ForEach(model.recentActivity) { entry in
                                    RecentActivityRow(entry: entry)
                                    if entry.id != model.recentActivity.last?.id {
                                        Divider()
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .frame(maxHeight: 360)
                    }
                }
            }

            GroupBox(waypointString("activity.diagnostics")) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(waypointString("activity.diagnostics_description"))
                        .foregroundStyle(.secondary)
                    HStack {
                        Button(waypointString("activity.preview_support_bundle"), systemImage: "doc.text.magnifyingglass", action: onPreview)
                            .buttonStyle(.glassProminent)
                        Button(waypointString("activity.save_preview"), systemImage: "square.and.arrow.down", action: onSave)
                            .disabled(model.diagnosticPreview == nil)
                            .help(model.diagnosticPreview == nil
                                ? waypointString("activity.save_preview_unavailable")
                                : waypointString("activity.save_preview_help"))
                    }

                    if let preview = model.diagnosticPreview {
                        ScrollView {
                            Text(preview)
                                .font(.system(.body, design: .monospaced))
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(12)
                        }
                        .frame(minHeight: 180, maxHeight: 320)
                        .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
                        .accessibilityLabel(waypointString("activity.redacted_preview_accessibility"))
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
        .task {
            model.refreshActivity()
            model.refreshPackageRecovery()
        }
    }
}

private struct PackageRecoverySection: View {
    @Bindable var model: ShellModel
    @State private var selectedOperation: PackageRecoveryOperation?

    private var showingConfirmation: Binding<Bool> {
        Binding(
            get: { selectedOperation != nil },
            set: { if !$0 { selectedOperation = nil } }
        )
    }

    var body: some View {
        GroupBox(waypointString("recovery.heading")) {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("recovery.description"))
                    .foregroundStyle(.secondary)

                HStack {
                    if model.packageRecoveryIsLoading {
                        ProgressView()
                            .controlSize(.small)
                            .accessibilityLabel(waypointString("recovery.refreshing"))
                    }
                    Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") {
                        model.refreshPackageRecovery()
                    }
                    .disabled(model.packageRecoveryIsLoading || model.packageRecoveryIsRunning)
                }

                if let error = model.packageRecoveryErrorMessage {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange)
                        .textSelection(.enabled)
                } else if model.packageRecoveryOperations.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("recovery.empty"), systemImage: "checkmark.circle")
                    } description: {
                        Text(model.packageRecoveryStatusMessage)
                    }
                    .frame(maxWidth: .infinity, minHeight: 96)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(model.packageRecoveryOperations) { operation in
                            PackageRecoveryRow(
                                operation: operation,
                                isBusy: model.packageRecoveryIsRunning,
                                onRestore: {
                                    model.reviewPackageRecovery(operation) { selectedOperation = $0 }
                                },
                                onDiscard: {
                                    model.reviewPackageRecovery(operation) { selectedOperation = $0 }
                                }
                            )
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                if !model.packageRecoveryStatusMessage.isEmpty,
                   !model.packageRecoveryOperations.isEmpty {
                    Text(model.packageRecoveryStatusMessage)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .confirmationDialog(
            confirmationTitle,
            isPresented: showingConfirmation,
            titleVisibility: .visible
        ) {
            if let operation = selectedOperation {
                if operation.kind == "interrupted-uninstall", operation.canRestore {
                    Button(waypointString("recovery.restore_action"), role: .destructive) {
                        model.resolvePackageRecovery(operation, restore: true)
                        selectedOperation = nil
                    }
                } else if operation.kind == "incomplete-staging" {
                    Button(waypointString("recovery.discard_action"), role: .destructive) {
                        model.resolvePackageRecovery(operation, restore: false)
                        selectedOperation = nil
                    }
                }
            }
            Button(waypointString("action.cancel"), role: .cancel) {
                selectedOperation = nil
            }
        } message: {
            Text(confirmationMessage)
        }
    }

    private var confirmationTitle: String {
        guard let operation = selectedOperation else { return waypointString("recovery.heading") }
        return operation.kind == "interrupted-uninstall"
            ? waypointString("recovery.confirm_restore_title")
            : waypointString("recovery.confirm_discard_title")
    }

    private var confirmationMessage: String {
        guard let operation = selectedOperation else { return waypointString("recovery.no_selection") }
        let fileSummary = operation.affectedFiles.prefix(20).joined(separator: "\n")
        let shownCount = min(operation.affectedFiles.count, 20)
        let remaining = operation.totalFileCount - shownCount
        let files = operation.affectedFilesTruncated || remaining > 0
            ? waypointString("recovery.file_preview_truncated", fileSummary, String(shownCount), String(operation.totalFileCount))
            : (fileSummary.isEmpty ? waypointString("recovery.no_owned_files") : fileSummary)
        let warning = operation.reasonDescription ?? waypointString("recovery.confirmation_warning")
        return waypointString("recovery.confirmation_detail", operation.packageLabel, warning, files)
    }
}

private struct PackageRecoveryRow: View {
    let operation: PackageRecoveryOperation
    let isBusy: Bool
    let onRestore: () -> Void
    let onDiscard: () -> Void

    var body: some View {
        DisclosureGroup {
            VStack(alignment: .leading, spacing: 8) {
                Text(waypointString("recovery.operation_id", operation.id))
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                if operation.affectedFiles.isEmpty {
                    Text(operation.reasonDescription ?? waypointString("recovery.no_owned_files"))
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(operation.affectedFiles, id: \.self) { path in
                        Text(path)
                            .font(.caption.monospaced())
                            .textSelection(.enabled)
                    }
                }
                HStack {
                    if operation.kind == "interrupted-uninstall", operation.canRestore {
                        Button(waypointString("recovery.restore_action"), systemImage: "arrow.uturn.backward") { onRestore() }
                            .buttonStyle(.glassProminent)
                            .disabled(isBusy)
                    } else if operation.kind == "incomplete-staging" {
                        Button(waypointString("recovery.discard_action"), systemImage: "trash") { onDiscard() }
                            .buttonStyle(.glass)
                            .disabled(isBusy)
                    }
                }
                .padding(.top, 4)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 6)
        } label: {
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline) {
                    Label(operation.packageLabel, systemImage: operation.canRestore ? "arrow.uturn.backward.circle" : "folder.badge.questionmark")
                        .font(.headline)
                        .lineLimit(2)
                        .textSelection(.enabled)
                }
                Text(operation.reasonDescription ?? waypointString("recovery.file_count", String(operation.totalFileCount), String(operation.totalFileBytes)))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
            .contentShape(Rectangle())
        }
        .padding(12)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))
    }
}

private struct RecentActivityRow: View {
    let entry: ActivityEntry

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(entry.title)
                    .font(.body.weight(.medium))
                Text("\(entry.componentLabel) · \(entry.levelLabel)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 12)
            Text(entry.date, format: Date.FormatStyle(date: .numeric, time: .shortened))
                .font(.caption)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.trailing)
        }
        .padding(.vertical, 10)
        .accessibilityElement(children: .combine)
    }
}

private enum ExportFileName {
    static let profileDefault = "Waypoint-profile.json"
    static let supportBundle = "Waypoint-support-bundle.json"
    static let profilePrefix = "Waypoint-"
    static let jsonExtension = ".json"
}

private func appearanceLabel(_ preference: AppearancePreference) -> String {
    switch preference {
    case .system: waypointString("settings.appearance_system")
    case .light: waypointString("settings.appearance_light")
    case .dark: waypointString("settings.appearance_dark")
    }
}

private func updateChannelLabel(_ channel: String) -> String {
    switch channel {
    case "nightly": waypointString("settings.update_channel_nightly")
    case "stable": waypointString("settings.update_channel_stable")
    default: channel
    }
}

private func updateSignatureLabel(_ status: String) -> String {
    switch status {
    case "unsigned": waypointString("settings.update_signature_unsigned")
    default: status
    }
}

private func updateIntegrityLabel(_ status: String) -> String {
    switch status {
    case "sha256-verified": waypointString("settings.update_integrity_verified")
    default: status
    }
}

struct SettingsScreen: View {
    @Bindable var model: ShellModel
    @State private var showStageConfirmation = false

    var body: some View {
        PageScaffold(title: waypointString("navigation.settings"), subtitle: waypointString("settings.subtitle")) {
            Form {
                Section(waypointString("settings.appearance")) {
                    Picker(waypointString("settings.color_scheme"), selection: $model.appearance) {
                        ForEach(AppearancePreference.allCases) { preference in
                            Text(appearanceLabel(preference)).tag(preference)
                        }
                    }
                }
                Section(waypointString("settings.app_updates")) {
                    Picker(waypointString("settings.update_channel"), selection: $model.updateChannel) {
                        Text(waypointString("settings.update_channel_stable")).tag("stable")
                        Text(waypointString("settings.update_channel_nightly")).tag("nightly")
                    }
                    Toggle(isOn: $model.checkForUpdates) {
                        Text(waypointString("settings.check_updates_on_start"))
                    }
                    .onChange(of: model.checkForUpdates) { _, enabled in
                        if !enabled { model.downloadUpdates = false }
                    }
                    Toggle(isOn: $model.downloadUpdates) {
                        Text(waypointString("settings.automatic_update_staging"))
                    }
                    .disabled(!model.checkForUpdates)
                    Text(waypointString("settings.automatic_update_staging_description"))
                        .foregroundStyle(.secondary)
                    if model.downloadUpdates != model.automaticUpdateStagingEnabled {
                        Text(waypointString("settings.automatic_update_staging_unsaved"))
                            .foregroundStyle(.secondary)
                    }
                    Text(waypointString("settings.update_channel_description"))
                        .foregroundStyle(.secondary)
                }
                .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)
                Section(waypointString("settings.more_preferences")) {
                    Label(waypointString("settings.system_accessibility"), systemImage: "accessibility")
                    Text(waypointString("settings.more_preferences_unavailable"))
                        .foregroundStyle(.secondary)
                }
                Section(waypointString("settings.shortcuts_heading")) {
                    Text(waypointString("settings.shortcuts_description"))
                        .foregroundStyle(.secondary)
                    ForEach(NavigationShortcutAction.allCases) { action in
                        HStack {
                            Text(action.title)
                            Spacer(minLength: 12)
                            Text(navigationShortcutHint(model.shortcuts[action.id]))
                                .monospaced()
                                .foregroundStyle(.secondary)
                            Picker(
                                action.title,
                                selection: Binding(
                                    get: { model.shortcuts[action.id]?.key ?? "" },
                                    set: { model.setNavigationShortcut(action.id, key: $0) }
                                )
                            ) {
                                Text(waypointString("settings.shortcuts.none")).tag("")
                                ForEach(1...9, id: \.self) { number in
                                    Text(String(number)).tag(String(number))
                                }
                            }
                            .frame(width: 92)
                        }
                    }
                    if let conflict = model.shortcutConflict {
                        Label(
                            waypointString(
                                "settings.shortcut_conflict",
                                navigationShortcutTitle(conflict.first),
                                navigationShortcutTitle(conflict.second)
                            ),
                            systemImage: "exclamationmark.triangle"
                        )
                        .foregroundStyle(.orange)
                    }
                }
            }
            .formStyle(.grouped)
            Button(waypointString("settings.save"), systemImage: "square.and.arrow.down") { model.saveSettings() }
                .buttonStyle(.glassProminent)
                .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)

            GroupBox(waypointString("settings.update_status_heading")) {
                VStack(alignment: .leading, spacing: 12) {
                    HStack {
                        Button(waypointString("settings.check_for_updates"), systemImage: "arrow.clockwise") {
                            model.checkAppUpdateManually()
                        }
                        .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)
                        Spacer()
                        if model.appUpdateCheckInProgress || model.appUpdateStageInProgress {
                            ProgressView()
                                .accessibilityLabel(model.appUpdateStatusMessage)
                        }
                    }

                    if !model.appUpdateStatusMessage.isEmpty {
                        Label(model.appUpdateStatusMessage, systemImage: model.appUpdateStatusSymbol)
                            .foregroundStyle(model.appUpdateErrorMessage == nil ? Color.primary : Color.orange)
                            .textSelection(.enabled)
                    }

                    if let error = model.appUpdateErrorMessage {
                        Text(error)
                            .textSelection(.enabled)
                        Text(waypointString("settings.update_error_guidance"))
                            .foregroundStyle(.secondary)
                    }

                    if let update = model.availableAppUpdate {
                        AppUpdateDetailsView(update: update)
                        if !model.automaticUpdateStagingEnabled || model.appUpdateFoundByManualCheck {
                            Button(waypointString("settings.stage_update"), systemImage: "square.and.arrow.down") {
                                showStageConfirmation = true
                            }
                            .buttonStyle(.glassProminent)
                            .disabled(
                                model.appUpdateCheckInProgress
                                    || model.appUpdateStageInProgress
                                    || update.channel != model.updateChannel
                            )
                            .help(update.channel != model.updateChannel
                                ? waypointString("settings.update_channel_changed")
                                : waypointString("settings.stage_update_help"))
                        } else if model.appUpdateErrorMessage != nil {
                            Button(waypointString("settings.retry_automatic_staging"), systemImage: "arrow.clockwise") {
                                model.retryAutomaticAppUpdateStage(update)
                            }
                            .buttonStyle(.glassProminent)
                            .disabled(
                                model.appUpdateCheckInProgress
                                    || model.appUpdateStageInProgress
                                    || update.channel != model.updateChannel
                            )
                            .help(waypointString("settings.retry_automatic_staging_help"))
                        } else if model.stagedAppUpdate?.tag != update.tag && !model.appUpdateStageInProgress {
                            Text(waypointString("settings.automatic_staging_check_again"))
                                .foregroundStyle(.secondary)
                        }
                    }

                    if let staged = model.stagedAppUpdate {
                        StagedAppUpdateView(update: staged)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            if !model.statusMessage.isEmpty {
                Text(model.statusMessage)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .preferredColorScheme(model.appearance.colorScheme)
        .confirmationDialog(
            waypointString("settings.stage_confirmation_title", model.availableAppUpdate?.tag ?? ""),
            isPresented: $showStageConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("settings.stage_update_confirm"), systemImage: "square.and.arrow.down") {
                if let update = model.availableAppUpdate {
                    model.stageAppUpdate(update)
                }
            }
            .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("settings.stage_confirmation_message"))
        }
    }
}

private struct AppUpdateDetailsView: View {
    let update: AvailableAppUpdate

    var body: some View {
        GroupBox(waypointString("settings.update_available_heading")) {
            VStack(alignment: .leading, spacing: 10) {
                LabeledContent(waypointString("settings.update_version"), value: update.version ?? update.tag)
                LabeledContent(waypointString("settings.update_tag"), value: update.tag)
                LabeledContent(waypointString("settings.update_channel"), value: updateChannelLabel(update.channel))
                LabeledContent(waypointString("settings.update_source"), value: update.source)
                if let publishedAt = update.publishedAt {
                    LabeledContent(waypointString("settings.update_published"), value: publishedAt)
                }
                LabeledContent(waypointString("settings.update_asset"), value: update.asset.name)
                LabeledContent(
                    waypointString("settings.update_size_bytes"),
                    value: Int64(update.asset.sizeBytes).formatted(
                        .byteCount(style: .file, includesActualByteCount: true)
                    )
                )
                LabeledContent(waypointString("settings.update_signature"), value: updateSignatureLabel(update.asset.signatureStatus))
                LabeledContent(waypointString("settings.update_expected_sha256")) {
                    Text(update.asset.sha256)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                LabeledContent(waypointString("settings.update_download_url")) {
                    Text(update.asset.downloadURL)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Text(waypointString("settings.update_unsigned_integrity_note"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Text(waypointString("settings.update_release_notes"))
                    .font(.headline)
                ScrollView {
                    Text(update.releaseNotes.isEmpty
                        ? waypointString("settings.update_no_release_notes")
                        : update.releaseNotes)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxHeight: 220)
                .accessibilityLabel(waypointString("settings.update_release_notes"))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct StagedAppUpdateView: View {
    let update: StagedAppUpdate

    var body: some View {
        GroupBox(waypointString("settings.staged_update_heading")) {
            VStack(alignment: .leading, spacing: 8) {
                Label(waypointString("settings.staged_not_installed", update.tag), systemImage: "checkmark.shield")
                    .font(.headline)
                LabeledContent(waypointString("settings.staged_path")) {
                    Text(update.path)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                LabeledContent(
                    waypointString("settings.update_size_bytes"),
                    value: Int64(update.sizeBytes).formatted(
                        .byteCount(style: .file, includesActualByteCount: true)
                    )
                )
                LabeledContent(waypointString("settings.staged_sha256"), value: update.sha256)
                LabeledContent(waypointString("settings.update_integrity"), value: updateIntegrityLabel(update.integrityStatus))
                LabeledContent(waypointString("settings.update_signature"), value: updateSignatureLabel(update.signatureStatus))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
        }
    }
}

private struct BundleExportView: View {
    @Bindable var model: ShellModel
    let profile: ProfileSummary
    @Environment(\.dismiss) private var dismiss
    @State private var packages: [String] = []
    @State private var selected: Set<String> = []
    @State private var error = ""
    @State private var ready = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(waypointString("bundle.export")).font(.title2)
            Text(profile.name)
            Text(waypointString("bundle.choose"))
            List(packages, id: \.self, selection: $selected) { id in Text(verbatim: id) }
            if !error.isEmpty { Text(verbatim: error) }
            HStack {
                Button(waypointString("action.cancel")) { dismiss() }
                Spacer()
                if model.archiveBusy { ProgressView() }
                Button(waypointString("action.export")) {
                    let panel = NSSavePanel()
                    panel.allowedContentTypes = [.zip]
                    panel.nameFieldStringValue = "Waypoint.zip"
                    panel.canCreateDirectories = true
                    panel.begin { result in
                        guard result == .OK, let url = panel.url else { return }
                        Task {
                            do {
                                try await model.exportBundle(profile, selected: selected.sorted(), to: url)
                                dismiss()
                            } catch { self.error = error.localizedDescription }
                        }
                    }
                }.disabled(!ready)
            }
        }
        .padding(20)
        .frame(minWidth: 400, minHeight: 300)
        .disabled(model.archiveBusy)
        .interactiveDismissDisabled(model.archiveBusy)
        .task {
            guard let data = model.exportProfile(profile),
                  let archive = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let record = archive["profile"] as? [String: Any],
                  let mods = record["mods"] as? [String: [String: Any]] else {
                error = waypointString("error.invalid_profile_archive")
                return
            }
            packages = mods.filter { ($0.value["source"] as? [String: Any])?["kind"] as? String == "local" }.keys.sorted()
            ready = true
        }
    }
}

private struct ProfileImportReviewView: View {
    @State private var review: ProfileImportReview
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss
    @State private var showReplaceConfirmation = false

    init(review: ProfileImportReview, model: ShellModel) {
        _review = State(initialValue: review)
        self.model = model
    }

    private func commit(_ resolution: [String: Any]) {
        Task {
            if await model.commitImport(review, resolution: resolution) {
                dismiss()
            } else if let refreshed = model.refreshImportReview(review) {
                review = refreshed
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("profile.import_review_title"))
                .font(.title2.weight(.semibold))
            LabeledContent(waypointString("common.name"), value: review.name)
            LabeledContent(waypointString("profile.id"), value: review.id)
            LabeledContent(
                waypointString("profile.import_destination_scope"),
                value: model.profileScopeLabel(review.target, displayName: review.targetDisplayName)
            )
            if review.scopeChanged {
                Label(
                    waypointString(
                        "profile.import_scope_remapped",
                        model.profileScopeLabel(review.sourceTarget, displayName: review.sourceTargetDisplayName),
                        model.profileScopeLabel(review.target, displayName: review.targetDisplayName)
                    ),
                    systemImage: "arrowshape.turn.up.right"
                )
                .foregroundStyle(.orange)
            }
            if let existingRevision = review.existingRevision {
                Label(waypointString("profile.import_existing_revision", String(existingRevision)), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            if let contents = review.bundleContents {
                Text(waypointString("bundle.review"))
                ScrollView { Text(verbatim: contents).textSelection(.enabled) }.frame(maxHeight: 100)
                if model.archiveBusy { ProgressView() } else { Text(model.statusMessage) }
            }
            Text(waypointString("profile.archive_contents"))
                .font(.headline)
            ScrollView([.vertical, .horizontal]) {
                Text(review.archiveJSON)
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
            }
            .frame(minHeight: 140, maxHeight: 280)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
            .accessibilityLabel(waypointString("profile.archive_contents_accessibility"))
            if let existingRevision = review.existingRevision {
                HStack {
                    Button(waypointString("profile.keep_both")) {
                        commit([
                            "resolution": ["type": "keep-both", "new_id": "imported-\(UUID().uuidString.lowercased())"],
                        ])
                    }
                    Button(waypointString("profile.replace_existing"), role: .destructive) {
                        showReplaceConfirmation = true
                    }
                    .buttonStyle(.glassProminent)
                }
            } else {
                Button(waypointString("profile.import"), systemImage: "square.and.arrow.down") {
                    commit(["resolution": ["type": "use-archive-id"]])
                }
                .buttonStyle(.glassProminent)
            }
            Button(waypointString("action.cancel"), role: .cancel) {
                model.importReview = nil
                dismiss()
            }
            Spacer()
        }
        .padding(24)
        .disabled(model.archiveBusy)
        .interactiveDismissDisabled(model.archiveBusy)
        .confirmationDialog(
            waypointString("profile.replace_confirmation_title", review.name),
            isPresented: $showReplaceConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.replace_existing"), role: .destructive) {
                guard let existingRevision = review.existingRevision else { return }
                commit([
                    "resolution": ["type": "replace-existing", "expected_revision": existingRevision],
                ])
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("profile.replace_confirmation_message"))
        }
    }
}

private struct ProfileHistoryView: View {
    let profile: ProfileSummary
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss
    @State private var revisionToRestore: ProfileHistoryRecord?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(waypointString("profile.history_title"))
                .font(.title2.weight(.semibold))
            Text(waypointString("profile.restore_revision_description", profile.name))
                .foregroundStyle(.secondary)
            List(model.historyReview) { record in
                HStack {
                    VStack(alignment: .leading) {
                        Text(waypointString("profile.revision", String(record.revision)))
                        if record.deleted { Text(waypointString("profile.deleted")).foregroundStyle(.secondary) }
                    }
                    Spacer()
                    Button(waypointString("action.restore")) { revisionToRestore = record }
                        .disabled(record.deleted || record.revision == profile.revision)
                }
            }
            HStack {
                Spacer()
                Button(waypointString("action.done")) { dismiss() }
            }
        }
        .padding(20)
        .confirmationDialog(
            waypointString("profile.restore_confirmation_title", String(revisionToRestore?.revision ?? 0)),
            isPresented: Binding(
                get: { revisionToRestore != nil },
                set: { if !$0 { revisionToRestore = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.restore_revision"), role: .destructive) {
                if let revisionToRestore,
                   model.restoreProfile(profile, revision: revisionToRestore.revision) {
                    dismiss()
                }
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("profile.restore_confirmation_message"))
        }
        .onAppear { model.loadHistory(for: profile) }
    }
}

private struct PageScaffold<Content: View>: View {
    let title: String
    let subtitle: String
    @ViewBuilder var content: Content

    var body: some View {
        GeometryReader { geometry in
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(title).font(.largeTitle.weight(.bold))
                        Text(subtitle).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    content
                }
                .frame(maxWidth: 920, alignment: .leading)
                .padding(.horizontal, geometry.size.width < 640 ? 16 : 32)
                .padding(.vertical, 26)
                .frame(maxWidth: .infinity, alignment: .topLeading)
            }
        }
    }
}

private enum ProfileEditMode: Equatable {
    case create
    case rename
    case duplicate

    var title: String {
        switch self {
        case .create: waypointString("profile.create_title")
        case .rename: waypointString("profile.rename_title")
        case .duplicate: waypointString("profile.duplicate_title")
        }
    }

    var actionTitle: String {
        switch self {
        case .create: waypointString("action.create")
        case .rename: waypointString("action.save")
        case .duplicate: waypointString("action.duplicate")
        }
    }

    var message: String {
        switch self {
        case .create: waypointString("profile.create_description")
        case .rename: waypointString("profile.rename_description")
        case .duplicate: waypointString("profile.duplicate_description")
        }
    }
}

private struct TextExportDocument: FileDocument {
    static let readableContentTypes: [UTType] = [.json]
    var text: String

    init(text: String) {
        self.text = text
    }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents,
              let decoded = String(data: data, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        text = decoded
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}
