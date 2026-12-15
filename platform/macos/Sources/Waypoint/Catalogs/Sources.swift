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
                                .controlSize(.small)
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

struct CatalogSourcesSection: View {
    let catalogs: [CatalogSummary]
    let presets: [CatalogPresetSummary]
    let activeGameID: String?
    let isLoading: Bool
    let isMutationRunning: Bool
    let onAddCustom: () -> Void
    let onSelectPreset: (CatalogPresetSummary) -> Void
    let onRefreshSources: () -> Void
    let onSetEnabled: (CatalogSummary, Bool) -> Void
    let onRefreshCatalog: (CatalogSummary) -> Void
    let onRemoveCatalog: (CatalogSummary) -> Void

    private var isWorking: Bool {
        isLoading || isMutationRunning
    }

    private var sortedPresets: [CatalogPresetSummary] {
        guard let activeGameID, !activeGameID.isEmpty else { return presets }
        return presets.sorted { left, right in
            let leftMatch = left.gameID == activeGameID
            let rightMatch = right.gameID == activeGameID
            if leftMatch != rightMatch { return leftMatch }
            return left.name.localizedStandardCompare(right.name) == .orderedAscending
        }
    }

    var body: some View {
        GroupBox(waypointString("catalog.sources_heading")) {
            VStack(alignment: .leading, spacing: 14) {
                Text(waypointString("catalog.sources_description"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) {
                        actionButtons
                        Spacer(minLength: 0)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        actionButtons
                    }
                }

                if isLoading && catalogs.isEmpty {
                    ProgressView(waypointString("catalog.loading_sources"))
                } else if catalogs.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("catalog.no_sources"), systemImage: "shippingbox")
                    } description: {
                        Text(waypointString("catalog.no_sources_description"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(catalogs) { catalog in
                            CatalogSourceCard(
                                name: catalog.name,
                                origin: catalog.origin,
                                format: catalog.format,
                                enabled: catalog.enabled,
                                indexURL: catalog.indexURL,
                                cachedPackageCount: catalog.cachedPackageCount,
                                fetchedAtUnixSeconds: catalog.fetchedAtUnixSeconds,
                                freshness: catalog.freshness,
                                lastRefreshStatus: catalog.lastRefreshStatus,
                                lastRefreshAttemptAtUnixSeconds: catalog.lastRefreshAttemptAtUnixSeconds,
                                lastRefreshErrorCode: catalog.lastRefreshErrorCode,
                                isWorking: isWorking,
                                onSetEnabled: { enabled in onSetEnabled(catalog, enabled) },
                                onRefresh: { onRefreshCatalog(catalog) },
                                onRemove: { onRemoveCatalog(catalog) }
                            )
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private var actionButtons: some View {
        if !sortedPresets.isEmpty {
            Menu {
                ForEach(sortedPresets) { preset in
                    Button {
                        onSelectPreset(preset)
                    } label: {
                        if preset.alreadyAdded {
                            Label(preset.name, systemImage: "checkmark")
                        } else {
                            Text(preset.name)
                        }
                    }
                    .disabled(preset.alreadyAdded)
                }
            } label: {
                Label(waypointString("catalog.add_community_catalog"), systemImage: "sparkles")
            }
            .menuStyle(.button)
            .buttonStyle(.glassProminent)
            .disabled(isWorking)
        }

        Button(waypointString("catalog.add_source"), systemImage: "plus", action: onAddCustom)
            .buttonStyle(.glass)
            .disabled(isWorking)

        Button(waypointString("catalog.refresh_sources"), systemImage: "arrow.clockwise", action: onRefreshSources)
            .buttonStyle(.glass)
            .disabled(isWorking)
    }
}

struct CatalogSourceCard: View {
    let name: String
    let origin: String
    let format: CatalogFormat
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
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(name).font(.headline)
                        formatBadge
                        Text(catalogOriginLabel(origin)).font(.caption).foregroundStyle(.secondary)
                        Spacer(minLength: 8)
                        stateLabel
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 6) {
                            Text(name).font(.headline)
                            formatBadge
                        }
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
                .foregroundStyle(lastRefreshStatus == "failed" ? Color.orange : Color.secondary)
                ViewThatFits(in: .horizontal) {
                    HStack {
                        sourceCardButtons
                        Spacer(minLength: 0)
                    }
                    VStack(alignment: .leading) {
                        sourceCardButtons
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .contain)
    }

    private var formatBadge: some View {
        Text(format.displayName)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(format == .thunderstoreV1 ? Color.accentColor : Color.secondary)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background {
                Capsule().fill((format == .thunderstoreV1 ? Color.accentColor : Color.secondary).opacity(0.14))
            }
    }

    @ViewBuilder
    private var sourceCardButtons: some View {
        Button(
            waypointString(enabled ? "catalog.source_disable" : "catalog.source_enable"),
            systemImage: enabled ? "pause.circle" : "checkmark.circle"
        ) {
            onSetEnabled(!enabled)
        }
        .buttonStyle(.glass)
        .help(waypointString(enabled ? "catalog.source_disable_help" : "catalog.source_enable_help"))
        .disabled(isWorking)

        Button(waypointString("catalog.source_refresh"), systemImage: "arrow.clockwise", action: onRefresh)
            .buttonStyle(.glass)
            .disabled(isWorking)

        if origin == "user-added" {
            Button(waypointString("catalog.source_remove"), systemImage: "trash", role: .destructive, action: onRemove)
                .buttonStyle(.glass)
                .help(waypointString("catalog.source_remove_help"))
                .disabled(isWorking)
        }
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
