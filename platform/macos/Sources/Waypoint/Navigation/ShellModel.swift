import Foundation
import Observation

@MainActor
@Observable
final class ShellModel {
    var runningBundles: Set<String> = []
    var openingBundles: Set<String> = []

    struct Download: Identifiable {
        let id: UInt64
        let manager: Bool
        let completed: Int64
        let total: Int64
        let cancelling: Bool
    }

    var downloads: [Download] = []

    var archiveBusy = false

    let bridge: CoreBridge?
    func editFields(_ draft: String, values: [String]? = nil) throws -> [String: Any] {
        guard let bridge else { throw CoreBridgeError.unavailable }
        var command: [String: Any] = ["type": "config-fields", "config_json": draft]
        if let values { command["values"] = values }
        guard let result = try bridge.request(command) as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        return result
    }

    private var didLoadSavedSettings = false
    var savedDownloadUpdates = false

    var profiles: [ProfileSummary] = []
    var gameInstallations: [GameInstallation] = []
    var gameInstallationsIsLoading = false
    var gameLibraryIsOperating = false
    var gameLibraryStatusMessage = ""
    var gameLibraryErrorMessage: String?
    var importReview: ProfileImportReview?
    var historyReview: [ProfileHistoryRecord] = []
    var appearance: AppearancePreference = .system
    var updateChannel = "stable"
    var locale = "system"
    var checkForUpdates = true
    var downloadUpdates = false
    var shortcuts: [String: ShortcutPreference] = [:]
    var statusMessage = ""
    var runtimeVerifiedCellCount = 0
    var moddedLaunchAvailable = false
    var diagnosticPreview: String?
    var recentActivity: [ActivityEntry] = []
    var packageRecoveryOperations: [PackageRecoveryOperation] = []
    var packageRecoveryIsLoading = false
    var packageRecoveryIsRunning = false
    var packageRecoveryStatusMessage = ""
    var packageRecoveryErrorMessage: String?
    var profileMods: [ProfileModSummary] = []
    var profileModsProfileID: String?
    var profileModsRevision: UInt64?
    var profileModsIsLoading = false
    var profileModMutationIsRunning = false
    var profileUpdatePreviewIsRunning = false
    var profileUpdateIsRunning = false
    var profileModUpdateReview: ProfileModUpdateReview?
    var profileUpdateStatusMessage = ""
    var profileUpdateErrorMessage: String?
    var profileUpdateCurrentPackageID: String?
    var profileUpdateProfileID: String?
    var configurationDraftIsDirty = false
    var profileModsStatusMessage = ""
    var profileModsErrorMessage: String?
    var profileModsOperationErrorMessage: String?
    var localPackageReview: LocalPackageReview?
    var localPackageReviewIsRunning = false
    var localPackageImportIsRunning = false
    var localPackageStatusMessage = ""
    var localPackageErrorMessage: String?
    var profileFolderSyncStatus = ""
    var profileFolderSyncIsRunning = false
    var profileFolderSyncFolderPath = ""
    var profileFolderSyncReview: ProfileFolderSyncReview?
    var appUpdateCheckInProgress = false
    var appUpdateStageInProgress = false
    var appUpdateStatusMessage = ""
    var appUpdateErrorMessage: String?
    var availableAppUpdate: AvailableAppUpdate?
    var appUpdateFoundByManualCheck = false
    var stagedAppUpdate: StagedAppUpdate?
    var catalogs: [CatalogSummary] = []
    var enabledCatalogOptions: [CatalogFilterOption] = []
    var catalogSearchQuery = ""
    var catalogSourceFilterID = ""
    var catalogInstalledFilter: CatalogProfileFilter = .all
    var catalogSearchResults: [CatalogSearchHit] = []
    var catalogHasSearched = false
    var catalogSearchHasError = false
    var catalogResultsTruncated = false
    var catalogListIsLoading = false
    var catalogSearchIsLoading = false
    var catalogMutationIsRunning = false
    var catalogOperationMessage = ""
    var catalogErrorMessage: String?
    var selectedCatalogPackage: CatalogPackageDetail?
    var catalogPackageIsLoading = false
    var catalogPackageDetailsLoaded = false
    var catalogPackageErrorMessage: String?
    var catalogPackageDownloadIsRunning = false
    var catalogPackageDownloadStatusMessage = ""
    var catalogPackageDownloadErrorMessage: String?
    var catalogPackageInstallReview: CatalogPackageInstallReview?
    var didLoadCatalogs = false
    var profileModsLoadRequestID: UUID?
    var profileModsLoadProfileID: String?

    var activeProfile: ProfileSummary? {
        let target = selectedProfileTarget
        return profiles.first { $0.isActive && $0.target == target }
    }

    var selectedProfileTarget: ProfileTarget {
        guard let installation = gameInstallations.first(where: \.isSelected),
              installation.present else { return .unassigned }
        return profileTarget(for: installation)
    }

