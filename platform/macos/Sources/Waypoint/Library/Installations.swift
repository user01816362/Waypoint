import Foundation

struct InstallationLaunchOptions: Equatable, Sendable {
    let customArgs: String
    let protonDLLOverride: String?

    static let empty = InstallationLaunchOptions(customArgs: "", protonDLLOverride: nil)
}

struct LaunchPlan: Equatable, Sendable {
    let installationID: String
    let launchOptions: InstallationLaunchOptions
    let parsedEnv: [String: String]
    let parsedPrefix: [String]
    let parsedArgs: [String]
    let protonDetected: Bool
    let suggestedDLLOverride: String?
    let effectiveDLLOverride: String?
    let executionEnvironment: String
    let steamLaunchOptionsPreview: String?
    let standardLaunchURI: String?
    let moddedLaunchAvailable: Bool
    let notes: [String]
}

struct SaveLaunchOptionsResult: Equatable, Sendable {
    let installationID: String
    let launchOptions: InstallationLaunchOptions
    let launchPlan: LaunchPlan
}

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
    let launchOptions: InstallationLaunchOptions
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

struct GameRuntimeInspection: Equatable, Sendable {
    let executableFormat: String?
    let architectures: [String]
    let primaryExecutable: String?
    let engine: String
    let runtime: String
    let executionEnvironment: String
    let detectedLoaders: [String]
    let evidence: [String]

    var formattedArchitectures: String {
        let unique = Set(architectures)
        if unique.contains("arm64") && unique.contains("x86_64") {
            return waypointString("library.runtime_arch_universal", architectures.joined(separator: ", "))
        }
        if architectures.isEmpty {
            return waypointString("library.runtime_unknown")
        }
        return architectures.joined(separator: ", ")
    }

    var engineDisplayName: String {
        switch engine {
        case "unity-mono": "Unity (Mono)"
        case "unity-il2cpp": "Unity (IL2CPP)"
        case "godot": "Godot"
        case "unreal": "Unreal Engine"
        case "unknown": waypointString("library.runtime_unknown")
        default: engine
        }
    }

    var runtimeDisplayName: String {
        switch runtime {
        case "mono": "Mono"
        case "il2cpp": "IL2CPP"
        case "gdscript-native": "GDScript / Native"
        case "native": waypointString("library.runtime_env_native")
        case "unknown": waypointString("library.runtime_unknown")
        default: runtime
        }
    }

    var environmentDisplayName: String {
        executionEnvironmentDisplayName(executionEnvironment)
    }

    var formattedLoaders: String {
        guard !detectedLoaders.isEmpty else {
            return waypointString("library.runtime_loaders_none")
        }
        return detectedLoaders.map { loader in
            switch loader {
            case "bepinex": "BepInEx"
            case "unity-doorstop": "Doorstop"
            case "melonloader": "MelonLoader"
            case "gdweave": "GDWeave"
            case "lovely": "Lovely"
            default: loader
            }
        }.joined(separator: ", ")
    }
}

struct GameRuntimeInspectionResponse: Equatable, Sendable {
    let installationID: String
    let present: Bool
    let inspection: GameRuntimeInspection
}

func executionEnvironmentDisplayName(_ value: String) -> String {
    switch value {
    case "native": waypointString("library.runtime_env_native")
    case "macos-rosetta": waypointString("library.runtime_env_rosetta")
    case "steam-proton": waypointString("library.runtime_env_proton")
    case "windows-emulation": waypointString("library.runtime_env_windows_emulation")
    case "incompatible-arch": waypointString("library.runtime_env_incompatible_arch")
    case "unknown": waypointString("library.runtime_unknown")
    default: value
    }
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

enum StandardLaunchTaskResult: Sendable {
    case route(StandardLaunchRoute)
    case failure(String)
}

enum StandardLaunchRecordResult: Sendable {
    case recorded
    case failure(String)
}
