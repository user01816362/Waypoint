use std::io::Cursor;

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
        format: CatalogFormat::WaypointV1,
        catalog_id: CatalogId::new(catalog).expect("valid catalog ID"),
        generated_at_unix_seconds: 1_700_000_000,
        packages: vec![PackageListing {
            id: id("sample-mod"),
            name: "Sample Mod".to_owned(),
            author: "Waypoint contributor".to_owned(),
            description: "A sample package for catalog checks.".to_owned(),
            readme_url: Some("https://example.org/sample-mod".to_owned()),
            categories: Vec::new(),
            is_deprecated: false,
            downloads: None,
            rating_score: None,
            icon_url: None,
            package_url: None,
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
                    sha256: Some("a".repeat(64)),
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
    for bad_url in [
        "http://example.org/index.json",
        "https://user:secret@example.org/index.json",
        "https://example.org:8443/index.json",
        "https://localhost/index.json",
        "https://127.0.0.1/index.json",
        "https://[::1]/index.json",
        "https://[64:ff9b:1::1]/index.json",
    ] {
        assert!(
            CatalogSource::user_added(
                CatalogId::new("custom").expect("valid ID"),
                "Custom",
                bad_url,
                true
            )
            .is_err(),
            "expected invalid source URL: {bad_url}"
        );
    }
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

#[test]
fn waypoint_v1_rejects_missing_sha256_and_thunderstore_enforces_host() {
    let mut strict = index("custom");
    strict.packages[0].releases[0].artifacts[0].sha256 = None;
    assert!(strict.validate().is_err());

    let mut ts = index("ts-custom");
    ts.format = CatalogFormat::ThunderstoreV1;
    ts.packages[0].releases[0].artifacts[0].sha256 = None;
    // Non-Thunderstore host must be rejected for ThunderstoreV1.
    assert!(ts.validate().is_err());

    ts.packages[0].releases[0].artifacts[0].download_url =
        "https://gcdn.thunderstore.io/live/repository/packages/Author-Mod-1.2.0.zip".to_owned();
    assert!(ts.validate().is_ok());

    ts.packages[0].releases[0].artifacts[0].sha256 = Some("not-valid-hex".to_owned());
    assert!(ts.validate().is_err());

    let mut manager = CatalogManager::default();
    let waypoint_source = source("ts-custom", "https://example.org/index.json");
    manager
        .add_custom_source(waypoint_source)
        .expect("add Waypoint source");
    ts.packages[0].releases[0].artifacts[0].sha256 = None;
    assert!(
        manager
            .replace_cache(&CatalogId::new("ts-custom").expect("valid ID"), ts, 100)
            .is_err()
    );
}

#[test]
fn artifact_redirect_hosts_isolates_host_families() {
    for raw in [
        "https://thunderstore.io/package/download/A/B/1.0.0/",
        "https://gcdn.thunderstore.io/live/repository/packages/A-B-1.0.0.zip",
        "https://cdn.thunderstore.io/live/repository/packages/A-B-1.0.0.zip",
    ] {
        let url = Url::parse(raw).expect("parse Thunderstore URL");
        assert_eq!(artifact_redirect_hosts(&url), THUNDERSTORE_REDIRECT_HOSTS);
    }

    for raw in [
        "https://github.com/org/repo/releases/download/v1.0.0/mod.zip",
        "https://objects.githubusercontent.com/bucket/mod.zip",
        "https://release-assets.githubusercontent.com/bucket/mod.zip",
        "https://github-releases.githubusercontent.com/bucket/mod.zip",
    ] {
        let url = Url::parse(raw).expect("parse GitHub URL");
        assert_eq!(artifact_redirect_hosts(&url), GITHUB_REDIRECT_HOSTS);
    }

    for raw in [
        "https://downloads.example.org/mod.zip",
        "https://raw.githubusercontent.com/org/repo/main/mod.zip",
        "https://evil-thunderstore.io/mod.zip",
    ] {
        let url = Url::parse(raw).expect("parse unknown URL");
        assert!(artifact_redirect_hosts(&url).is_empty());
    }
}

#[test]
fn detect_catalog_format_and_curated_presets_are_valid() {
    for raw in [
        "https://thunderstore.io/c/lethal-company/api/v1/package/",
        "https://thunderstore.io/c/lethal-company/api/v1/package",
        "https://thunderstore.io/api/v1/package/",
        "https://thunderstore.io/api/v1/package",
    ] {
        let url = Url::parse(raw).expect("parse URL");
        assert_eq!(detect_catalog_format(&url), CatalogFormat::ThunderstoreV1);
    }

    for raw in [
        "https://raw.githubusercontent.com/user01816362/Waypoint/main/support/catalog.json",
        "http://thunderstore.io/c/lethal-company/api/v1/package/",
        "https://thunderstore.io/c/lethal-company/",
        "https://evil.example.org/c/lethal-company/api/v1/package/",
    ] {
        let url = Url::parse(raw).expect("parse URL");
        assert_eq!(detect_catalog_format(&url), CatalogFormat::WaypointV1);
    }

    let presets = curated_thunderstore_presets();
    assert_eq!(presets.len(), 12);
    let mut ids = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut games = BTreeSet::new();
    for preset in presets {
        assert!(ids.insert(preset.id), "duplicate preset ID {}", preset.id);
        assert!(
            slugs.insert(preset.community_slug),
            "duplicate slug {}",
            preset.community_slug
        );
        assert!(
            games.insert(preset.game_id),
            "duplicate game ID {}",
            preset.game_id
        );
        assert_eq!(preset.catalog_format, CatalogFormat::ThunderstoreV1);
        let catalog_id = CatalogId::new(preset.id).expect("valid preset catalog ID");
        let _game_id = GameId::new(preset.game_id).expect("valid preset game ID");
        let url = Url::parse(preset.index_url).expect("valid preset URL");
        assert_eq!(detect_catalog_format(&url), CatalogFormat::ThunderstoreV1);
        let src = CatalogSource::user_added_with_format(
            catalog_id,
            preset.name,
            preset.index_url,
            true,
            None,
        )
        .expect("preset builds valid source");
        assert_eq!(src.format, CatalogFormat::ThunderstoreV1);
    }

    let mut manager = CatalogManager::default();
    let auto_src = CatalogSource::user_added_with_format(
        CatalogId::new("ts-auto").expect("valid ID"),
        "Auto TS",
        "https://thunderstore.io/c/valheim/api/v1/package",
        true,
        Some(CatalogFormat::WaypointV1),
    )
    .expect("build source");
    manager
        .add_custom_source_with_format(auto_src, None)
        .expect("register with auto-detected format");
    let stored = manager.sources().next().expect("stored source");
    assert_eq!(stored.format, CatalogFormat::ThunderstoreV1);
}

#[test]
fn thunderstore_streaming_parser_normalizes_and_skips_malformed_entries() {
    let long_owner = "SuperLongAuthorNameForThunderstoreTesting";
    let long_name = "AnExceptionallyLongPackageNameThatExceedsTheEightyByteIdentifierLimit";
    let long_full_name = format!("{long_owner}-{long_name}");
    assert!(long_full_name.len() > 80);

    let payload = format!(
        r#"[
        null,
        42,
        {{"name": 123, "owner": "Broken"}},
        {{
            "name": "BepInExPack",
            "full_name": "BepInEx-BepInExPack",
            "owner": "BepInEx",
            "package_url": "https://thunderstore.io/c/lethal-company/p/BepInEx/BepInExPack/",
            "rating_score": 500,
            "is_deprecated": false,
            "categories": ["BepInEx", "Tools"],
            "versions": [
                {{
                    "description": "Inactive version",
                    "version_number": "9.9.9",
                    "dependencies": [],
                    "download_url": "https://thunderstore.io/package/download/BepInEx/BepInExPack/9.9.9/",
                    "downloads": 10,
                    "is_active": false,
                    "file_size": 100
                }},
                {{
                    "description": "Latest pack",
                    "icon": "https://gcdn.thunderstore.io/live/repository/icons/BepInEx-5.4.2100.png",
                    "version_number": "5.4.2100",
                    "dependencies": [],
                    "download_url": "https://thunderstore.io/package/download/BepInEx/BepInExPack/5.4.2100/",
                    "downloads": 2000,
                    "website_url": "https://github.com/BepInEx/BepInEx",
                    "is_active": true,
                    "file_size": 4096
                }}
            ]
        }},
        {{
            "name": "MoreCompany",
            "full_name": "_NotAtomic-MoreCompany",
            "owner": "_NotAtomic",
            "package_url": "https://thunderstore.io/c/lethal-company/p/_NotAtomic/MoreCompany/",
            "rating_score": 88,
            "is_deprecated": true,
            "categories": ["Mods", "Multiplayer"],
            "versions": [
                {{"version_number": "1.2", "description": "v1.2", "dependencies": [], "download_url": "https://thunderstore.io/package/download/a/b/1.2/", "downloads": 5, "is_active": true, "file_size": 100}},
                {{"version_number": "01.02.03", "description": "v1.2.3", "dependencies": [], "download_url": "https://thunderstore.io/package/download/a/b/1.2.3/", "downloads": 10, "is_active": true, "file_size": 100}},
                {{"version_number": "1.2.3.4", "description": "v1.2.3+4", "dependencies": [], "download_url": "https://thunderstore.io/package/download/a/b/1.2.3.4/", "downloads": 15, "is_active": true, "file_size": 100}},
                {{"version_number": "2.0.0", "description": "v2", "dependencies": [], "download_url": "https://thunderstore.io/package/download/a/b/2.0.0/", "downloads": 20, "is_active": true, "file_size": 100}},
                {{"version_number": "3.0.0", "description": "v3", "dependencies": [], "download_url": "https://thunderstore.io/package/download/a/b/3.0.0/", "downloads": 25, "is_active": true, "file_size": 100}},
                {{
                    "version_number": "4.0.0",
                    "description": "Newest release",
                    "dependencies": [
                        "BepInEx-BepInExPack-5.4.1900",
                        "BepInEx-BepInExPack-5.4.2100",
                        "_NotAtomic-MoreCompany-4.0.0"
                    ],
                    "download_url": "https://gcdn.thunderstore.io/live/repository/packages/NotAtomic-MoreCompany-4.0.0.zip",
                    "downloads": 100,
                    "is_active": true,
                    "file_size": 2048
                }},
                {{"version_number": "5.0.0", "description": "Evil host", "dependencies": [], "download_url": "https://evil.example.org/mod.zip", "downloads": 1, "is_active": true, "file_size": 100}},
                {{"version_number": "6.0.0", "description": "Zero size", "dependencies": [], "download_url": "https://thunderstore.io/package/download/a/b/6.0.0/", "downloads": 1, "is_active": true, "file_size": 0}}
            ]
        }},
        {{
            "name": "{long_name}",
            "full_name": "{long_full_name}",
            "owner": "{long_owner}",
            "rating_score": -10,
            "is_deprecated": false,
            "categories": [],
            "versions": [
                {{
                    "description": "Long ID package",
                    "version_number": "1.2",
                    "dependencies": ["BepInEx-BepInExPack-5.4.2100"],
                    "download_url": "https://cdn.thunderstore.io/live/repository/packages/long-1.2.zip",
                    "downloads": 7,
                    "is_active": true,
                    "file_size": 512
                }}
            ]
        }}
    ]"#
    );

    let ts_source = source(
        "thunderstore-lethal-company",
        "https://thunderstore.io/c/lethal-company/api/v1/package/",
    );
    assert_eq!(ts_source.format, CatalogFormat::ThunderstoreV1);

    let parsed = parse_thunderstore_v1_reader(&ts_source, Cursor::new(payload.as_bytes()))
        .expect("parse Thunderstore stream");
    assert_eq!(parsed.format, CatalogFormat::ThunderstoreV1);
    assert_eq!(parsed.catalog_id, ts_source.id);
    assert_eq!(parsed.packages.len(), 3);

    let bepinex = &parsed.packages[0];
    assert_eq!(bepinex.id.as_str(), "bepinex-bepinexpack");
    assert_eq!(bepinex.downloads, Some(2010));
    assert_eq!(bepinex.rating_score, Some(500));
    assert_eq!(bepinex.categories, vec!["BepInEx", "Tools"]);
    assert_eq!(
        bepinex.icon_url.as_deref(),
        Some("https://gcdn.thunderstore.io/live/repository/icons/BepInEx-5.4.2100.png")
    );
    assert_eq!(
        bepinex.readme_url.as_deref(),
        Some("https://github.com/BepInEx/BepInEx")
    );
    assert_eq!(
        bepinex.package_url.as_deref(),
        Some("https://thunderstore.io/c/lethal-company/p/BepInEx/BepInExPack/")
    );
    assert_eq!(bepinex.releases.len(), 1);
    assert_eq!(
        bepinex.releases[0].targets[0].game_id.as_str(),
        "lethal-company"
    );
    assert_eq!(
        bepinex.releases[0].targets[0].operating_system,
        TargetOperatingSystem::Any
    );
    assert_eq!(
        bepinex.releases[0].targets[0].architecture,
        TargetArchitecture::Any
    );
    assert_eq!(bepinex.releases[0].artifacts[0].sha256, None);
    assert_eq!(
        bepinex.releases[0].artifacts[0].filename,
        "BepInEx-BepInExPack-5.4.2100.zip"
    );

    let more_company = &parsed.packages[1];
    assert_eq!(more_company.id.as_str(), "p_notatomic-morecompany");
    assert!(more_company.is_deprecated);
    assert_eq!(more_company.downloads, Some(177));
    assert_eq!(more_company.releases.len(), 5);
    let versions: Vec<&str> = more_company
        .releases
        .iter()
        .map(|release| release.version.as_str())
        .collect();
    assert_eq!(
        versions,
        vec!["4.0.0", "3.0.0", "2.0.0", "1.2.3+4", "1.2.3"]
    );
    assert_eq!(more_company.releases[0].dependencies.len(), 1);
    assert_eq!(
        more_company.releases[0].dependencies[0].package_id.as_str(),
        "bepinex-bepinexpack"
    );
    assert_eq!(
        more_company.releases[0].dependencies[0].version_requirement,
        ">=5.4.2100"
    );

    let long_pkg = &parsed.packages[2];
    assert_eq!(long_pkg.id.as_str().len(), 80);
    assert_eq!(&long_pkg.id.as_str()[63..64], "-");
    assert!(
        long_pkg.id.as_str()[64..]
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    );
    assert_eq!(long_pkg.rating_score, None);
    assert_eq!(long_pkg.releases[0].version.as_str(), "1.2.0");

    let mut manager = CatalogManager::default();
    let catalog_id = ts_source.id.clone();
    manager
        .add_custom_source(ts_source)
        .expect("register Thunderstore source");
    manager
        .replace_cache(&catalog_id, parsed, 1_700_000_000)
        .expect("cache Thunderstore index");
    let compact = manager
        .cached_catalog_to_json(&catalog_id)
        .expect("serialize compact cache")
        .expect("cache bytes");
    assert!(!compact.contains(&b'\n'));
    manager
        .restore_cached_catalog(&catalog_id, &compact)
        .expect("restore compact Thunderstore cache");

    let search = PackageSearch {
        text: "multiplayer".to_owned(),
        game: Some(GameId::new("lethal-company").expect("valid game ID")),
        ..PackageSearch::default()
    };
    let hits = manager.search(&search, 1_700_000_010, DEFAULT_CACHE_TTL_SECONDS);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].package.id.as_str(), "p_notatomic-morecompany");
}

