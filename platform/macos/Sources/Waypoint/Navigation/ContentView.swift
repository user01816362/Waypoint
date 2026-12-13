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
    @State private var showImportReview = false

    var body: some View {
        NavigationSplitView {
            List(DesktopSection.allCases.filter { $0 != .profiles }, id: \.self, selection: $selection) { section in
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
                        onManageMods: { selection = .mods }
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
                        .dropDestination(for: URL.self, isEnabled: !model.localPackageReviewIsRunning && !model.localPackageImportIsRunning) { urls, _ in
                            guard urls.count == 1, let url = urls.first, url.isFileURL else {
                                model.reportLocalPackageError(waypointString("mods.drop_one"))
                                return
                            }
                            guard let profile = model.activeProfile else {
                                model.reportLocalPackageError(waypointString("mods.local_package_profile_required"))
                                return
                            }
                            model.reviewLocalPackage(at: url, for: profile)
                        }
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
                ToolbarItem(placement: .primaryAction) {
                    ActiveProfileToolbar(
                        profiles: model.profiles.filter { $0.target == model.selectedProfileTarget },
                        onSelect: model.selectProfile,
                        onCreate: beginProfileCreation,
                        onManage: { selection = .profiles }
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
    var onCreate: (() -> Void)?
    var onManage: (() -> Void)?

    var body: some View {
        if !profiles.isEmpty || onManage != nil {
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
                if !profiles.isEmpty && onManage != nil { Divider() }
                if let onCreate {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                }
                if let onManage {
                    Button(waypointString("library.manage_profiles"), systemImage: "person.2", action: onManage)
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
