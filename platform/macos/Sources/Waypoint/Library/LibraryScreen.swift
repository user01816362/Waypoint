import AppKit
import Combine
import SwiftUI
import UniformTypeIdentifiers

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
    @State private var installationPendingRemoval: GameInstallation?

    private var results: [GameInstallation] {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !term.isEmpty else { return model.gameInstallations }
        return model.gameInstallations.filter {
            $0.displayName.localizedStandardContains(term) || $0.path.localizedStandardContains(term)
        }
    }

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
                    }
                    .labelStyle(.iconOnly)
                    .fixedSize()
                }
            }

            if model.gameInstallationsIsLoading && model.gameInstallations.isEmpty {
                ProgressView(waypointString("library.loading_installations"))
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else if model.gameInstallations.isEmpty {
                EmptyGameLibrary()
            } else if results.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 320), spacing: 16)], spacing: 16) {
                    ForEach(results) { installation in
                        let target = model.profileTarget(for: installation)
                        let activeProfile = model.profiles.first { $0.isActive && $0.target == target }
                        let metadata = model.cachedMetadata(for: installation)
                        let normalizedPath = metadata?.standardizedPath ?? model.standardizedPath(for: installation.path)
                        GameInstallationCard(
                            model: model,
                            installation: installation,
                            icon: model.installationIcon(for: installation),
                            localVersion: metadata?.localVersion,
                            canLaunchLocalApp: metadata?.canLaunchLocalApp ?? false,
                            isBusy: model.gameLibraryIsOperating,
                            activeProfileName: activeProfile?.name,
                            enabledModCount: activeProfile?.enabledCount ?? 0,
                            installedModCount: activeProfile?.installedCount ?? 0,
                            isRunning: model.runningBundles.contains(normalizedPath),
                            opening: model.openingBundles.contains(normalizedPath),
                            onSelect: { model.selectGameInstallation(installation) {} },
                            onLaunchStandard: { model.selectAndLaunchStandardGame(installation) },
                            onManageMods: { model.selectGameInstallation(installation) { onManageMods() } },
                            onLaunchLocal: { model.openLocalGame(installation) },
                            onRemove: { installationPendingRemoval = installation }
                        )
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
            model.loadGameInstallationsIfNeeded()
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
            item: $installationPendingRemoval,
            titleVisibility: .visible
        ) { installation in
            Button(waypointString("library.remove_from_library"), role: .destructive) {
                model.removeGameInstallation(installation)
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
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
        .buttonStyle(.glass)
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

private struct GameInstallationCard: View {
    let model: ShellModel
    let installation: GameInstallation
    let icon: NSImage?
    let localVersion: String?
    let canLaunchLocalApp: Bool
    let isBusy: Bool
    let activeProfileName: String?
    let enabledModCount: Int
    let installedModCount: Int
    let isRunning: Bool
    let opening: Bool
    let onSelect: () -> Void
    let onLaunchStandard: () -> Void
    let onManageMods: () -> Void
    let onLaunchLocal: () -> Void
    let onRemove: () -> Void

    @State private var showingDetails = false

    private var location: URL { URL(fileURLWithPath: installation.path) }

    private var hasPlayAction: Bool {
        canLaunchLocalApp || installation.standardLaunchAvailable
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            // Element 1: Header (44px icon + bold title + at most 1 status pill + info & more buttons)
            // Element 2: 1-line muted subtitle directly beneath title
            HStack(alignment: .top, spacing: 12) {
                GameIconView(icon: icon)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .center, spacing: 6) {
                        Text(installation.displayName)
                            .font(.headline.weight(.bold))
                            .lineLimit(1)
                        if !installation.present {
                            Text(waypointString("library.missing_badge"))
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.orange)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background {
                                    Capsule().fill(Color.orange.opacity(0.16))
                                }
                        } else if installation.isSelected {
                            Text(waypointString("library.active_badge"))
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(Color.accentColor)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background {
                                    Capsule().fill(Color.accentColor.opacity(0.16))
                                }
                        }
                    }
                    Text(summary)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 4)
                HStack(spacing: 4) {
                    Button {
                        showingDetails.toggle()
                    } label: {
                        Image(systemName: "info.circle")
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .help(waypointString("library.details_help"))
                    .accessibilityLabel(waypointString("library.details"))
                    .popover(isPresented: $showingDetails, arrowEdge: .trailing) {
                        InstallationDetailsPopover(
                            model: model,
                            installation: installation,
                            localVersion: localVersion,
                            location: location
                        )
                    }

                    Menu {
                        Button(waypointString("library.details"), systemImage: "info.circle") {
                            showingDetails = true
                        }
                        Button(waypointString("library.launch_options_action"), systemImage: "terminal") {
                            model.openLaunchOptions(for: installation)
                        }
                        .disabled(!installation.present)
                        Button(waypointString("library.reveal"), systemImage: "folder") {
                            NSWorkspace.shared.activateFileViewerSelecting([location])
                        }
                        .disabled(!installation.present)
                        if !installation.isSelected {
                            Button(waypointString("library.use_installation"), systemImage: "arrow.right.circle") {
                                onSelect()
                            }
                            .disabled(isBusy || !installation.present)
                        }
                        Divider()
                        Button(waypointString("library.remove_from_library"), systemImage: "trash", role: .destructive, action: onRemove)
                            .disabled(isBusy)
                    } label: {
                        Image(systemName: "ellipsis")
                            .frame(width: 22, height: 22)
                            .contentShape(Rectangle())
                    }
                    .menuStyle(.button)
                    .buttonStyle(.borderless)
                    .fixedSize()
                    .accessibilityLabel(waypointString("library.actions"))
                    .help(waypointString("library.actions"))
                }
            }

            // Element 3: 1 compact preset pill
            HStack(spacing: 6) {
                Image(systemName: "person.crop.square")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                if let activeProfileName {
                    Text(waypointString(
                        "library.preset_pill",
                        activeProfileName,
                        String(enabledModCount),
                        String(installedModCount)
                    ))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                } else {
                    Text(waypointString("library.no_active_profile"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background {
                Capsule().fill(.separator.opacity(0.18))
            }

            Spacer(minLength: 0)

            // Element 4: Footer (Play + Manage)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { cardActions }
                VStack(alignment: .leading, spacing: 8) { cardActions }
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background {
            ZStack {
                RoundedRectangle(cornerRadius: 14)
                    .fill(.background.secondary)
                if installation.isSelected {
                    RoundedRectangle(cornerRadius: 14)
                        .fill(Color.accentColor.opacity(0.08))
                }
            }
        }
        .overlay {
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(
                    installation.isSelected
                        ? AnyShapeStyle(Color.accentColor)
                        : AnyShapeStyle(SeparatorShapeStyle.separator.opacity(0.45)),
                    lineWidth: installation.isSelected ? 1.5 : 1
                )
                .allowsHitTesting(false)
        }
        .contentShape(RoundedRectangle(cornerRadius: 14))
        .onTapGesture {
            if installation.present && !installation.isSelected && !isBusy {
                onSelect()
            }
        }
    }

    private var summary: String {
        var parts = [waypointString(sourceLocalizationKey(for: installation.source))]
        if let build = installation.providerBuildID, !build.isEmpty {
            let key = installation.source == "steam" ? "library.build_id" : "library.version"
            parts.append(waypointString(key, build))
        } else if let localVersion, !localVersion.isEmpty {
            parts.append(waypointString("library.version", localVersion))
        }
        return parts.joined(separator: " · ")
    }

    @ViewBuilder
    private var cardActions: some View {
        if canLaunchLocalApp {
            if isRunning {
                Label(waypointString("library.running"), systemImage: "play.circle.fill")
                    .font(.callout.weight(.medium))
                    .foregroundStyle(.green)
            } else {
                Button(
                    waypointString(opening ? "library.starting" : "library.play"),
                    systemImage: "play.fill",
                    action: onLaunchLocal
                )
                .buttonStyle(.glassProminent)
                .disabled(isBusy || opening)
            }
        } else if installation.standardLaunchAvailable {
            Button(waypointString("library.play"), systemImage: "play.fill", action: onLaunchStandard)
                .buttonStyle(.glassProminent)
                .disabled(isBusy || !installation.present)
                .accessibilityHint(waypointString("library.standard_launch_hint"))
        }

        if hasPlayAction {
            Button(waypointString("library.manage_short"), systemImage: "shippingbox", action: onManageMods)
                .buttonStyle(.glass)
                .disabled(isBusy || !installation.present)
        } else {
            Button(waypointString("library.manage_short"), systemImage: "shippingbox", action: onManageMods)
                .buttonStyle(.glassProminent)
                .disabled(isBusy || !installation.present)
        }
    }
}

private struct GameIconView: View {
    let icon: NSImage?

    var body: some View {
        if let icon {
            Image(nsImage: icon)
                .resizable()
                .scaledToFit()
                .frame(width: 44, height: 44)
                .accessibilityHidden(true)
        } else {
            Image(systemName: "gamecontroller")
                .font(.title2)
                .foregroundStyle(.secondary)
                .frame(width: 44, height: 44)
                .accessibilityHidden(true)
        }
    }
}

private struct InstallationDetailsPopover: View {
    let model: ShellModel
    let installation: GameInstallation
    let localVersion: String?
    let location: URL

    @State private var isInspectingRuntime = false
    @State private var runtimeInspection: GameRuntimeInspection?
    @State private var runtimeError: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(installation.displayName)
                        .font(.headline)
                    Spacer(minLength: 8)
                    if installation.present {
                        Button(waypointString("library.reveal"), systemImage: "folder") {
                            NSWorkspace.shared.activateFileViewerSelecting([location])
                        }
                        .buttonStyle(.glass)
                        .controlSize(.small)
                    }
                }

                Divider()

                VStack(alignment: .leading, spacing: 8) {
                    Text(waypointString("library.runtime_section"))
                        .font(.subheadline.weight(.semibold))

                    if !installation.present {
                        Label(waypointString("library.installation_missing"), systemImage: "exclamationmark.triangle")
                            .font(.caption)
                            .foregroundStyle(.orange)
                    } else if isInspectingRuntime {
                        HStack(spacing: 8) {
                            ProgressView()
                                .controlSize(.small)
                            Text(waypointString("library.runtime_inspecting"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    } else if let runtimeError {
                        Label(runtimeError, systemImage: "exclamationmark.triangle")
                            .font(.caption)
                            .foregroundStyle(.orange)
                            .fixedSize(horizontal: false, vertical: true)
                    } else if let inspection = runtimeInspection {
                        LabeledContent(
                            waypointString("library.runtime_engine"),
                            value: inspection.engineDisplayName
                        )
                        LabeledContent(
                            waypointString("library.runtime_label"),
                            value: inspection.runtimeDisplayName
                        )
                        LabeledContent(
                            waypointString("library.runtime_architectures"),
                            value: inspection.formattedArchitectures
                        )
                        LabeledContent(
                            waypointString("library.runtime_environment"),
                            value: inspection.environmentDisplayName
                        )
                        LabeledContent(
                            waypointString("library.runtime_loaders"),
                            value: inspection.formattedLoaders
                        )
                        if let executable = inspection.primaryExecutable {
                            LabeledContent(waypointString("library.runtime_executable")) {
                                Text(executable)
                                    .font(.caption.monospaced())
                                    .textSelection(.enabled)
                                    .multilineTextAlignment(.trailing)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }
                .font(.callout)

                Divider()

                VStack(alignment: .leading, spacing: 8) {
                    LabeledContent(
                        waypointString("library.compatibility_label"),
                        value: waypointString(compatibilityLocalizationKey(for: installation.compatibilityStatus))
                    )

                    LabeledContent(
                        waypointString("library.source_label"),
                        value: waypointString(sourceLocalizationKey(for: installation.source))
                    )

                    if let productID = installation.providerProductID {
                        LabeledContent(
                            waypointString("library.evidence_provider_product_id"),
                            value: productID
                        )
                    }

                    if let build = installation.providerBuildID, !build.isEmpty {
                        let key = installation.source == "steam" ? "library.build_id" : "library.version"
                        LabeledContent(waypointString("mods.local_package_version"), value: waypointString(key, build))
                    } else if let localVersion, !localVersion.isEmpty {
                        LabeledContent(waypointString("mods.local_package_version"), value: localVersion)
                    }

                    LabeledContent(
                        waypointString("library.identity_label"),
                        value: waypointString(identityStatusLocalizationKey(for: installation.identityStatus))
                    )

                    LabeledContent(waypointString("library.path_label")) {
                        Text(installation.path)
                            .font(.caption.monospaced())
                            .textSelection(.enabled)
                            .multilineTextAlignment(.trailing)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    Text(waypointString("library.identity_evidence", evidenceSummary))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)

                    if let inspection = runtimeInspection, !inspection.evidence.isEmpty {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(waypointString("library.runtime_evidence_heading"))
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                            ForEach(inspection.evidence, id: \.self) { note in
                                Text(verbatim: "• \(note)")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                        .padding(.top, 2)
                    }
                }
                .font(.callout)
            }
            .padding(16)
        }
        .frame(minWidth: 400, maxWidth: 400, maxHeight: 520)
        .task(id: installation.id) {
            guard installation.present else { return }
            isInspectingRuntime = true
            runtimeError = nil
            do {
                let response = try await model.inspectGameRuntime(installationID: installation.id)
                guard !Task.isCancelled else { return }
                runtimeInspection = response.inspection
            } catch {
                guard !Task.isCancelled else { return }
                runtimeError = error.localizedDescription
            }
            isInspectingRuntime = false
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

private func sourceLocalizationKey(for source: String) -> String {
    switch source {
    case "steam": "library.source_steam"
    case "heroic-epic": "library.source_heroic_epic"
    case "heroic-gog": "library.source_heroic_gog"
    case "epic-launcher": "library.source_epic_launcher"
    case "manual": "library.source_manual"
    default: "library.source_provider"
    }
}

private func compatibilityLocalizationKey(for status: String) -> String {
    switch status {
    case "runtime-verified": "library.compatibility_runtime_verified"
    case "unsupported": "library.compatibility_unsupported"
    default: "library.compatibility_unverified"
    }
}

private func identityStatusLocalizationKey(for status: String) -> String {
    switch status {
    case "provider-reported": "library.identity_provider_reported"
    case "game-validated": "library.identity_game_validated"
    default: "library.identity_unidentified"
    }
}
