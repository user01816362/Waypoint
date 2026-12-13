import SwiftUI

struct ProfileHistoryView: View {
    let profile: ProfileSummary
    @Bindable var model: ShellModel
    @Environment(\.dismiss) private var dismiss
    @State private var revisionToRestore: ProfileHistoryRecord?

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
                        .disabled(record.deleted || record.revision == profile.revision)
                }
            }
            HStack {
                Spacer()
                Button(waypointString("action.done")) { dismiss() }
            }
        }
        .padding(20)
        .confirmationDialog(
            waypointString("profile.restore_confirmation_title", String(revisionToRestore?.revision ?? 0)),
            isPresented: Binding(
                get: { revisionToRestore != nil },
                set: { if !$0 { revisionToRestore = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button(waypointString("profile.restore_revision"), role: .destructive) {
                if let revisionToRestore,
                   model.restoreProfile(profile, revision: revisionToRestore.revision) {
                    dismiss()
                }
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("profile.restore_confirmation_message"))
        }
        .onAppear { model.loadHistory(for: profile) }
    }
}
