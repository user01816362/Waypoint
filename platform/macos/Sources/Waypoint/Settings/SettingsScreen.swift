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
                DisclosureGroup(waypointString("settings.shortcuts_heading")) {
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
            .formStyle(.columns)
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