    func profileTarget(for installation: GameInstallation) -> ProfileTarget {
        if installation.identityStatus == "game-validated",
           let gameID = installation.gameID,
           !gameID.isEmpty {
            return .game(gameID)
        }
        return .installation(installation.id)
    }

    func profileScopeLabel(_ target: ProfileTarget, displayName: String? = nil) -> String {
        switch target {
        case .unassigned:
            return waypointString("profile.scope_unassigned")
        case .installation(let id):
            let name = displayName
                ?? gameInstallations.first(where: { $0.id == id })?.displayName
                ?? id
            return waypointString("profile.scope_installation_named", name)
        case .game(let id):
            return waypointString("profile.scope_game_named", displayName ?? id)
        }
    }

    var availableProfileModUpdates: [ProfileModSummary] {
        guard profileModsProfileID == activeProfile?.id else { return [] }
        return profileMods.filter { $0.updateCandidate?.status == .available }
    }

    var canStartProfileModUpdates: Bool {
        guard let profile = activeProfile,
              profileModsProfileID == profile.id,
              profileModsRevision == profile.revision,
              !profileModsIsLoading,
              profileModsErrorMessage == nil,
              !profileModMutationIsRunning,
              !profileUpdatePreviewIsRunning,
              !profileUpdateIsRunning,
              profileModUpdateReview == nil,
              !catalogPackageDownloadIsRunning,
              !localPackageImportIsRunning,
              !profileFolderSyncIsRunning else {
            return false
        }
        return true
    }

    var appUpdateStatusSymbol: String {
        if appUpdateErrorMessage != nil { return "exclamationmark.triangle" }
        if appUpdateCheckInProgress || appUpdateStageInProgress { return "arrow.triangle.2.circlepath" }
        if stagedAppUpdate != nil { return "checkmark.shield" }
        if availableAppUpdate != nil { return "arrow.down.app" }
        return "checkmark.circle"
    }

    var automaticUpdateStagingEnabled: Bool { savedDownloadUpdates }

    init(checkAtStartup: Bool = true) {
        do {
            bridge = try CoreBridge()
            refresh()
            if checkAtStartup && didLoadSavedSettings && checkForUpdates {
                checkAppUpdate(saveCurrentSettings: false, allowAutomaticStaging: true)
            }
        } catch {
            bridge = nil
            statusMessage = error.localizedDescription
        }
    }

    func openMods() {
        do {
            try loadProfiles(openMods: true, loadMods: true)
        } catch {
            reportLocalPackageError(error.localizedDescription)
        }
    }

    private func loadProfiles(openMods: Bool, loadMods shouldLoadProfileMods: Bool) throws {
        if let rows = try bridge?.request(["type": openMods ? "open-mods" : "list-profiles"]) as? [[String: Any]] {
            profiles = rows.compactMap { row in
                guard let id = row["id"] as? String,
                      let name = row["name"] as? String,
                      let target = ProfileTarget(jsonValue: row["target"]) else { return nil }
                return ProfileSummary(
                    id: id,
                    name: name,
                    target: target,
                    targetDisplayName: row["target_display_name"] as? String,
                    revision: row["revision"] as? UInt64 ?? 0,
                    installedCount: row["installed_package_count"] as? Int ?? 0,
                    enabledCount: row["enabled_package_count"] as? Int ?? 0,
                    isActive: row["is_active"] as? Bool ?? false
                )
            }
            if shouldLoadProfileMods {
                loadProfileModsIfNeeded()
            }
        }
    }

    func refresh(loadProfileMods shouldLoadProfileMods: Bool = true) {
        do {
            if let overview = try bridge?.request(["type": "get-overview"]) as? [String: Any] {
                runtimeVerifiedCellCount = overview["runtime_verified_cells"] as? Int ?? 0
                moddedLaunchAvailable = overview["modded_launch_available"] as? Bool ?? false
            }
            try loadProfiles(openMods: false, loadMods: shouldLoadProfileMods)
            if let settings = try bridge?.request(["type": "get-settings"]) as? [String: Any] {
                appearance = AppearancePreference(rawValue: settings["appearance"] as? String ?? "system") ?? .system
                updateChannel = settings["update_channel"] as? String ?? "stable"
                locale = settings["locale"] as? String ?? "system"
                checkForUpdates = settings["check_for_updates_on_start"] as? Bool ?? true
                downloadUpdates = checkForUpdates && (settings["download_updates_automatically"] as? Bool ?? false)
                savedDownloadUpdates = downloadUpdates
                shortcuts = Self.shortcutPreferences(from: settings["shortcuts"])
                didLoadSavedSettings = true
            }
            refreshActivity()
        } catch {
            statusMessage = error.localizedDescription
        }
    }

}
