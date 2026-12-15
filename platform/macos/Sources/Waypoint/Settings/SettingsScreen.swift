import SwiftUI

private func appearanceLabel(_ preference: AppearancePreference) -> String {
    switch preference {
    case .system: waypointString("settings.appearance_system")
    case .light: waypointString("settings.appearance_light")
    case .dark: waypointString("settings.appearance_dark")
    }
}

func updateChannelLabel(_ channel: String) -> String {
    switch channel {
    case "nightly": waypointString("settings.update_channel_nightly")
    case "stable": waypointString("settings.update_channel_stable")
    default: channel
    }
}

func updateSignatureLabel(_ status: String) -> String {
    switch status {
    case "unsigned": waypointString("settings.update_signature_unsigned")
    default: status
    }
}

func updateIntegrityLabel(_ status: String) -> String {
    switch status {
    case "sha256-verified": waypointString("settings.update_integrity_verified")
    default: status
    }
}

struct SettingsScreen: View {
    @Bindable var model: ShellModel
    let onPreviewDiagnostics: () -> Void
    let onSaveDiagnostics: () -> Void
    @State private var updatePendingStage: AvailableAppUpdate?
    @State private var showingPruneConfirmation = false

    private var formattedReclaimableBytes: String {
        let bytes = model.unusedPackagesSnapshot?.totalReclaimableBytes ?? 0
        return ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }

    private var formattedStoredBytes: String {
        let bytes = model.unusedPackagesSnapshot?.totalStoredBytes ?? 0
        return ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }

