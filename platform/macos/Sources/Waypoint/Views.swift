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
    @State private var showFolderImporter = false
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
    @State private var showResetSetupConfirmation = false
    @State private var showImportReview = false

    private var onboardingStatusLabel: String {
        switch model.onboardingStatus {
        case "not-started": waypointString("onboarding.status_not_started")
        case "in-progress": waypointString("onboarding.status_in_progress")
        case "skipped": waypointString("onboarding.status_skipped")
        case "complete": waypointString("onboarding.status_complete")
        default: waypointString("common.unknown")
        }
    }

    private var onboardingStepLabel: String {
        switch model.onboardingStep {
        case "welcome": waypointString("onboarding.step_welcome")
        case "game-selection": waypointString("onboarding.step_game_selection")
        case "compatibility": waypointString("onboarding.step_compatibility")
        case "profile-selection": waypointString("onboarding.step_profile_selection")
        case "review": waypointString("onboarding.step_review")
        case "ready": waypointString("onboarding.step_ready")
        default: waypointString("common.unknown")
        }
    }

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
            .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: 280)
        } detail: {
            Group {
                switch selection ?? .library {
                case .library:
                    libraryPage
                case .profiles:
                    profilesPage
                case .mods:
                    modsPage
                case .configuration:
                    configurationPage
                case .activity:
                    activityPage
                case .settings:
                    SettingsScreen(model: model)
                }
            }
            .frame(minWidth: 690, minHeight: 520)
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
            waypointString("onboarding.reset_confirmation_title"),
            isPresented: $showResetSetupConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("onboarding.reset"), role: .destructive) { model.resetOnboarding() }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("onboarding.reset_confirmation_message"))
        }
        .fileImporter(isPresented: $showFolderImporter, allowedContentTypes: [.folder]) { result in
            switch result {
            case .success(let url):
                model.selectedFolder = url.path
                model.statusMessage = waypointString("status.folder_selected_unverified")
            case .failure(let error):
                model.statusMessage = error.localizedDescription
            }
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

    private var libraryPage: some View {
        PageScaffold(title: waypointString("navigation.library"), subtitle: waypointString("library.subtitle")) {
            ContentUnavailableView {
                Label(waypointString("library.no_verified_games"), systemImage: "gamecontroller")
            } description: {
                Text(waypointString("library.compatibility_requirement"))
            } actions: {
                Button(waypointString("library.choose_game_folder"), systemImage: "folder") {
                    showFolderImporter = true
                }
                .buttonStyle(.borderedProminent)
            }

            if let selectedFolder = model.selectedFolder {
                LabeledContent(waypointString("library.selected_folder"), value: selectedFolder)
                    .textSelection(.enabled)
                Label(waypointString("library.folder_unverified"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.secondary)
            }

            GroupBox(waypointString("library.support_status")) {
                VStack(alignment: .leading, spacing: 8) {
                    Label(waypointString("library.verified_support_count", String(model.runtimeVerifiedCellCount)), systemImage: "checkmark.shield")
                    Text(waypointString("library.modded_launch_unavailable"))
                        .foregroundStyle(.secondary)
                    HStack {
                        availabilityBadge(waypointString("route.standard"), available: false)
                        availabilityBadge(waypointString("route.modded"), available: false)
                        availabilityBadge(waypointString("state.offline"), available: true)
                        availabilityBadge(waypointString("state.recovery"), available: false)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            onboardingCard
        }
    }

    private var onboardingCard: some View {
        GroupBox(waypointString("onboarding.title")) {
            VStack(alignment: .leading, spacing: 12) {
                LabeledContent(waypointString("common.status"), value: waypointString("onboarding.status_and_step", onboardingStatusLabel, onboardingStepLabel))
                Text(waypointString("onboarding.description"))
                    .foregroundStyle(.secondary)
                HStack {
                    Button(model.onboardingStatus == "not-started" ? waypointString("onboarding.start") : waypointString("onboarding.resume")) {
                        model.beginOrResumeOnboarding()
                    }
                    Button(waypointString("onboarding.skip_for_now")) { model.skipOnboarding() }
                    Button(waypointString("onboarding.reset"), role: .destructive) { showResetSetupConfirmation = true }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var profilesPage: some View {
        PageScaffold(title: waypointString("navigation.profiles"), subtitle: waypointString("profile.subtitle")) {
            HStack {
                Button(waypointString("profile.create"), systemImage: "plus") {
                    profileToEdit = nil
                    profileName = ""
                    profileEditMode = .create
                    showProfileEdit = true
                }
                .buttonStyle(.borderedProminent)
                Button(waypointString("action.import"), systemImage: "square.and.arrow.down") { showProfileImporter = true }
                Spacer()
                Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") { model.refresh() }
            }

            if model.profiles.isEmpty {
                ContentUnavailableView(waypointString("profile.none"), systemImage: "person.2", description: Text(waypointString("profile.empty_description")))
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
                            Button(waypointString("action.duplicate")) { edit(profile, mode: .duplicate) }
                            Button(waypointString("action.rename")) { edit(profile, mode: .rename) }
                            Button(waypointString("action.history")) { model.loadHistory(for: profile); profileHistory = profile }
                            Button(waypointString("action.export")) { export(profile) }
                            Divider()
                            Button(waypointString("action.delete"), role: .destructive) {
                                profileToDelete = profile
                                showDeleteConfirmation = true
                            }
                        }
                    }
                }
                .frame(minHeight: 250)
            }
            Label(model.statusMessage, systemImage: "info.circle")
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
        }
    }

    private var modsPage: some View {
        PageScaffold(title: waypointString("navigation.mods"), subtitle: waypointString("mods.subtitle")) {
            TextField(waypointString("mods.search_placeholder"), text: .constant(""))
                .textFieldStyle(.roundedBorder)
                .disabled(true)
                .accessibilityHint(waypointString("mods.search_unavailable_hint"))
            ContentUnavailableView(waypointString("mods.no_sources"), systemImage: "shippingbox", description: Text(waypointString("mods.not_connected_description")))
            Label(waypointString("mods.runtime_unverified"), systemImage: "lock.shield")
                .foregroundStyle(.secondary)
        }
    }

    private var configurationPage: some View {
        PageScaffold(title: waypointString("navigation.configuration"), subtitle: waypointString("configuration.subtitle")) {
            ContentUnavailableView(waypointString("configuration.none_supported"), systemImage: "slider.horizontal.3", description: Text(waypointString("configuration.none_supported_description")))
            Text(waypointString("configuration.no_files_loaded"))
                .foregroundStyle(.secondary)
        }
    }

    private var activityPage: some View {
        PageScaffold(title: waypointString("navigation.activity"), subtitle: waypointString("activity.subtitle")) {
            GroupBox(waypointString("activity.recent_status")) {
                VStack(alignment: .leading, spacing: 8) {
                    Text(model.statusMessage.isEmpty ? waypointString("activity.no_recent_operations") : model.statusMessage)
                        .textSelection(.enabled)
                    Text(waypointString("activity.timelines_not_connected"))
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                Button(waypointString("activity.preview_support_bundle"), systemImage: "doc.text.magnifyingglass") { model.previewDiagnostics() }
                    .buttonStyle(.borderedProminent)
                Button(waypointString("activity.save_preview"), systemImage: "square.and.arrow.down") {
                    guard let preview = model.diagnosticPreview else { return }
                    diagnosticDocument = TextExportDocument(text: preview)
                    showDiagnosticExporter = true
                }
                .disabled(model.diagnosticPreview == nil)
            }
            if let preview = model.diagnosticPreview {
                TextEditor(text: .constant(preview))
                    .font(.system(.body, design: .monospaced))
                    .frame(minHeight: 230)
                    .accessibilityLabel(waypointString("activity.redacted_preview_accessibility"))
            }
        }
    }

    private func availabilityBadge(_ title: String, available: Bool) -> some View {
        Label(title, systemImage: available ? "checkmark.circle" : "minus.circle")
            .font(.caption)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(.quaternary, in: Capsule())
            .accessibilityLabel(waypointString("availability.accessibility", title, waypointString(available ? "common.available" : "common.unavailable")))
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
                    Slider(value: $model.uiScalePercent, in: 75...200, step: 5) {
                        Text(waypointString("settings.ui_scale"))
                    } minimumValueLabel: {
                        Text(waypointString("settings.ui_scale_minimum"))
                    } maximumValueLabel: {
                        Text(waypointString("settings.ui_scale_maximum"))
                    }
                    Text(waypointString("settings.ui_scale_value", String(Int(model.uiScalePercent))))
                        .foregroundStyle(.secondary)
                }
                Section(waypointString("settings.accessibility")) {
                    Toggle(waypointString("settings.high_contrast"), isOn: $model.highContrast)
                    Toggle(waypointString("settings.reduce_motion"), isOn: $model.reducedMotion)
                }
                Section(waypointString("settings.updates")) {
                    Picker(waypointString("settings.update_channel"), selection: $model.updateChannel) {
                        Text(waypointString("settings.channel_stable")).tag("stable")
                        Text(waypointString("settings.channel_nightly")).tag("nightly")
                    }
                    Toggle(waypointString("settings.check_updates_at_startup"), isOn: $model.checkForUpdates)
                    Toggle(waypointString("settings.download_updates_automatically"), isOn: $model.downloadUpdates)
                    Text(waypointString("settings.update_confirmation_note"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Section(waypointString("settings.keyboard")) {
                    Text(waypointString("settings.shortcuts_unavailable"))
                        .foregroundStyle(.secondary)
                }
            }
            .formStyle(.grouped)
            Button(waypointString("settings.save"), systemImage: "square.and.arrow.down") { model.saveSettings() }
                .buttonStyle(.borderedProminent)
            Text(model.statusMessage)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .preferredColorScheme(model.appearance.colorScheme)
    }
}

private struct ProfileImportReviewView: View {
    let review: ProfileImportReview
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("profile.import_review_title"))
                .font(.title2.weight(.semibold))
            LabeledContent(waypointString("common.name"), value: review.name)
            LabeledContent(waypointString("profile.id"), value: review.id)
            if let existingRevision = review.existingRevision {
                Label(waypointString("profile.import_existing_revision", String(existingRevision)), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
                Button(waypointString("profile.replace_existing")) {
                    model.commitImport(review, resolution: [
                        "resolution": ["type": "replace-existing", "expected_revision": existingRevision],
                    ])
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                Button(waypointString("profile.keep_both")) {
                    model.commitImport(review, resolution: [
                        "resolution": ["type": "keep-both", "new_id": "imported-\(UUID().uuidString.lowercased())"],
                    ])
                    dismiss()
                }
            } else {
                Button(waypointString("profile.import")) {
                    model.commitImport(review, resolution: ["resolution": ["type": "use-archive-id"]])
                    dismiss()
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
                if let revisionToRestore {
                    model.restoreProfile(profile, revision: revisionToRestore.revision)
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
            VStack(alignment: .leading, spacing: 20) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(title).font(.largeTitle.weight(.semibold))
                    Text(subtitle).foregroundStyle(.secondary)
                }
                content
            }
            .frame(maxWidth: 1000, alignment: .leading)
            .padding(28)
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
