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

    var profiles: [ProfileSummary] = []
    var gameInstallations: [GameInstallation] = []
    var installationMetadata: [String: CachedInstallationMetadata] = [:]
    var installationIcons: [String: NSImage] = [:]
    var didLoadGameInstallations = false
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
    var profileLoadOrder: [String] = []
    var profileFileConflicts: [ProfileFileConflict] = []
    var profileHealthReport: ProfileHealthReport?
    var profileHealthIsLoading = false
    var profileHealthRequestID: UUID?
    var pendingCascadeToggle: ModTogglePreview?
    var selectedConfigurationPackageID: String?
    var selectedSettingsTab: SettingsTab = .general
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
    var configFileDraftIsDirty = false
    var jsonConfigurationDraftIsDirty = false

    var configurationDraftIsDirty: Bool {
        configFileDraftIsDirty || jsonConfigurationDraftIsDirty
    }
    var profileModsStatusMessage = ""
    var profileModsErrorMessage: String?
    var profileModsOperationErrorMessage: String?
    var localPackageReview: LocalPackageReview?
    var activeLocalPackageFileAccess: SecurityScopedFileAccess?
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

    var activeProfile: ProfileSummary? {
        let target = selectedProfileTarget
        return profiles.first { $0.isActive && $0.target == target }
    }

    var selectedProfileTarget: ProfileTarget {
        guard let installation = selectedInstallation else { return .unassigned }
        return profileTarget(for: installation)
    }

    var shouldPollDownloads: Bool {
        appUpdateStageInProgress
            || catalogPackageDownloadIsRunning
            || profileUpdateIsRunning
            || !downloads.isEmpty
    }

    subscript(navigationShortcutKey action: String) -> String {
        get { shortcuts[action]?.key ?? "" }
        set { setNavigationShortcut(action, key: newValue) }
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
              pendingModToggleIDs.isEmpty,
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
            Task { [weak self] in
                guard let self else { return }
                self.refreshGameInstallations(silent: true)
                self.refreshPackageRecovery()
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

    nonisolated static func parseProfiles(from rows: [[String: Any]]) -> [ProfileSummary] {
        rows.compactMap { row in
            guard let id = row["id"] as? String,
                  let name = row["name"] as? String,
                  let target = ProfileTarget(jsonValue: row["target"]) else { return nil }
            return ProfileSummary(
                id: id,
                name: name,
                target: target,
                targetDisplayName: row["target_display_name"] as? String,
                revision: CoreBridge.nonnegativeUInt64(row["revision"]) ?? 0,
                installedCount: CoreBridge.nonnegativeInt(row["installed_package_count"]) ?? 0,
                enabledCount: CoreBridge.nonnegativeInt(row["enabled_package_count"]) ?? 0,
                isActive: row["is_active"] as? Bool ?? false
            )
        }
    }

    nonisolated static func parseActivityEntries(from rows: [[String: Any]]) -> [ActivityEntry] {
        var counts: [String: Int] = [:]
        var chronological: [ActivityEntry] = []
        chronological.reserveCapacity(rows.count)
        for row in rows.reversed() {
            guard let timestamp = CoreBridge.nonnegativeUInt64(row["timestamp_unix_millis"]),
                  let code = row["code"] as? String,
                  let component = row["component"] as? String,
                  let level = row["level"] as? String else { continue }
            let baseKey = "\(timestamp)-\(component)-\(code)-\(level)"
            let occurrence = counts[baseKey, default: 0]
            counts[baseKey] = occurrence + 1
            chronological.append(ActivityEntry(
                id: "\(baseKey)-\(occurrence)",
                timestampUnixMillis: timestamp,
                code: code,
                component: component,
                level: level
            ))
        }
        return chronological.reversed()
    }

    nonisolated static func parseDownloads(from result: [String: Any]) -> [Download]? {
        guard let rows = result["downloads"] as? [[String: Any]] else { return nil }
        return rows.compactMap { row in
            guard let id = CoreBridge.nonnegativeUInt64(row["id"]),
                  let completed = CoreBridge.numericValue(row["completed_bytes"])?.int64Value,
                  let total = CoreBridge.numericValue(row["total_bytes"])?.int64Value,
                  let cancelling = row["cancel_requested"] as? Bool else { return nil }
            return Download(
                id: id,
                manager: row["kind"] as? String == "manager",
                completed: completed,
                total: total,
                cancelling: cancelling
            )
        }
    }

    nonisolated static func metadataMap(for installations: [GameInstallation]) -> [String: CachedInstallationMetadata] {
        Dictionary(uniqueKeysWithValues: installations.map { ($0.id, CachedInstallationMetadata.load(for: $0)) })
    }
}