#[test]
fn artifact_selection_prefers_exact_target_and_falls_back_to_any() {
    fn make_artifact(
        name: &str,
        operating_system: TargetOperatingSystem,
        architecture: TargetArchitecture,
    ) -> DownloadArtifact {
        DownloadArtifact {
            filename: name.to_owned(),
            download_url: "https://gcdn.thunderstore.io/packages/mod.zip".to_owned(),
            size_bytes: 128,
            sha256: None,
            operating_system,
            architecture,
        }
    }

    assert!(TargetOperatingSystem::Any.matches_os(TargetOperatingSystem::Windows));
    assert!(TargetOperatingSystem::Windows.matches_os(TargetOperatingSystem::Any));
    assert!(!TargetOperatingSystem::Linux.matches_os(TargetOperatingSystem::MacOs));
    assert!(TargetArchitecture::Any.matches_arch(TargetArchitecture::Aarch64));
    assert!(!TargetArchitecture::X86_64.matches_arch(TargetArchitecture::Aarch64));

    let release = PackageRelease {
        version: Version::new("1.0.0").expect("valid version"),
        release_notes: String::new(),
        dependencies: Vec::new(),
        conflicts: Vec::new(),
        targets: Vec::new(),
        artifacts: vec![
            make_artifact(
                "universal.zip",
                TargetOperatingSystem::Any,
                TargetArchitecture::Any,
            ),
            make_artifact(
                "win-any.zip",
                TargetOperatingSystem::Windows,
                TargetArchitecture::Any,
            ),
            make_artifact(
                "win-x64.zip",
                TargetOperatingSystem::Windows,
                TargetArchitecture::X86_64,
            ),
        ],
    };

    assert_eq!(
        release
            .select_artifact(TargetOperatingSystem::Windows, TargetArchitecture::X86_64)
            .map(|artifact| artifact.filename.as_str()),
        Some("win-x64.zip")
    );
    assert_eq!(
        release
            .select_artifact(TargetOperatingSystem::Windows, TargetArchitecture::Aarch64)
            .map(|artifact| artifact.filename.as_str()),
        Some("win-any.zip")
    );
    assert_eq!(
        release
            .select_artifact(TargetOperatingSystem::MacOs, TargetArchitecture::Aarch64)
            .map(|artifact| artifact.filename.as_str()),
        Some("universal.zip")
    );

    let linux_only = [make_artifact(
        "linux.zip",
        TargetOperatingSystem::Linux,
        TargetArchitecture::X86_64,
    )];
    assert!(
        select_artifact_for_target(
            &linux_only,
            TargetOperatingSystem::Windows,
            TargetArchitecture::X86_64,
        )
        .is_none()
    );
}

#[test]
fn thunderstore_artifact_filenames_sanitize_windows_forbidden_chars_and_trailing_dots() {
    let payload = r#"[
        {
            "name": "Mod<Name>|?*End.. ",
            "full_name": "Author-ModName",
            "owner": "Auth\"or.. ",
            "versions": [
                {
                    "description": "Sanitized filename check",
                    "version_number": "1.0.0",
                    "dependencies": [],
                    "download_url": "https://gcdn.thunderstore.io/live/repository/packages/Author-ModName-1.0.0.zip",
                    "downloads": 1,
                    "is_active": true,
                    "file_size": 256
                }
            ]
        }
    ]"#;
    let ts_source = source(
        "thunderstore-valheim",
        "https://thunderstore.io/c/valheim/api/v1/package/",
    );
    let parsed = parse_thunderstore_v1_reader(&ts_source, Cursor::new(payload.as_bytes()))
        .expect("parse Thunderstore stream");
    let filename = &parsed.packages[0].releases[0].artifacts[0].filename;
    assert_eq!(filename, "Auth-or-Mod-Name----End-1.0.0.zip");
    assert!(
        !filename
            .chars()
            .any(|ch| matches!(ch, '<' | '>' | '"' | '|' | '?' | '*'))
    );
}
