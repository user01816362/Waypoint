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

struct ActivityScreen: View {
    @Bindable var model: ShellModel
    let onPreview: () -> Void
    let onSave: () -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.activity"), subtitle: waypointString("activity.subtitle")) {
            ForEach(model.downloads) { download in
                DownloadProgressRow(
                    download: download,
                    onCancel: { model.refreshDownloads(cancel: download.id) }
                )
            }
            PackageRecoverySection(model: model)

            GroupBox {
                VStack(alignment: .leading, spacing: 14) {
                    HStack {
                        Text(waypointString("activity.recent_heading"))
                            .font(.headline)
                        Spacer()
                        Button(waypointString("activity.clear"), systemImage: "eraser", action: model.clearRecentActivity)
                            .disabled(model.recentActivity.isEmpty)
                        Button(waypointString("action.refresh"), systemImage: "arrow.clockwise", action: model.refreshActivity)
                    }

                    if model.recentActivity.isEmpty {
                        ContentUnavailableView {
                            Label(waypointString("activity.no_recent_operations"), systemImage: "clock")
                        } description: {
                            Text(waypointString("activity.no_activity_description"))
                        }
                        .frame(maxWidth: .infinity, minHeight: 100)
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
                    Text(waypointString("activity.diagnostics_description"))
                        .foregroundStyle(.secondary)
                    HStack {
                        Button(waypointString("activity.preview_support_bundle"), systemImage: "doc.text.magnifyingglass", action: onPreview)
                            .buttonStyle(.glassProminent)
                        Button(waypointString("activity.save_preview"), systemImage: "square.and.arrow.down", action: onSave)
                            .disabled(model.diagnosticPreview == nil)
                            .help(model.diagnosticPreview == nil
                                ? waypointString("activity.save_preview_unavailable")
                                : waypointString("activity.save_preview_help"))
                    }

                    if let preview = model.diagnosticPreview {
                        Text(preview)
                            .font(.body.monospaced())
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(12)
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

            if !model.statusMessage.isEmpty {
                Label(model.statusMessage, systemImage: "info.circle")
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .task {
            model.refreshActivity()
            model.refreshPackageRecovery()
            await model.refreshDownloadsAsync()
        }
    }
}
