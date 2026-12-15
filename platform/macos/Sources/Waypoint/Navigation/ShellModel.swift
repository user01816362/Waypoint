import AppKit
import Foundation
import Observation

enum SettingsTab: String, CaseIterable, Identifiable, Equatable, Sendable {
    case general
    case updates
    case shortcuts
    case diagnostics

    var id: String { rawValue }
}

struct PendingModToggleRequest: Sendable {
    struct PreviousState: Equatable, Sendable {
        let packageID: String
        let previousEnabled: Bool
    }

    let profileID: String
    let packageID: String
    let desiredEnabled: Bool
    let previousStates: [PreviousState]
    let cascade: Bool
}

final class SecurityScopedFileAccess: @unchecked Sendable {
    let url: URL
    private let lock = NSLock()
    private var isAccessing: Bool

    init(url: URL) {
        self.url = url
        isAccessing = url.startAccessingSecurityScopedResource()
    }

    var hasAccess: Bool {
        let accessing = lock.withLock { isAccessing }
        return accessing || FileManager.default.isReadableFile(atPath: url.path)
    }

    func stop() {
        let shouldStop = lock.withLock { () -> Bool in
            guard isAccessing else { return false }
            isAccessing = false
            return true
        }
        if shouldStop {
            url.stopAccessingSecurityScopedResource()
        }
    }

    deinit {
        stop()
    }
}

private struct ShellRefreshSnapshot: Sendable {
    let runtimeVerifiedCellCount: Int?
    let moddedLaunchAvailable: Bool?
    let profiles: [ProfileSummary]?
    let appearance: AppearancePreference?
    let updateChannel: String?
    let locale: String?
    let checkForUpdates: Bool?
    let downloadUpdates: Bool?
    let shortcuts: [String: ShortcutPreference]?
    let didLoadSettings: Bool
    let recentActivity: [ActivityEntry]?
}

@MainActor
@Observable
final class ShellModel {
    var runningBundles: Set<String> = []
    var openingBundles: Set<String> = []

    struct Download: Identifiable, Equatable, Sendable {
        let id: UInt64
        let manager: Bool
        let completed: Int64
        let total: Int64
        let cancelling: Bool
    }

    var downloads: [Download] = []
    var archiveBusy = false

    let bridge: CoreBridge?

    // Settings state
    var didLoadSavedSettings = false
    var savedDownloadUpdates = false
    var savedAppearance: AppearancePreference = .system
    var savedUpdateChannel = "stable"
    var savedLocale = "system"
    var savedCheckForUpdates = true
    var savedShortcuts: [String: ShortcutPreference] = [:]
    var appearanceGeneration: UInt64 = 0
    var appearanceSaveWorkerRunning = false
    var appearanceSaveWorkerTask: Task<Void, Never>?
    var settingsSaveInFlight = false
    var settingsSaveTask: Task<Bool, Never>?
    var appearance: AppearancePreference = .system
    var updateChannel = "stable"
    var locale = "system"
    var checkForUpdates = true
    var downloadUpdates = false
    var shortcuts: [String: ShortcutPreference] = [:]
    var selectedSettingsTab: SettingsTab = .general

    // Library, launch options, and deployment state
    var gameInstallations: [GameInstallation] = []
    var installationMetadata: [String: CachedInstallationMetadata] = [:]
    var installationIcons: [String: NSImage] = [:]
    var didLoadGameInstallations = false
    var gameInstallationsIsLoading = false
    var gameLibraryIsOperating = false
    var gameLibraryStatusMessage = ""
    var gameLibraryErrorMessage: String?
    var runtimeVerifiedCellCount = 0
    var moddedLaunchAvailable = false

    var deploymentStatus: DeploymentStatus?
    var deploymentStatusRequestID: UUID?
    var deploymentStatusIsLoading = false
    var deploymentOperationIsRunning = false
    var deploymentStatusMessage = ""
    var deploymentErrorMessage: String?
    var deploymentPreview: DeploymentPreview?
    var deploymentVerification: DeploymentVerificationResult?

