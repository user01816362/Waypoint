import Foundation

struct GameInstallation: Identifiable, Equatable, Sendable {
    let id: String
    let gameID: String?
    let displayName: String
    let path: String
    let source: String
    let providerProductID: String?
    let providerBuildID: String?
    let identityStatus: String
    let identityEvidence: [String]
    let isSelected: Bool
    let present: Bool
    let standardLaunchAvailable: Bool
    let standardLaunchUnavailableReason: String?
    let moddedLaunchAvailable: Bool
    let compatibilityStatus: String
}

struct GameDiscoveryResult: Sendable {
    let installations: [GameInstallation]
    let discoveredCount: Int
    let totalInstallations: Int
    let providerWarningCount: Int
}

struct StandardLaunchRoute: Sendable {
    let installationID: String
    let uri: URL
}

enum GameLibraryTaskResult: Sendable {
    case loaded([GameInstallation])
    case discovered(GameDiscoveryResult)
    case added([GameInstallation])
    case selected([GameInstallation])
    case removed([GameInstallation])
    case failure(String)
}

final class GameFolderAccess: @unchecked Sendable {
    let url: URL
    private let shouldStopAccessing: Bool

    init(url: URL) {
        self.url = url
        shouldStopAccessing = url.startAccessingSecurityScopedResource()
    }

    deinit {
        if shouldStopAccessing {
            url.stopAccessingSecurityScopedResource()
        }
    }
}

private enum GameFolderTaskResult: Sendable {
    case success([GameInstallation])
    case failure(String)
}

enum StandardLaunchTaskResult: Sendable {
    case route(StandardLaunchRoute)
    case failure(String)
}

enum StandardLaunchRecordResult: Sendable {
    case recorded
    case failure(String)
}
