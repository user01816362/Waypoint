import Foundation

let maximumProfileArchiveBytes = 8 * 1024 * 1024

enum ProfileTarget: Equatable, Sendable {
    case unassigned
    case installation(String)
    case game(String)

    init?(jsonValue: Any?) {
        guard let value = jsonValue as? [String: Any],
              let kind = value["kind"] as? String else { return nil }
        switch kind {
        case "unassigned": self = .unassigned
        case "installation":
            guard let id = value["installation_id"] as? String, !id.isEmpty else { return nil }
            self = .installation(id)
        case "game":
            guard let id = value["game_id"] as? String, !id.isEmpty else { return nil }
            self = .game(id)
        default: return nil
        }
    }

    var requestValue: [String: String] {
        switch self {
        case .unassigned: return ["kind": "unassigned"]
        case .installation(let id): return ["kind": "installation", "installation_id": id]
        case .game(let id): return ["kind": "game", "game_id": id]
        }
    }
}

struct ProfileSummary: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let target: ProfileTarget
    let targetDisplayName: String?
    var revision: UInt64
    let installedCount: Int
    var enabledCount: Int
    let isActive: Bool
}
