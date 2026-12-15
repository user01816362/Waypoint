import SwiftUI

enum ConfigFileEditorMode: String, CaseIterable, Identifiable {
    case form
    case rawText

    var id: String { rawValue }
}

private struct ConfigFileSectionGroup: Identifiable {
    let name: String
    let entries: [ProfileConfigFileEntry]

    var id: String { name }
}

struct ConfigFileFormView: View {
    let files: [ProfileConfigFile]
    let file: ProfileConfigFile
    @Binding var selectedFilePath: String
    @Binding var editorMode: ConfigFileEditorMode
    @Binding var editedValues: [String: String]
    @Binding var rawTextDraft: String
    let isDirty: Bool
    let canSave: Bool
    let isSaving: Bool
    let isWorkspaceBusy: Bool
    let onRevert: () -> Void
    let onSave: () -> Void
    let onRequestReset: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    fileHeaderSelector
                    Spacer(minLength: 8)
                    modePicker
                }
                VStack(alignment: .leading, spacing: 8) {
                    fileHeaderSelector
                    modePicker
                }
            }

            switch editorMode {
            case .form:
                if file.entries.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("configuration.no_parsed_entries"), systemImage: "doc.text")
                    } description: {
                        Text(waypointString("configuration.use_raw_text_hint"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    let sections = groupedSections(from: file.entries)
                    ForEach(sections) { section in
                        GroupBox(section.name.isEmpty ? waypointString("configuration.section_general") : section.name) {
                            VStack(alignment: .leading, spacing: 12) {
                                ForEach(section.entries) { entry in
                                    configEntryControl(entry: entry)
                                    if entry.id != section.entries.last?.id {
                                        Divider()
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 4)
                        }
                    }
                }
            case .rawText:
                TextEditor(text: $rawTextDraft)
                    .font(.body.monospaced())
                    .disabled(isSaving)
                    .frame(minHeight: 300)
                    .overlay {
                        RoundedRectangle(cornerRadius: 8)
                            .strokeBorder(.separator.opacity(0.6), lineWidth: 1)
                            .allowsHitTesting(false)
                    }
                    .accessibilityLabel(file.relativePath)
            }

            HStack(spacing: 10) {
                if file.hasOverride {
                    Button(
                        waypointString("configuration.reset_to_default"),
                        systemImage: "arrow.uturn.backward",
                        role: .destructive,
                        action: onRequestReset
                    )
                    .buttonStyle(.glass)
                    .disabled(isWorkspaceBusy)
                }

                Button(waypointString("configuration.revert_unsaved"), systemImage: "arrow.counterclockwise", action: onRevert)
                    .buttonStyle(.glass)
                    .disabled(!isDirty || isSaving)

                Spacer(minLength: 8)

                if isSaving {
                    ProgressView()
                        .controlSize(.small)
                }

                Button(waypointString("action.save"), systemImage: "square.and.arrow.down", action: onSave)
                    .buttonStyle(.glassProminent)
                    .disabled(!canSave || isWorkspaceBusy)
            }
        }
    }

    private var fileHeaderSelector: some View {
        HStack(spacing: 8) {
            if files.count > 1 {
                Picker(waypointString("configuration.file_picker"), selection: $selectedFilePath) {
                    ForEach(files) { item in
                        Text(filePickerLabel(for: item))
                            .tag(item.relativePath)
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .disabled(isSaving)
            } else {
                Label(file.relativePath, systemImage: "doc.text")
                    .font(.callout.monospaced().weight(.medium))
            }

            Text(file.format.uppercased())
                .font(.caption2.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background {
                    Capsule().fill(.separator.opacity(0.2))
                }

            sourceBadge

            if let synced = file.syncedWithInstallation {
                Label(
                    waypointString(synced ? "configuration.sync_status_synced" : "configuration.sync_status_out_of_sync"),
                    systemImage: synced ? "checkmark.circle.fill" : "exclamationmark.circle"
                )
                .font(.caption2.weight(.semibold))
                .foregroundStyle(synced ? Color.green : Color.orange)
                .padding(.horizontal, 7)
                .padding(.vertical, 2)
                .background {
                    Capsule().fill((synced ? Color.green : Color.orange).opacity(0.14))
                }
            }

            if file.hasOverride {
                Text(waypointString("configuration.override_badge"))
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background {
                        Capsule().fill(Color.accentColor.opacity(0.14))
                    }
            }
        }
    }

    private var sourceBadge: some View {
        let isGameFolder = file.configSource == .installation
        let tint: Color = isGameFolder ? .accentColor : .secondary
        return Text(waypointString(isGameFolder ? "configuration.source_game_folder" : "configuration.source_package"))
            .font(.caption2.weight(.semibold))
            .foregroundStyle(tint)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background {
                Capsule().fill(tint.opacity(0.14))
            }
    }

    private func filePickerLabel(for item: ProfileConfigFile) -> String {
        let sourceTag = waypointString(
            item.configSource == .installation ? "configuration.source_game_folder" : "configuration.source_package"
        )
        let suffix = item.hasOverride ? " •" : ""
        return "\(item.relativePath) (\(sourceTag))\(suffix)"
    }

    private var modePicker: some View {
        Picker(waypointString("configuration.editor_mode"), selection: $editorMode) {
            Text(waypointString("configuration.mode_form")).tag(ConfigFileEditorMode.form)
            Text(waypointString("configuration.mode_raw")).tag(ConfigFileEditorMode.rawText)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .disabled(isSaving)
    }

    @ViewBuilder
    private func configEntryControl(entry: ProfileConfigFileEntry) -> some View {
        let currentValue = editedValues[entry.compositeKey] ?? entry.value
        let isModified = currentValue != entry.value
        let differsFromDefault = entry.defaultValue.map { $0 != currentValue } ?? false

        VStack(alignment: .leading, spacing: 5) {
            switch entry.valueKind {
            case .boolean:
                HStack(spacing: 8) {
                    Text(entry.key)
                        .font(.body.weight(.medium))
                    if isModified {
                        modifiedDot
                    }
                    Spacer(minLength: 12)
                    Toggle(
                        entry.key,
                        isOn: Binding(
                            get: { (editedValues[entry.compositeKey] ?? entry.value).lowercased() == "true" },
                            set: { editedValues[entry.compositeKey] = $0 ? "true" : "false" }
                        )
                    )
                    .toggleStyle(.switch)
                    .labelsHidden()
                    .disabled(isSaving)
                }

            case .enumValue:
                let options = entry.acceptableValues.contains(currentValue)
                    ? entry.acceptableValues
                    : [currentValue] + entry.acceptableValues
                HStack(spacing: 8) {
                    Text(entry.key)
                        .font(.body.weight(.medium))
                    if isModified {
                        modifiedDot
                    }
                    Spacer(minLength: 12)
                    Picker(
                        entry.key,
                        selection: Binding(
                            get: { editedValues[entry.compositeKey] ?? entry.value },
                            set: { editedValues[entry.compositeKey] = $0 }
                        )
                    ) {
                        ForEach(options, id: \.self) { option in
                            Text(option).tag(option)
                        }
                    }
                    .pickerStyle(.menu)
                    .labelsHidden()
                    .fixedSize()
                    .disabled(isSaving)
                }

            case .integer, .float, .string:
                HStack(spacing: 8) {
                    Text(entry.key)
                        .font(.body.weight(.medium))
                    if isModified {
                        modifiedDot
                    }
                    Spacer(minLength: 12)
                    TextField(
                        entry.key,
                        text: Binding(
                            get: { editedValues[entry.compositeKey] ?? entry.value },
                            set: { editedValues[entry.compositeKey] = $0 }
                        )
                    )
                    .textFieldStyle(.roundedBorder)
                    .font(entry.valueKind == .string ? Font.body : Font.body.monospacedDigit())
                    .frame(minWidth: 140, maxWidth: 260)
                    .disabled(isSaving)
                }
            }

            if !entry.description.isEmpty {
                Text(entry.description)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: 10) {
                if let rangeText = rangeHint(for: entry) {
                    Text(rangeText)
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                if let defaultValue = entry.defaultValue {
                    Text(waypointString("configuration.default_value_hint", defaultValue))
                        .font(.caption2)
                        .foregroundStyle(differsFromDefault ? Color.orange : Color.secondary)
                }
            }
        }
    }

    private var modifiedDot: some View {
        Circle()
            .fill(Color.accentColor)
            .frame(width: 6, height: 6)
            .accessibilityHidden(true)
    }

    private func groupedSections(from entries: [ProfileConfigFileEntry]) -> [ConfigFileSectionGroup] {
        var order: [String] = []
        var grouped: [String: [ProfileConfigFileEntry]] = [:]
        var deduped: [ProfileConfigFileEntry] = []
        var indexByKey: [String: Int] = [:]
        for entry in entries {
            if let existingIndex = indexByKey[entry.compositeKey] {
                deduped[existingIndex] = entry
            } else {
                indexByKey[entry.compositeKey] = deduped.count
                deduped.append(entry)
            }
        }
        for entry in deduped {
            if grouped[entry.section] == nil {
                order.append(entry.section)
            }
            grouped[entry.section, default: []].append(entry)
        }
        return order.map { ConfigFileSectionGroup(name: $0, entries: grouped[$0] ?? []) }
    }

    private func rangeHint(for entry: ProfileConfigFileEntry) -> String? {
        guard entry.minValue != nil || entry.maxValue != nil else { return nil }
        let formatBound: (Double) -> String = { value in
            if let exact = Int64(exactly: value) {
                return String(exact)
            }
            return value.formatted()
        }
        switch (entry.minValue, entry.maxValue) {
        case let (min?, max?):
            return waypointString("configuration.range_min_max", formatBound(min), formatBound(max))
        case let (min?, nil):
            return waypointString("configuration.range_min", formatBound(min))
        case let (nil, max?):
            return waypointString("configuration.range_max", formatBound(max))
        case (nil, nil):
            return nil
        }
    }
}
