import SwiftUI

struct DownloadProgressRow: View {
    let download: ShellModel.Download
    let onCancel: () -> Void

    private var title: String {
        download.manager ? "Waypoint" : waypointString("navigation.mods")
    }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            if download.total > 0 {
                ProgressView(
                    value: Double(min(download.completed, download.total)),
                    total: Double(download.total)
                ) {
                    Text(title)
                } currentValueLabel: {
                    Text(verbatim: download.completed.formatted(.byteCount(style: .file)) + " / " +
                         download.total.formatted(.byteCount(style: .file)))
                }
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    Text(title)
                        .font(.callout.weight(.medium))
                    ProgressView()
                        .progressViewStyle(.linear)
                    if download.completed > 0 {
                        Text(download.completed.formatted(.byteCount(style: .file)))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            Button(waypointString("download.cancel"), action: onCancel)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(download.cancelling)
        }
        .padding(12)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }
}

struct DiagnosticsRecoveryPanel: View {
    @Bindable var model: ShellModel
    let onPreview: () -> Void
    let onSave: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            PackageRecoverySection(model: model)

            if !model.stagedUpdateTags.isEmpty {
                GroupBox(waypointString("settings.staged_recovery_heading")) {
                    HStack(spacing: 12) {
                        Label(
                            waypointString("settings.staged_recovery_count", model.stagedUpdateTags.count.formatted()),
                            systemImage: "arrow.down.app"
                        )
                        .font(.callout)
                        Spacer(minLength: 8)
                        Button(waypointString("settings.staged_open_updates")) {
                            model.selectedSettingsTab = .updates
                        }
                        .buttonStyle(.glass)
                        .controlSize(.small)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }

            GroupBox {
                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        Text(waypointString("activity.recent_heading"))
                            .font(.headline)
                        Spacer()
                        Button(waypointString("activity.clear"), systemImage: "eraser", action: model.clearRecentActivity)
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(model.recentActivity.isEmpty)
                        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise", action: model.refreshActivity)
                            .labelStyle(.iconOnly)
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .help(waypointString("action.refresh"))
                    }

                    if model.recentActivity.isEmpty {
                        Label(waypointString("activity.no_recent_operations"), systemImage: "clock")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .padding(.vertical, 8)
                    } else {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(model.recentActivity) { entry in
                                RecentActivityRow(entry: entry)
                                if entry.id != model.recentActivity.last?.id {
                                    Divider()
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }

            GroupBox(waypointString("activity.diagnostics")) {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 8) {
                        Button(waypointString("activity.preview_support_bundle"), systemImage: "doc.text.magnifyingglass", action: onPreview)
                            .buttonStyle(.glassProminent)
                        Button(waypointString("activity.save_preview"), systemImage: "square.and.arrow.down", action: onSave)
                            .buttonStyle(.glass)
                            .disabled(model.diagnosticPreview == nil)
                            .help(model.diagnosticPreview == nil
                                ? waypointString("activity.save_preview_unavailable")
                                : waypointString("activity.save_preview_help"))
                    }

                    if let preview = model.diagnosticPreview {
                        ScrollView {
                            Text(preview)
                                .font(.caption.monospaced())
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(10)
                        }
                        .frame(minHeight: 120, maxHeight: 260)
                        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 10))
                        .overlay {
                            RoundedRectangle(cornerRadius: 10)
                                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                                .allowsHitTesting(false)
                        }
                        .accessibilityLabel(waypointString("activity.redacted_preview_accessibility"))
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .task {
            model.refreshActivity()
            model.refreshPackageRecovery()
            model.refreshStagedUpdates()
        }
    }
}
