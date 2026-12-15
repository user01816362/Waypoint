import SwiftUI

struct CatalogSearchPanel: View {
    @Binding var query: String
    @Binding var sourceFilterID: String
    @Binding var installedFilter: CatalogProfileFilter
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
                    .disabled(isLoading)
                    .onSubmit(onSearch)
                    .accessibilityLabel(waypointString("catalog.search_placeholder"))
                ViewThatFits(in: .horizontal) {
                    searchFilters
                    VStack(alignment: .leading, spacing: 10) {
                        sourcePicker
                        installedPicker
                    }
                }
                HStack {
                    Button(waypointString("catalog.search"), systemImage: "magnifyingglass", action: onSearch)
                        .buttonStyle(.glassProminent)
                        .disabled(isLoading || isMutationRunning)
                    if isLoading {
                        ProgressView(waypointString("catalog.searching"))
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
                            CatalogPackageResultCard(
                                name: hit.package.name,
                                author: hit.package.author,
                                description: hit.package.description,
                                catalogName: hit.catalogName,
                                origin: hit.origin,
                                freshness: hit.freshness
                            ) {
                                onSelectPackage(hit)
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var searchFilters: some View {
        HStack(alignment: .center, spacing: 10) {
            sourcePicker
            installedPicker
        }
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
    let name: String
    let author: String
    let description: String
    let catalogName: String
    let origin: String
    let freshness: String
    let onSelect: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 6) {
                Text(name).font(.headline)
                Text(waypointString("catalog.package_by_author", author))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Text(description)
                    .foregroundStyle(.secondary)
                    .lineLimit(3)
                    .multilineTextAlignment(.leading)
                HStack {
                    Text(waypointString("catalog.package_source", catalogName))
                    Text(catalogOriginLabel(origin))
                    Text(catalogFreshnessLabel(freshness))
                }
                .font(.caption)
                .foregroundStyle(.secondary)
                Button(waypointString("catalog.package_details"), systemImage: "chevron.right", action: onSelect)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct AddCatalogSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var catalogID = ""
    @State private var catalogName = ""
    @State private var indexURL = ""
    @State private var validationError: String?
    @State private var showingConfirmation = false
    let isWorking: Bool
    let onAdd: (String, String, String) -> Void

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
            }
            if let validationError {
                Label(validationError, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button(waypointString("action.cancel")) { dismiss() }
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
        .frame(minWidth: 460, minHeight: 360)
        .confirmationDialog(
            waypointString("catalog.add_confirmation_title", catalogName.trimmingCharacters(in: .whitespacesAndNewlines)),
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button(waypointString("catalog.confirm_add")) {
                onAdd(
                    catalogID.trimmingCharacters(in: .whitespacesAndNewlines),
                    catalogName.trimmingCharacters(in: .whitespacesAndNewlines),
                    indexURL.trimmingCharacters(in: .whitespacesAndNewlines)
                )
                dismiss()
            }
            Button(waypointString("action.cancel"), role: .cancel) {}
        } message: {
            Text(waypointString("catalog.add_confirmation_message"))
        }
    }
}
