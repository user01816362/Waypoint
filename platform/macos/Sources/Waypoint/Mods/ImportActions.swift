import Foundation

extension ShellModel {
    func reportLocalPackageError(_ message: String) {
        localPackageErrorMessage = message
        localPackageStatusMessage = waypointString("mods.local_package_review_failed")
    }

    private func releaseLocalPackageFileAccess() {
        activeLocalPackageFileAccess?.stop()
        activeLocalPackageFileAccess = nil
    }

    func reviewLocalPackage(at url: URL, for profile: ProfileSummary) {
        guard !localPackageReviewIsRunning,
              !localPackageImportIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning else { return }
        guard let bridge else {
            reportLocalPackageError(waypointString("error.manager_unavailable"))
            return
        }
        releaseLocalPackageFileAccess()
        let fileAccess = SecurityScopedFileAccess(url: url)
        guard fileAccess.hasAccess else {
            fileAccess.stop()
            reportLocalPackageError(waypointString("error.local_package_file_access"))
            return
        }
        activeLocalPackageFileAccess = fileAccess
        localPackageReview = nil
        localPackageReviewIsRunning = true
        localPackageErrorMessage = nil
        localPackageStatusMessage = waypointString("mods.local_package_reviewing", url.lastPathComponent)
        let profileID = profile.id
        let profileName = profile.name
        let archivePath = url.path
        let expectedRevision = profileModsProfileID == profile.id
            ? (profileModsRevision ?? profile.revision)
            : profile.revision
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                withExtendedLifetime(fileAccess) {
                    do {
                        return LocalPackageReviewTaskResult.success(try bridge.reviewLocalPackage(archivePath: archivePath))
                    } catch {
                        return LocalPackageReviewTaskResult.failure(error.localizedDescription)
                    }
                }
            }.value
            guard let self else { return }
            self.localPackageReviewIsRunning = false
            switch result {
            case .success(let archiveReview):
                guard self.profiles.contains(where: { $0.id == profileID }) else {
                    self.releaseLocalPackageFileAccess()
                    self.discardLocalPackageReviewToken(archiveReview.reviewID)
                    self.reportLocalPackageError(waypointString("mods.local_package_profile_missing"))
                    return
                }
                self.localPackageReview = LocalPackageReview(
                    review: archiveReview,
                    archiveURL: url,
                    profileID: profileID,
                    profileName: profileName,
                    expectedRevision: expectedRevision
                )
                self.localPackageStatusMessage = waypointString("mods.local_package_review_ready", archiveReview.fileName)
                self.localPackageErrorMessage = nil
            case .failure(let message):
                self.releaseLocalPackageFileAccess()
                self.reportLocalPackageError(message)
            }
        }
    }

    func importLocalPackage(packageID: String, version: String) {
        guard !localPackageImportIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              let review = localPackageReview else { return }
        guard activeProfile?.id == review.profileID else {
            reportLocalPackageError(waypointString("mods.local_package_profile_required"))
            return
        }
        guard let bridge else {
            reportLocalPackageError(waypointString("error.manager_unavailable"))
            return
        }
        let normalizedPackageID = packageID.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalizedVersion = version.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !normalizedPackageID.isEmpty, !normalizedVersion.isEmpty else {
            localPackageErrorMessage = waypointString("mods.local_package_id_version_required")
            return
        }
        if activeLocalPackageFileAccess == nil || activeLocalPackageFileAccess?.url != review.archiveURL {
            releaseLocalPackageFileAccess()
            let access = SecurityScopedFileAccess(url: review.archiveURL)
            guard access.hasAccess else {
                access.stop()
                reportLocalPackageError(waypointString("error.local_package_file_access"))
                return
            }
            activeLocalPackageFileAccess = access
        }
        localPackageImportIsRunning = true
        localPackageErrorMessage = nil
        localPackageStatusMessage = waypointString("mods.local_package_importing", normalizedPackageID)
        let reviewID = review.review.reviewID
        let fileAccess = activeLocalPackageFileAccess
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                withExtendedLifetime(fileAccess) {
                    do {
                        return LocalPackageImportTaskResult.success(try bridge.importLocalPackage(
                            reviewID: review.review.reviewID,
                            profileID: review.profileID,
                            expectedRevision: review.expectedRevision,
                            packageID: normalizedPackageID,
                            version: normalizedVersion
                        ))
                    } catch {
                        return LocalPackageImportTaskResult.failure(error.localizedDescription)
                    }
                }
            }.value
            guard let self else { return }
            self.localPackageImportIsRunning = false
            self.releaseLocalPackageFileAccess()
            switch result {
            case .success(let imported):
                self.localPackageStatusMessage = waypointString(
                    imported.reusedExisting ? "mods.local_package_reused" : "mods.local_package_imported",
                    imported.packageID,
                    imported.version
                )
                if imported.cleanupPending {
                    self.localPackageStatusMessage += " " + waypointString("mods.local_package_cleanup_pending")
                }
                self.localPackageErrorMessage = nil
                self.localPackageReview = nil
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            case .failure(let message):
                self.discardLocalPackageReviewToken(reviewID)
                self.localPackageReview = nil
                self.localPackageStatusMessage = waypointString("mods.local_package_import_failed")
                self.localPackageErrorMessage = message
                self.refresh(loadProfileMods: false)
                self.loadProfileModsIfNeeded(force: true)
            }
        }
    }

    func cancelLocalPackageReview(reviewID: String? = nil) {
        guard !localPackageImportIsRunning else { return }
        let currentReview = localPackageReview
        let tokenID = reviewID ?? currentReview?.review.reviewID
        if let tokenID { discardLocalPackageReviewToken(tokenID) }
        guard currentReview?.review.reviewID == tokenID else { return }
        releaseLocalPackageFileAccess()
        localPackageReview = nil
        localPackageErrorMessage = nil
        localPackageStatusMessage = waypointString("mods.local_package_review_cancelled")
    }

    private func discardLocalPackageReviewToken(_ reviewID: String) {
        guard let bridge else { return }
        Task.detached(priority: .utility) {
            try? bridge.cancelLocalPackageReview(reviewID: reviewID)
        }
    }
}
