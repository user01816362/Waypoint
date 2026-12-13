import SwiftUI

struct ActivityScreen: View {
    @Bindable var model: ShellModel
    let onPreview: () -> Void
    let onSave: () -> Void

    var body: some View {
        PageScaffold(title: waypointString("navigation.activity"), subtitle: waypointString("activity.subtitle")) {
            ForEach(model.downloads) { download in
                HStack {
                    ProgressView(value: Double(download.completed), total: Double(max(1, download.total))) {
                        Text(download.manager ? "Waypoint" : waypointString("navigation.mods"))
                    } currentValueLabel: {
                        Text(verbatim: download.completed.formatted(.byteCount(style: .file)) + " / " +
                             download.total.formatted(.byteCount(style: .file)))
                    }
                    Button(waypointString("download.cancel")) { model.refreshDownloads(cancel: download.id) }
                        .disabled(download.cancelling)
                }
            }
            PackageRecoverySection(model: model)
                .task {
                    while !Task.isCancelled {
                        model.refreshDownloads()
                        try? await Task.sleep(for: .milliseconds(750))
                    }
                }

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
                        ScrollView {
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
                        .frame(maxHeight: 360)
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
                        ScrollView {
                            Text(preview)
                                .font(.system(.body, design: .monospaced))
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(12)
                        }
                        .frame(minHeight: 180, maxHeight: 320)
                        .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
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
        }
    }
}
