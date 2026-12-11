import Foundation
import SwiftUI
import UniformTypeIdentifiers

private enum DesktopSection: String, CaseIterable, Identifiable {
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

struct ContentView: View {
    @Bindable var model: ShellModel

    @State private var selection: DesktopSection? = .library
    @State private var showProfileImporter = false
    @State private var showProfileExporter = false
    @State private var showDiagnosticExporter = false
    @State private var profileDocument = TextExportDocument(text: "")
    @State private var diagnosticDocument = TextExportDocument(text: "")
    @State private var exportName = ExportFileName.profileDefault
    @State private var profileToEdit: ProfileSummary?
    @State private var profileToDelete: ProfileSummary?
    @State private var profileHistory: ProfileSummary?
    @State private var profileName = ""
    @State private var profileEditMode: ProfileEditMode = .rename
    @State private var showProfileEdit = false
    @State private var showDeleteConfirmation = false
    @State private var showImportReview = false

    var body: some View {
        NavigationSplitView {
            List(selection: $selection) {
                Section(waypointString("navigation.app_name")) {
                    ForEach(DesktopSection.allCases) { section in
                        Label(section.title, systemImage: section.symbol)
                            .tag(section as DesktopSection?)
                    }
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: 260)
        } detail: {
            Group {
                switch selection ?? .library {
                case .library:
                    LibraryScreen(model: model) { selection = .profiles }
                case .profiles:
                    ProfilesScreen(
                        model: model,
                        onCreate: beginProfileCreation,
                        onImport: { showProfileImporter = true },
                        onEdit: edit,
                        onHistory: showHistory,
                        onExport: export,
                        onDelete: confirmDelete
                    )
                case .mods:
                    ModsScreen()
                case .configuration:
                    ConfigurationScreen()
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
            .frame(minWidth: 690, minHeight: 520)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    ActiveProfileToolbar(profiles: model.profiles, onSelect: model.selectProfile)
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
        .fileImporter(isPresented: $showProfileImporter, allowedContentTypes: [.json]) { result in
            switch result {
            case .success(let url):
                model.previewImport(url)
                showImportReview = model.importReview != nil
            case .failure(let error):
                model.statusMessage = error.localizedDescription
            }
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
        }
    }
}

private struct LibraryScreen: View {
    @Bindable var model: ShellModel
    let onManageProfiles: () -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.library"), subtitle: waypointString("library.subtitle")) {
            GroupBox {
                HStack(alignment: .top, spacing: 18) {
                    Image(systemName: "gamecontroller")
                        .font(.system(size: 34, weight: .regular))
                        .symbolRenderingMode(.hierarchical)
                        .foregroundStyle(.secondary)
                        .frame(width: 44, alignment: .leading)
                        .accessibilityHidden(true)

                    VStack(alignment: .leading, spacing: 8) {
                        Text(waypointString("library.empty_title"))
                            .font(.title2.weight(.semibold))
                        Text(waypointString("library.empty_description"))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)

                        Button(waypointString("library.manage_profiles"), systemImage: "person.2") {
                            onManageProfiles()
                        }
                        .buttonStyle(.borderedProminent)
                        .padding(.top, 4)
                    }
                    Spacer(minLength: 0)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 8)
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
}

private struct ProfilesScreen: View {
    @Bindable var model: ShellModel
    let onCreate: () -> Void
    let onImport: () -> Void
    let onEdit: (ProfileSummary, ProfileEditMode) -> Void
    let onHistory: (ProfileSummary) -> Void
    let onExport: (ProfileSummary) -> Void
    let onDelete: (ProfileSummary) -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.profiles"), subtitle: waypointString("profile.subtitle")) {
            HStack {
                Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                    .buttonStyle(.borderedProminent)
                Button(waypointString("action.import"), systemImage: "square.and.arrow.down", action: onImport)
                Spacer()
                Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") { model.refresh() }
                    .help(waypointString("profile.refresh_help"))
            }

            if model.profiles.isEmpty {
                ContentUnavailableView {
                    Label(waypointString("profile.none"), systemImage: "person.2")
                } description: {
                    Text(waypointString("profile.empty_description"))
                } actions: {
                    Button(waypointString("profile.create"), systemImage: "plus", action: onCreate)
                        .buttonStyle(.borderedProminent)
                }
            } else {
                Table(model.profiles) {
                    TableColumn(waypointString("profile.table.profile")) { profile in
                        VStack(alignment: .leading, spacing: 3) {
                            Text(profile.name)
                                .fontWeight(profile.isActive ? .semibold : .regular)
                            Text(waypointString("profile.row_summary", String(profile.revision), String(profile.enabledCount), String(profile.installedCount)))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    TableColumn(waypointString("common.status")) { profile in
                        if profile.isActive {
                            Label(waypointString("profile.active"), systemImage: "checkmark.circle.fill")
                                .foregroundStyle(.green)
                        } else {
                            Button(waypointString("profile.use")) { model.selectProfile(profile) }
                                .accessibilityLabel(waypointString("profile.use_named", profile.name))
                        }
                    }
                    TableColumn(waypointString("common.actions")) { profile in
                        Menu(waypointString("common.actions")) {
                            Button(waypointString("action.duplicate")) { onEdit(profile, .duplicate) }
                            Button(waypointString("action.rename")) { onEdit(profile, .rename) }
                            Button(waypointString("action.history")) { onHistory(profile) }
                            Button(waypointString("action.export")) { onExport(profile) }
                            Divider()
                            Button(waypointString("action.delete"), role: .destructive) { onDelete(profile) }
                        }
                    }
                }
                .frame(minHeight: 250)
            }

            if !model.statusMessage.isEmpty {
                Label(model.statusMessage, systemImage: "info.circle")
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
    }
}

private struct ModsScreen: View {
    var body: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            CapabilityEmptyState(
                title: waypointString("mods.unavailable_title"),
                description: waypointString("mods.not_connected_description"),
                symbol: "shippingbox"
            )
        }
    }
}

private struct ConfigurationScreen: View {
    var body: some View {
        PageScaffold(title: waypointString("navigation.configuration"), subtitle: waypointString("configuration.subtitle")) {
            CapabilityEmptyState(
                title: waypointString("configuration.none_supported"),
                description: waypointString("configuration.none_supported_description"),
                symbol: "slider.horizontal.3"
            )
        }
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
            ContentUnavailableView {
                Label(waypointString("activity.no_recent_operations"), systemImage: "clock")
            } description: {
                Text(waypointString("activity.timelines_not_connected"))
            }

            GroupBox(waypointString("activity.diagnostics")) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(waypointString("activity.diagnostics_description"))
                        .foregroundStyle(.secondary)
                    HStack {
                        Button(waypointString("activity.preview_support_bundle"), systemImage: "doc.text.magnifyingglass", action: onPreview)
                            .buttonStyle(.borderedProminent)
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

struct SettingsScreen: View {
    @Bindable var model: ShellModel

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
                Section(waypointString("settings.more_preferences")) {
                    Label(waypointString("settings.system_accessibility"), systemImage: "accessibility")
                    Text(waypointString("settings.more_preferences_unavailable"))
                        .foregroundStyle(.secondary)
                }
            }
            .formStyle(.grouped)
            Button(waypointString("settings.save"), systemImage: "square.and.arrow.down") { model.saveSettings() }
                .buttonStyle(.borderedProminent)
            if !model.statusMessage.isEmpty {
                Text(model.statusMessage)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .preferredColorScheme(model.appearance.colorScheme)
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

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("profile.import_review_title"))
                .font(.title2.weight(.semibold))
            LabeledContent(waypointString("common.name"), value: review.name)
            LabeledContent(waypointString("profile.id"), value: review.id)
            if let existingRevision = review.existingRevision {
                Label(waypointString("profile.import_existing_revision", String(existingRevision)), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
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
                        if model.commitImport(review, resolution: [
                            "resolution": ["type": "keep-both", "new_id": "imported-\(UUID().uuidString.lowercased())"],
                        ]) {
                            dismiss()
                        } else if let refreshed = model.refreshImportReview(review) {
                            review = refreshed
                        }
                    }
                    Button(waypointString("profile.replace_existing"), role: .destructive) {
                        showReplaceConfirmation = true
                    }
                    .buttonStyle(.borderedProminent)
                }
            } else {
                Button(waypointString("profile.import"), systemImage: "square.and.arrow.down") {
                    if model.commitImport(review, resolution: ["resolution": ["type": "use-archive-id"]]) {
                        dismiss()
                    } else if let refreshed = model.refreshImportReview(review) {
                        review = refreshed
                    }
                }
                .buttonStyle(.borderedProminent)
            }
            Button(waypointString("action.cancel"), role: .cancel) {
                model.importReview = nil
                dismiss()
            }
            Spacer()
        }
        .padding(24)
        .confirmationDialog(
            waypointString("profile.replace_confirmation_title", review.name),
            isPresented: $showReplaceConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.replace_existing"), role: .destructive) {
                guard let existingRevision = review.existingRevision else { return }
                if model.commitImport(review, resolution: [
                    "resolution": ["type": "replace-existing", "expected_revision": existingRevision],
                ]) {
                    dismiss()
                } else if let refreshed = model.refreshImportReview(review) {
                    review = refreshed
                }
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
            .padding(.horizontal, 32)
            .padding(.vertical, 26)
            .frame(maxWidth: .infinity, alignment: .topLeading)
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
