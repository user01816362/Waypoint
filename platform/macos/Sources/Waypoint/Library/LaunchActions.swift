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
        let normalizedPath = url.path
        updateRunningGames()
        let canLaunch = cachedMetadata(for: installation)?.canLaunchLocalApp
            ?? (url.pathExtension.lowercased() == "app" && Bundle(url: url)?.executableURL != nil)
        guard installation.present, installation.source == "manual",
              canLaunch,
              !runningBundles.contains(normalizedPath), openingBundles.insert(normalizedPath).inserted else { return }
        gameLibraryErrorMessage = nil
        Task { [weak self] in
            defer { self?.openingBundles.remove(normalizedPath) }
            do {
                let app = try await NSWorkspace.shared.openApplication(at: url, configuration: .init())
                guard let self else { return }
                self.updateRunningGames()
                if !app.isTerminated, app.bundleURL?.standardizedFileURL.path == normalizedPath {
                    self.runningBundles.insert(normalizedPath)
                }
            } catch {
                self?.reportGameLibraryError(error.localizedDescription)
            }
        }
    }

    func selectAndLaunchStandardGame(_ installation: GameInstallation) {
        guard installation.present, installation.standardLaunchAvailable else { return }
        if installation.isSelected {
            launchStandardGame(installation)
            return
        }
        let targetID = installation.id
        selectGameInstallation(installation) { [weak self] in
            guard let self,
                  let selected = self.gameInstallations.first(where: {
                      $0.id == targetID && $0.isSelected && $0.present
                  }) else {
                return
            }
            self.launchStandardGame(selected)
        }
    }

    func selectGameInstallation(_ installation: GameInstallation, then completion: @escaping @MainActor () -> Void) {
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
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    try bridge.selectGameInstallation(id: installationID)
                    let rows = try bridge.listGameInstallations()
                    let metadata = ShellModel.metadataMap(for: rows)
                    return GameLibraryTaskResult.selected(rows, metadata)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard let self else { return }
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
            if case .selected(let rows, _) = result,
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
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    try bridge.removeGameInstallation(id: installationID)
                    let rows = try bridge.listGameInstallations()
                    let metadata = ShellModel.metadataMap(for: rows)
                    return GameLibraryTaskResult.removed(rows, metadata)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard let self else { return }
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
        Task { [weak self] in
            let routeResult = await Task.detached(priority: .userInitiated) {
                do {
                    return StandardLaunchTaskResult.route(
                        try bridge.standardLaunchRoute(installationID: installationID)
                    )
                } catch {
                    return StandardLaunchTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard let self else { return }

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

    func finishGameLibraryTask(_ result: GameLibraryTaskResult, silent: Bool = false) {
        let previousProfileTarget = selectedProfileTarget
        let previousActiveGameID = selectedInstallation?.gameID
        switch result {
        case .loaded(let installations, let metadata):
            refreshInstallationIcons(for: installations)
            installationMetadata = metadata
            gameInstallations = installations
            didLoadGameInstallations = true
            if !silent {
                gameLibraryStatusMessage = waypointString("library.installations_loaded", String(installations.count))
                gameLibraryErrorMessage = nil
            }
        case .discovered(let discovery, let metadata):
            refreshInstallationIcons(for: discovery.installations)
            installationMetadata = metadata
            gameInstallations = discovery.installations
            didLoadGameInstallations = true
            let summary = waypointString(
                "library.discovery_finished",
                String(discovery.discoveredCount),
                String(discovery.totalInstallations)
            )
            gameLibraryStatusMessage = discovery.providerWarningCount == 0
                ? summary
                : waypointString("library.discovery_warnings", summary, String(discovery.providerWarningCount))
            gameLibraryErrorMessage = nil
        case .added(let installations, let metadata):
            refreshInstallationIcons(for: installations)
            installationMetadata = metadata
            gameInstallations = installations
            didLoadGameInstallations = true
            gameLibraryStatusMessage = waypointString("library.installations_loaded", String(installations.count))
            gameLibraryErrorMessage = nil
        case .selected(let installations, let metadata):
            refreshInstallationIcons(for: installations)
            installationMetadata = metadata
            gameInstallations = installations
            didLoadGameInstallations = true
            gameLibraryStatusMessage = waypointString("library.installation_selected")
            gameLibraryErrorMessage = nil
        case .removed(let installations, let metadata):
            refreshInstallationIcons(for: installations)
            installationMetadata = metadata
            gameInstallations = installations
            didLoadGameInstallations = true
            gameLibraryStatusMessage = waypointString("library.installation_removed")
            gameLibraryErrorMessage = nil
        case .failure(let message):
            gameLibraryStatusMessage = ""
            gameLibraryErrorMessage = message
        }
        if previousProfileTarget != selectedProfileTarget {
            loadProfileModsIfNeeded(force: true)
        }
        let currentActiveGameID = selectedInstallation?.gameID
        if previousActiveGameID != currentActiveGameID {
            if currentActiveGameID?.isEmpty != false {
                if catalogGameScope == .activeGame {
                    catalogGameScope = .allGames
                    if catalogHasSearched {
                        searchCatalogPackages()
                    }
                }
            } else if catalogGameScope == .activeGame && catalogHasSearched {
                searchCatalogPackages()
            }
        }
        refreshDeploymentStatus()
    }
}