    var launchOptionsInstallation: GameInstallation?
    var launchPlan: LaunchPlan?
    var launchPlanIsLoading = false
    var launchOptionsIsSaving = false
    var launchOptionsStatusMessage = ""
    var launchOptionsErrorMessage: String?

    // Profiles and sync state
    var profiles: [ProfileSummary] = []
    var importReview: ProfileImportReview?
    var historyReview: [ProfileHistoryRecord] = []
    var profileFolderSyncStatus = ""
    var profileFolderSyncIsRunning = false
    var profileFolderSyncFolderPath = ""
    var profileFolderSyncReview: ProfileFolderSyncReview?

    // Installed mods, health, updates, and local import state
    var profileMods: [ProfileModSummary] = []
    var profileLoadOrder: [String] = []
    var profileFileConflicts: [ProfileFileConflict] = []
    var profileHealthReport: ProfileHealthReport?
    var profileHealthIsLoading = false
    var profileHealthRequestID: UUID?
    var pendingCascadeToggle: ModTogglePreview?
    var selectedConfigurationPackageID: String?
    var profileModsProfileID: String?
    var profileModsRevision: UInt64?
    var profileModsIsLoading = false
    var profileModMutationIsRunning = false
    var pendingModToggleIDs: Set<String> = []
    var modToggleQueue: [PendingModToggleRequest] = []
    var modToggleWorkerTask: Task<Void, Never>?
    var needsProfileModsReloadAfterToggles = false
    var profileUpdatePreviewIsRunning = false
    var profileUpdateIsRunning = false
    var profileModUpdateReview: ProfileModUpdateReview?
    var profileUpdateStatusMessage = ""
    var profileUpdateErrorMessage: String?
    var profileUpdateCurrentPackageID: String?
    var profileUpdateProfileID: String?
    var profileModsStatusMessage = ""
    var profileModsErrorMessage: String?
    var profileModsOperationErrorMessage: String?
    var profileModsLoadRequestID: UUID?
    var profileModsLoadProfileID: String?

    var localPackageReview: LocalPackageReview?
    var activeLocalPackageFileAccess: SecurityScopedFileAccess?
    var localPackageReviewIsRunning = false
    var localPackageImportIsRunning = false
    var localPackageStatusMessage = ""
    var localPackageErrorMessage: String?

    // Configuration unsaved-draft guard state
    var configFileDraftIsDirty = false
    var jsonConfigurationDraftIsDirty = false
    var pendingNavigationRequest: DesktopSection?
    var pendingSettingsTabAfterNavigation: SettingsTab?
    @ObservationIgnored var pendingSaveConfigFileHandler: (@MainActor () async -> Bool)?
    @ObservationIgnored var pendingDiscardConfigFileHandler: (@MainActor () -> Void)?
    @ObservationIgnored var pendingDiscardJSONDraftHandler: (@MainActor () -> Void)?

    var configurationDraftIsDirty: Bool {
        configFileDraftIsDirty || jsonConfigurationDraftIsDirty
    }

    // Activity, diagnostics, package recovery, staged updates, and storage cleanup state
    var statusMessage = ""
    var diagnosticPreview: String?
    var recentActivity: [ActivityEntry] = []
    var packageRecoveryOperations: [PackageRecoveryOperation] = []
    var packageRecoveryIsLoading = false
    var packageRecoveryIsRunning = false
    var packageRecoveryStatusMessage = ""
    var packageRecoveryErrorMessage: String?

    var appUpdateCheckInProgress = false
    var appUpdateStageInProgress = false
    var appUpdateStatusMessage = ""
    var appUpdateErrorMessage: String?
    var availableAppUpdate: AvailableAppUpdate?
    var appUpdateFoundByManualCheck = false
    var stagedAppUpdate: StagedAppUpdate?
    var stagedUpdateTags: [String] = []
    var stagedUpdatesIsLoading = false
    var stagedUpdateRecoveryInProgress = false
    var stagedUpdateRecoveryMessage = ""
    var stagedUpdateRecoveryError: String?

