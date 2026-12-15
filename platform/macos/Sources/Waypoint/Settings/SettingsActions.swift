import Foundation

extension ShellModel {
    func applyAndSaveAppearance() {
        appearanceGeneration &+= 1
        appearance.applyToApplication()
        startAppearanceSaveWorkerIfNeeded()
    }

    private func startAppearanceSaveWorkerIfNeeded() {
        guard !appearanceSaveWorkerRunning,
              !settingsSaveInFlight,
              appearance != savedAppearance,
              let bridge else {
            return
        }
        appearanceSaveWorkerRunning = true
        appearanceSaveWorkerTask = Task { [weak self] in
            guard let self else { return }
            defer {
                self.appearanceSaveWorkerRunning = false
                self.appearanceSaveWorkerTask = nil
            }
            while self.appearance != self.savedAppearance && !self.settingsSaveInFlight {
                let target = self.appearance
                let errorMessage: String? = await Task.detached(priority: .userInitiated) {
                    do {
                        guard var persisted = try bridge.request(["type": "get-settings"]) as? [String: Any] else {
                            throw CoreBridgeError.invalidResponse
                        }
                        persisted["appearance"] = target.rawValue
                        _ = try bridge.request(["type": "save-settings", "settings": persisted])
                        return nil
                    } catch {
                        return error.localizedDescription
                    }
                }.value
                if let errorMessage {
                    self.statusMessage = errorMessage
                    break
                }
                self.savedAppearance = target
            }
        }
    }

    func saveSettings() {
        Task { [weak self] in
            _ = await self?.saveSettingsAsync()
        }
    }

    @discardableResult
    func saveSettingsAsync() async -> Bool {
        while let activeTask = settingsSaveTask {
            _ = await activeTask.value
        }
        if let conflict = shortcutConflict {
            statusMessage = waypointString(
                "settings.shortcut_conflict",
                navigationShortcutTitle(conflict.first),
                navigationShortcutTitle(conflict.second)
            )
            return false
        }
        settingsSaveInFlight = true
        let task = Task<Bool, Never> { @MainActor in
            defer {
                self.settingsSaveInFlight = false
                self.settingsSaveTask = nil
                self.startAppearanceSaveWorkerIfNeeded()
            }
            if let worker = self.appearanceSaveWorkerTask {
                await worker.value
            }
            if let conflict = self.shortcutConflict {
                self.statusMessage = waypointString(
                    "settings.shortcut_conflict",
                    navigationShortcutTitle(conflict.first),
                    navigationShortcutTitle(conflict.second)
                )
                return false
            }
            let selectedAppearance = self.appearance
            let selectedUpdateChannel = self.updateChannel
            let selectedLocale = self.locale
            let selectedCheckForUpdates = self.checkForUpdates
            let selectedDownloadUpdates = selectedCheckForUpdates && self.downloadUpdates
            let selectedShortcuts = self.shortcuts
            let settings: [String: Any] = [
                "schema_version": 2,
                "appearance": selectedAppearance.rawValue,
                "locale": selectedLocale,
                "update_channel": selectedUpdateChannel,
                "check_for_updates_on_start": selectedCheckForUpdates,
                "download_updates_automatically": selectedDownloadUpdates,
                "shortcuts": selectedShortcuts.mapValues { ["key": $0.key, "modifiers": $0.modifiers] },
            ]
            let saved = await self.performAsync(
                ["type": "save-settings", "settings": settings],
                success: waypointString("status.settings_saved")
            )
            if saved {
                self.savedAppearance = selectedAppearance
                self.savedUpdateChannel = selectedUpdateChannel
                self.savedLocale = selectedLocale
                self.savedCheckForUpdates = selectedCheckForUpdates
                self.savedDownloadUpdates = selectedDownloadUpdates
                self.savedShortcuts = selectedShortcuts
                self.appearance.applyToApplication()
            }
            return saved
        }
        settingsSaveTask = task
        return await task.value
    }

    var shortcutConflict: (first: String, second: String)? {
        var assigned: [String: String] = [:]
        for (action, shortcut) in shortcuts.sorted(by: { $0.key < $1.key }) {
            let signature = "\(shortcut.modifiers.sorted().joined(separator: "+")):\(shortcut.key.lowercased())"
            if let previous = assigned[signature] {
                return (previous, action)
            }
            assigned[signature] = action
        }
        return nil
    }

    func setNavigationShortcut(_ action: String, key: String) {
        if key.isEmpty {
            shortcuts.removeValue(forKey: action)
        } else {
            let modifiers = shortcuts[action]?.modifiers ?? Self.defaultShortcutModifiers
            shortcuts[action] = ShortcutPreference(key: key, modifiers: modifiers)
        }
    }

    private static var defaultShortcutModifiers: [String] {
        ["super"]
    }

