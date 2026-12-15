import AppKit
import SwiftUI

struct LaunchOptionsSheet: View {
    @Bindable var model: ShellModel
    let installation: GameInstallation
    @Environment(\.dismiss) private var dismiss

    @State private var customArgs: String
    @State private var protonDLLOverride: String
    @State private var didCopyPreview = false

    init(model: ShellModel, installation: GameInstallation) {
        self.model = model
        self.installation = installation
        _customArgs = State(initialValue: installation.launchOptions.customArgs)
        _protonDLLOverride = State(initialValue: installation.launchOptions.protonDLLOverride ?? "")
    }

    private var savedLaunchOptions: InstallationLaunchOptions {
        if model.launchOptionsInstallation?.id == installation.id,
           let current = model.launchOptionsInstallation?.launchOptions {
            return current
        }
        return installation.launchOptions
    }

    private var hasUnsavedChanges: Bool {
        let savedArgs = savedLaunchOptions.customArgs
        let savedOverride = savedLaunchOptions.protonDLLOverride ?? ""
        return customArgs != savedArgs
            || protonDLLOverride.trimmingCharacters(in: .whitespacesAndNewlines) != savedOverride
    }

    private var liveSteamPreview: String? {
        if !hasUnsavedChanges, let serverPreview = model.launchPlan?.steamLaunchOptionsPreview, !serverPreview.isEmpty {
            return serverPreview
        }
        let trimmedArgs = customArgs.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedOverride = protonDLLOverride.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveOverride: String?
        if !trimmedOverride.isEmpty {
            effectiveOverride = trimmedOverride
        } else if model.launchPlan?.protonDetected == true {
            effectiveOverride = model.launchPlan?.suggestedDLLOverride
        } else {
            effectiveOverride = nil
        }

        var parts: [String] = []
        if let effectiveOverride, !effectiveOverride.isEmpty {
            let base = effectiveOverride.lowercased().hasSuffix(".dll")
                ? String(effectiveOverride.dropLast(4))
                : effectiveOverride
            if !trimmedArgs.contains("WINEDLLOVERRIDES=") {
                parts.append("WINEDLLOVERRIDES=\"\(base)=n,b\"")
            }
        }
        if !trimmedArgs.isEmpty {
            if trimmedArgs.contains("%command%") {
                parts.append(trimmedArgs)
            } else {
                parts.append("%command%")
                parts.append(trimmedArgs)
            }
        } else if !parts.isEmpty {
            parts.append("%command%")
        }
        let combined = parts.joined(separator: " ")
        return combined.isEmpty ? nil : combined
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(waypointString("library.launch_options_title"))
                        .font(.title2.weight(.semibold))
                    HStack(spacing: 8) {
                        Text(installation.displayName)
                            .foregroundStyle(.secondary)
                        if let plan = model.launchPlan {
                            Text(executionEnvironmentDisplayName(plan.executionEnvironment))
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(plan.protonDetected ? Color.accentColor : Color.secondary)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background {
                                    Capsule().fill(
                                        (plan.protonDetected ? Color.accentColor : Color.secondary).opacity(0.14)
                                    )
                                }
                        }
                    }
                }
                Spacer(minLength: 8)
                Button(waypointString("action.done"), systemImage: "xmark") {
                    dismiss()
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.glass)
                .disabled(model.launchOptionsIsSaving)
            }

            if model.launchPlanIsLoading && model.launchPlan == nil {
                ProgressView(waypointString("library.launch_options_loading"))
                    .controlSize(.small)
            }

            Form {
                Section(waypointString("library.launch_options_arguments_section")) {
                    TextField(
                        waypointString("library.launch_options_custom_args"),
                        text: $customArgs,
                        prompt: Text(waypointString("library.launch_options_custom_args_placeholder"))
                    )
                    .font(.body.monospaced())
                    .disabled(model.launchOptionsIsSaving)

                    Text(waypointString("library.launch_options_custom_args_help"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                Section(waypointString("library.launch_options_proton_section")) {
                    HStack(spacing: 8) {
                        TextField(
                            waypointString("library.launch_options_dll_override"),
                            text: $protonDLLOverride,
                            prompt: Text(waypointString("library.launch_options_dll_override_placeholder"))
                        )
                        .font(.body.monospaced())
                        .disabled(model.launchOptionsIsSaving)

                        if let suggested = model.launchPlan?.suggestedDLLOverride,
                           !suggested.isEmpty,
                           protonDLLOverride.trimmingCharacters(in: .whitespacesAndNewlines) != suggested {
                            Button(waypointString("library.launch_options_use_suggested", suggested)) {
                                protonDLLOverride = suggested
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                            .disabled(model.launchOptionsIsSaving)
                        }
                    }

                    Text(waypointString("library.launch_options_dll_override_help"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .formStyle(.grouped)

            GroupBox(waypointString("library.launch_options_steam_preview_heading")) {
                VStack(alignment: .leading, spacing: 8) {
                    if let preview = liveSteamPreview {
                        HStack(alignment: .center, spacing: 10) {
                            Text(verbatim: preview)
                                .font(.caption.monospaced())
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Button(
                                waypointString(didCopyPreview ? "library.launch_options_copied" : "library.launch_options_copy"),
                                systemImage: didCopyPreview ? "checkmark" : "doc.on.doc"
                            ) {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(preview, forType: .string)
                                didCopyPreview = true
                            }
                            .buttonStyle(.glass)
                            .controlSize(.small)
                        }
                    } else {
                        Text(waypointString("library.launch_options_preview_empty"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }

                    if let notes = model.launchPlan?.notes, !notes.isEmpty {
                        Divider()
                        ForEach(notes, id: \.self) { note in
                            Text(verbatim: "• \(note)")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            if !model.launchOptionsStatusMessage.isEmpty {
                Label(model.launchOptionsStatusMessage, systemImage: "checkmark.circle")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let error = model.launchOptionsErrorMessage {
                Label(error, systemImage: "exclamationmark.triangle")
                    .font(.callout)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                Button(waypointString("action.cancel"), role: .cancel) {
                    dismiss()
                }
                .buttonStyle(.glass)
                .disabled(model.launchOptionsIsSaving)

                Spacer()

                if model.launchOptionsIsSaving {
                    ProgressView()
                        .controlSize(.small)
                }

                Button(waypointString("action.save"), systemImage: "square.and.arrow.down") {
                    Task {
                        let overrideValue = protonDLLOverride.trimmingCharacters(in: .whitespacesAndNewlines)
                        if let normalized = await model.saveLaunchOptions(
                            for: installation.id,
                            customArgs: customArgs,
                            protonDLLOverride: overrideValue.isEmpty ? nil : overrideValue
                        ) {
                            customArgs = normalized.customArgs
                            protonDLLOverride = normalized.protonDLLOverride ?? ""
                            didCopyPreview = false
                        }
                    }
                }
                .buttonStyle(.glassProminent)
                .disabled(!hasUnsavedChanges || model.launchOptionsIsSaving)
            }
        }
        .padding(24)
        .frame(minWidth: 560, minHeight: 460)
        .onChange(of: customArgs) { _, _ in didCopyPreview = false }
        .onChange(of: protonDLLOverride) { _, _ in didCopyPreview = false }
        .interactiveDismissDisabled(model.launchOptionsIsSaving)
    }
}
