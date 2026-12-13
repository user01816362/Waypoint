import SwiftUI

func catalogInstallActionLabel(_ action: ProfileModUpdatePlanAction) -> String {
    switch action {
    case .add: waypointString("catalog.install_plan_action_add")
    case .update: waypointString("catalog.install_plan_action_update")
    case .keep: waypointString("catalog.install_plan_action_keep")
    }
}

func resolutionPreviewLines(_ preview: CatalogResolutionPreview) -> [String] {
    let status: String
    switch preview.status {
    case "ready": status = waypointString("catalog.resolution_ready")
    case "blocked": status = waypointString("catalog.resolution_blocked")
    default: status = waypointString("catalog.resolution_not_evaluated")
    }
    var lines = [status]
    if !preview.packages.isEmpty {
        lines.append(preview.packages.joined(separator: " · "))
    }
    if let error = resolutionPreviewErrorLine(preview) {
        lines.append(error)
    }
    lines.append(waypointString("catalog.resolution_scope_notice"))
    return lines
}

private func resolutionPreviewErrorLine(_ preview: CatalogResolutionPreview) -> String? {
    switch preview.errorCode {
    case "catalog-invalid":
        return waypointString("catalog.resolution_error_catalog_invalid")
    case "catalog-unavailable":
        return waypointString("catalog.resolution_error_catalog_unavailable")
    case "package-not-found", "version-not-found":
        return waypointString("catalog.resolution_error_package_unavailable")
    case "dependency-missing":
        return waypointString("catalog.resolution_error_dependency_missing", preview.packageID ?? "")
    case "dependency-version-unavailable":
        return waypointString("catalog.resolution_error_dependency_version", preview.packageID ?? "")
    case "dependency-source-ambiguous":
        return waypointString("catalog.resolution_error_ambiguous_source", preview.packageID ?? "")
    case "package-conflict":
        return waypointString(
            "catalog.resolution_error_conflict",
            preview.packageID ?? "",
            preview.conflictingPackageID ?? ""
        )
    case "dependency-cycle":
        return waypointString("catalog.resolution_error_cycle", preview.packageID ?? "")
    case "search-limit":
        return waypointString("catalog.resolution_error_search_limit")
    case "preview-limit":
        return waypointString("catalog.resolution_error_preview_limit")
    default:
        return nil
    }
}

struct CatalogReleaseSection: View {
    let title: String
    let emptyMessage: String
    let values: [String]

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.subheadline.weight(.semibold))
            if values.isEmpty {
                Text(emptyMessage).foregroundStyle(.secondary)
            } else {
                ForEach(Array(values.enumerated()), id: \.offset) { entry in
                    Text(entry.element)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }
}

func catalogFreshnessLabel(_ freshness: String) -> String {
    switch freshness {
    case "fresh": waypointString("catalog.freshness_fresh")
    case "stale": waypointString("catalog.freshness_stale")
    case "clock-skew": waypointString("catalog.freshness_clock_skew")
    case "missing": waypointString("catalog.freshness_missing")
    default: waypointString("catalog.freshness_unknown")
    }
}

func catalogOriginLabel(_ origin: String) -> String {
    switch origin {
    case "included": waypointString("catalog.source_origin_included")
    case "user-added": waypointString("catalog.source_origin_user_added")
    default: waypointString("catalog.source_origin_unknown")
    }
}

func catalogCacheCountLabel(_ count: Int?) -> String {
    guard let count else { return waypointString("catalog.cache_missing") }
    return waypointString("catalog.cache_count", String(count))
}
