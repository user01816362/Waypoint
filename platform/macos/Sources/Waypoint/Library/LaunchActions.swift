import Foundation
import AppKit

extension ShellModel {
    func updateRunningGames() {
        runningBundles = Set(NSWorkspace.shared.runningApplications.compactMap { app -> String? in
            guard !app.isTerminated else { return nil }
            return app.bundleURL?.standardizedFileURL.path
        })
    }

    func openLocalGame(_ installation: GameInstallation) {
        let url = URL(fileURLWithPath: installation.path).standardizedFileURL
        updateRunningGames()
        guard installation.present, installation.source == "manual",
              url.pathExtension.lowercased() == "app", Bundle(url: url)?.executableURL != nil,
              !runningBundles.contains(url.path), openingBundles.insert(url.path).inserted else { return }
        gameLibraryErrorMessage = nil
        Task {
            defer { openingBundles.remove(url.path) }
            do {
                let app = try await NSWorkspace.shared.openApplication(at: url, configuration: .init())
                updateRunningGames()
                if !app.isTerminated, app.bundleURL?.standardizedFileURL.path == url.path {
                    runningBundles.insert(url.path)
                }
            } catch { reportGameLibraryError(error.localizedDescription) }
        }
    }

    func selectGameInstallation(_ installation: GameInstallation, then completion: @escaping () -> Void) {
        if installation.isSelected {
            completion()
            return
        }
        guard !installation.isSelected,
              !gameInstallationsIsLoading,
              !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.selecting_installation", installation.displayName)
        gameLibraryErrorMessage = nil
        let installationID = installation.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    try bridge.selectGameInstallation(id: installationID)
                    return GameLibraryTaskResult.selected(try bridge.listGameInstallations())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
            if case .selected(let rows) = result,
               rows.contains(where: { $0.id == installationID && $0.isSelected && $0.present }) {
                completion()
            }
        }
    }

    func removeGameInstallation(_ installation: GameInstallation) {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.removing_installation", installation.displayName)
        gameLibraryErrorMessage = nil
        let installationID = installation.id
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    try bridge.removeGameInstallation(id: installationID)
                    return GameLibraryTaskResult.removed(try bridge.listGameInstallations())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }

    func launchStandardGame(_ installation: GameInstallation) {
        guard installation.present,
              installation.isSelected,
              installation.standardLaunchAvailable,
              !gameInstallationsIsLoading,
              !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.standard_launch_handoff_in_progress")
        gameLibraryErrorMessage = nil
        let installationID = installation.id
        Task {
            let routeResult = await Task.detached(priority: .utility) {
                do {
                    return StandardLaunchTaskResult.route(
                        try bridge.standardLaunchRoute(installationID: installationID)
                    )
                } catch {
                    return StandardLaunchTaskResult.failure(error.localizedDescription)
                }
            }.value

            guard case .route(let route) = routeResult else {
                if case .failure(let message) = routeResult {
                    self.gameLibraryIsOperating = false
                    self.gameLibraryStatusMessage = ""
                    self.gameLibraryErrorMessage = message
                }
                return
            }

            let handedOff = NSWorkspace.shared.open(route.uri)
            let recordResult = await Task.detached(priority: .utility) {
                do {
                    try bridge.recordStandardLaunchHandoff(
                        installationID: route.installationID,
                        handedOff: handedOff
                    )
                    return StandardLaunchRecordResult.recorded
                } catch {
                    return StandardLaunchRecordResult.failure(error.localizedDescription)
                }
            }.value

            self.gameLibraryIsOperating = false
            switch recordResult {
            case .recorded:
                self.gameLibraryStatusMessage = waypointString(
                    handedOff ? "library.standard_launch_handed_off" : "library.standard_launch_handoff_failed"
                )
                self.gameLibraryErrorMessage = nil
            case .failure(let message):
                self.gameLibraryStatusMessage = waypointString(
                    handedOff ? "library.standard_launch_handed_off" : "library.standard_launch_handoff_failed"
                )
                self.gameLibraryErrorMessage = message
            }
        }
    }

    func finishGameLibraryTask(_ result: GameLibraryTaskResult) {
        let previousProfileTarget = selectedProfileTarget
        switch result {
        case .loaded(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installations_loaded", String(installations.count))
            gameLibraryErrorMessage = nil
        case .discovered(let discovery):
            gameInstallations = discovery.installations
            let summary = waypointString(
                "library.discovery_finished",
                String(discovery.discoveredCount),
                String(discovery.totalInstallations)
            )
            gameLibraryStatusMessage = discovery.providerWarningCount == 0
                ? summary
                : waypointString("library.discovery_warnings", summary, String(discovery.providerWarningCount))
            gameLibraryErrorMessage = nil
        case .added(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installations_loaded", String(installations.count))
            gameLibraryErrorMessage = nil
        case .selected(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installation_selected")
            gameLibraryErrorMessage = nil
        case .removed(let installations):
            gameInstallations = installations
            gameLibraryStatusMessage = waypointString("library.installation_removed")
            gameLibraryErrorMessage = nil
        case .failure(let message):
            gameInstallations = []
            gameLibraryStatusMessage = ""
            gameLibraryErrorMessage = message
        }
        if previousProfileTarget != selectedProfileTarget {
            loadProfileModsIfNeeded(force: true)
        }
    }
}
