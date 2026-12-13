import SwiftUI

struct AppUpdateDetailsView: View {
    let update: AvailableAppUpdate

    var body: some View {
        GroupBox(waypointString("settings.update_available_heading")) {
            VStack(alignment: .leading, spacing: 10) {
                LabeledContent(waypointString("settings.update_version"), value: update.version ?? update.tag)
                LabeledContent(waypointString("settings.update_tag"), value: update.tag)
                LabeledContent(waypointString("settings.update_channel"), value: updateChannelLabel(update.channel))
                LabeledContent(waypointString("settings.update_source"), value: update.source)
                if let publishedAt = update.publishedAt {
                    LabeledContent(waypointString("settings.update_published"), value: publishedAt)
                }
                LabeledContent(waypointString("settings.update_asset"), value: update.asset.name)
                LabeledContent(
                    waypointString("settings.update_size_bytes"),
                    value: Int64(update.asset.sizeBytes).formatted(
                        .byteCount(style: .file, includesActualByteCount: true)
                    )
                )
                LabeledContent(waypointString("settings.update_signature"), value: updateSignatureLabel(update.asset.signatureStatus))
                LabeledContent(waypointString("settings.update_expected_sha256")) {
                    Text(update.asset.sha256)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                LabeledContent(waypointString("settings.update_download_url")) {
                    Text(update.asset.downloadURL)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Text(waypointString("settings.update_unsigned_integrity_note"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Text(waypointString("settings.update_release_notes"))
                    .font(.headline)
                ScrollView {
                    Text(update.releaseNotes.isEmpty
                        ? waypointString("settings.update_no_release_notes")
                        : update.releaseNotes)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxHeight: 220)
                .accessibilityLabel(waypointString("settings.update_release_notes"))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct StagedAppUpdateView: View {
    let update: StagedAppUpdate

    var body: some View {
        GroupBox(waypointString("settings.staged_update_heading")) {
            VStack(alignment: .leading, spacing: 8) {
                Label(waypointString("settings.staged_not_installed", update.tag), systemImage: "checkmark.shield")
                    .font(.headline)
                LabeledContent(waypointString("settings.staged_path")) {
                    Text(update.path)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                LabeledContent(
                    waypointString("settings.update_size_bytes"),
                    value: Int64(update.sizeBytes).formatted(
                        .byteCount(style: .file, includesActualByteCount: true)
                    )
                )
                LabeledContent(waypointString("settings.staged_sha256"), value: update.sha256)
                LabeledContent(waypointString("settings.update_integrity"), value: updateIntegrityLabel(update.integrityStatus))
                LabeledContent(waypointString("settings.update_signature"), value: updateSignatureLabel(update.signatureStatus))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
        }
    }
}
