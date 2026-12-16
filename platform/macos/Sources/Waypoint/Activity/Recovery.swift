import SwiftUI

struct PackageRecoverySection: View {
    @Bindable var model: ShellModel
    @State private var selectedOperation: PackageRecoveryOperation?

    var body: some View {
        GroupBox(waypointString("recovery.heading")) {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("recovery.description"))
                    .foregroundStyle(.secondary)

                HStack {
                    if model.packageRecoveryIsLoading {
                        ProgressView()
                            .controlSize(.small)
                            .accessibilityLabel(waypointString("recovery.refreshing"))
                    }
                    Button(waypointString("action.refresh"), systemImage: "arrow.clockwise") {
                        model.refreshPackageRecovery()
                    }
                    .disabled(model.packageRecoveryIsLoading || model.packageRecoveryIsRunning)
                }

                if let error = model.packageRecoveryErrorMessage {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange)
                        .textSelection(.enabled)
                } else if model.packageRecoveryOperations.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("recovery.empty"), systemImage: "checkmark.circle")
                    } description: {
                        Text(model.packageRecoveryStatusMessage)
                    }
                    .frame(maxWidth: .infinity, minHeight: 96)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(model.packageRecoveryOperations) { operation in
                            PackageRecoveryRow(
                                operation: operation,
                                isBusy: model.packageRecoveryIsRunning,
                                onRestore: {
                                    model.reviewPackageRecovery(operation) { selectedOperation = $0 }
                                },
                                onDiscard: {
                                    model.reviewPackageRecovery(operation) { selectedOperation = $0 }
                                }
                            )
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                if !model.packageRecoveryStatusMessage.isEmpty,
                   !model.packageRecoveryOperations.isEmpty {
                    Text(model.packageRecoveryStatusMessage)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .confirmationDialog(
            confirmationTitle(for: selectedOperation),
            item: $selectedOperation,
            titleVisibility: .visible
        ) { operation in
            if operation.kind == "interrupted-uninstall", operation.canRestore {
                Button(waypointString("recovery.restore_action"), role: .destructive) {
                    model.resolvePackageRecovery(operation, restore: true)
                }
            } else if operation.kind == "incomplete-staging" {
                Button(waypointString("recovery.discard_action"), role: .destructive) {
                    model.resolvePackageRecovery(operation, restore: false)
                }
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { operation in
            Text(confirmationMessage(for: operation))
        }
    }

    private func confirmationTitle(for operation: PackageRecoveryOperation?) -> String {
        guard let operation else { return waypointString("recovery.heading") }
        return operation.kind == "interrupted-uninstall"
            ? waypointString("recovery.confirm_restore_title")
            : waypointString("recovery.confirm_discard_title")
    }

    private func confirmationMessage(for operation: PackageRecoveryOperation) -> String {
        let fileSummary = operation.affectedFiles.prefix(20).joined(separator: "\n")
        let shownCount = min(operation.affectedFiles.count, 20)
        let remaining = operation.totalFileCount - shownCount
        let files = operation.affectedFilesTruncated || remaining > 0
            ? waypointString("recovery.file_preview_truncated", fileSummary, String(shownCount), String(operation.totalFileCount))
            : (fileSummary.isEmpty ? waypointString("recovery.no_owned_files") : fileSummary)
        let warning = operation.reasonDescription ?? waypointString("recovery.confirmation_warning")
        return waypointString("recovery.confirmation_detail", operation.packageLabel, warning, files)
    }
}

private struct PackageRecoveryRow: View {
    let operation: PackageRecoveryOperation
    let isBusy: Bool
    let onRestore: () -> Void
    let onDiscard: () -> Void

    var body: some View {
        DisclosureGroup {
            VStack(alignment: .leading, spacing: 8) {
                Text(waypointString("recovery.operation_id", operation.id))
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                if operation.affectedFiles.isEmpty {
                    Text(operation.reasonDescription ?? waypointString("recovery.no_owned_files"))
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(operation.affectedFiles, id: \.self) { path in
                        Text(path)
                            .font(.caption.monospaced())
                            .textSelection(.enabled)
                    }
                }
                HStack {
                    if operation.kind == "interrupted-uninstall", operation.canRestore {
                        Button(waypointString("recovery.restore_action"), systemImage: "arrow.uturn.backward") { onRestore() }
                            .buttonStyle(.glassProminent)
                            .disabled(isBusy)
                    } else if operation.kind == "incomplete-staging" {
                        Button(waypointString("recovery.discard_action"), systemImage: "trash") { onDiscard() }
                            .buttonStyle(.glass)
                            .disabled(isBusy)
                    }
                }
                .padding(.top, 4)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 6)
        } label: {
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline) {
                    Label(operation.packageLabel, systemImage: operation.canRestore ? "arrow.uturn.backward.circle" : "folder.badge.questionmark")
                        .font(.headline)
                        .lineLimit(2)
                        .textSelection(.enabled)
                }
                Text(operation.reasonDescription ?? waypointString(
                    "recovery.file_count",
                    operation.totalFileCount.formatted(),
                    ByteCountFormatter.string(
                        fromByteCount: Int64(clamping: operation.totalFileBytes),
                        countStyle: .file
                    )
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
            }
            .contentShape(Rectangle())
        }
        .padding(12)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 14))
        .overlay {
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }
}
