import Foundation

extension ShellModel {
    func refreshGameInstallations() {
        guard !gameInstallationsIsLoading, !gameLibraryIsOperating else { return }
        guard let bridge else {
            gameInstallations = []
            gameLibraryErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        gameInstallationsIsLoading = true
        gameLibraryErrorMessage = nil
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return GameLibraryTaskResult.loaded(try bridge.listGameInstallations())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameInstallationsIsLoading = false
            self.finishGameLibraryTask(result)
        }
    }

    func reportGameLibraryError(_ message: String) {
        gameLibraryStatusMessage = ""
        gameLibraryErrorMessage = message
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
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    return GameLibraryTaskResult.discovered(try bridge.discoverGames())
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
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
        Task {
            let result = await Task.detached(priority: .utility) {
                do {
                    let installation = try bridge.addGameInstallation(path: folderAccess.url.path)
                    let installations = try bridge.listGameInstallations()
                    guard installations.contains(where: { $0.id == installation.id }) else {
                        throw CoreBridgeError.invalidResponse
                    }
                    return GameLibraryTaskResult.added(installations)
                } catch {
                    return GameLibraryTaskResult.failure(error.localizedDescription)
                }
            }.value
            self.gameLibraryIsOperating = false
            self.finishGameLibraryTask(result)
        }
    }
}
