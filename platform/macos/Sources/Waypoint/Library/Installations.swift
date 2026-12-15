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

struct CachedInstallationMetadata: Equatable, Sendable {
    let standardizedPath: String
    let localVersion: String?
    let canLaunchLocalApp: Bool

    static func load(for installation: GameInstallation) -> CachedInstallationMetadata {
        let url = URL(fileURLWithPath: installation.path).standardizedFileURL
        guard installation.present,
              installation.source == "manual",
              url.pathExtension.lowercased() == "app",
              let bundle = Bundle(url: url) else {
            return CachedInstallationMetadata(
                standardizedPath: url.path,
                localVersion: nil,
                canLaunchLocalApp: false
            )
        }
        let rawVersion = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        let localVersion: String?
        if let rawVersion,
           !rawVersion.isEmpty,
           rawVersion.utf8.count <= 256,
           rawVersion.rangeOfCharacter(from: .controlCharacters) == nil {
            localVersion = rawVersion
        } else {
            localVersion = nil
        }
        return CachedInstallationMetadata(
            standardizedPath: url.path,
            localVersion: localVersion,
            canLaunchLocalApp: bundle.executableURL != nil
        )
    }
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
    case loaded([GameInstallation], [String: CachedInstallationMetadata])
    case discovered(GameDiscoveryResult, [String: CachedInstallationMetadata])
    case added([GameInstallation], [String: CachedInstallationMetadata])
    case selected([GameInstallation], [String: CachedInstallationMetadata])
    case removed([GameInstallation], [String: CachedInstallationMetadata])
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
