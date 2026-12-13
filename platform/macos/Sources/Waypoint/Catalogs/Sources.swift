import SwiftUI

struct CatalogStatusMessage: View {
    let message: String
    let error: String?
    let isWorking: Bool

    var body: some View {
        if !message.isEmpty || error != nil {
            VStack(alignment: .leading, spacing: 6) {
                if !message.isEmpty {
                    HStack {
                        Label(message, systemImage: "info.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 8)
                        if isWorking {
                            ProgressView()
                                .accessibilityLabel(message)
                        }
                    }
                }
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityLabel(waypointString("catalog.error_with_message", waypointString("catalog.error_status"), error))
                }
            }
        }
    }
}

struct CatalogSourceCard: View {
    let name: String
    let origin: String
    let enabled: Bool
    let indexURL: String
    let cachedPackageCount: Int?
    let fetchedAtUnixSeconds: UInt64?
    let freshness: String
    let lastRefreshStatus: String
    let lastRefreshAttemptAtUnixSeconds: UInt64?
    let lastRefreshErrorCode: String?
    let isWorking: Bool
    let onSetEnabled: (Bool) -> Void
    let onRefresh: () -> Void
    let onRemove: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(name).font(.headline)
                        Text(catalogOriginLabel(origin)).font(.caption).foregroundStyle(.secondary)
                        Spacer(minLength: 8)
                        stateLabel
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        Text(name).font(.headline)
                        Text(catalogOriginLabel(origin)).font(.caption).foregroundStyle(.secondary)
                        stateLabel
                    }
                }
                Text(verbatim: indexURL)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Label(catalogFreshnessLabel(freshness), systemImage: "clock")
                    Text(catalogCacheCountLabel(cachedPackageCount))
                    if let fetched = fetchedAtUnixSeconds {
                        Text(waypointString(
                            "catalog.fetched_at",
                            Date(timeIntervalSince1970: TimeInterval(fetched)).formatted(date: .abbreviated, time: .shortened)
                        ))
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Label(waypointString("catalog.last_refresh_this_session"), systemImage: "arrow.clockwise")
                    Text(catalogRefreshSessionStatus(lastRefreshStatus))
                    if let lastRefreshErrorCode {
                        Text(verbatim: "· \(lastRefreshErrorCode)")
                    }
                    if let attempted = lastRefreshAttemptAtUnixSeconds {
                        Text(Date(timeIntervalSince1970: TimeInterval(attempted)).formatted(date: .abbreviated, time: .shortened))
                    }
                }
                .font(.caption)
                .foregroundStyle(lastRefreshStatus == "failed" ? .orange : .secondary)
                ViewThatFits(in: .horizontal) {
                    HStack {
                        Button(
                            waypointString(enabled ? "catalog.source_disable" : "catalog.source_enable"),
                            systemImage: enabled ? "pause.circle" : "checkmark.circle"
                        ) {
                            onSetEnabled(!enabled)
                        }
                        .help(waypointString(enabled ? "catalog.source_disable_help" : "catalog.source_enable_help"))
                        .disabled(isWorking)
                        Button(waypointString("catalog.source_refresh"), systemImage: "arrow.clockwise", action: onRefresh)
                            .disabled(isWorking)
                        if origin == "user-added" {
                            Button(waypointString("catalog.source_remove"), systemImage: "trash", role: .destructive, action: onRemove)
                                .help(waypointString("catalog.source_remove_help"))
                                .disabled(isWorking)
                        }
                        Spacer(minLength: 0)
                    }
                    VStack(alignment: .leading) {
                        Button(
                            waypointString(enabled ? "catalog.source_disable" : "catalog.source_enable"),
                            systemImage: enabled ? "pause.circle" : "checkmark.circle"
                        ) {
                            onSetEnabled(!enabled)
                        }
                        .help(waypointString(enabled ? "catalog.source_disable_help" : "catalog.source_enable_help"))
                        .disabled(isWorking)
                        Button(waypointString("catalog.source_refresh"), systemImage: "arrow.clockwise", action: onRefresh)
                            .disabled(isWorking)
                        if origin == "user-added" {
                            Button(waypointString("catalog.source_remove"), systemImage: "trash", role: .destructive, action: onRemove)
                                .help(waypointString("catalog.source_remove_help"))
                                .disabled(isWorking)
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .contain)
    }

    private var stateLabel: some View {
        Label(
            waypointString(enabled ? "catalog.source_enabled" : "catalog.source_disabled"),
            systemImage: enabled ? "checkmark.circle" : "pause.circle"
        )
        .foregroundStyle(enabled ? Color.primary : Color.secondary)
    }
}

private func catalogRefreshSessionStatus(_ status: String) -> String {
    switch status {
    case "running": waypointString("catalog.refresh_session_running")
    case "succeeded": waypointString("catalog.refresh_session_succeeded")
    case "failed": waypointString("catalog.refresh_session_failed")
    default: waypointString("catalog.refresh_session_not_checked")
    }
}
