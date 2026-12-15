import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct BundleExportView: View {
    @Bindable var model: ShellModel
    let profile: ProfileSummary
    @Environment(\.dismiss) private var dismiss
    @State private var packages: [String] = []
    @State private var selected: Set<String> = []
    @State private var error = ""
    @State private var ready = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(waypointString("bundle.export")).font(.title2)
            Text(profile.name)
            Text(waypointString("bundle.choose"))
            List(packages, id: \.self, selection: $selected) { id in Text(verbatim: id) }
            if !error.isEmpty { Text(verbatim: error) }
            HStack {
                Button(waypointString("action.cancel")) { dismiss() }
                Spacer()
                if model.archiveBusy { ProgressView() }
                Button(waypointString("action.export")) {
                    let panel = NSSavePanel()
                    panel.allowedContentTypes = [.zip]
                    panel.nameFieldStringValue = "Waypoint.zip"
                    panel.canCreateDirectories = true
                    panel.begin { result in
                        guard result == .OK, let url = panel.url else { return }
                        Task {
                            do {
                                try await model.exportBundle(profile, selected: selected.sorted(), to: url)
                                dismiss()
                            } catch { self.error = error.localizedDescription }
                        }
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled(!ready)
            }
        }
        .padding(20)
        .frame(minWidth: 400, minHeight: 300)
        .disabled(model.archiveBusy)
        .interactiveDismissDisabled(model.archiveBusy)
        .task {
            let data = await model.exportProfileAsync(profile)
            guard !Task.isCancelled else { return }
            guard let data,
                  let archive = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let record = archive["profile"] as? [String: Any],
                  let mods = record["mods"] as? [String: [String: Any]] else {
                error = waypointString("error.invalid_profile_archive")
                return
            }
            packages = mods.filter { ($0.value["source"] as? [String: Any])?["kind"] as? String == "local" }.keys.sorted()
            ready = true
        }
    }
}

struct ProfileImportReviewView: View {
    @State private var review: ProfileImportReview
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss
    @State private var showReplaceConfirmation = false

    init(review: ProfileImportReview, model: ShellModel) {
        self.model = model
        self.review = review
    }

    private func commit(_ resolution: [String: Any]) {
        guard !model.archiveBusy else { return }
        Task {
            if await model.commitImport(review, resolution: resolution) {
                dismiss()
            } else if let refreshed = await model.refreshImportReview(review) {
                review = refreshed
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("profile.import_review_title"))
                .font(.title2.weight(.semibold))
            LabeledContent(waypointString("common.name"), value: review.name)
            LabeledContent(waypointString("profile.id"), value: review.id)
            LabeledContent(
                waypointString("profile.import_destination_scope"),
                value: model.profileScopeLabel(review.target, displayName: review.targetDisplayName)
            )
            if review.scopeChanged {
                Label(
                    waypointString(
                        "profile.import_scope_remapped",
                        model.profileScopeLabel(review.sourceTarget, displayName: review.sourceTargetDisplayName),
                        model.profileScopeLabel(review.target, displayName: review.targetDisplayName)
                    ),
                    systemImage: "arrowshape.turn.up.right"
                )
                .foregroundStyle(.orange)
            }
            if let existingRevision = review.existingRevision {
                Label(waypointString("profile.import_existing_revision", String(existingRevision)), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            if let contents = review.bundleContents {
                Text(waypointString("bundle.review"))
                ScrollView { Text(verbatim: contents).textSelection(.enabled) }.frame(maxHeight: 100)
                if model.archiveBusy { ProgressView() } else { Text(model.statusMessage) }
            }
            Text(waypointString("profile.archive_contents"))
                .font(.headline)
            ScrollView([.vertical, .horizontal]) {
                Text(review.archiveJSON)
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
            }
            .frame(minHeight: 140, maxHeight: 280)
            .background(.background.secondary, in: RoundedRectangle(cornerRadius: 10))
            .overlay {
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                    .allowsHitTesting(false)
            }
            .accessibilityLabel(waypointString("profile.archive_contents_accessibility"))
            if review.existingRevision != nil {
                HStack {
                    Button(waypointString("profile.keep_both")) {
                        commit([
                            "resolution": ["type": "keep-both", "new_id": "imported-\(UUID().uuidString.lowercased())"],
                        ])
                    }
                    Button(waypointString("profile.replace_existing"), role: .destructive) {
                        showReplaceConfirmation = true
                    }
                    .buttonStyle(.glassProminent)
                }
            } else {
                Button(waypointString("profile.import"), systemImage: "square.and.arrow.down") {
                    commit(["resolution": ["type": "use-archive-id"]])
                }
                .buttonStyle(.glassProminent)
            }
            Button(waypointString("action.cancel"), role: .cancel) {
                model.importReview = nil
                dismiss()
            }
            Spacer()
        }
        .padding(24)
        .disabled(model.archiveBusy)
        .interactiveDismissDisabled(model.archiveBusy)
        .confirmationDialog(
            waypointString("profile.replace_confirmation_title", review.name),
            isPresented: $showReplaceConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.replace_existing"), role: .destructive) {
                guard let existingRevision = review.existingRevision else { return }
                commit([
                    "resolution": ["type": "replace-existing", "expected_revision": existingRevision],
                ])
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("profile.replace_confirmation_message"))
        }
    }
}

struct ImportShareCodeSheet: View {
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss

    @State private var codeText = ""
    @State private var preview: ProfileCodePreview?
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var showReplaceConfirmation = false

