import SwiftUI

struct ModsStatusAndDeployStrip: View {
    let model: ShellModel
    let onDeploy: () -> Void
    let onVerify: () -> Void
    let onRequestRestoreVanilla: () -> Void
    let onRequestRecoverDeployment: () -> Void
    let onOpenLaunchOptions: () -> Void

    @State private var showingHealthPopover = false

    private var enabledCount: Int {
        if let profile = model.activeProfile, model.profileModsProfileID == profile.id {
            return model.profileMods.filter(\.enabled).count
        }
        return model.activeProfile?.enabledCount ?? 0
    }

    private var totalCount: Int {
        if let profile = model.activeProfile, model.profileModsProfileID == profile.id {
            return model.profileMods.count
        }
        return model.activeProfile?.installedCount ?? 0
    }

    private var isModsBusy: Bool {
        model.profileModMutationIsRunning
            || model.profileModsIsLoading
            || model.profileUpdatePreviewIsRunning
            || model.profileUpdateIsRunning
            || !model.pendingModToggleIDs.isEmpty
    }

    private var canDeploy: Bool {
        model.selectedInstallation != nil
            && model.activeProfile != nil
            && !model.deploymentOperationIsRunning
            && model.deploymentStatus?.isInterrupted != true
            && !isModsBusy
    }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                leadingBadges
                Spacer(minLength: 6)
                trailingControls
            }
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 10) {
                    leadingBadges
                    Spacer(minLength: 0)
                }
                HStack(spacing: 8) {
                    trailingControls
                    Spacer(minLength: 0)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(.separator.opacity(0.45), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }

    @ViewBuilder
    private var leadingBadges: some View {
        if model.activeProfile != nil {
            Text(waypointString("mods.context_counts", enabledCount.formatted(), totalCount.formatted()))
                .font(.caption.monospacedDigit().weight(.medium))
                .foregroundStyle(.secondary)
                .lineLimit(1)

            Button {
                showingHealthPopover.toggle()
            } label: {
                ProfileHealthBadgeLabel(
                    report: model.profileHealthReport,
                    isLoading: model.profileHealthIsLoading
                )
            }
            .buttonStyle(.plain)
            .popover(isPresented: $showingHealthPopover, arrowEdge: .bottom) {
                ProfileHealthPopover(
                    report: model.profileHealthReport,
                    isLoading: model.profileHealthIsLoading,
                    isBusy: isModsBusy,
                    onRefresh: model.refreshProfileHealth,
                    onFixDependencies: { issue in
                        showingHealthPopover = false
                        model.fixDisabledDependencies(for: issue)
                    }
                )
            }
        } else {
            Label(waypointString("mods.no_active_profile"), systemImage: "person.crop.square")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var trailingControls: some View {
        if model.selectedInstallation != nil {
            DeploymentStatusMenu(
                status: model.deploymentStatus,
                isLoading: model.deploymentStatusIsLoading,
                isOperating: model.deploymentOperationIsRunning,
                canDeploy: canDeploy,
                onDeploy: onDeploy,
                onVerify: onVerify,
                onRestoreVanilla: onRequestRestoreVanilla,
                onRecoverInterrupted: onRequestRecoverDeployment,
                onRefreshStatus: model.refreshDeploymentStatus
            )

            Menu {
                Button(waypointString("library.launch_options_action"), systemImage: "terminal", action: onOpenLaunchOptions)
                Button(waypointString("configuration.open_config_folder"), systemImage: "folder") {
                    model.openConfigFolderForSelectedInstallation()
                }
            } label: {
                Image(systemName: "ellipsis")
                    .frame(width: 24, height: 24)
                    .contentShape(Rectangle())
            }
            .menuStyle(.button)
            .buttonStyle(.glass)
            .controlSize(.small)
            .fixedSize()
            .accessibilityLabel(waypointString("library.actions"))
            .help(waypointString("library.actions"))
        }
    }
}

struct DeploymentStatusMenu: View {
    let status: DeploymentStatus?
    let isLoading: Bool
    let isOperating: Bool
    let canDeploy: Bool
    let onDeploy: () -> Void
    let onVerify: () -> Void
    let onRestoreVanilla: () -> Void
    let onRecoverInterrupted: () -> Void
    let onRefreshStatus: () -> Void

    private var pillTint: Color {
        guard let status else { return .secondary }
        if status.isInterrupted { return .orange }
        if status.isCommitted { return .green }
        return .secondary
    }

    private var pillSymbol: String {
        guard let status else { return "folder.badge.questionmark" }
        if status.isInterrupted { return "exclamationmark.triangle.fill" }
        if status.isCommitted { return "checkmark.circle.fill" }
        return "square.and.arrow.down.on.square"
    }

    private var pillText: String {
        if isOperating {
            return waypointString("deploy.working")
        }
        guard let status else {
            return isLoading
                ? waypointString("deploy.status_checking")
                : waypointString("deploy.status_not_deployed")
        }
        if status.isInterrupted {
            return waypointString("deploy.status_interrupted")
        }
        if status.isCommitted {
            return waypointString("deploy.status_deployed_count", status.deployedFileCount.formatted())
        }
        return waypointString("deploy.status_not_deployed")
    }

    var body: some View {
        Menu {
            if status?.isInterrupted == true {
                Button(
                    waypointString("deploy.recover_action"),
                    systemImage: "arrow.uturn.backward.circle",
                    action: onRecoverInterrupted
                )
                .disabled(isOperating)
                Divider()
            } else {
                Button(
                    waypointString("deploy.deploy_action"),
                    systemImage: "square.and.arrow.down.on.square",
                    action: onDeploy
                )
                .disabled(!canDeploy)

                if status?.isCommitted == true {
                    Button(
                        waypointString("deploy.verify_action"),
                        systemImage: "checkmark.shield",
                        action: onVerify
                    )
                    .disabled(isOperating)
                    Divider()
                    Button(
                        waypointString("deploy.restore_vanilla_action"),
                        systemImage: "arrow.uturn.backward",
                        role: .destructive,
                        action: onRestoreVanilla
                    )
                    .disabled(isOperating)
                }
            }
            Divider()
            Button(waypointString("action.refresh"), systemImage: "arrow.clockwise", action: onRefreshStatus)
                .disabled(isLoading || isOperating)
        } label: {
            HStack(spacing: 5) {
                if isOperating || (isLoading && status == nil) {
                    ProgressView()
                        .controlSize(.mini)
                } else {
                    Image(systemName: pillSymbol)
                        .foregroundStyle(pillTint)
                }
                Text(pillText)
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(pillTint)
                    .lineLimit(1)
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 4)
            .background {
                Capsule().fill(pillTint.opacity(0.14))
            }
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .fixedSize()
        .help(waypointString("deploy.menu_help"))
    }
}

struct DeploymentStatusBanner: View {
    let isOperating: Bool
    let statusMessage: String
    let errorMessage: String?
    let verification: DeploymentVerificationResult?

    var body: some View {
        if isOperating || !statusMessage.isEmpty || errorMessage != nil || verification != nil {
            VStack(alignment: .leading, spacing: 6) {
                if isOperating {
                    ProgressView(statusMessage.isEmpty ? waypointString("deploy.working") : statusMessage)
                        .controlSize(.small)
                } else if !statusMessage.isEmpty {
                    Label(statusMessage, systemImage: "checkmark.circle")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let errorMessage {
                    Label(errorMessage, systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let verification, verification.hasDeployment, !verification.intact {
                    VStack(alignment: .leading, spacing: 4) {
                        if !verification.missingFiles.isEmpty {
                            Text(waypointString("deploy.verify_missing_files", verification.missingFiles.joined(separator: ", ")))
                                .font(.caption2.monospaced())
                                .foregroundStyle(.orange)
                        }
                        if !verification.modifiedFiles.isEmpty {
                            Text(waypointString("deploy.verify_modified_files", verification.modifiedFiles.joined(separator: ", ")))
                                .font(.caption2.monospaced())
                                .foregroundStyle(.orange)
                        }
                        if !verification.missingBackups.isEmpty {
                            Text(waypointString("deploy.verify_missing_backups", verification.missingBackups.joined(separator: ", ")))
                                .font(.caption2.monospaced())
                                .foregroundStyle(.red)
                        }
                    }
                }
            }
        }
    }
}

struct DeploymentPreviewSheet: View {
    let preview: DeploymentPreview
    let isWorking: Bool
    let onConfirm: () -> Void
    let onCancel: () -> Void

    private var formattedSize: String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: preview.totalBytes), countStyle: .file)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text(waypointString("deploy.preview_title"))
                    .font(.title2.weight(.semibold))
                Text(waypointString("deploy.preview_subtitle", preview.profileName, preview.installationName, preview.revision.formatted()))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            if preview.willReplaceExisting {
                Label(waypointString("deploy.preview_replace_warning"), systemImage: "arrow.triangle.2.circlepath")
                    .font(.callout)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }

            GroupBox(waypointString("deploy.preview_summary_heading")) {
                HStack(spacing: 16) {
                    summaryMetric(waypointString("deploy.metric_files"), value: preview.fileCount.formatted())
                    summaryMetric(waypointString("deploy.metric_size"), value: formattedSize)
                    summaryMetric(waypointString("deploy.metric_backups"), value: preview.backupCount.formatted())
                    summaryMetric(waypointString("deploy.metric_overrides"), value: preview.configOverrideCount.formatted())
                    if preview.conflictCount > 0 {
                        summaryMetric(waypointString("deploy.metric_conflicts"), value: preview.conflictCount.formatted())
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 4)
            }

            GroupBox(waypointString("deploy.preview_files_heading")) {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 6) {
                        ForEach(preview.files) { file in
                            HStack(spacing: 8) {
                                Text(file.relativePath)
                                    .font(.caption.monospaced())
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer(minLength: 8)
                                if file.isConfigOverride {
                                    tagPill(waypointString("deploy.tag_config"), color: .accentColor)
                                }
                                if file.willBackup {
                                    tagPill(waypointString("deploy.tag_backup"), color: .orange)
                                }
                                if file.hasConflict {
                                    tagPill(waypointString("deploy.tag_conflict"), color: .red)
                                }
                                Text(file.sourcePackageID)
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                            if file.id != preview.files.last?.id {
                                Divider()
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(minHeight: 160, maxHeight: 280)
                if preview.filesTruncated {
                    Text(waypointString("deploy.preview_truncated", preview.files.count.formatted(), preview.fileCount.formatted()))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .padding(.top, 4)
                }
            }

            Text(waypointString("deploy.preview_safety_notice"))
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            HStack {
                Button(waypointString("action.cancel"), role: .cancel, action: onCancel)
                    .buttonStyle(.glass)
                    .keyboardShortcut(.cancelAction)
                    .disabled(isWorking)
                Spacer()
                Button(
                    waypointString(preview.willReplaceExisting ? "deploy.confirm_replace" : "deploy.confirm_deploy"),
                    systemImage: "square.and.arrow.down.on.square",
                    action: onConfirm
                )
                .buttonStyle(.glassProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(isWorking || preview.fileCount == 0)
            }
        }
        .padding(24)
        .frame(minWidth: 640, minHeight: 500)
        .interactiveDismissDisabled(isWorking)
    }

    private func summaryMetric(_ label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(value)
                .font(.headline.monospacedDigit())
            Text(label)
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func tagPill(_ title: String, color: Color) -> some View {
        Text(title)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(color)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background {
                Capsule().fill(color.opacity(0.14))
            }
    }
}

struct ProfileHealthBadgeLabel: View {
    let report: ProfileHealthReport?
    let isLoading: Bool

    var body: some View {
        HStack(spacing: 5) {
            if isLoading && report == nil {
                ProgressView()
                    .controlSize(.mini)
                Text(waypointString("mods.health_checking"))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
            } else if let report {
                switch report.status {
                case .healthy:
                    Image(systemName: "checkmark.shield.fill")
                        .foregroundStyle(.green)
                    Text(waypointString("mods.health_healthy"))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.green)
                case .warning:
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(waypointString("mods.health_warnings", report.warningCount.formatted()))
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(.orange)
                case .error:
                    let total = report.errorCount + report.warningCount
                    Image(systemName: "xmark.octagon.fill")
                        .foregroundStyle(.red)
                    Text(waypointString("mods.health_issues", total.formatted()))
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(.red)
                }
            } else {
                Image(systemName: "shield")
                    .foregroundStyle(.secondary)
                Text(waypointString("mods.health_title"))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background {
            Capsule().fill(badgeFillColor)
        }
    }

    private var badgeFillColor: Color {
        guard let report else { return Color.secondary.opacity(0.14) }
        switch report.status {
        case .healthy: return Color.green.opacity(0.14)
        case .warning: return Color.orange.opacity(0.16)
        case .error: return Color.red.opacity(0.16)
        }
    }
}

struct ProfileHealthPopover: View {
    let report: ProfileHealthReport?
    let isLoading: Bool
    let isBusy: Bool
    let onRefresh: () -> Void
    let onFixDependencies: (ProfileHealthIssue) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(waypointString("mods.health_title"))
                        .font(.headline)
                    Spacer()
                    if isLoading {
                        ProgressView()
                            .controlSize(.small)
                    }
                    Button(waypointString("action.refresh"), systemImage: "arrow.clockwise", action: onRefresh)
                        .labelStyle(.iconOnly)
                        .buttonStyle(.glass)
                        .controlSize(.small)
                        .disabled(isLoading)
                }

                if let report {
                    HStack(spacing: 12) {
                        healthCounter(waypointString("mods.health_errors_label"), value: report.errorCount, color: report.errorCount > 0 ? .red : .secondary)
                        healthCounter(waypointString("mods.health_warnings_label"), value: report.warningCount, color: report.warningCount > 0 ? .orange : .secondary)
                        healthCounter(waypointString("mods.health_conflicts_label"), value: report.fileConflictCount, color: report.fileConflictCount > 0 ? .orange : .secondary)
                        healthCounter(waypointString("mods.health_updates_label"), value: report.updateAvailableCount, color: report.updateAvailableCount > 0 ? .accentColor : .secondary)
                    }

                    Divider()

                    if report.issues.isEmpty {
                        Label(waypointString("mods.health_no_issues"), systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                            .font(.callout)
                    } else {
                        VStack(alignment: .leading, spacing: 10) {
                            ForEach(report.issues) { issue in
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack(alignment: .top, spacing: 6) {
                                        Image(systemName: severitySymbol(for: issue.severity))
                                            .foregroundStyle(severityColor(for: issue.severity))
                                            .font(.callout)
                                        VStack(alignment: .leading, spacing: 2) {
                                            if let pkg = issue.packageID {
                                                Text(pkg)
                                                    .font(.callout.weight(.semibold))
                                            }
                                            Text(issue.detail)
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                                .fixedSize(horizontal: false, vertical: true)
                                            if !issue.relatedPackages.isEmpty {
                                                Text(issue.relatedPackages.joined(separator: ", "))
                                                    .font(.caption2.monospaced())
                                                    .foregroundStyle(.secondary)
                                                    .fixedSize(horizontal: false, vertical: true)
                                            }
                                        }
                                    }
                                    if issue.fixableAction == "enable-dependencies" {
                                        Button(waypointString("mods.health_fix_enable_dependencies"), systemImage: "wand.and.stars") {
                                            onFixDependencies(issue)
                                        }
                                        .buttonStyle(.glassProminent)
                                        .controlSize(.small)
                                        .disabled(isBusy)
                                        .padding(.top, 2)
                                    }
                                }
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    }
                } else {
                    Text(waypointString("mods.health_unavailable"))
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(16)
        }
        .frame(minWidth: 380, maxWidth: 380, maxHeight: 460)
    }

    private func healthCounter(_ label: String, value: Int, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(value.formatted())
                .font(.headline.monospacedDigit())
                .foregroundStyle(color)
            Text(label)
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func severitySymbol(for severity: String) -> String {
        switch severity {
        case "error": "xmark.octagon.fill"
        case "warning": "exclamationmark.triangle.fill"
        default: "info.circle.fill"
        }
    }

    private func severityColor(for severity: String) -> Color {
        switch severity {
        case "error": .red
        case "warning": .orange
        default: .secondary
        }
    }
}

struct ModsSelectionActionBar: View {
    let selectedCount: Int
    let isBusy: Bool
    let onEnable: () -> Void
    let onDisable: () -> Void
    let onRemove: () -> Void
    let onClear: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Label(
                waypointString("mods.selected_count", selectedCount.formatted()),
                systemImage: "checkmark.square.fill"
            )
            .font(.callout.weight(.semibold))
            .foregroundStyle(Color.accentColor)

            Spacer(minLength: 8)

            Button(waypointString("mods.selection_enable"), action: onEnable)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(isBusy)

            Button(waypointString("mods.selection_disable"), action: onDisable)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(isBusy)

            Button(waypointString("action.delete"), role: .destructive, action: onRemove)
                .buttonStyle(.glass)
                .controlSize(.small)
                .disabled(isBusy)

            Button(waypointString("mods.selection_clear"), action: onClear)
                .buttonStyle(.plain)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
                .disabled(isBusy)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background {
            RoundedRectangle(cornerRadius: 10)
                .fill(Color.accentColor.opacity(0.10))
        }
        .overlay {
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(Color.accentColor.opacity(0.35), lineWidth: 1)
                .allowsHitTesting(false)
        }
    }
}
