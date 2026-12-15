import AppKit
import Foundation

extension ShellModel {
    var selectedInstallation: GameInstallation? {
        gameInstallations.first { $0.isSelected && $0.present }
    }

    var isSelectedInstallationRunning: Bool {
        guard let installation = selectedInstallation else { return false }
        let path = cachedMetadata(for: installation)?.standardizedPath ?? standardizedPath(for: installation.path)
        return runningBundles.contains(path)
    }

    var isSelectedInstallationOpening: Bool {
        guard let installation = selectedInstallation else { return false }
        let path = cachedMetadata(for: installation)?.standardizedPath ?? standardizedPath(for: installation.path)
        return openingBundles.contains(path)
    }

    var canPlaySelectedInstallation: Bool {
        guard let installation = selectedInstallation, installation.present else { return false }
        if cachedMetadata(for: installation)?.canLaunchLocalApp == true {
            return true
        }
        return installation.standardLaunchAvailable
    }

    func playSelectedInstallation() {
        guard let installation = selectedInstallation, installation.present else { return }
        if cachedMetadata(for: installation)?.canLaunchLocalApp == true {
            openLocalGame(installation)
        } else if installation.standardLaunchAvailable {
            selectAndLaunchStandardGame(installation)
        }
    }

    func standardizedPath(for path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.path
    }

    func installationIcon(for installation: GameInstallation) -> NSImage? {
        installationIcons[installation.id]
    }

    func cachedMetadata(for installation: GameInstallation) -> CachedInstallationMetadata? {
        installationMetadata[installation.id]
    }

    func refreshInstallationIcons(for installations: [GameInstallation]) {
        let currentIDs = Set(installations.map(\.id))
        var nextIcons = installationIcons.filter { currentIDs.contains($0.key) }
        for installation in installations {
            let path = installation.path
            let existing = nextIcons[installation.id]
            let previousPath = installationMetadata[installation.id]?.standardizedPath
            let newPath = standardizedPath(for: path)
            if existing == nil || previousPath != newPath {
                nextIcons[installation.id] = NSWorkspace.shared.icon(forFile: path)
            }
        }
        installationIcons = nextIcons
    }

    nonisolated static func metadataMap(for installations: [GameInstallation]) -> [String: CachedInstallationMetadata] {
        Dictionary(uniqueKeysWithValues: installations.map { ($0.id, CachedInstallationMetadata.load(for: $0)) })
    }

    // MARK: - Launch Options & Proton/Steam Helper

    func openLaunchOptions(for installation: GameInstallation) {
        launchOptionsInstallation = installation
        launchPlan = nil
        launchOptionsErrorMessage = nil
        launchOptionsStatusMessage = ""
        loadLaunchPlan(for: installation.id)
    }

