use super::*;

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) schema_version: u32,
    pub(crate) request_id: String,
    pub(crate) command: Command,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UnusedPackageRef {
    pub(crate) package_id: PackageId,
    pub(crate) version: Version,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Command {
    GetOverview,
    ListGameInstallations,
    DiscoverGames,
    AddGameInstallation {
        path: String,
    },
    RemoveGameInstallation {
        installation_id: String,
        confirmed: bool,
    },
    SelectGameInstallation {
        installation_id: String,
    },
    GetStandardLaunchUri {
        installation_id: String,
    },
    InspectGameRuntime {
        installation_id: String,
    },
    SetInstallationLaunchOptions {
        installation_id: String,
        custom_args: String,
        #[serde(default)]
        proton_dll_override: Option<String>,
    },
    GetLaunchPlan {
        installation_id: String,
    },
    RecordStandardLaunchHandoff {
        installation_id: String,
        handed_off: bool,
    },
    ListProfiles,
    OpenMods,
    ClearRecentActivity,
    CreateProfile {
        name: String,
        #[serde(default)]
        target: Option<ProfileTarget>,
    },
    SetProfileTarget {
        profile_id: ProfileId,
        target: ProfileTarget,
        expected_revision: u64,
        confirmed: bool,
    },
    SelectProfile {
        profile_id: ProfileId,
    },
    CloneProfile {
        source_id: ProfileId,
        name: String,
    },
    RenameProfile {
        profile_id: ProfileId,
        name: String,
        expected_revision: u64,
    },
    DeleteProfile {
        profile_id: ProfileId,
        expected_revision: u64,
        confirmed: bool,
    },
    ListProfileHistory {
        profile_id: ProfileId,
    },
    RestoreProfile {
        profile_id: ProfileId,
        source_revision: u64,
        expected_current_revision: u64,
        confirmed: bool,
    },
    ExportProfileBundle {
        profile_id: ProfileId,
        archive_path: PathBuf,
        selected: Vec<PackageId>,
        expected_revision: u64,
    },
    PreviewProfileBundle {
        archive_path: PathBuf,
    },
    ImportProfileBundle {
        archive_path: PathBuf,
        expected_sha256: String,
        target: ProfileTarget,
        resolution: ImportResolutionRequest,
        confirmed: bool,
    },
    ListDownloads,
    CancelDownload {
        id: u64,
    },
    ListStagedUpdates,
    RecoverStagedUpdate {
        tag: String,
    },
    ExportProfile {
        profile_id: ProfileId,
    },
    ExportProfileCode {
        profile_id: ProfileId,
    },
    PreviewProfileCode {
        code: String,
    },
    CommitProfileCode {
        code: String,
        resolution: ImportResolutionRequest,
        #[serde(default)]
        target: Option<ProfileTarget>,
    },
    PreviewProfileImport {
        archive_json: String,
    },
    CommitProfileImport {
        archive_json: String,
        resolution: ImportResolutionRequest,
        #[serde(default)]
        target: Option<ProfileTarget>,
    },
    ReviewLocalPackage {
        archive_path: String,
    },
    CancelLocalPackageReview {
        review_id: String,
    },
    ImportLocalPackage {
        review_id: String,
        profile_id: ProfileId,
        expected_revision: u64,
        package_id: PackageId,
        version: Version,
        confirmed: bool,
    },
    ListProfileMods {
        profile_id: ProfileId,
    },
    AnalyzeProfileHealth {
        profile_id: ProfileId,
    },
    PreviewModToggle {
        profile_id: ProfileId,
        package_id: PackageId,
        enabled: bool,
    },
    SetAllProfileModsEnabled {
        profile_id: ProfileId,
        enabled: bool,
        expected_revision: u64,
    },
    BulkProfileMods {
        profile_id: ProfileId,
        action: BulkModAction,
        package_ids: Vec<PackageId>,
        expected_revision: u64,
        #[serde(default)]
        cascade: bool,
        #[serde(default)]
        confirmed: bool,
    },
    ReorderProfileMod {
        profile_id: ProfileId,
        package_id: PackageId,
        target_index: usize,
        expected_revision: u64,
    },
    ListProfileConfigFiles {
        profile_id: ProfileId,
        package_id: PackageId,
        #[serde(default = "default_true")]
        include_installation_configs: bool,
    },
    SaveProfileConfigFile {
        profile_id: ProfileId,
        package_id: PackageId,
        relative_path: String,
        #[serde(default)]
        edits: BTreeMap<String, String>,
        #[serde(default)]
        raw_text: Option<String>,
        expected_revision: u64,
        #[serde(default)]
        sync_to_installation: bool,
    },
    ResetProfileConfigFile {
        profile_id: ProfileId,
        package_id: PackageId,
        relative_path: String,
        expected_revision: u64,
    },
    OpenConfigFolder {
        installation_id: String,
    },
    GetDeploymentStatus {
        installation_id: String,
    },
    PreviewProfileDeployment {
        profile_id: ProfileId,
        installation_id: String,
        expected_revision: u64,
    },
    DeployProfileToInstallation {
        profile_id: ProfileId,
        installation_id: String,
        expected_revision: u64,
        #[serde(default)]
        replace_existing: bool,
        #[serde(default)]
        confirmed: bool,
    },
    VerifyProfileDeployment {
        installation_id: String,
    },
    RestoreInstallationVanilla {
        installation_id: String,
        #[serde(default)]
        confirmed: bool,
    },
    RecoverInstallationDeployment {
        installation_id: String,
        #[serde(default)]
        confirmed: bool,
    },
    PreviewProfileModUpdates {
        profile_id: ProfileId,
        expected_revision: u64,
        updates: Vec<ProfileModUpdateRequest>,
    },
    ConfigFields {
        config_json: String,
        values: Option<Vec<String>>,
    },
    SetProfileModConfig {
        profile_id: ProfileId,
        package_id: PackageId,
        config_json: String,
        expected_revision: u64,
    },
    ClearProfileModConfig {
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
    },
    SetProfileModEnabled {
        profile_id: ProfileId,
        package_id: PackageId,
        enabled: bool,
        expected_revision: u64,
        #[serde(default)]
        cascade: bool,
    },
    SetProfileModPin {
        profile_id: ProfileId,
        package_id: PackageId,
        version: Option<Version>,
        expected_revision: u64,
    },
    SetProfileModIgnore {
        profile_id: ProfileId,
        package_id: PackageId,
        version: Option<Version>,
        expected_revision: u64,
    },
    SetProfileLoadOrder {
        profile_id: ProfileId,
        order: Vec<PackageId>,
        expected_revision: u64,
    },
    RemoveProfileMod {
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
        confirmed: bool,
    },
    SyncProfileFolder {
        profile_id: ProfileId,
        folder_path: String,
    },
    ResolveProfileFolderSync {
        profile_id: ProfileId,
        folder_path: String,
        resolution: FolderSyncResolutionRequest,
    },
    GetSettings,
    SaveSettings {
        settings: UserSettings,
    },
    GetOnboarding,
    BeginOrResumeOnboarding,
    AdvanceOnboarding,
    SkipOnboarding,
    ResetOnboarding,
    ChooseOnboardingInstallation {
        installation_id: Option<String>,
    },
    ChooseOnboardingProfile {
        profile_id: ProfileId,
    },
    MarkSetupReviewed,
    ListRecentActivity {
        limit: usize,
    },
    ListPackageRecovery,
    PreviewPackageRecovery {
        operation_id: String,
    },
    DiscardPackageRecovery {
        operation_id: String,
        confirmed: bool,
    },
    RestorePackageRecovery {
        operation_id: String,
        confirmed: bool,
    },
    ListUnusedPackages {
        #[serde(default)]
        include_history_retained: bool,
    },
    PruneUnusedPackages {
        packages: Vec<UnusedPackageRef>,
        #[serde(default)]
        include_history_retained: bool,
        #[serde(default)]
        confirmed: bool,
    },
    ListCatalogs,
    ListCatalogPresets,
    AddCustomCatalog {
        id: CatalogId,
        name: String,
        index_url: String,
        confirmed: bool,
        #[serde(default)]
        catalog_format: Option<CatalogFormat>,
    },
    SetCatalogEnabled {
        id: CatalogId,
        enabled: bool,
    },
    RemoveCustomCatalog {
        id: CatalogId,
        confirmed: bool,
    },
    RefreshCatalog {
        id: CatalogId,
    },
    SearchCatalogs {
        query: String,
        source_id: Option<CatalogId>,
        game_id: Option<GameId>,
        installed_filter: String,
    },
    GetCatalogPackage {
        catalog_id: CatalogId,
        package_id: PackageId,
    },
    PreviewCatalogPackageInstall {
        catalog_id: CatalogId,
        package_id: PackageId,
        version: Version,
        profile_id: ProfileId,
        expected_revision: u64,
    },
    DownloadCatalogPackage {
        catalog_id: CatalogId,
        package_id: PackageId,
        version: Version,
        profile_id: ProfileId,
        expected_revision: u64,
        expected_plan_sha256: String,
        confirmed: bool,
    },
    CheckAppUpdate,
    StageAppUpdate {
        expected_tag: String,
        expected_sha256: String,
        expected_size: u64,
        confirmed: bool,
    },
    PreviewDiagnostics,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum ImportResolutionRequest {
    UseArchiveId,
    KeepBoth { new_id: ProfileId },
    ReplaceExisting { expected_revision: u64 },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum FolderSyncResolutionRequest {
    UseLocal,
    UseShared,
}

#[derive(Serialize)]
pub(crate) struct Response {
    pub(crate) schema_version: u32,
    pub(crate) request_id: String,
    pub(crate) success: bool,
    pub(crate) result: Option<Value>,
    pub(crate) error: Option<FfiError>,
}

#[derive(Serialize)]
pub(crate) struct FfiError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}