    private var trimmedCode: String {
        codeText.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("profile.import_share_code_title"))
                .font(.title2.weight(.semibold))

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text(waypointString("profile.share_code_field_label"))
                        .font(.callout.weight(.medium))
                    Spacer()
                    Button(waypointString("profile.share_code_paste"), systemImage: "doc.on.clipboard") {
                        if let clipboard = NSPasteboard.general.string(forType: .string) {
                            codeText = clipboard.trimmingCharacters(in: .whitespacesAndNewlines)
                            preview = nil
                            errorMessage = nil
                        }
                    }
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .disabled(isLoading || model.archiveBusy)
                }

                TextField(
                    waypointString("profile.share_code_placeholder"),
                    text: $codeText,
                    axis: .vertical
                )
                .textFieldStyle(.roundedBorder)
                .font(.caption.monospaced())
                .lineLimit(3...6)
                .disabled(isLoading || model.archiveBusy)
                .onChange(of: codeText) { _, _ in
                    if preview != nil {
                        preview = nil
                    }
                    errorMessage = nil
                }

                HStack {
                    Button(waypointString("profile.share_code_preview"), systemImage: "magnifyingglass") {
                        runPreview()
                    }
                    .buttonStyle(.glass)
                    .disabled(trimmedCode.isEmpty || isLoading || model.archiveBusy)

                    if isLoading {
                        ProgressView()
                            .controlSize(.small)
                    }
                    Spacer()
                }
            }

            if let errorMessage {
                Label(errorMessage, systemImage: "exclamationmark.triangle")
                    .font(.callout)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }

            if let preview {
                GroupBox(waypointString("profile.share_code_preview_heading")) {
                    VStack(alignment: .leading, spacing: 8) {
                        LabeledContent(waypointString("common.name"), value: preview.name)
                        LabeledContent(waypointString("profile.id"), value: preview.profileID)
                        LabeledContent(
                            waypointString("navigation.mods"),
                            value: waypointString(
                                "profile.share_code_mod_counts",
                                preview.enabledCount.formatted(),
                                preview.modCount.formatted()
                            )
                        )
                        LabeledContent(
                            waypointString("profile.import_destination_scope"),
                            value: model.profileScopeLabel(preview.target, displayName: preview.targetDisplayName)
                        )
                        if preview.scopeChanged {
                            Label(
                                waypointString(
                                    "profile.import_scope_remapped",
                                    model.profileScopeLabel(preview.sourceTarget, displayName: preview.sourceTargetDisplayName),
                                    model.profileScopeLabel(preview.target, displayName: preview.targetDisplayName)
                                ),
                                systemImage: "arrowshape.turn.up.right"
                            )
                            .font(.caption)
                            .foregroundStyle(.orange)
                            .fixedSize(horizontal: false, vertical: true)
                        }
                        if let existingRevision = preview.existingRevision {
                            Label(
                                waypointString("profile.import_existing_revision", String(existingRevision)),
                                systemImage: "exclamationmark.triangle"
                            )
                            .font(.caption)
                            .foregroundStyle(.orange)
                            .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }

            Spacer(minLength: 0)

            HStack(spacing: 10) {
                Button(waypointString("action.cancel"), role: .cancel) {
                    dismiss()
                }
                .buttonStyle(.glass)
                .disabled(isLoading || model.archiveBusy)

                Spacer()

                if let preview {
                    if preview.collision, preview.existingRevision != nil {
                        Button(waypointString("profile.keep_both")) {
                            commit(preview, resolution: .keepBoth(newID: "imported-\(UUID().uuidString.lowercased())"))
                        }
                        .buttonStyle(.glass)
                        .disabled(isLoading || model.archiveBusy)

                        Button(waypointString("profile.replace_existing"), role: .destructive) {
                            showReplaceConfirmation = true
                        }
                        .buttonStyle(.glassProminent)
                        .disabled(isLoading || model.archiveBusy)
                    } else {
                        Button(waypointString("profile.import"), systemImage: "square.and.arrow.down") {
                            commit(preview, resolution: .useArchiveID)
                        }
                        .buttonStyle(.glassProminent)
                        .disabled(isLoading || model.archiveBusy)
                    }
                }
            }
        }
        .padding(24)
        .frame(minWidth: 480, minHeight: 340)
        .interactiveDismissDisabled(isLoading || model.archiveBusy)
        .confirmationDialog(
            waypointString("profile.replace_confirmation_title", preview?.name ?? ""),
            isPresented: $showReplaceConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.replace_existing"), role: .destructive) {
                guard let preview, let existingRevision = preview.existingRevision else { return }
                commit(preview, resolution: .replaceExisting(expectedRevision: existingRevision))
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("profile.replace_confirmation_message"))
        }
    }

    private func runPreview() {
        guard !trimmedCode.isEmpty, !isLoading else { return }
        isLoading = true
        errorMessage = nil
        preview = nil
        let raw = trimmedCode
        Task {
            defer { isLoading = false }
            do {
                preview = try await model.previewProfileShareCode(raw)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func commit(_ preview: ProfileCodePreview, resolution: ProfileImportResolution) {
        guard !isLoading, !model.archiveBusy else { return }
        isLoading = true
        errorMessage = nil
        Task {
            defer { isLoading = false }
            do {
                _ = try await model.commitProfileShareCode(preview, resolution: resolution)
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
                if let refreshed = try? await model.previewProfileShareCode(preview.code) {
                    self.preview = refreshed
                }
            }
        }
    }
}