    var unusedPackagesSnapshot: UnusedPackagesSnapshot?
    var unusedPackagesIsLoading = false
    var unusedPackagesIsPruning = false
    var includeHistoryRetainedUnused = false
    var storageCleanupStatusMessage = ""
    var storageCleanupErrorMessage: String?

    // Catalogs state
    var catalogs: [CatalogSummary] = []
    var catalogPresets: [CatalogPresetSummary] = []
    var enabledCatalogOptions: [CatalogFilterOption] = []
    var catalogSearchQuery = ""
    var catalogSourceFilterID = ""
    var catalogInstalledFilter: CatalogProfileFilter = .all
    var catalogGameScope: CatalogGameScope = .allGames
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

    subscript(navigationShortcutKey action: String) -> String {
        get { shortcuts[action]?.key ?? "" }
        set { setNavigationShortcut(action, key: newValue) }
    }

    init(checkAtStartup: Bool = true) {
        do {
            bridge = try CoreBridge()
            Task { [weak self] in
                guard let self else { return }
                self.refreshGameInstallations(silent: true)
                self.refreshPackageRecovery()
                self.refreshStagedUpdates()
                await self.refreshAsync(loadProfileMods: true)
                if checkAtStartup && self.didLoadSavedSettings && self.checkForUpdates {
                    self.checkAppUpdate(saveCurrentSettings: false, allowAutomaticStaging: true)
                }
            }
        } catch {
            bridge = nil
            statusMessage = error.localizedDescription
        }
    }

    func openMods() {
        Task { [weak self] in
            await self?.openModsAsync()
        }
    }

    func openModsAsync() async {
        guard let bridge else {
            reportLocalPackageError(waypointString("error.manager_unavailable"))
            return
        }
        let result: Result<[ProfileSummary]?, Error> = await Task.detached(priority: .userInitiated) {
            do {
                if let rows = try bridge.request(["type": "open-mods"]) as? [[String: Any]] {
                    return .success(Self.parseProfiles(from: rows))
                }
                return .success(nil)
            } catch {
                return .failure(error)
            }
        }.value
        switch result {
        case .success(let loadedProfiles):
            if let loadedProfiles {
                profiles = loadedProfiles
                loadProfileModsIfNeeded()
                refreshDeploymentStatus()
            }
        case .failure(let error):
            reportLocalPackageError(error.localizedDescription)
        }
    }

    func refresh(loadProfileMods shouldLoadProfileMods: Bool = true) {
        Task { [weak self] in
            await self?.refreshAsync(loadProfileMods: shouldLoadProfileMods)
        }
    }