    func loadLaunchPlan(for installationID: String) {
        guard let bridge else {
            launchOptionsErrorMessage = waypointString("error.manager_unavailable")
            return
        }
        launchPlanIsLoading = true
        launchOptionsErrorMessage = nil
        Task { [weak self] in
            let result: Result<LaunchPlan, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.getLaunchPlan(installationID: installationID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.launchPlanIsLoading = false
            guard self.launchOptionsInstallation?.id == installationID else { return }
            switch result {
            case .success(let plan):
                self.launchPlan = plan
            case .failure(let error):
                self.launchOptionsErrorMessage = error.localizedDescription
            }
        }
    }

    func saveLaunchOptions(
        for installationID: String,
        customArgs: String,
        protonDLLOverride: String?
    ) async -> InstallationLaunchOptions? {
        guard let bridge else {
            launchOptionsErrorMessage = waypointString("error.manager_unavailable")
            return nil
        }
        guard !launchOptionsIsSaving else { return nil }
        launchOptionsIsSaving = true
        launchOptionsErrorMessage = nil
        launchOptionsStatusMessage = ""
        let result: Result<(SaveLaunchOptionsResult, [GameInstallation], [String: CachedInstallationMetadata]), Error> =
            await Task.detached(priority: .userInitiated) {
                do {
                    let saved = try bridge.setInstallationLaunchOptions(
                        installationID: installationID,
                        customArgs: customArgs,
                        protonDLLOverride: protonDLLOverride
                    )
                    let installations = try bridge.listGameInstallations()
                    let metadata = ShellModel.metadataMap(for: installations)
                    return .success((saved, installations, metadata))
                } catch {
                    return .failure(error)
                }
            }.value
        launchOptionsIsSaving = false
        switch result {
        case .success(let (saved, installations, metadata)):
            refreshInstallationIcons(for: installations)
            installationMetadata = metadata
            gameInstallations = installations
            if launchOptionsInstallation?.id == installationID {
                if let updated = installations.first(where: { $0.id == installationID }) {
                    launchOptionsInstallation = updated
                }
                launchPlan = saved.launchPlan
                launchOptionsStatusMessage = waypointString("library.launch_options_saved")
            }
            refreshActivity()
            return saved.launchOptions
        case .failure(let error):
            if launchOptionsInstallation?.id == installationID {
                launchOptionsErrorMessage = error.localizedDescription
            }
            return nil
        }
    }

    // MARK: - Open Config Folder

    func openConfigFolderForSelectedInstallation() {
        guard let installation = selectedInstallation, installation.present else {
            statusMessage = waypointString("library.installation_missing")
            return
        }
        guard let bridge else {
            statusMessage = waypointString("error.manager_unavailable")
            return
        }
        let installationID = installation.id
        Task { [weak self] in
            let result: Result<OpenConfigFolderResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.openConfigFolder(installationID: installationID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            switch result {
            case .success(let folder):
                NSWorkspace.shared.open(URL(fileURLWithPath: folder.path))
            case .failure(let error):
                self.statusMessage = error.localizedDescription
            }
        }
    }

    // MARK: - Game-Folder Deployment, Verification & Vanilla Restore

    func refreshDeploymentStatus() {
        guard let installation = selectedInstallation, installation.present, let bridge else {
            deploymentStatusRequestID = UUID()
            deploymentStatus = nil
            deploymentStatusIsLoading = false
            deploymentVerification = nil
            return
        }
        let installationID = installation.id
        if deploymentStatus?.installationID != installationID {
            deploymentStatus = nil
            deploymentVerification = nil
            deploymentStatusMessage = ""
            deploymentErrorMessage = nil
        }
        let requestID = UUID()
        deploymentStatusRequestID = requestID
        deploymentStatusIsLoading = true
        Task { [weak self] in
            let result: Result<DeploymentStatus, Error> = await Task.detached(priority: .utility) {
                do {
                    return .success(try bridge.getDeploymentStatus(installationID: installationID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self, self.deploymentStatusRequestID == requestID else { return }
            self.deploymentStatusIsLoading = false
            guard self.selectedInstallation?.id == installationID else { return }
            switch result {
            case .success(let status):
                self.deploymentStatus = status
                self.deploymentErrorMessage = nil
            case .failure(let error):
                self.deploymentErrorMessage = error.localizedDescription
            }
        }
    }

    func previewActiveProfileDeployment() {
        guard !deploymentOperationIsRunning,
              let installation = selectedInstallation,
              installation.present,
              let profile = activeProfile,
              let bridge else {
            return
        }
        let expectedRevision = profileModsProfileID == profile.id
            ? (profileModsRevision ?? profile.revision)
            : profile.revision
        let profileID = profile.id
        let profileName = profile.name
        let installationID = installation.id
        let installationName = installation.displayName

        deploymentOperationIsRunning = true
        deploymentErrorMessage = nil
        deploymentStatusMessage = waypointString("deploy.previewing")
        deploymentVerification = nil

        Task { [weak self] in
            let result: Result<DeploymentPreview, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.previewProfileDeployment(
                        profileID: profileID,
                        profileName: profileName,
                        installationID: installationID,
                        installationName: installationName,
                        expectedRevision: expectedRevision
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.deploymentOperationIsRunning = false
            guard self.selectedInstallation?.id == installationID,
                  self.activeProfile?.id == profileID else {
                self.deploymentStatusMessage = ""
                self.deploymentErrorMessage = nil
                return
            }
            switch result {
            case .success(let preview):
                self.deploymentPreview = preview
                self.deploymentStatusMessage = ""
                self.deploymentErrorMessage = nil
            case .failure(let error):
                self.deploymentStatusMessage = ""
                self.deploymentErrorMessage = error.localizedDescription
            }
        }
    }

    func dismissDeploymentPreview() {
        guard !deploymentOperationIsRunning else { return }
        deploymentPreview = nil
    }

    func confirmProfileDeployment(_ preview: DeploymentPreview) {
        guard !deploymentOperationIsRunning,
              deploymentPreview?.id == preview.id,
              let bridge else {
            return
        }
        deploymentPreview = nil
        deploymentOperationIsRunning = true
        deploymentErrorMessage = nil
        deploymentStatusMessage = waypointString("deploy.deploying", preview.profileName)
        deploymentVerification = nil

        Task { [weak self] in
            let result: Result<DeploymentCommitResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.deployProfileToInstallation(
                        profileID: preview.profileID,
                        installationID: preview.installationID,
                        expectedRevision: preview.revision,
                        replaceExisting: preview.willReplaceExisting
                    ))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.deploymentOperationIsRunning = false
            let isTargetStillCurrent = self.selectedInstallation?.id == preview.installationID
            switch result {
            case .success(let committed):
                if isTargetStillCurrent {
                    self.deploymentStatusMessage = waypointString(
                        "deploy.completed",
                        committed.deployedFileCount.formatted(),
                        preview.installationName
                    )
                    self.deploymentErrorMessage = nil
                }
                self.refreshDeploymentStatus()
                self.refreshActivity()
            case .failure(let error):
                if isTargetStillCurrent {
                    self.deploymentStatusMessage = ""
                    self.deploymentErrorMessage = error.localizedDescription
                }
                self.refreshDeploymentStatus()
                self.refreshActivity()
            }
        }
    }

    func verifyActiveDeployment() {
        guard !deploymentOperationIsRunning,
              let installation = selectedInstallation,
              installation.present,
              let bridge else {
            return
        }
        let installationID = installation.id
        deploymentOperationIsRunning = true
        deploymentErrorMessage = nil
        deploymentStatusMessage = waypointString("deploy.verifying")
        Task { [weak self] in
            let result: Result<DeploymentVerificationResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.verifyProfileDeployment(installationID: installationID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.deploymentOperationIsRunning = false
            guard self.selectedInstallation?.id == installationID else {
                self.deploymentStatusMessage = ""
                self.deploymentErrorMessage = nil
                return
            }
            switch result {
            case .success(let verification):
                self.deploymentVerification = verification
                if !verification.hasDeployment {
                    self.deploymentStatusMessage = waypointString("deploy.status_not_deployed")
                } else if verification.intact {
                    self.deploymentStatusMessage = waypointString("deploy.verify_intact")
                } else {
                    let issueCount = verification.missingFiles.count
                        + verification.modifiedFiles.count
                        + verification.missingBackups.count
                    self.deploymentStatusMessage = waypointString("deploy.verify_issues", issueCount.formatted())
                }
                self.deploymentErrorMessage = nil
                self.refreshDeploymentStatus()
            case .failure(let error):
                self.deploymentStatusMessage = ""
                self.deploymentErrorMessage = error.localizedDescription
            }
        }
    }

    func restoreActiveInstallationVanilla() {
        guard !deploymentOperationIsRunning,
              let installation = selectedInstallation,
              installation.present,
              let bridge else {
            return
        }
        let installationID = installation.id
        deploymentOperationIsRunning = true
        deploymentErrorMessage = nil
        deploymentStatusMessage = waypointString("deploy.restoring_vanilla")
        deploymentVerification = nil
        Task { [weak self] in
            let result: Result<DeploymentRestoreResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.restoreInstallationVanilla(installationID: installationID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.deploymentOperationIsRunning = false
            let isTargetStillCurrent = self.selectedInstallation?.id == installationID
            switch result {
            case .success(let outcome):
                if isTargetStillCurrent {
                    if outcome.preservedModifiedFiles.isEmpty {
                        self.deploymentStatusMessage = waypointString(
                            "deploy.restored_vanilla_summary",
                            outcome.removedFiles.count.formatted(),
                            outcome.restoredBackups.count.formatted()
                        )
                    } else {
                        self.deploymentStatusMessage = waypointString(
                            "deploy.restored_vanilla_preserved",
                            outcome.removedFiles.count.formatted(),
                            outcome.preservedModifiedFiles.count.formatted()
                        )
                    }
                    self.deploymentErrorMessage = nil
                }
                self.refreshDeploymentStatus()
                self.refreshActivity()
            case .failure(let error):
                if isTargetStillCurrent {
                    self.deploymentStatusMessage = ""
                    self.deploymentErrorMessage = error.localizedDescription
                }
                self.refreshDeploymentStatus()
                self.refreshActivity()
            }
        }
    }

    func recoverActiveInstallationDeployment() {
        guard !deploymentOperationIsRunning,
              let installation = selectedInstallation,
              installation.present,
              let bridge else {
            return
        }
        let installationID = installation.id
        deploymentOperationIsRunning = true
        deploymentErrorMessage = nil
        deploymentStatusMessage = waypointString("deploy.recovering")
        deploymentVerification = nil
        Task { [weak self] in
            let result: Result<DeploymentRestoreResult, Error> = await Task.detached(priority: .userInitiated) {
                do {
                    return .success(try bridge.recoverInstallationDeployment(installationID: installationID))
                } catch {
                    return .failure(error)
                }
            }.value
            guard let self else { return }
            self.deploymentOperationIsRunning = false
            let isTargetStillCurrent = self.selectedInstallation?.id == installationID
            switch result {
            case .success(let outcome):
                if isTargetStillCurrent {
                    self.deploymentStatusMessage = waypointString(
                        "deploy.recovered_summary",
                        outcome.removedFiles.count.formatted(),
                        outcome.restoredBackups.count.formatted()
                    )
                    self.deploymentErrorMessage = nil
                }
                self.refreshDeploymentStatus()
                self.refreshActivity()
            case .failure(let error):
                if isTargetStillCurrent {
                    self.deploymentStatusMessage = ""
                    self.deploymentErrorMessage = error.localizedDescription
                }
                self.refreshDeploymentStatus()
                self.refreshActivity()
            }
        }
    }
}
