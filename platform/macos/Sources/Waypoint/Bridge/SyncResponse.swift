import Foundation

extension CoreBridge {
    static func profileFolderSyncOutcome(from value: Any) throws -> ProfileFolderSyncOutcome {
        guard let result = value as? [String: Any],
              let sync = result["sync"] as? [String: Any],
              let status = sync["status"] as? String else {
            throw CoreBridgeError.invalidResponse
        }
        let sharedRevision = (sync["shared_revision"] as? NSNumber)?.uint64Value
        switch status {
        case "published":
            guard let sharedRevision else { throw CoreBridgeError.invalidResponse }
            return .published(sharedRevision: sharedRevision)
        case "pulled":
            guard let sharedRevision,
                  let localRevision = (sync["local_revision"] as? NSNumber)?.uint64Value else {
                throw CoreBridgeError.invalidResponse
            }
            return .pulled(sharedRevision: sharedRevision, localRevision: localRevision)
        case "unchanged":
            guard let sharedRevision else { throw CoreBridgeError.invalidResponse }
            return .unchanged(sharedRevision: sharedRevision)
        case "conflict":
            guard let localCopy = sync["local_copy"] as? String else {
                throw CoreBridgeError.invalidResponse
            }
            return .conflict(
                sharedRevision: sharedRevision,
                localCopy: localCopy,
                sharedCopy: sync["shared_copy"] as? String
            )
        default:
            throw CoreBridgeError.invalidResponse
        }
    }
}
