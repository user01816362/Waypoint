import Foundation

extension ShellModel {
    @discardableResult
    func saveSettings() -> Bool {
        if let conflict = shortcutConflict {
            statusMessage = waypointString(
                "settings.shortcut_conflict",
                navigationShortcutTitle(conflict.first),
                navigationShortcutTitle(conflict.second)
            )
            return false
        }
        let settings: [String: Any] = [
            "schema_version": 2,
            "appearance": appearance.rawValue,
            "locale": locale,
            "update_channel": updateChannel,
            "check_for_updates_on_start": checkForUpdates,
            "download_updates_automatically": downloadUpdates,
            "shortcuts": shortcuts.mapValues { ["key": $0.key, "modifiers": $0.modifiers] },
        ]
        let saved = perform(["type": "save-settings", "settings": settings], success: waypointString("status.settings_saved"))
        if saved {
            savedDownloadUpdates = downloadUpdates
        }
        return saved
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

    static func shortcutPreferences(from value: Any?) -> [String: ShortcutPreference] {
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
        if saveCurrentSettings && !saveSettings() {
            appUpdateStatusMessage = waypointString("settings.update_settings_save_failed")
            appUpdateErrorMessage = statusMessage
            return
        }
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
