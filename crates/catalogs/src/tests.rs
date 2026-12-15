use super::*;

fn id(value: &str) -> PackageId {
    PackageId::new(value).expect("valid package ID")
}

fn source(id_value: &str, url: &str) -> CatalogSource {
    CatalogSource::user_added(
        CatalogId::new(id_value).expect("valid catalog ID"),
        "Custom source",
        url,
        true,
    )
    .expect("valid source")
}

fn index(catalog: &str) -> CatalogIndex {
    CatalogIndex {
        schema_version: CATALOG_SCHEMA_VERSION,
        catalog_id: CatalogId::new(catalog).expect("valid catalog ID"),
        generated_at_unix_seconds: 1_700_000_000,
        packages: vec![PackageListing {
            id: id("sample-mod"),
            name: "Sample Mod".to_owned(),
            author: "Waypoint contributor".to_owned(),
            description: "A sample package for catalog checks.".to_owned(),
            readme_url: Some("https://example.org/sample-mod".to_owned()),
            releases: vec![PackageRelease {
                version: Version::new("1.2.0").expect("valid version"),
                release_notes: "First release".to_owned(),
                dependencies: Vec::new(),
                conflicts: Vec::new(),
                targets: vec![GameTarget {
                    game_id: GameId::new("sample-game").expect("valid game ID"),
                    game_builds: vec!["build-7".to_owned()],
                    runtimes: vec!["runtime-a".to_owned()],
                    operating_system: TargetOperatingSystem::Windows,
                    architecture: TargetArchitecture::X86_64,
                }],
                artifacts: vec![DownloadArtifact {
                    filename: "sample-mod.zip".to_owned(),
                    download_url: "https://downloads.example.org/sample-mod.zip".to_owned(),
                    size_bytes: 512,
                    sha256: "a".repeat(64),
                    operating_system: TargetOperatingSystem::Windows,
                    architecture: TargetArchitecture::X86_64,
                }],
            }],
        }],
    }
}

#[test]
fn release_previews_use_semantic_precedence_and_are_independent_of_catalog_order() {
    let release_template = index("custom").packages.remove(0).releases.remove(0);
    let mut releases = Vec::new();
    for version in ["1.0.0+alpha", "1.0.1-rc.1", "2.0.0", "1.0.0+zeta", "1.0.0"] {
        let mut release = release_template.clone();
        release.version = Version::new(version).expect("valid semantic version");
        releases.push(release);
    }

    let newest = latest_release_versions(&releases, 3).expect("valid release versions");
    assert_eq!(
        newest.iter().map(Version::as_str).collect::<Vec<_>>(),
        vec!["2.0.0", "1.0.1-rc.1", "1.0.0+zeta"]
    );
}

#[test]
fn custom_catalog_requires_explicit_user_confirmation() {
    assert!(matches!(
        CatalogSource::user_added(
            CatalogId::new("custom").expect("valid ID"),
            "Custom",
            "https://example.org/index.json",
            false
        ),
        Err(CatalogError::ConfirmationRequired)
    ));
}

#[test]
fn source_and_download_urls_reject_non_https_credentials_and_fragments() {
    assert!(
        CatalogSource::user_added(
            CatalogId::new("custom").expect("valid ID"),
            "Custom",
            "http://example.org/index.json",
            true
        )
        .is_err()
    );
    assert!(
        CatalogSource::user_added(
            CatalogId::new("custom").expect("valid ID"),
            "Custom",
            "https://user:secret@example.org/index.json",
            true
        )
        .is_err()
    );
    let mut broken = index("custom");
    broken.packages[0].releases[0].artifacts[0].download_url =
        "https://example.org/download.zip#fragment".to_owned();
    assert!(broken.validate().is_err());
}

#[test]
fn cache_freshness_exposes_stale_and_clock_skew_states() {
    let cached = CachedCatalog {
        index: index("custom"),
        fetched_at_unix_seconds: 100,
    };
    assert_eq!(
        cached.freshness(110, 20),
        CacheFreshness::Fresh { age_seconds: 10 }
    );
    assert_eq!(
        cached.freshness(150, 20),
        CacheFreshness::Stale { age_seconds: 50 }
    );
    assert_eq!(cached.freshness(90, 20), CacheFreshness::ClockSkew);
}

#[test]
fn package_search_filters_by_installed_state_source_and_game() {
    let mut manager = CatalogManager::default();
    let source = source("custom", "https://example.org/index.json");
    let catalog_id = source.id.clone();
    manager.add_custom_source(source).expect("register source");
    manager
        .replace_cache(&catalog_id, index("custom"), 100)
        .expect("load index");
    let package_id = id("sample-mod");
    let query = PackageSearch {
        text: "sample".to_owned(),
        source: Some(catalog_id.clone()),
        game: Some(GameId::new("sample-game").expect("valid game ID")),
        installed: BTreeSet::from([package_id]),
        installed_filter: InstalledFilter::Installed,
    };
    let results = manager.search(&query, 110, 20);
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].freshness,
        CacheFreshness::Fresh { age_seconds: 10 }
    );
    assert_eq!(results[0].origin, CatalogOrigin::UserAdded);
}

