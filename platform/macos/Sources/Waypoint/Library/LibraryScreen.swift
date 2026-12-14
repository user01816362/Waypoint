import AppKit
import SwiftUI
import UniformTypeIdentifiers
import Combine

struct LibraryScreen: View {
    @Bindable var model: ShellModel
    let onManageMods: () -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.library"), subtitle: waypointString("library.subtitle")) {
            GameInstallationsSection(model: model, onManageMods: onManageMods)
        }
    }
}

private struct GameInstallationsSection: View {
    @Bindable var model: ShellModel
    let onManageMods: () -> Void

    @State private var query = ""
    @State private var isChoosingGameFolder = false

    private var results: [GameInstallation] {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !term.isEmpty else { return model.gameInstallations }
        return model.gameInstallations.filter {
            $0.displayName.localizedStandardContains(term) || $0.path.localizedStandardContains(term)
        }
    }
    @State private var installationPendingRemoval: GameInstallation?
    @State private var isShowingRemoveConfirmation = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    chooseFolderButton
                    discoverButton
                    Spacer()
                    refreshButton.labelStyle(.iconOnly)
                }
                HStack {
                    chooseFolderButton
                    Spacer()
                    Menu {
                        discoverButton
                        refreshButton
                    } label: {
                        Label(waypointString("library.actions"), systemImage: "ellipsis.circle")
                    }.labelStyle(.iconOnly).fixedSize()
                }
            }

            if model.gameInstallationsIsLoading {
                ProgressView(waypointString("library.loading_installations"))
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else if model.gameInstallations.isEmpty {
                EmptyGameLibrary()
            } else if results.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 320), spacing: 16)], spacing: 16) {
                    ForEach(results) { installation in
                        GameInstallationRow(
                            installation: installation,
                            isBusy: model.gameLibraryIsOperating,
                            profiles: model.profiles.filter { $0.target == model.profileTarget(for: installation) },
                            isRunning: model.runningBundles.contains(installation.path),
                            opening: model.openingBundles.contains(installation.path),
                            onSelect: { model.selectGameInstallation(installation) {} },
                            onLaunchStandard: { model.launchStandardGame(installation) },
                            onManageMods: { model.selectGameInstallation(installation, then: onManageMods) },
                            onLaunchLocal: { model.openLocalGame(installation) },
                            onRemove: {
                                installationPendingRemoval = installation
                                isShowingRemoveConfirmation = true
                            }
                        )
                        .padding(16)
                        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 16))
                    }
                }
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
        .searchable(text: $query, prompt: waypointString("library.search"))
        .onAppear { model.updateRunningGames() }
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didLaunchApplicationNotification)) { _ in
            model.updateRunningGames()
        }
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didTerminateApplicationNotification)) { _ in
            model.updateRunningGames()
        }
        .task {
            model.refreshGameInstallations()
        }
        .fileImporter(
            isPresented: $isChoosingGameFolder,
            allowedContentTypes: [.directory, .applicationBundle],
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
        .buttonStyle(.glass)
        .disabled(model.gameLibraryIsOperating || model.gameInstallationsIsLoading)
        .accessibilityHint(waypointString("library.discover_available_hint"))
    }

    private var chooseFolderButton: some View {
        Button(waypointString("library.choose_game_folder"), systemImage: "folder") {
            isChoosingGameFolder = true
        }
        .buttonStyle(.glassProminent)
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

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(waypointString("library.empty_title"), systemImage: "gamecontroller")
                .font(.title3.weight(.semibold))
            Text(waypointString("library.empty_description"))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 8)
    }
}

private struct GameInstallationRow: View {
    let installation: GameInstallation
    let isBusy: Bool
    let profiles: [ProfileSummary]
    let isRunning: Bool
    let opening: Bool
    let onSelect: () -> Void
    let onLaunchStandard: () -> Void
    let onManageMods: () -> Void
    let onLaunchLocal: () -> Void
    let onRemove: () -> Void

    private var location: URL { URL(fileURLWithPath: installation.path) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Image(nsImage: NSWorkspace.shared.icon(forFile: installation.path))
                    .resizable().scaledToFit().frame(width: 48, height: 48)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(installation.displayName).font(.headline).lineLimit(2)
                    Text(summary).font(.caption).foregroundStyle(.secondary)
                    if !installation.present {
                        Label(waypointString("library.installation_missing"), systemImage: "exclamationmark.triangle")
                            .font(.caption)
                    }
                }
                Spacer()
                Menu {
                    if !installation.isSelected { selectionButton }
                    Button(waypointString("library.reveal"), systemImage: "folder") {
                        NSWorkspace.shared.activateFileViewerSelecting([location])
                    }.disabled(!installation.present)
                    Divider()
                    removeButton
                } label: {
                    Label(waypointString("library.actions"), systemImage: "ellipsis.circle")
                }.labelStyle(.iconOnly).menuStyle(.borderlessButton).fixedSize()
            }
            if let active = profiles.first(where: \.isActive) {
                Text(waypointString("library.enabled_count", String(active.enabledCount), String(active.installedCount)))
                    .font(.caption).foregroundStyle(.secondary)
            }
            ViewThatFits(in: .horizontal) {
                HStack { cardActions }
                VStack(alignment: .leading) { cardActions }
            }
            DisclosureGroup(waypointString("library.details")) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(installation.path).textSelection(.enabled)
                    installationFacts
                    Text(waypointString("library.identity_evidence", evidenceSummary))
                }.font(.caption).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var localApp: Bundle? {
        guard installation.present, installation.source == "manual",
              location.pathExtension.lowercased() == "app" else { return nil }
        return Bundle(url: location)
    }

    private var summary: String {
        var parts = [waypointString(sourceLocalizationKey)]
        if let build = installation.providerBuildID, !build.isEmpty {
            let key = installation.source == "steam" ? "library.build_id" : "library.version"
            parts.append(waypointString(key, build))
        } else if let version = localApp?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
                  !version.isEmpty, version.utf8.count <= 256,
                  version.rangeOfCharacter(from: .controlCharacters) == nil {
            parts.append(waypointString("library.version", version))
        }
        if installation.isSelected { parts.append(waypointString("library.selected_installation")) }
        return parts.joined(separator: " · ")
    }

    @ViewBuilder private var cardActions: some View {
        if localApp?.executableURL != nil {
            if isRunning {
                Label(waypointString("library.running"), systemImage: "play.circle.fill")
                    .foregroundStyle(.green)
            } else {
                Button(waypointString(opening ? "library.starting" : "library.play"),
                       systemImage: "play.fill", action: onLaunchLocal)
                    .buttonStyle(.glassProminent).disabled(isBusy || opening)
            }
        } else if installation.isSelected && installation.standardLaunchAvailable {
            Button(waypointString("library.play_steam"), systemImage: "play.fill", action: onLaunchStandard)
                .buttonStyle(.glassProminent).disabled(isBusy)
                .accessibilityHint(waypointString("library.standard_launch_hint"))
        }
        Button(waypointString("library.manage_mods"), systemImage: "shippingbox", action: onManageMods)
            .disabled(isBusy || !installation.present)
    }

    @ViewBuilder
    private var installationFacts: some View {
        Label(
            waypointString(installation.present ? "library.installation_present" : "library.installation_missing"),
            systemImage: installation.present ? "checkmark.circle" : "exclamationmark.circle"
        )
        .foregroundStyle(.secondary)


        if let productID = installation.providerProductID {
            Label(waypointString("library.provider_product_id", productID), systemImage: "number")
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
