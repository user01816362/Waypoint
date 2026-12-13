import SwiftUI

struct CatalogPackageDetailSheet: View {
    @Bindable var model: ShellModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(waypointString("catalog.package_details")).font(.title2.weight(.semibold))
                Spacer()
                Button(waypointString("catalog.close_details"), systemImage: "xmark") {
                    model.selectedCatalogPackage = nil
                }
                .labelStyle(.iconOnly)
                .help(waypointString("catalog.close_details"))
            }
            if model.catalogPackageIsLoading {
                ProgressView(waypointString("catalog.package_loading"))
            }
            if let error = model.catalogPackageErrorMessage {
                Label(
                    waypointString("catalog.error_with_message", waypointString("catalog.package_detail_failed"), error),
                    systemImage: "exclamationmark.triangle"
                )
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let detail = model.selectedCatalogPackage {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        CatalogPackageOverview(
                            packageName: detail.package.name,
                            author: detail.package.author,
                            description: detail.package.description,
                            readmeURL: detail.package.readmeURL,
                            catalogName: detail.catalogName,
                            origin: detail.origin,
                            freshness: detail.freshness,
                            sourceURL: model.catalogs.first(where: { $0.id == detail.catalogID })?.indexURL
                        )
                        if model.catalogPackageDetailsLoaded {
                            CatalogReleaseList(model: model, detail: detail)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 2)
                }
                VStack(alignment: .leading, spacing: 8) {
                    if let review = model.catalogPackageInstallReview {
                        CatalogPackageInstallReviewPanel(
                            review: review,
                            isWorking: model.catalogPackageDownloadIsRunning,
                            onConfirm: { model.confirmCatalogPackageInstallReview(id: review.id) },
                            onCancel: { model.cancelCatalogPackageInstallReview(id: review.id) }
                        )
                    }
                    if model.catalogPackageDownloadIsRunning {
                        ProgressView(model.catalogPackageDownloadStatusMessage)
                    } else if !model.catalogPackageDownloadStatusMessage.isEmpty {
                        Label(model.catalogPackageDownloadStatusMessage, systemImage: "checkmark.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let error = model.catalogPackageDownloadErrorMessage {
                        Label(
                            waypointString("catalog.error_with_message", waypointString("catalog.download_failed"), error),
                            systemImage: "exclamationmark.triangle"
                        )
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    if model.activeProfile == nil {
                        Label(waypointString("catalog.download_profile_required"), systemImage: "person.crop.circle.badge.exclamationmark")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    } else if model.profileModsIsLoading || model.profileModsRevision != model.activeProfile?.revision {
                        Label(waypointString("catalog.download_profile_loading"), systemImage: "arrow.triangle.2.circlepath")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Label(waypointString("catalog.storage_only_notice"), systemImage: "externaldrive")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .padding(20)
    }
}

private struct CatalogPackageOverview: View {
    let packageName: String
    let author: String
    let description: String
    let readmeURL: String?
    let catalogName: String
    let origin: String
    let freshness: String
    let sourceURL: String?

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 8) {
                Text(packageName).font(.title3.weight(.semibold))
                Text(waypointString("catalog.package_by_author", author))
                    .foregroundStyle(.secondary)
                Text(description)
                    .fixedSize(horizontal: false, vertical: true)
                Text(waypointString("catalog.package_source", catalogName))
                    .font(.callout)
                LabeledContent(
                    waypointString("catalog.source_provenance"),
                    value: catalogOriginLabel(origin)
                )
                if let sourceURL {
                    LabeledContent(waypointString("catalog.source_index_url")) {
                        Text(verbatim: sourceURL)
                            .textSelection(.enabled)
                            .multilineTextAlignment(.trailing)
                    }
                }
                Label(catalogFreshnessLabel(freshness), systemImage: "clock")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                if let readmeURL {
                    LabeledContent(waypointString("catalog.readme")) {
                        Text(verbatim: readmeURL)
                            .textSelection(.enabled)
                            .multilineTextAlignment(.trailing)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct CatalogReleaseList: View {
    @Bindable var model: ShellModel
    let detail: CatalogPackageDetail

    var body: some View {
        GroupBox(waypointString("catalog.package_releases")) {
            if detail.package.releases.isEmpty {
                Text(waypointString("catalog.package_no_releases"))
                    .foregroundStyle(.secondary)
            } else {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(detail.package.releases) { release in
                        CatalogReleaseCard(
                            release: release,
                            canDownload: model.canDownloadCatalogRelease(release),
                            isDownloading: model.catalogPackageDownloadIsRunning
                        ) {
                            model.previewCatalogPackageInstall(detail, release: release)
                        }
                    }
                }
            }
        }
    }
}

private struct CatalogReleaseCard: View {
    let release: CatalogRelease
    let canDownload: Bool
    let isDownloading: Bool
    let onDownload: () -> Void

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 12) {
                Text(waypointString("catalog.release_version", release.version))
                    .font(.headline)
                CatalogReleaseSection(
                    title: waypointString("catalog.release_notes"),
                    emptyMessage: waypointString("catalog.no_release_notes"),
                    values: release.releaseNotes.isEmpty ? [] : [release.releaseNotes]
                )
                if let preview = release.resolutionPreview {
                    CatalogReleaseSection(
                        title: waypointString("catalog.resolution_preview"),
                        emptyMessage: waypointString("catalog.resolution_unavailable"),
                        values: resolutionPreviewLines(preview)
                    )
                }
                CatalogReleaseSection(
                    title: waypointString("catalog.dependencies"),
                    emptyMessage: waypointString("catalog.no_dependencies"),
                    values: release.dependencies.map {
                        waypointString("catalog.dependency_detail", $0.packageID, $0.versionRequirement)
                    }
                )
                CatalogReleaseSection(
                    title: waypointString("catalog.conflicts"),
                    emptyMessage: waypointString("catalog.no_conflicts"),
                    values: release.conflicts
                )
                CatalogReleaseSection(
                    title: waypointString("catalog.targets"),
                    emptyMessage: waypointString("catalog.no_targets"),
                    values: release.targets.map {
                        waypointString(
                            "catalog.target_detail",
                            $0.gameID,
                            $0.gameBuilds.formatted(),
                            $0.runtimes.formatted(),
                            $0.operatingSystem,
                            $0.architecture
                        )
                    }
                )
                CatalogReleaseSection(
                    title: waypointString("catalog.artifacts"),
                    emptyMessage: waypointString("catalog.no_artifacts"),
                    values: release.artifacts.flatMap { artifact in
                        [
                            waypointString(
                                "catalog.artifact_detail",
                                artifact.filename,
                                String(artifact.sizeBytes),
                                artifact.operatingSystem,
                                artifact.architecture
                            ),
                            waypointString("catalog.artifact_integrity", artifact.sha256),
                            artifact.downloadURL,
                        ]
                    }
                )
                if release.resolutionPreview?.status == "ready" {
                    if release.hasArtifactForCurrentMacBuild {
                        Button(
                            waypointString("catalog.review_install_plan"),
                            systemImage: "arrow.down.circle"
                        ) {
                            onDownload()
                        }
                        .buttonStyle(.glassProminent)
                        .disabled(!canDownload || isDownloading)
                        .help(waypointString("catalog.review_install_plan_help"))
                    } else {
                        Label(waypointString("catalog.download_artifact_unavailable"), systemImage: "xmark.circle")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct CatalogPackageInstallReviewPanel: View {
    let review: CatalogPackageInstallReview
    let isWorking: Bool
    let onConfirm: () -> Void
    let onCancel: () -> Void

    var body: some View {
        GroupBox(waypointString("catalog.install_plan_title")) {
            VStack(alignment: .leading, spacing: 10) {
                Text(waypointString(
                    "catalog.install_plan_summary",
                    review.packageName,
                    review.version,
                    review.profileName,
                    review.revision.formatted()
                ))
                    .fixedSize(horizontal: false, vertical: true)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(review.packages) { package in
                            VStack(alignment: .leading, spacing: 3) {
                                Text("\(package.packageID) · \(package.version) · \(catalogInstallActionLabel(package.action))")
                                    .font(.callout.weight(.medium))
                                if let previousVersion = package.previousVersion {
                                    Text(waypointString("catalog.install_plan_previous_version", previousVersion))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Text(waypointString(
                                    "catalog.install_plan_enabled",
                                    waypointString(package.enabled ? "catalog.install_plan_enabled_yes" : "catalog.install_plan_enabled_no")
                                ))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                if !package.dependencies.isEmpty {
                                    Text(waypointString("catalog.install_plan_dependencies", package.dependencies.joined(separator: ", ")))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Text(waypointString("catalog.install_plan_artifact", package.artifact.filename, String(package.artifact.sizeBytes), package.artifact.sha256))
                                    .font(.caption.monospaced())
                                    .textSelection(.enabled)
                                    .foregroundStyle(.secondary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 4)
                            if package.id != review.packages.last?.id {
                                Divider()
                            }
                        }
                    }
                }
                .frame(maxHeight: 280)
                LabeledContent(waypointString("catalog.install_plan_fingerprint")) {
                    Text(review.planSHA256)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .multilineTextAlignment(.trailing)
                }
                HStack {
                    Button(waypointString("action.cancel"), role: .cancel, action: onCancel)
                    Spacer()
                    Button(waypointString("catalog.download_confirm"), systemImage: "arrow.down.circle", action: onConfirm)
                        .buttonStyle(.glassProminent)
                        .disabled(isWorking)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
