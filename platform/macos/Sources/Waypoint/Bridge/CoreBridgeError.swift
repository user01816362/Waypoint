import Foundation

enum CoreBridgeError: LocalizedError, Sendable {
    case unavailable
    case versionMismatch
    case invalidResponse
    case requestFailed(String)

    var errorDescription: String? {
        switch self {
        case .unavailable: waypointString("error.manager_unavailable")
        case .versionMismatch: waypointString("error.version_mismatch")
        case .invalidResponse: waypointString("error.invalid_response")
        case .requestFailed(let message): message
        }
    }
}
