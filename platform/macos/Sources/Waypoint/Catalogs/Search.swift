import SwiftUI

struct CatalogSearchPanel: View {
    @Binding var query: String
    @Binding var sourceFilterID: String
    @Binding var installedFilter: CatalogProfileFilter
    @Binding var gameScope: CatalogGameScope
    let canScopeToActiveGame: Bool
    let activeGameName: String?
    let catalogs: [CatalogFilterOption]
    let results: [CatalogSearchHit]
    let hasSearched: Bool
    let searchHasError: Bool
    let isLoading: Bool
    let isMutationRunning: Bool
    let isTruncated: Bool
    let onSearch: () -> Void
    let onSelectPackage: (CatalogSearchHit) -> Void

    var body: some View {
        GroupBox(waypointString("catalog.search_heading")) {
            VStack(alignment: .leading, spacing: 14) {
                Text(waypointString("catalog.search_description"))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                TextField(waypointString("catalog.search_placeholder"), text: $query)
                    .textFieldStyle(.roundedBorder)
                    .disabled(isLoading)
                    .onSubmit(onSearch)
                    .accessibilityLabel(waypointString("catalog.search_placeholder"))
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .center, spacing: 10) {
                        gameScopePicker
                        sourcePicker
                        installedPicker
                    }
                    VStack(alignment: .leading, spacing: 10) {
                        gameScopePicker
                        HStack(spacing: 10) {
                            sourcePicker
                            installedPicker
                        }
                    }
                }
                HStack {
                    Button(waypointString("catalog.search"), systemImage: "magnifyingglass", action: onSearch)
                        .buttonStyle(.glassProminent)
                        .disabled(isLoading || isMutationRunning)
                    if isLoading {
                        ProgressView(waypointString("catalog.searching"))
                            .controlSize(.small)
                    }
                    Spacer(minLength: 0)
                }
                if isTruncated {
                    Label(waypointString("catalog.search_more_results"), systemImage: "info.circle")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if hasSearched && !searchHasError && !isLoading && results.isEmpty {
                    ContentUnavailableView {
                        Label(waypointString("catalog.search_empty"), systemImage: "magnifyingglass")
                    } description: {
                        Text(waypointString("catalog.search_empty_description"))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        ForEach(results) { hit in
                            CatalogPackageResultCard(hit: hit) {
                                onSelectPackage(hit)
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var gameScopePicker: some View {
        Picker(waypointString("catalog.game_scope_filter"), selection: $gameScope) {
            Text(waypointString("catalog.scope_active_game")).tag(CatalogGameScope.activeGame)
            Text(waypointString("catalog.scope_all_games")).tag(CatalogGameScope.allGames)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .disabled(!canScopeToActiveGame || isLoading || isMutationRunning)
        .onChange(of: gameScope) { _, _ in onSearch() }
        .accessibilityLabel(waypointString("catalog.game_scope_filter"))
        .help(
            canScopeToActiveGame
                ? waypointString("catalog.scope_active_game_help", activeGameName ?? "")
                : waypointString("catalog.scope_active_game_unavailable_help")
        )
    }

    private var sourcePicker: some View {
        Picker(waypointString("catalog.source_filter"), selection: $sourceFilterID) {
            Text(waypointString("catalog.all_sources")).tag("")
            ForEach(catalogs) { catalog in
                Text(catalog.name).tag(catalog.id)
            }
        }
        .disabled(isLoading || isMutationRunning)
        .onChange(of: sourceFilterID) { _, _ in onSearch() }
        .accessibilityLabel(waypointString("catalog.source_filter"))
    }

    private var installedPicker: some View {
        Picker(waypointString("catalog.installed_filter"), selection: $installedFilter) {
            Text(waypointString("catalog.filter_all")).tag(CatalogProfileFilter.all)
            Text(waypointString("catalog.filter_installed")).tag(CatalogProfileFilter.activeProfile)
            Text(waypointString("catalog.filter_available")).tag(CatalogProfileFilter.notInActiveProfile)
        }
        .disabled(isLoading || isMutationRunning)
        .onChange(of: installedFilter) { _, _ in onSearch() }
        .accessibilityLabel(waypointString("catalog.installed_filter"))
    }
}

private struct CatalogPackageResultCard: View {
    let hit: CatalogSearchHit
    let onSelect: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 7) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(hit.package.name)
                        .font(.headline)
                        .lineLimit(1)
                    if let latestVersion = hit.package.latestVersion, !latestVersion.isEmpty {
                        Text(verbatim: "v\(latestVersion)")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    if hit.package.isDeprecated {
                        Text(waypointString("catalog.deprecated_badge"))
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.orange)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background {
                                Capsule().fill(Color.orange.opacity(0.16))
                            }
                    }
                    Spacer(minLength: 4)
                    if let downloads = hit.package.downloads {
                        Label(downloads.formatted(.number.notation(.compactName)), systemImage: "arrow.down.circle")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    Text(hit.format.displayName)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(hit.format == .thunderstoreV1 ? Color.accentColor : Color.secondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background {
                            Capsule().fill(
                                (hit.format == .thunderstoreV1 ? Color.accentColor : Color.secondary).opacity(0.14)
                            )
                        }
                }

                Text(waypointString("catalog.package_by_author", hit.package.author))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)

                Text(hit.package.description)
                    .foregroundStyle(.secondary)
                    .lineLimit(3)
                    .multilineTextAlignment(.leading)

                if !hit.package.categories.isEmpty {
                    HStack(spacing: 6) {
                        ForEach(Array(hit.package.categories.prefix(4)), id: \.self) { category in
                            Text(category)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background {
                                    Capsule().fill(.separator.opacity(0.2))
                                }
                        }
                    }
                }

                HStack(spacing: 8) {
                    Text(waypointString("catalog.package_source", hit.catalogName))
                    Text(verbatim: "·")
                    Text(catalogOriginLabel(hit.origin))
                    Text(verbatim: "·")
                    Text(catalogFreshnessLabel(hit.freshness))
                    Spacer(minLength: 4)
                    Button(waypointString("catalog.package_details"), systemImage: "chevron.right", action: onSelect)
                        .buttonStyle(.glass)
                        .controlSize(.small)
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct AddCatalogSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var catalogID: String
    @State private var catalogName: String
    @State private var indexURL: String
    @State private var selectedFormat: CatalogFormat
    @State private var useExplicitFormat: Bool
    @State private var validationError: String?
    @State private var showingConfirmation = false
    let isWorking: Bool
    let onAdd: (String, String, String, CatalogFormat?) -> Void

    init(
        preset: CatalogPresetSummary? = nil,
        isWorking: Bool,
        onAdd: @escaping (String, String, String, CatalogFormat?) -> Void
    ) {
        _catalogID = State(initialValue: preset?.id ?? "")
        _catalogName = State(initialValue: preset?.name ?? "")
        _indexURL = State(initialValue: preset?.indexURL ?? "")
        _selectedFormat = State(initialValue: preset?.catalogFormat ?? .waypointV1)
        _useExplicitFormat = State(initialValue: preset != nil)
        self.isWorking = isWorking
        self.onAdd = onAdd
    }

    private var canReview: Bool {
        !catalogID.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !catalogName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && isHTTPSIndexURL
    }

    private var isHTTPSIndexURL: Bool {
        guard let components = URLComponents(string: indexURL.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            return false
        }
        return components.scheme?.lowercased() == "https" && components.host != nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(waypointString("catalog.add_title")).font(.title2.weight(.semibold))
            Text(waypointString("catalog.add_description"))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Form {
                TextField(waypointString("catalog.source_id"), text: $catalogID)
                    .accessibilityLabel(waypointString("catalog.source_id"))
                TextField(waypointString("catalog.source_name"), text: $catalogName)
                    .accessibilityLabel(waypointString("catalog.source_name"))
                TextField(waypointString("catalog.index_url"), text: $indexURL)
                    .accessibilityLabel(waypointString("catalog.index_url"))
                Picker(waypointString("catalog.format_label"), selection: Binding(
                    get: { useExplicitFormat ? selectedFormat.rawValue : "auto" },
                    set: { value in
                        if let parsed = CatalogFormat(rawValue: value) {
                            selectedFormat = parsed
                            useExplicitFormat = true
                        } else {
                            useExplicitFormat = false
                        }
                    }
                )) {
                    Text(waypointString("catalog.format_auto")).tag("auto")
                    Text(CatalogFormat.waypointV1.displayName).tag(CatalogFormat.waypointV1.rawValue)
                    Text(CatalogFormat.thunderstoreV1.displayName).tag(CatalogFormat.thunderstoreV1.rawValue)
                }
            }
            if let validationError {
                Label(validationError, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button(waypointString("action.cancel")) { dismiss() }
                    .buttonStyle(.glass)
                Spacer()
                Button(waypointString("catalog.review_add"), systemImage: "plus") {
                    guard canReview else {
                        validationError = waypointString("catalog.add_source_invalid")
                        return
                    }
                    validationError = nil
                    showingConfirmation = true
                }
                .buttonStyle(.glassProminent)
                .disabled(isWorking)
            }
        }
        .padding(22)
        .frame(minWidth: 480, minHeight: 380)
        .confirmationDialog(
            waypointString("catalog.add_confirmation_title", catalogName.trimmingCharacters(in: .whitespacesAndNewlines)),
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("catalog.confirm_add")) {
                onAdd(
                    catalogID.trimmingCharacters(in: .whitespacesAndNewlines),
                    catalogName.trimmingCharacters(in: .whitespacesAndNewlines),
                    indexURL.trimmingCharacters(in: .whitespacesAndNewlines),
                    useExplicitFormat ? selectedFormat : nil
                )
                dismiss()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("catalog.add_confirmation_message"))
        }
    }
}
