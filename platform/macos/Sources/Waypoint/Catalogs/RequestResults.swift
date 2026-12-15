import Foundation

enum CatalogMutationResult: Sendable {
    case source(CatalogSummary)
    case removed(String)
    case refreshed(CatalogRefreshResult)
    case failure(String)
}

enum CatalogListResult: Sendable {
    case success([CatalogSummary], [CatalogPresetSummary])
    case failure(String)
}

enum CatalogSearchResult: Sendable {
    case success(CatalogSearchPage)
    case failure(String)
}

enum CatalogPackageResult: Sendable {
    case success(CatalogPackageDetail)
    case failure(String)
}

enum CatalogPackageDownloadTaskResult: Sendable {
    case success(CatalogPackageDownloadReceipt)
    case failure(String)
}

enum CatalogPackageInstallPreviewResult: Sendable {
    case success(CatalogPackageInstallPreview)
    case failure(String)
}
