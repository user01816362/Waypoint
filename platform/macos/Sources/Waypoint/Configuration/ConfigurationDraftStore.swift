import Foundation

struct PersistedConfigurationDraftMetadata: Codable, Equatable, Sendable {
    let schemaVersion: Int
    let profileID: String
    let packageID: String
    let baselineRevision: UInt64
    let baselineJSON: String
    let hasOverride: Bool
}

actor ConfigurationDraftStore {
    static let shared = ConfigurationDraftStore()

    private let maximumDraftBytes = 1_048_576
    private let maximumMetadataBytes = 1_048_576 * 6 + 4_096

    private var defaults: UserDefaults { .standard }

    func load(profileID: String, packageID: String) -> (PersistedConfigurationDraftMetadata, String)? {
        let keys = ConfigurationDraftRecovery.storageKeys(profileID: profileID, packageID: packageID)
        guard let metadataData = defaults.data(forKey: keys.metadata),
              metadataData.count <= maximumMetadataBytes,
              let metadata = try? JSONDecoder().decode(PersistedConfigurationDraftMetadata.self, from: metadataData),
              metadata.schemaVersion == 1,
              metadata.profileID == profileID,
              metadata.packageID == packageID,
              metadata.baselineJSON.utf8.count <= maximumDraftBytes,
              let draft = defaults.string(forKey: keys.draft),
              draft.utf8.count <= maximumDraftBytes,
              draft != metadata.baselineJSON else {
            return nil
        }
        return (metadata, draft)
    }

    func updateDraft(_ draft: String, metadata: PersistedConfigurationDraftMetadata) {
        let keys = ConfigurationDraftRecovery.storageKeys(profileID: metadata.profileID, packageID: metadata.packageID)
        guard draft != metadata.baselineJSON, draft.utf8.count <= maximumDraftBytes else {
            defaults.removeObject(forKey: keys.draft)
            return
        }
        if !defaults.bool(forKey: keys.prepared) {
            guard let data = try? JSONEncoder().encode(metadata), data.count <= maximumMetadataBytes else { return }
            defaults.set(data, forKey: keys.metadata)
            defaults.set(true, forKey: keys.prepared)
        }
        defaults.set(draft, forKey: keys.draft)
    }

    func clear(profileID: String, packageID: String) {
        let keys = ConfigurationDraftRecovery.storageKeys(profileID: profileID, packageID: packageID)
        defaults.removeObject(forKey: keys.metadata)
        defaults.removeObject(forKey: keys.draft)
        defaults.removeObject(forKey: keys.prepared)
    }
}

enum ConfigurationDraftRecovery {
    private static let keyPrefix = "com.waypoint.manager.configuration-draft.v1"

    nonisolated static func storageKeys(
        profileID: String,
        packageID: String
    ) -> (metadata: String, draft: String, prepared: String) {
        let profileToken = Data(profileID.utf8).base64EncodedString()
        let packageToken = Data(packageID.utf8).base64EncodedString()
        let identity = "\(keyPrefix).\(profileToken).\(packageToken)"
        return ("\(identity).metadata", "\(identity).text", "\(identity).prepared")
    }

    static func load(profileID: String, packageID: String) async -> (PersistedConfigurationDraftMetadata, String)? {
        await ConfigurationDraftStore.shared.load(profileID: profileID, packageID: packageID)
    }

    static func updateDraft(_ draft: String, metadata: PersistedConfigurationDraftMetadata) async {
        await ConfigurationDraftStore.shared.updateDraft(draft, metadata: metadata)
    }

    static func clear(profileID: String, packageID: String) async {
        await ConfigurationDraftStore.shared.clear(profileID: profileID, packageID: packageID)
    }

    nonisolated static func clearImmediately(profileID: String, packageID: String) {
        let keys = storageKeys(profileID: profileID, packageID: packageID)
        let defaults = UserDefaults.standard
        defaults.removeObject(forKey: keys.metadata)
        defaults.removeObject(forKey: keys.draft)
        defaults.removeObject(forKey: keys.prepared)
    }
}