    nonisolated static func shortcutPreferences(from value: Any?) -> [String: ShortcutPreference] {
        guard let raw = value as? [String: [String: Any]] else { return [:] }
        return raw.compactMapValues { item in
            guard let key = item["key"] as? String,
                  let modifiers = item["modifiers"] as? [String] else {
                return nil
            }
            return ShortcutPreference(key: key, modifiers: modifiers)
        }
    }

    func checkAppUpdateManually() {
        checkAppUpdate(saveCurrentSettings: true, allowAutomaticStaging: false)
    }

    func stageAppUpdate(_ update: AvailableAppUpdate) {
        stageAppUpdate(update, automatically: false)
    }

    func retryAutomaticAppUpdateStage(_ update: AvailableAppUpdate) {
        guard savedDownloadUpdates else { return }
        stageAppUpdate(update, automatically: true)
    }

    func stageAppUpdate(_ update: AvailableAppUpdate, automatically: Bool) {
        guard !appUpdateCheckInProgress, !appUpdateStageInProgress else { return }
        guard !automatically || savedDownloadUpdates else { return }
        guard update.channel == updateChannel else {
            appUpdateStatusMessage = waypointString("settings.update_channel_changed")
            return
        }
        guard let bridge else {
            appUpdateErrorMessage = waypointString("error.manager_unavailable")
            appUpdateStatusMessage = waypointString("settings.update_stage_failed")
            return
        }
        appUpdateStageInProgress = true
        appUpdateErrorMessage = nil
        appUpdateStatusMessage = waypointString(
            automatically ? "settings.update_auto_staging" : "settings.update_staging",
            update.tag
        )
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return AppUpdateTaskResult.staged(try bridge.stageAppUpdate(for: update))
                } catch {
                    return AppUpdateTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.appUpdateStageInProgress = false
            switch result {
            case .staged(let staged):
                self.stagedAppUpdate = staged
                self.appUpdateStatusMessage = waypointString("settings.update_staged", staged.tag)
                self.appUpdateErrorMessage = nil
                self.refreshStagedUpdates()
            case .failure(let message):
                self.appUpdateStatusMessage = waypointString("settings.update_stage_failed")
                self.appUpdateErrorMessage = message
            case .checked(_):
                self.appUpdateStatusMessage = waypointString("error.invalid_response")
                self.appUpdateErrorMessage = waypointString("error.invalid_response")
            }
            self.refreshActivity()
        }
    }

    func checkAppUpdate(saveCurrentSettings: Bool, allowAutomaticStaging: Bool) {
        guard !appUpdateCheckInProgress, !appUpdateStageInProgress else { return }
        guard let bridge else {
            appUpdateStatusMessage = waypointString("settings.update_check_failed")
            appUpdateErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        appUpdateCheckInProgress = true
        appUpdateErrorMessage = nil
        availableAppUpdate = nil
        appUpdateFoundByManualCheck = false
        appUpdateStatusMessage = waypointString("settings.update_checking")
        Task {
            if saveCurrentSettings {
                let saved = await self.saveSettingsAsync()
                if !saved {
                    self.appUpdateCheckInProgress = false
                    self.appUpdateStatusMessage = waypointString("settings.update_settings_save_failed")
                    self.appUpdateErrorMessage = self.statusMessage
                    return
                }
            }
            let result = await Task.detached(priority: .utility) {
                do {
                    return AppUpdateTaskResult.checked(try bridge.checkAppUpdate())
                } catch {
                    return AppUpdateTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.appUpdateCheckInProgress = false
            switch result {
            case .checked(.upToDate(let channel)):
                guard channel == self.updateChannel else {
                    self.appUpdateStatusMessage = waypointString("settings.update_channel_changed")
                    self.appUpdateErrorMessage = nil
                    self.refreshActivity()
                    return
                }
                let channelKey = channel == "nightly"
                    ? "settings.update_channel_nightly"
                    : "settings.update_channel_stable"
                self.appUpdateStatusMessage = waypointString("settings.update_up_to_date", waypointString(channelKey))
            case .checked(.available(let update)):
                guard update.channel == self.updateChannel else {
                    self.appUpdateStatusMessage = waypointString("settings.update_channel_changed")
                    self.appUpdateErrorMessage = nil
                    self.refreshActivity()
                    return
                }
                self.availableAppUpdate = update
                self.appUpdateFoundByManualCheck = !allowAutomaticStaging
                self.appUpdateStatusMessage = waypointString("settings.update_available", update.tag)
                if allowAutomaticStaging && self.savedDownloadUpdates && self.stagedAppUpdate?.tag != update.tag {
                    self.stageAppUpdate(update, automatically: true)
                }
            case .failure(let message):
                self.appUpdateStatusMessage = waypointString("settings.update_check_failed")
                self.appUpdateErrorMessage = message
            case .staged(_):
                self.appUpdateStatusMessage = waypointString("error.invalid_response")
                self.appUpdateErrorMessage = waypointString("error.invalid_response")
            }
            self.refreshActivity()
        }
    }
}
