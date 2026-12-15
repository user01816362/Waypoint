import Foundation

extension ShellModel {
    func loadGameInstallationsIfNeeded() {
        guard !didLoadGameInstallations else { return }
        refreshGameInstallations()
    }

    func refreshGameInstallations(silent: Bool = false) {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameInstallationsIsLoading = true
        if !silent {
            gameLibraryErrorMessage = nil
        }
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    let installations = try bridge.listGameInstallations()
                    let metadata = ShellModel.metadataMap(for: installations)
                    return GameLibraryTaskResult.loaded(installations, metadata)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard let self else { return }
            self.gameInstallationsIsLoading = false
            self.finishGameLibraryTask(result, silent: silent)
        }
    }

    func reportGameLibraryError(_ message: String) {
        gameLibraryStatusMessage = ""
        gameLibraryErrorMessage = message
    }

    func inspectGameRuntime(installationID: String) async throws -> GameRuntimeInspectionResponse {
        guard let bridge else {
            throw CoreBridgeError.unavailable
        }
        return try await Task.detached(priority: .userInitiated) {
            try bridge.inspectGameRuntime(installationID: installationID)
        }.value
    }

    func discoverGamesFromStores() {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.discovering")
        gameLibraryErrorMessage = nil
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    let discovery = try bridge.discoverGames()
                    let metadata = ShellModel.metadataMap(for: discovery.installations)
                    return GameLibraryTaskResult.discovered(discovery, metadata)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard let self else { return }
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }

    func addGameInstallation(at folderURL: URL) {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        let folderAccess = GameFolderAccess(url: folderURL)
        gameLibraryIsOperating = true
        gameLibraryStatusMessage = waypointString("library.adding_installation")
        gameLibraryErrorMessage = nil
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                do {
                    let installation = try bridge.addGameInstallation(path: folderAccess.url.path)
                    let installations = try bridge.listGameInstallations()
                    guard installations.contains(where: { $0.id == installation.id }) else {
                        throw CoreBridgeError.invalidResponse
                    }
                    let metadata = ShellModel.metadataMap(for: installations)
                    return GameLibraryTaskResult.added(installations, metadata)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            guard let self else { return }
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }
}
