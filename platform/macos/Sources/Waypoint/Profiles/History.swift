import SwiftUI

struct ProfileHistoryView: View {
    let profile: ProfileSummary
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss
    @State private var revisionToRestore: ProfileHistoryRecord?
    @State private var isRestoring = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(waypointString("profile.history_title"))
                .font(.title2.weight(.semibold))
            Text(waypointString("profile.restore_revision_description", profile.name))
                .foregroundStyle(.secondary)
            List(model.historyReview) { record in
                HStack {
                    VStack(alignment: .leading) {
                        Text(waypointString("profile.revision", String(record.revision)))
                        if record.deleted { Text(waypointString("profile.deleted")).foregroundStyle(.secondary) }
                    }
                    Spacer()
                    Button(waypointString("action.restore")) { revisionToRestore = record }
                        .disabled(isRestoring || record.deleted || record.revision == profile.revision)
                }
            }
            HStack {
                if isRestoring {
                    ProgressView()
                        .controlSize(.small)
                }
                Spacer()
                Button(waypointString("action.done")) { dismiss() }
                    .disabled(isRestoring)
            }
        }
        .padding(20)
        .interactiveDismissDisabled(isRestoring)
        .confirmationDialog(
            waypointString("profile.restore_confirmation_title", String(revisionToRestore?.revision ?? 0)),
            item: $revisionToRestore,
            titleVisibility: .visible
        ) { record in
            Button(waypointString("profile.restore_revision"), role: .destructive) {
                guard !isRestoring else { return }
                isRestoring = true
                Task {
                    defer { isRestoring = false }
                    if await model.restoreProfile(profile, revision: record.revision) {
                        dismiss()
                    }
                }
            }
            .disabled(isRestoring)
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: { _ in
            Text(waypointString("profile.restore_confirmation_message"))
        }
        .onAppear { model.loadHistory(for: profile) }
    }
}
