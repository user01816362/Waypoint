import Foundation

struct ActivityEntry: Identifiable, Equatable, Sendable {
    let id: String
    let timestampUnixMillis: UInt64
    let code: String
    let component: String
    let level: String

    var date: Date {
        Date(timeIntervalSince1970: Double(timestampUnixMillis) / 1_000)
    }

    var title: String {
        let key: String
        switch code {
        case "profile_created": key = "activity.event.profile_created"
        case "profile_selected": key = "activity.event.profile_selected"
        case "profile_cloned": key = "activity.event.profile_cloned"
        case "profile_renamed": key = "activity.event.profile_renamed"
        case "profile_deleted": key = "activity.event.profile_deleted"
        case "profile_restored": key = "activity.event.profile_restored"
        case "profile_exported": key = "activity.event.profile_exported"
        case "profile_imported": key = "activity.event.profile_imported"
        case "profile_folder_sync_checked": key = "activity.event.profile_folder_sync_checked"
        case "profile_folder_sync_resolved": key = "activity.event.profile_folder_sync_resolved"
        case "app_update_checked": key = "activity.event.app_update_checked"
        case "app_update_staged": key = "activity.event.app_update_staged"
        case "app_update_operation_failed": key = "activity.event.app_update_operation_failed"
        case "package_staging_discarded": key = "activity.event.package_staging_discarded"
        case "package_uninstall_restored": key = "activity.event.package_uninstall_restored"
        case "settings_saved": key = "activity.event.settings_saved"
        case "setup_resumed": key = "activity.event.setup_resumed"
        case "setup_advanced": key = "activity.event.setup_advanced"
        case "setup_skipped": key = "activity.event.setup_skipped"
        case "setup_reset": key = "activity.event.setup_reset"
        case "setup_installation_selected": key = "activity.event.setup_installation_selected"
        case "setup_profile_selected": key = "activity.event.setup_profile_selected"
        case "setup_reviewed": key = "activity.event.setup_reviewed"
        case "manager_request_failed": key = "activity.event.manager_request_failed"
        default: key = "activity.event.unknown"
        }
        return waypointString(key)
    }

    var componentLabel: String {
        let key: String
        switch component {
        case "catalog": key = "activity.component.catalog"
        case "package": key = "activity.component.package"
        case "profile": key = "activity.component.profile"
        case "loader": key = "activity.component.loader"
        case "payload": key = "activity.component.game_integration"
        case "update": key = "activity.component.update"
        case "recovery": key = "activity.component.recovery"
        default: key = "activity.component.manager"
        }
        return waypointString(key)
    }

    var levelLabel: String {
        let key: String
        switch level {
        case "warning": key = "activity.level.warning"
        case "error": key = "activity.level.error"
        default: key = "activity.level.information"
        }
        return waypointString(key)
    }
}

struct PackageRecoveryOperation: Identifiable, Equatable, Sendable {
    let id: String
    let kind: String
    let packageID: String?
    let version: String?
    let affectedFiles: [String]
    let totalFileCount: Int
    let affectedFilesTruncated: Bool
    let totalFileBytes: UInt64
    let canRestore: Bool
    let reasonCode: String?

    static func parse(_ row: [String: Any]) -> PackageRecoveryOperation? {
        guard let id = row["operation_id"] as? String,
              let kind = row["kind"] as? String,
              let files = row["affected_files"] as? [String],
              let canRestore = row["can_restore"] as? Bool else { return nil }
        return PackageRecoveryOperation(
            id: id,
            kind: kind,
            packageID: row["package_id"] as? String,
            version: row["version"] as? String,
            affectedFiles: files,
            totalFileCount: (row["total_file_count"] as? NSNumber)?.intValue ?? files.count,
            affectedFilesTruncated: row["affected_files_truncated"] as? Bool ?? false,
            totalFileBytes: (row["total_file_bytes"] as? NSNumber)?.uint64Value ?? 0,
            canRestore: canRestore,
            reasonCode: row["reason_code"] as? String
        )
    }

    var packageLabel: String {
        guard let packageID, let version else { return id }
        return "\(packageID) · \(version)"
    }

    var reasonDescription: String? {
        guard let reasonCode else { return nil }
        let key: String
        switch reasonCode {
        case "ownership-record-missing": key = "recovery.reason.ownership_record_missing"
        case "destination-exists": key = "recovery.reason.destination_exists"
        case "ownership-verification-failed": key = "recovery.reason.ownership_verification_failed"
        case "incomplete-staging": key = "recovery.reason.incomplete_staging"
        case "verification-required": key = "recovery.reason.verification_required"
        default: key = "recovery.reason.unavailable"
        }
        return waypointString(key)
    }
}

enum PackageRecoveryTaskResult: Sendable {
    case listed([PackageRecoveryOperation])
    case completed
    case failed(String)
}

enum PackageRecoveryPreviewResult: Sendable {
    case previewed(PackageRecoveryOperation)
    case failed(String)
}
