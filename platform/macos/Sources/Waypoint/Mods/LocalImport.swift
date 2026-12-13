import SwiftUI

struct LocalPackageImportPanel: View {
    @Bindable var model: ShellModel
    let onImport: () -> Void

    var body: some View {
        GroupBox(waypointString("mods.local_package_heading")) {
            VStack(alignment: .leading, spacing: 12) {
                Button(action: onImport) {
                    VStack(spacing: 8) {
                        Image(systemName: "square.and.arrow.down").font(.title2)
                        Text(waypointString("mods.local_package_import")).font(.headline)
                        Text(waypointString("mods.local_package_description"))
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(18)
                    .contentShape(Rectangle())
                    .overlay {
                        RoundedRectangle(cornerRadius: 12)
                            .strokeBorder(.secondary, style: StrokeStyle(lineWidth: 1, dash: [6, 4]))
                            .allowsHitTesting(false)
                    }
                }
                .buttonStyle(.plain)
                .disabled(model.profileUpdatePreviewIsRunning || model.profileUpdateIsRunning
                    || model.localPackageReviewIsRunning || model.localPackageImportIsRunning)
                if model.localPackageReviewIsRunning || model.localPackageImportIsRunning {
                    ProgressView(model.localPackageStatusMessage)
                        .accessibilityLabel(model.localPackageStatusMessage)
                } else if !model.localPackageStatusMessage.isEmpty {
                    Label(model.localPackageStatusMessage, systemImage: "info.circle")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let error = model.localPackageErrorMessage {
                    Label(
                        waypointString("catalog.error_with_message", waypointString("catalog.error_status"), error),
                        systemImage: "exclamationmark.triangle"
                    )
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct LocalPackageReviewSheet: View {
    @Bindable var model: ShellModel
    let reviewID: String
    @State private var packageID = ""
    @State private var version = ""
    @State private var showingConfirmation = false

    private var canImport: Bool {
        !packageID.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !version.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let review = model.localPackageReview {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(waypointString("mods.local_package_review_title"))
                            .font(.title2.weight(.semibold))
                        Text(waypointString("mods.local_package_review_description"))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 8)
                    Button(waypointString("action.cancel"), systemImage: "xmark") {
                        model.cancelLocalPackageReview(reviewID: reviewID)
                    }
                    .labelStyle(.iconOnly)
                    .help(waypointString("action.cancel"))
                    .disabled(model.localPackageImportIsRunning)
                }

                GroupBox(waypointString("mods.local_package_archive")) {
                    VStack(alignment: .leading, spacing: 8) {
                        LabeledContent(waypointString("common.name"), value: review.review.fileName)
                        if let details = review.review.suggestions["details"], !details.isEmpty {
                            Text(verbatim: details).textSelection(.enabled)
                        }
                        Text(waypointString("profile.active_named", review.profileName))
                        Text(waypointString("profile.revision", String(review.expectedRevision)))
                        LabeledContent(
                            waypointString("mods.local_package_archive_size"),
                            value: formattedByteCount(review.review.archiveBytes)
                        )
                        LabeledContent(
                            waypointString("mods.local_package_uncompressed_size"),
                            value: formattedByteCount(review.review.uncompressedBytes)
                        )
                        Text(waypointString("mods.local_package_entry_count", review.review.entries.count.formatted()))
                        if review.review.entries.count > 200 {
                            Text(waypointString("mods.local_package_preview_truncated"))
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        LabeledContent(waypointString("mods.local_package_sha256")) {
                            Text(review.review.archiveSHA256)
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                GroupBox(waypointString("mods.local_package_entries")) {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 6) {
                            ForEach(review.review.entries.prefix(200)) { entry in
                                HStack(alignment: .firstTextBaseline, spacing: 8) {
                                    Image(systemName: entry.isDirectory ? "folder" : "doc")
                                        .foregroundStyle(.secondary)
                                        .accessibilityHidden(true)
                                    Text(entry.relativePath)
                                        .textSelection(.enabled)
                                        .fixedSize(horizontal: false, vertical: true)
                                    Spacer(minLength: 8)
                                    Text(formattedByteCount(entry.uncompressedBytes))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .accessibilityElement(children: .combine)
                                .accessibilityLabel(waypointString(
                                    entry.isDirectory ? "mods.local_package_entry_directory" : "mods.local_package_entry_file",
                                    entry.relativePath
                                ))
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .frame(maxHeight: 190)
                }

                Form {
                    TextField(waypointString("mods.local_package_id"), text: $packageID)
                        .accessibilityLabel(waypointString("mods.local_package_id"))
                    TextField(waypointString("mods.local_package_version"), text: $version)
                        .accessibilityLabel(waypointString("mods.local_package_version"))
                }

                Label(
                    waypointString("mods.local_package_import_to_profile", review.profileName),
                    systemImage: "externaldrive"
                )
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

                HStack {
                    Spacer()
                    Button(waypointString("mods.confirm_import"), systemImage: "square.and.arrow.down") {
                        showingConfirmation = true
                    }
                    .buttonStyle(.glassProminent)
                    .disabled(!canImport || model.localPackageImportIsRunning)
                }
            }
        }
        .padding(22)
        .onAppear {
            let fields = model.localPackageReview?.review.suggestions
            packageID = fields?["package_id"] ?? ""
            version = fields?["version"] ?? ""
        }
        .onDisappear {
            model.cancelLocalPackageReview(reviewID: reviewID)
        }
        .confirmationDialog(
            waypointString(
                "mods.local_package_confirm_title",
                packageID.trimmingCharacters(in: .whitespacesAndNewlines),
                version.trimmingCharacters(in: .whitespacesAndNewlines)
            ),
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("mods.confirm_import")) {
                model.importLocalPackage(packageID: packageID, version: version)
            }
            .disabled(model.localPackageImportIsRunning)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString(
                "mods.local_package_confirm_message",
                model.localPackageReview?.profileName ?? ""
            ))
        }
        .interactiveDismissDisabled(model.localPackageImportIsRunning)
    }
}
