use super::*;

impl CoreState {
    pub(crate) fn open(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&root)
            .map_err(|_| "cannot create Waypoint data directory".to_owned())?;
        let root = fs::canonicalize(&root)
            .map_err(|_| "cannot resolve Waypoint data directory".to_owned())?;
        let profiles =
            FileProfileStore::open(root.join("profiles")).map_err(|error| error.to_string())?;
        let settings =
            SettingsStore::open(root.join("settings")).map_err(|error| error.to_string())?;
        let mut diagnostics =
            DiagnosticLog::open(root.join("diagnostics"), RedactionRules::for_current_user())
                .map_err(|error| error.to_string())?;
        let catalogs = CatalogStore::open(&root, &mut diagnostics)?;
        let compatibility = CompatibilityManifest::from_json(include_bytes!(
            "../../../../support/compatibility.json"
        ))
        .map_err(|error| error.to_string())?;
        let installations = match InstallationRegistry::open(root.join("games")) {
            Ok(installations) => installations,
            Err(_) => {
                let _ = diagnostics.record(
                    LogLevel::Warning,
                    LogComponent::Manager,
                    "game_registry_unavailable",
                    "Game installation data could not be loaded. Existing data was left unchanged; game library operations are disabled.",
                    Default::default(),
                );
                InstallationRegistry::unavailable(root.join("games"))
            }
        };
        let onboarding_path = root.join("onboarding.json");
        let onboarding = load_onboarding(&onboarding_path)?;
        Ok(Self {
            packages: Arc::new(
                PackageStore::open(root.join("packages")).map_err(|error| error.to_string())?,
            ),
            root,
            profiles,
            settings,
            diagnostics,
            catalogs,
            compatibility,
            installations,
            pending_package_reviews: BTreeMap::new(),
            onboarding_path,
            onboarding,
        })
    }
}