    func refreshAsync(loadProfileMods shouldLoadProfileMods: Bool = true) async {
        guard let bridge else { return }
        let capturedAppearanceGeneration = appearanceGeneration
        let result: Result<ShellRefreshSnapshot, Error> = await Task.detached(priority: .userInitiated) {
            do {
                var verifiedCount: Int?
                var moddedAvailable: Bool?
                if let overview = try bridge.request(["type": "get-overview"]) as? [String: Any] {
                    verifiedCount = overview["runtime_verified_cells"] as? Int ?? 0
                    moddedAvailable = overview["modded_launch_available"] as? Bool ?? false
                }
                let parsedProfiles: [ProfileSummary]?
                if let rows = try bridge.request(["type": "list-profiles"]) as? [[String: Any]] {
                    parsedProfiles = Self.parseProfiles(from: rows)
                } else {
                    parsedProfiles = nil
                }
                var loadedAppearance: AppearancePreference?
                var loadedChannel: String?
                var loadedLocale: String?
                var loadedCheck: Bool?
                var loadedDownload: Bool?
                var loadedShortcuts: [String: ShortcutPreference]?
                var didLoad = false
                if let settings = try bridge.request(["type": "get-settings"]) as? [String: Any] {
                    loadedAppearance = AppearancePreference(rawValue: settings["appearance"] as? String ?? "system") ?? .system
                    loadedChannel = settings["update_channel"] as? String ?? "stable"
                    loadedLocale = settings["locale"] as? String ?? "system"
                    let check = settings["check_for_updates_on_start"] as? Bool ?? true
                    loadedCheck = check
                    loadedDownload = check && (settings["download_updates_automatically"] as? Bool ?? false)
                    loadedShortcuts = Self.shortcutPreferences(from: settings["shortcuts"])
                    didLoad = true
                }
                let parsedActivity: [ActivityEntry]?
                if let activityRows = try bridge.request([
                    "type": "list-recent-activity",
                    "limit": 100,
                ]) as? [[String: Any]] {
                    parsedActivity = Self.parseActivityEntries(from: activityRows)
                } else {
                    parsedActivity = nil
                }
                return .success(ShellRefreshSnapshot(
                    runtimeVerifiedCellCount: verifiedCount,
                    moddedLaunchAvailable: moddedAvailable,
                    profiles: parsedProfiles,
                    appearance: loadedAppearance,
                    updateChannel: loadedChannel,
                    locale: loadedLocale,
                    checkForUpdates: loadedCheck,
                    downloadUpdates: loadedDownload,
                    shortcuts: loadedShortcuts,
                    didLoadSettings: didLoad,
                    recentActivity: parsedActivity
                ))
            } catch {
                return .failure(error)
            }
        }.value

        switch result {
        case .success(let snapshot):
            if let verifiedCount = snapshot.runtimeVerifiedCellCount {
                runtimeVerifiedCellCount = verifiedCount
            }
            if let moddedAvailable = snapshot.moddedLaunchAvailable {
                moddedLaunchAvailable = moddedAvailable
            }
            if let loadedProfiles = snapshot.profiles {
                profiles = loadedProfiles
                if shouldLoadProfileMods {
                    loadProfileModsIfNeeded()
                }
            }
            if snapshot.didLoadSettings {
                if appearanceGeneration == capturedAppearanceGeneration,
                   !appearanceSaveWorkerRunning,
                   !settingsSaveInFlight,
                   let loadedAppearance = snapshot.appearance {
                    savedAppearance = loadedAppearance
                    appearance = loadedAppearance
                    loadedAppearance.applyToApplication()
                }
                if !settingsSaveInFlight {
                    if let loadedChannel = snapshot.updateChannel {
                        if updateChannel == savedUpdateChannel {
                            updateChannel = loadedChannel
                        }
                        savedUpdateChannel = loadedChannel
                    }
                    if let loadedLocale = snapshot.locale {
                        if locale == savedLocale {
                            locale = loadedLocale
                        }
                        savedLocale = loadedLocale
                    }
                    if let loadedCheck = snapshot.checkForUpdates {
                        if checkForUpdates == savedCheckForUpdates {
                            checkForUpdates = loadedCheck
                        }
                        savedCheckForUpdates = loadedCheck
                    }
                    if let loadedDownload = snapshot.downloadUpdates {
                        if downloadUpdates == savedDownloadUpdates {
                            downloadUpdates = checkForUpdates && loadedDownload
                        }
                        savedDownloadUpdates = loadedDownload
                    }
                    if let loadedShortcuts = snapshot.shortcuts {
                        if shortcuts == savedShortcuts {
                            shortcuts = loadedShortcuts
                        }
                        savedShortcuts = loadedShortcuts
                    }
                }
                didLoadSavedSettings = true
            }
            if let parsedActivity = snapshot.recentActivity {
                recentActivity = parsedActivity
            }
        case .failure(let error):
            statusMessage = error.localizedDescription
        }
    }
}