    var body: some View {
        PageScaffold(title: waypointString("navigation.settings"), subtitle: waypointString("settings.subtitle")) {
            VStack(alignment: .leading, spacing: 18) {
                Picker(waypointString("navigation.settings"), selection: $model.selectedSettingsTab) {
                    Text(waypointString("settings.tab_general")).tag(SettingsTab.general)
                    Text(waypointString("settings.tab_updates")).tag(SettingsTab.updates)
                    Text(waypointString("settings.tab_shortcuts")).tag(SettingsTab.shortcuts)
                    if model.packageRecoveryOperations.isEmpty {
                        Text(waypointString("settings.tab_diagnostics")).tag(SettingsTab.diagnostics)
                    } else {
                        Text(waypointString(
                            "settings.tab_diagnostics_badge",
                            model.packageRecoveryOperations.count.formatted()
                        ))
                        .tag(SettingsTab.diagnostics)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()

                switch model.selectedSettingsTab {
                case .general:
                    generalSection
                case .updates:
                    updatesSection
                case .shortcuts:
                    shortcutsSection
                case .diagnostics:
                    DiagnosticsRecoveryPanel(
                        model: model,
                        onPreview: onPreviewDiagnostics,
                        onSave: onSaveDiagnostics
                    )
                }

                if !model.statusMessage.isEmpty {
                    Label(model.statusMessage, systemImage: "info.circle")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
        }
        .confirmationDialog(
            waypointString("settings.stage_confirmation_title", updatePendingStage?.tag ?? ""),
            item: $updatePendingStage,
            titleVisibility: .visible
        ) { update in
            Button(waypointString("settings.stage_update_confirm"), systemImage: "square.and.arrow.down") {
                model.stageAppUpdate(update)
            }
            .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
            Text(waypointString("settings.stage_confirmation_message"))
        }
        .confirmationDialog(
            waypointString(
                "settings.storage_prune_confirm_title",
                (model.unusedPackagesSnapshot?.packages.count ?? 0).formatted(),
                formattedReclaimableBytes
            ),
            isPresented: $showingPruneConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("settings.storage_prune_confirm_action"), role: .destructive) {
                model.pruneUnusedPackages()
            }
            .disabled(model.unusedPackagesIsPruning)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("settings.storage_prune_confirm_message"))
        }
    }

    private var generalSection: some View {
        VStack(alignment: .leading, spacing: 18) {
            Form {
                Section(waypointString("settings.appearance")) {
                    Picker(waypointString("settings.color_scheme"), selection: $model.appearance) {
                        ForEach(AppearancePreference.allCases) { preference in
                            Text(appearanceLabel(preference)).tag(preference)
                        }
                    }
                    .onChange(of: model.appearance) { _, _ in
                        model.applyAndSaveAppearance()
                    }
                }
            }
            .formStyle(.columns)

            storageCleanupSection

            Text(waypointString("settings.system_accessibility"))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private var storageCleanupSection: some View {
        GroupBox(waypointString("settings.storage_heading")) {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("settings.storage_description"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                if let snapshot = model.unusedPackagesSnapshot {
                    HStack(spacing: 16) {
                        LabeledContent(
                            waypointString("settings.storage_total_stored"),
                            value: waypointString(
                                "settings.storage_count_and_size",
                                snapshot.totalStoredCount.formatted(),
                                formattedStoredBytes
                            )
                        )
                        Spacer(minLength: 12)
                        LabeledContent(
                            waypointString("settings.storage_reclaimable"),
                            value: formattedReclaimableBytes
                        )
                    }
                    .font(.callout.monospacedDigit())
                }

                Toggle(
                    waypointString("settings.storage_include_history"),
                    isOn: $model.includeHistoryRetainedUnused
                )
                .toggleStyle(.checkbox)
                .controlSize(.small)
                .disabled(model.unusedPackagesIsLoading || model.unusedPackagesIsPruning)
                .onChange(of: model.includeHistoryRetainedUnused) { _, _ in
                    let hadSnapshot = model.unusedPackagesSnapshot != nil
                    model.unusedPackagesSnapshot = nil
                    model.storageCleanupStatusMessage = ""
                    model.storageCleanupErrorMessage = nil
                    if hadSnapshot {
                        model.scanUnusedPackages()
                    }
                }

                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) {
                        storageActionButtons
                        Spacer(minLength: 0)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        storageActionButtons
                    }
                }

                if model.unusedPackagesIsLoading || model.unusedPackagesIsPruning {
                    ProgressView(model.storageCleanupStatusMessage)
                        .controlSize(.small)
                } else if !model.storageCleanupStatusMessage.isEmpty {
                    Label(model.storageCleanupStatusMessage, systemImage: "checkmark.circle")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if let error = model.storageCleanupErrorMessage {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if let snapshot = model.unusedPackagesSnapshot, !snapshot.packages.isEmpty {
                    DisclosureGroup(waypointString("settings.storage_unused_list", snapshot.packages.count.formatted())) {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(snapshot.packages) { pkg in
                                HStack(spacing: 8) {
                                    Text(verbatim: "\(pkg.packageID) · v\(pkg.version)")
                                        .font(.caption.monospaced())
                                        .lineLimit(1)
                                    if pkg.retainedForHistory {
                                        Text(waypointString("settings.storage_history_badge"))
                                            .font(.caption2.weight(.semibold))
                                            .foregroundStyle(.orange)
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 1)
                                            .background {
                                                Capsule().fill(Color.orange.opacity(0.14))
                                            }
                                    }
                                    Spacer(minLength: 8)
                                    Text(ByteCountFormatter.string(
                                        fromByteCount: Int64(clamping: pkg.totalBytes),
                                        countStyle: .file
                                    ))
                                    .font(.caption.monospacedDigit())
                                    .foregroundStyle(.secondary)
                                }
                            }
                        }
                        .padding(.top, 6)
                    }
                    .font(.callout)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private var storageActionButtons: some View {
        Button(waypointString("settings.storage_scan"), systemImage: "magnifyingglass") {
            model.scanUnusedPackages()
        }
        .buttonStyle(.glass)
        .disabled(model.unusedPackagesIsLoading || model.unusedPackagesIsPruning)

        let canPrune = !(model.unusedPackagesSnapshot?.packages.isEmpty ?? true)
            && !model.unusedPackagesIsLoading
            && !model.unusedPackagesIsPruning

        Button(
            waypointString("settings.storage_prune_action"),
            systemImage: "trash",
            role: .destructive
        ) {
            showingPruneConfirmation = true
        }
        .buttonStyle(.glass)
        .disabled(!canPrune)
    }

    private var updatesSection: some View {
        VStack(alignment: .leading, spacing: 16) {
            Form {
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
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if model.downloadUpdates != model.automaticUpdateStagingEnabled {
                        Text(waypointString("settings.automatic_update_staging_unsaved"))
                            .font(.caption)
                            .foregroundStyle(.orange)
                    }
                }
                .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)
            }
            .formStyle(.columns)

            HStack(spacing: 10) {
                Button(waypointString("settings.save"), systemImage: "square.and.arrow.down") {
                    model.saveSettings()
                }
                .buttonStyle(.glassProminent)
                .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)

                Button(waypointString("settings.check_for_updates"), systemImage: "arrow.clockwise") {
                    model.checkAppUpdateManually()
                }
                .buttonStyle(.glass)
                .disabled(model.appUpdateCheckInProgress || model.appUpdateStageInProgress)

                if model.appUpdateCheckInProgress || model.appUpdateStageInProgress {
                    ProgressView()
                        .controlSize(.small)
                        .accessibilityLabel(model.appUpdateStatusMessage)
                }
            }

            if !model.appUpdateStatusMessage.isEmpty || model.availableAppUpdate != nil || model.stagedAppUpdate != nil {
                GroupBox(waypointString("settings.update_status_heading")) {
                    VStack(alignment: .leading, spacing: 12) {
                        if !model.appUpdateStatusMessage.isEmpty {
                            Label(model.appUpdateStatusMessage, systemImage: model.appUpdateStatusSymbol)
                                .foregroundStyle(model.appUpdateErrorMessage == nil ? Color.primary : Color.orange)
                                .textSelection(.enabled)
                        }

                        if let error = model.appUpdateErrorMessage {
                            Text(error)
                                .font(.callout)
                                .textSelection(.enabled)
                        }

                        if let update = model.availableAppUpdate {
                            AppUpdateDetailsView(update: update)
                            if !model.automaticUpdateStagingEnabled || model.appUpdateFoundByManualCheck {
                                Button(waypointString("settings.stage_update"), systemImage: "square.and.arrow.down") {
                                    updatePendingStage = update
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
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }

                        if let staged = model.stagedAppUpdate {
                            StagedAppUpdateView(update: staged)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }

            stagedUpdateRecoverySection
        }
        .task {
            model.refreshStagedUpdates()
        }
    }

    @ViewBuilder
    private var stagedUpdateRecoverySection: some View {
        if !model.stagedUpdateTags.isEmpty
            || !model.stagedUpdateRecoveryMessage.isEmpty
            || model.stagedUpdateRecoveryError != nil {
            GroupBox(waypointString("settings.staged_recovery_heading")) {
                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        Text(waypointString("settings.staged_recovery_description"))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 8)
                        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") {
                            model.refreshStagedUpdates()
                        }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(model.stagedUpdatesIsLoading || model.stagedUpdateRecoveryInProgress)
                    }

                    ForEach(model.stagedUpdateTags, id: \.self) { tag in
                        HStack(spacing: 10) {
                            Label(tag, systemImage: "shippingbox")
                                .font(.callout.monospaced())
                            Spacer(minLength: 8)
                            Button(waypointString("settings.staged_recovery_action"), systemImage: "checkmark.shield") {
                                model.recoverStagedUpdate(tag: tag)
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(model.stagedUpdateRecoveryInProgress)
                        }
                    }

                    if model.stagedUpdateRecoveryInProgress {
                        ProgressView(model.stagedUpdateRecoveryMessage)
                            .controlSize(.small)
                    } else if !model.stagedUpdateRecoveryMessage.isEmpty {
                        Label(model.stagedUpdateRecoveryMessage, systemImage: "checkmark.circle")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    if let error = model.stagedUpdateRecoveryError {
                        Label(error, systemImage: "exclamationmark.triangle")
                            .font(.callout)
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private var shortcutsSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            GroupBox(waypointString("settings.shortcuts_heading")) {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(NavigationShortcutAction.allCases) { action in
                        HStack {
                            Text(action.title)
                            Spacer(minLength: 12)
                            Text(navigationShortcutHint(model.shortcuts[action.id]))
                                .monospaced()
                                .foregroundStyle(.secondary)
                            Picker(
                                action.title,
                                selection: $model[navigationShortcutKey: action.id]
                            ) {
                                Text(waypointString("settings.shortcuts.none")).tag("")
                                ForEach(1...9, id: \.self) { number in
                                    Text(String(number)).tag(String(number))
                                }
                            }
                            .labelsHidden()
                            .fixedSize()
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
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            Button(waypointString("settings.save"), systemImage: "square.and.arrow.down") {
                model.saveSettings()
            }
            .buttonStyle(.glassProminent)
            .disabled(model.shortcutConflict != nil)
        }
    }
}
