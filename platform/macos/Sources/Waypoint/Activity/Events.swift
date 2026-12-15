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
        let key = "activity.event.\(code)"
        let resolved = waypointString(key)
        return resolved == key ? waypointString("activity.event.unknown") : resolved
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
