import SwiftUI

struct ProfileModUpdateControl: View {
    let candidate: ProfileModUpdateCandidate
    let profileID: String
    let profileRevision: UInt64
    let isWorking: Bool
    let isUpdating: Bool
    let onUpdate: (ProfileModUpdateCandidate, String, UInt64) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ViewThatFits(in: .horizontal) {
                HStack {
                    statusLabel
                    Spacer(minLength: 8)
                    updateAction
                }
                VStack(alignment: .leading, spacing: 6) {
                    statusLabel
                    updateAction
                }
            }
            if let reasonCode = candidate.reasonCode {
                Text(reasonCode.localizedDescription)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if candidate.status == .available {
                Text(waypointString(
                    "mods.update_candidate_details",
                    (candidate.dependencyCount ?? 0).formatted(),
                    catalogFreshnessLabel(candidate.cacheFreshness)
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
            } else {
                Text(waypointString(
                    "mods.update_candidate_freshness",
                    catalogFreshnessLabel(candidate.cacheFreshness)
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            if let artifact = candidate.artifact {
                Text(waypointString(
                    "mods.update_artifact_summary",
                    artifact.filename,
                    formattedByteCount(artifact.sizeBytes),
                    artifact.displayIntegrity
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    @ViewBuilder
    private var statusLabel: some View {
        if isUpdating {
            Label(
                waypointString("mods.update_progress_row", candidate.candidateVersion ?? ""),
                systemImage: "arrow.down.circle"
            )
            .foregroundStyle(.secondary)
        } else {
            Label(updateStatusTitle, systemImage: updateStatusSymbol)
                .foregroundStyle(candidate.status == .available ? Color.accentColor : Color.secondary)
        }
    }

    @ViewBuilder
    private var updateAction: some View {
        if candidate.status == .available, let version = candidate.candidateVersion {
            Button(waypointString("mods.update_to_version", version), systemImage: "arrow.down.circle") {
                onUpdate(candidate, profileID, profileRevision)
            }
            .buttonStyle(.glass)
            .disabled(isWorking)
            .help(waypointString("mods.update_exact_version_help", version))
            .accessibilityHint(waypointString("mods.update_exact_version_help", version))
        }
    }

    private var updateStatusTitle: String {
        switch candidate.status {
        case .available:
            waypointString("mods.update_candidate_available", candidate.candidateVersion ?? "")
        case .upToDate:
            waypointString("mods.update_candidate_up_to_date")
        case .ignored:
            waypointString("mods.update_candidate_ignored")
        case .pinned:
            waypointString("mods.update_candidate_pinned")
        case .blocked:
            waypointString("mods.update_candidate_blocked")
        case .metadataUnavailable:
            waypointString("mods.update_candidate_metadata_unavailable")
        }
    }

    private var updateStatusSymbol: String {
        switch candidate.status {
        case .available: "arrow.down.circle"
        case .upToDate: "checkmark.circle"
        case .ignored: "eye.slash"
        case .pinned: "pin"
        case .blocked: "hand.raised"
        case .metadataUnavailable: "questionmark.circle"
        }
    }

}

struct ProfileModUpdateReviewSheet: View {
    let review: ProfileModUpdateReview
    let onConfirm: () -> Void
    let onCancel: () -> Void

    private var title: String {
        if review.isBatch {
            waypointString("mods.update_all_confirmation_title", review.updates.count.formatted())
        } else if let update = review.updates.first {
            waypointString(
                "mods.update_confirmation_title",
                update.packageID,
                update.candidateVersion
            )
        } else {
            waypointString("mods.update_review_title")
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text(title)
                    .font(.title2.weight(.semibold))
                Text(waypointString(
                    "mods.update_review_profile_revision",
                    review.profileName,
                    review.revision.formatted()
                ))
                .foregroundStyle(.secondary)
                Text(waypointString("mods.update_private_store_notice"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(review.updates) { update in
                        ProfileModUpdatePlanSection(update: update)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityLabel(waypointString("mods.update_review_plan_list"))

            HStack {
                Spacer()
                Button(waypointString("action.cancel"), role: .cancel, action: onCancel)
                    .keyboardShortcut(.cancelAction)
                Button(waypointString("mods.update_review_confirm"), systemImage: "arrow.down.circle", action: onConfirm)
                    .buttonStyle(.glassProminent)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(minWidth: 680, minHeight: 560)
    }
}

private struct ProfileModUpdatePlanSection: View {
    let update: ProfileModUpdatePreview

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                if update.status == .includedInUpdatePlan {
                    Label(
                        waypointString("mods.update_review_included"),
                        systemImage: "arrow.triangle.branch"
                    )
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text(waypointString(
                        "mods.update_review_entry",
                        update.packageID,
                        update.previousVersion ?? update.currentVersion,
                        update.candidateVersion,
                        max(0, update.planPackages.count - 1).formatted(),
                        catalogFreshnessLabel(update.cacheFreshness)
                    ))
                    .font(.headline)
                    .fixedSize(horizontal: false, vertical: true)
                    if let planSHA256 = update.planSHA256 {
                        LabeledContent(waypointString("mods.update_plan_sha256")) {
                            Text(planSHA256)
                                .font(.caption.monospaced())
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    ForEach(update.planPackages) { package in
                        ProfileModUpdatePlanPackageRow(package: package)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } label: {
            Text(update.packageID)
                .font(.headline)
                .textSelection(.enabled)
        }
    }
}

private struct ProfileModUpdatePlanPackageRow: View {
    let package: ProfileModUpdatePlanPackage

    var body: some View {
        GroupBox(waypointString("mods.update_plan_package_heading", package.packageID, package.version)) {
            VStack(alignment: .leading, spacing: 7) {
                LabeledContent(
                    waypointString("mods.update_plan_catalog"),
                    value: package.catalogID
                )
                LabeledContent(
                    waypointString("mods.update_plan_action"),
                    value: actionLabel
                )
                LabeledContent(
                    waypointString("mods.update_plan_previous_version"),
                    value: package.previousVersion ?? waypointString("mods.update_plan_new_package")
                )
                LabeledContent(
                    waypointString("mods.update_plan_enabled"),
                    value: waypointString(package.enabled
                        ? "mods.update_plan_enabled_yes"
                        : "mods.update_plan_enabled_no")
                )
                if !package.dependencies.isEmpty {
                    Text(waypointString("mods.dependencies", package.dependencies.formatted()))
                        .fixedSize(horizontal: false, vertical: true)
                }
                Text(waypointString(
                    "mods.update_artifact_summary",
                    package.artifact.filename,
                    formattedByteCount(package.artifact.sizeBytes),
                    package.artifact.displayIntegrity
                ))
                .font(.caption)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var actionLabel: String {
        switch package.action {
        case .add: waypointString("mods.update_plan_action_add")
        case .update: waypointString("mods.update_plan_action_update")
        case .keep: waypointString("mods.update_plan_action_keep")
        }
    }
}