#[test]
fn limited_search_stops_at_the_requested_hit_cap_and_reports_more_results() {
    let mut manager = CatalogManager::default();
    let source = source("custom", "https://example.org/index.json");
    let catalog_id = source.id.clone();
    manager.add_custom_source(source).expect("add source");
    let mut catalog_index = index("custom");
    let mut second_package = catalog_index.packages[0].clone();
    second_package.id = id("another-mod");
    second_package.name = "Another Mod".to_owned();
    catalog_index.packages.push(second_package);
    manager
        .replace_cache(&catalog_id, catalog_index, 100)
        .expect("cache index");

    let (hits, truncated) =
        manager.search_limited(&PackageSearch::default(), 100, DEFAULT_CACHE_TTL_SECONDS, 1);

    assert_eq!(hits.len(), 1);
    assert!(truncated);
    assert_eq!(hits[0].package.id, id("another-mod"));
}

#[test]
fn catalog_sources_and_offline_cache_round_trip_as_separate_documents() {
    let mut manager = CatalogManager::default();
    let source = source("custom", "https://example.org/index.json");
    let catalog_id = source.id.clone();
    manager.add_custom_source(source).expect("register source");
    manager
        .replace_cache(&catalog_id, index("custom"), 100)
        .expect("load index");

    let source_document = manager.sources_to_json().expect("serialize sources");
    let cache_document = manager
        .cached_catalog_to_json(&catalog_id)
        .expect("serialize cache")
        .expect("cache exists");
    let mut reopened =
        CatalogManager::sources_from_json(&source_document).expect("restore sources");
    reopened
        .restore_cached_catalog(&catalog_id, &cache_document)
        .expect("restore offline cache");
    assert_eq!(reopened.search(&PackageSearch::default(), 200, 20).len(), 1);
    assert_eq!(
        reopened.search(&PackageSearch::default(), 200, 20)[0].freshness,
        CacheFreshness::Stale { age_seconds: 100 }
    );
}

#[test]
fn disabled_sources_keep_cache_for_reenable_but_are_hidden_from_search() {
    let mut manager = CatalogManager::default();
    let source = source("custom", "https://example.org/index.json");
    let catalog_id = source.id.clone();
    manager.add_custom_source(source).expect("register source");
    manager
        .replace_cache(&catalog_id, index("custom"), 100)
        .expect("load index");
    manager
        .set_enabled(&catalog_id, false)
        .expect("disable source");
    assert!(
        manager
            .search(&PackageSearch::default(), 100, 20)
            .is_empty()
    );
    assert!(manager.cached_catalog(&catalog_id).is_some());
    manager
        .set_enabled(&catalog_id, true)
        .expect("enable source");
    assert_eq!(manager.search(&PackageSearch::default(), 100, 20).len(), 1);
}

#[test]
fn cache_replacement_requires_matching_enabled_source_identity() {
    let mut manager = CatalogManager::default();
    let source = source("custom", "https://example.org/index.json");
    let catalog_id = source.id.clone();
    manager.add_custom_source(source).expect("register source");
    manager
        .set_enabled(&catalog_id, false)
        .expect("disable source");
    assert!(matches!(
        manager.replace_cache(&catalog_id, index("custom"), 100),
        Err(CatalogError::DisabledSource(_))
    ));
    manager
        .set_enabled(&catalog_id, true)
        .expect("enable source");
    assert!(matches!(
        manager.replace_cache(&catalog_id, index("different"), 100),
        Err(CatalogError::CatalogMismatch { .. })
    ));
}

#[test]
fn catalog_rejects_duplicate_package_ids_and_unsafe_artifact_names() {
    let mut catalog = index("custom");
    catalog.packages.push(catalog.packages[0].clone());
    assert!(catalog.validate().is_err());
    let mut catalog = index("custom");
    catalog.packages[0].releases[0].artifacts[0].filename = "../../save.dat".to_owned();
    assert!(catalog.validate().is_err());
}

#[test]
fn index_parser_enforces_byte_limit_and_strict_schema() {
    assert!(matches!(
        CatalogIndex::from_json(&vec![b' '; MAX_CATALOG_BYTES + 1]),
        Err(CatalogError::TooLarge { .. })
    ));
    assert!(CatalogIndex::from_json(br#"{"schema_version":1,"catalog_id":"custom","generated_at_unix_seconds":1,"packages":[],"guess":true}"#).is_err());
}
