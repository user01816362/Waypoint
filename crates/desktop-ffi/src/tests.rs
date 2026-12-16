mod catalog;

use super::*;
use waypoint_application::OnboardingStep;
use waypoint_catalogs::{
    CATALOG_SCHEMA_VERSION, DownloadArtifact, GameTarget, PackageDependency, PackageListing,
    PackageRelease, TargetArchitecture, TargetOperatingSystem,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[test]
fn abi_version_is_explicit_and_stable() {
    assert_eq!(waypoint_core_abi_version(), 6);
}

#[test]
fn profile_names_generate_safe_ids() {
    let root = test_root("profile-name");
    let store = FileProfileStore::open(&root).unwrap();
    let parse = |name| profile_id_from_name(name, &ProfileTarget::Unassigned, &store);
    assert_eq!(parse("My Profile").unwrap().as_str(), "my-profile");
    assert!(parse("---").is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn empty_onboarding_is_initialized_for_each_data_root() {
    let root = std::env::temp_dir().join(format!(
        "waypoint-ffi-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let state = CoreState::open(root.clone()).unwrap();
    assert_eq!(state.onboarding.step, OnboardingStep::Welcome);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_game_selection_migrates_to_installation_selection_without_claiming_completion() {
    let root = test_root("onboarding-v1-migration");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("onboarding.json");
    fs::write(
        &path,
        br#"{"schema_version":1,"status":"complete","step":"ready","selected_game":"legacy-game","selected_profile":"default","setup_reviewed":true}"#,
    )
    .unwrap();

    let migrated = load_onboarding(&path).expect("migrate legacy setup state");
    assert_eq!(
        migrated.status,
        waypoint_application::OnboardingStatus::InProgress
    );
    assert_eq!(migrated.step, OnboardingStep::GameSelection);
    assert_eq!(migrated.selected_installation_id, None);
    assert_eq!(migrated.selected_profile, None);
    migrated.validate().expect("migrated record is valid");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn successful_profile_changes_are_listed_and_persisted_as_activity() {
    let root = std::env::temp_dir().join(format!(
        "waypoint-activity-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let manager = ManagerClient::open(&root).unwrap();

    manager
        .request(json!({"type": "create-profile", "name": "Primary"}))
        .unwrap();
    let events = manager
        .request(json!({"type": "list-recent-activity", "limit": 10}))
        .unwrap();
    let events = events.as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["code"], "profile_created");

    drop(manager);
    let reopened = ManagerClient::open(&root).unwrap();
    let events = reopened
        .request(json!({"type": "list-recent-activity", "limit": 10}))
        .unwrap();
    assert_eq!(events[0]["code"], "profile_created");

    reopened
        .request(json!({"type":"clear-recent-activity"}))
        .unwrap();
    let events = reopened
        .request(json!({"type":"list-recent-activity","limit":10}))
        .unwrap();
    assert_eq!(events, json!([]));
    drop(reopened);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn opening_mods_reuses_a_default_without_assigning_another_games_mods() {
    let root = test_root("mods-workspace");
    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    for game in ["first", "second"] {
        let path = root.join(game);
        fs::create_dir_all(&path).unwrap();
        let installation = manager
            .request(json!({"type":"add-game-installation","path":path}))
            .unwrap();
        manager
            .request(
                json!({"type":"select-game-installation","installation_id":installation["id"]}),
            )
            .unwrap();
        let profiles = manager.request(json!({"type":"open-mods"})).unwrap();
        let repeated = manager.request(json!({"type":"open-mods"})).unwrap();
        assert_eq!(profiles, repeated);
        let mut current = profiles
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["is_current"] == true);
        let active = current.next().unwrap();
        let overview = manager.request(json!({"type":"get-overview"})).unwrap();
        assert_eq!(overview["active_profile"], active["id"]);
        assert_eq!(active["target"]["installation_id"], installation["id"]);
        assert!(current.next().is_none());
    }
    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn profiles_and_active_selection_are_scoped_to_the_selected_installation() {
    let root = test_root("profile-installation-scope");
    let game_a = root.join("games/game-a");
    let game_b = root.join("games/game-b");
    fs::create_dir_all(&game_a).unwrap();
    fs::create_dir_all(&game_b).unwrap();
    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    let installation_a = manager
        .request(json!({
            "type":"add-game-installation",
            "path":game_a.to_string_lossy()
        }))
        .unwrap();
    let installation_b = manager
        .request(json!({
            "type":"add-game-installation",
            "path":game_b.to_string_lossy()
        }))
        .unwrap();
    let installation_a_id = installation_a["id"].as_str().unwrap();
    let installation_b_id = installation_b["id"].as_str().unwrap();

    manager
        .request(json!({
            "type":"select-game-installation",
            "installation_id":installation_a_id
        }))
        .unwrap();
    let profile_a = manager
        .request(json!({"type":"create-profile","name":"Shared setup"}))
        .unwrap();
    manager
        .request(json!({
            "type":"select-game-installation",
            "installation_id":installation_b_id
        }))
        .unwrap();
    let profile_b = manager
        .request(json!({"type":"create-profile","name":"Shared setup"}))
        .unwrap();

    assert_ne!(profile_a["profile_id"], profile_b["profile_id"]);
    assert_eq!(profile_a["target"]["installation_id"], installation_a_id);
    assert_eq!(profile_b["target"]["installation_id"], installation_b_id);
    let profiles = manager.request(json!({"type":"list-profiles"})).unwrap();
    let rows = profiles.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row["is_active"] == true));

    let scoped = manager.request(json!({"type":"open-mods"})).unwrap();
    assert_eq!(scoped, profiles);
    let current: Vec<_> = rows
        .iter()
        .filter(|row| row["is_current"] == true)
        .collect();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0]["id"], profile_b["profile_id"]);

    let moved = manager
        .request(json!({
            "type":"set-profile-target",
            "profile_id":profile_a["profile_id"],
            "target":{"kind":"unassigned"},
            "expected_revision":1,
            "confirmed":true
        }))
        .unwrap();
    assert_eq!(moved["revision"], 2);
    assert_eq!(moved["target"]["kind"], "unassigned");

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_package_review_import_profile_edits_and_removal_preserve_store_history() {
    let root = test_root("local-package-lifecycle");
    fs::create_dir_all(&root).unwrap();
    let archive_path = root.join("sample-mod.zip");
    write_test_zip(&archive_path);
    let data_root = root.join("app-data");
    let manager = ManagerClient::open(&data_root).unwrap();
    manager
        .request(json!({"type":"create-profile","name":"Primary"}))
        .unwrap();

    let preview = manager
        .request(json!({
            "type":"review-local-package",
            "archive_path":archive_path.to_string_lossy()
        }))
        .unwrap();
    assert_eq!(preview["file_name"], "sample-mod.zip");
    assert_eq!(preview["entries"].as_array().unwrap().len(), 1);
    assert_eq!(preview["entries"][0]["relative_path"], "mods/mod.json");

    let imported = manager
        .request(json!({
            "type":"import-local-package",
            "review_id":preview["review_id"],
            "profile_id":"primary",
            "expected_revision":1,
            "package_id":"sample-mod",
            "version":"1.2.3",
            "confirmed":true
        }))
        .unwrap();
    assert_eq!(imported["revision"], 2);
    assert_eq!(imported["enabled"], false);
    assert_eq!(imported["source_sha256"], preview["archive_sha256"]);
    assert_eq!(imported["reused_existing"], false);

    let profile_mods = manager
        .request(json!({"type":"list-profile-mods","profile_id":"primary"}))
        .unwrap();
    assert_eq!(profile_mods["revision"], 2);
    assert_eq!(profile_mods["mods"][0]["source"]["kind"], "local");
    assert_eq!(profile_mods["mods"][0]["load_order_index"], Value::Null);
    assert_eq!(profile_mods["mods"][0]["has_config_override"], false);
    assert_eq!(profile_mods["mods"][0]["config_json"], "{}");

    let config = r#"{"known":true,"future":{"x":1}}"#;
    let saved_config = manager
        .request(json!({
            "type":"set-profile-mod-config",
            "profile_id":"primary",
            "package_id":"sample-mod",
            "config_json":config,
            "expected_revision":2
        }))
        .unwrap();
    assert_eq!(saved_config["revision"], 3);
    assert_eq!(saved_config["has_config_override"], true);
    let configured_mods = manager
        .request(json!({"type":"list-profile-mods","profile_id":"primary"}))
        .unwrap();
    let preserved_config: Value =
        serde_json::from_str(configured_mods["mods"][0]["config_json"].as_str().unwrap()).unwrap();
    assert_eq!(preserved_config, json!({"known":true,"future":{"x":1}}));

    let cleared_config = manager
        .request(json!({
            "type":"clear-profile-mod-config",
            "profile_id":"primary",
            "package_id":"sample-mod",
            "expected_revision":3
        }))
        .unwrap();
    assert_eq!(cleared_config["revision"], 4);
    assert_eq!(cleared_config["has_config_override"], false);

    let enabled = manager
        .request(json!({
            "type":"set-profile-mod-enabled",
            "profile_id":"primary",
            "package_id":"sample-mod",
            "enabled":true,
            "expected_revision":4
        }))
        .unwrap();
    assert_eq!(enabled["revision"], 5);
    assert_eq!(enabled["load_order"], json!(["sample-mod"]));
    let pinned = manager
        .request(json!({
            "type":"set-profile-mod-pin",
            "profile_id":"primary",
            "package_id":"sample-mod",
            "version":"1.2.3",
            "expected_revision":5
        }))
        .unwrap();
    assert_eq!(pinned["revision"], 6);
    let ignored = manager
        .request(json!({
            "type":"set-profile-mod-ignore",
            "profile_id":"primary",
            "package_id":"sample-mod",
            "version":"1.2.4",
            "expected_revision":6
        }))
        .unwrap();
    assert_eq!(ignored["revision"], 7);
    let ordered = manager
        .request(json!({
            "type":"set-profile-load-order",
            "profile_id":"primary",
            "order":["sample-mod"],
            "expected_revision":7
        }))
        .unwrap();
    // Reapplying the existing order does not create a new revision.
    assert_eq!(ordered["revision"], 7);
    assert!(
        manager
            .request(json!({
                "type":"set-profile-load-order",
                "profile_id":"primary",
                "order":[],
                "expected_revision":7
            }))
            .is_err()
    );

    let removed = manager
        .request(json!({
            "type":"remove-profile-mod",
            "profile_id":"primary",
            "package_id":"sample-mod",
            "expected_revision":7,
            "confirmed":true
        }))
        .unwrap();
    assert_eq!(removed["revision"], 8);
    assert_eq!(removed["store_cleanup_status"], "retained-profile-history");

    let restored = manager
        .request(json!({
            "type":"restore-profile",
            "profile_id":"primary",
            "source_revision":2,
            "expected_current_revision":8,
            "confirmed":true
        }))
        .unwrap();
    assert_eq!(restored["revision"], 9);
    let store_package_directory = data_root.join("packages/sample-mod");
    let version_directory = fs::read_dir(&store_package_directory)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        fs::read_to_string(version_directory.join("mods/mod.json")).unwrap(),
        "{\"enabled\":true}"
    );

    assert!(
        manager
            .request(json!({
                "type":"set-profile-mod-enabled",
                "profile_id":"primary",
                "package_id":"sample-mod",
                "enabled":false,
                "expected_revision":7
            }))
            .is_err()
    );

    manager
        .request(json!({"type":"create-profile","name":"Second"}))
        .unwrap();
    let stale_review = manager
        .request(json!({
            "type":"review-local-package",
            "archive_path":archive_path.to_string_lossy()
        }))
        .unwrap();
    manager
        .request(json!({"type":"select-profile","profile_id":"second"}))
        .unwrap();
    assert!(
        manager
            .request(json!({
                "type":"import-local-package",
                "review_id":stale_review["review_id"],
                "profile_id":"second",
                "expected_revision":1,
                "package_id":"sample-mod",
                "version":"1.2.3",
                "confirmed":true
            }))
            .is_err()
    );
    let second_review = manager
        .request(json!({
            "type":"review-local-package",
            "archive_path":archive_path.to_string_lossy()
        }))
        .unwrap();
    let second_import = manager
        .request(json!({
            "type":"import-local-package",
            "review_id":second_review["review_id"],
            "profile_id":"second",
            "expected_revision":1,
            "package_id":"sample-mod",
            "version":"1.2.3",
            "confirmed":true
        }))
        .unwrap();
    assert_eq!(second_import["reused_existing"], true);

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn folder_sync_commands_use_an_explicit_selected_path_and_return_status() {
    let root = std::env::temp_dir().join(format!(
        "waypoint-folder-sync-ffi-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let sync_folder = root.join("user-selected-sync");
    fs::create_dir_all(&sync_folder).unwrap();
    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    manager
        .request(json!({"type": "create-profile", "name": "Primary"}))
        .unwrap();

    let result = manager
        .request(json!({
            "type": "sync-profile-folder",
            "profile_id": "primary",
            "folder_path": sync_folder.to_string_lossy()
        }))
        .unwrap();
    assert_eq!(result["sync"]["status"], "published");
    assert_eq!(result["sync"]["shared_revision"], 1);
    assert!(
        sync_folder
            .join("waypoint-sync/waypoint-profile-primary.json")
            .is_file()
    );

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

fn test_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "waypoint-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

fn write_test_zip(path: &Path) {
    use std::io::Write as _;

    let file = fs::File::create(path).unwrap();
    let mut archive = ZipWriter::new(file);
    archive
        .start_file(
            "mods/mod.json",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
    archive.write_all(b"{\"enabled\":true}").unwrap();
    archive.finish().unwrap();
}

fn sample_catalog_index(catalog_id: CatalogId) -> CatalogIndex {
    CatalogIndex {
        schema_version: CATALOG_SCHEMA_VERSION,
        format: CatalogFormat::WaypointV1,
        catalog_id,
        generated_at_unix_seconds: now_unix_seconds(),
        packages: vec![
            PackageListing {
                id: PackageId::new("sample-mod").unwrap(),
                name: "Sample Mod".to_owned(),
                author: "Waypoint team".to_owned(),
                description: "A catalog package used to verify the manager contract.".to_owned(),
                readme_url: Some("https://mods.example.org/sample-mod/readme".to_owned()),
                categories: Vec::new(),
                is_deprecated: false,
                downloads: None,
                rating_score: None,
                icon_url: None,
                package_url: None,
                releases: vec![PackageRelease {
                    version: waypoint_domain::Version::new("1.2.3").unwrap(),
                    release_notes: "Initial release".to_owned(),
                    dependencies: vec![PackageDependency {
                        package_id: PackageId::new("base-library").unwrap(),
                        version_requirement: ">=1.0.0".to_owned(),
                    }],
                    conflicts: Vec::new(),
                    targets: vec![GameTarget {
                        game_id: GameId::new("sample-game").unwrap(),
                        game_builds: vec!["build-1".to_owned()],
                        runtimes: vec!["mono".to_owned()],
                        operating_system: TargetOperatingSystem::Linux,
                        architecture: TargetArchitecture::X86_64,
                    }],
                    artifacts: vec![DownloadArtifact {
                        filename: "sample-mod.zip".to_owned(),
                        download_url: "https://downloads.example.org/sample-mod.zip".to_owned(),
                        size_bytes: 1_024,
                        sha256: Some("a".repeat(64)),
                        operating_system: TargetOperatingSystem::Linux,
                        architecture: TargetArchitecture::X86_64,
                    }],
                }],
            },
            PackageListing {
                id: PackageId::new("base-library").unwrap(),
                name: "Base Library".to_owned(),
                author: "Waypoint team".to_owned(),
                description: "A required library for catalog detail coverage.".to_owned(),
                readme_url: None,
                categories: Vec::new(),
                is_deprecated: false,
                downloads: None,
                rating_score: None,
                icon_url: None,
                package_url: None,
                releases: vec![PackageRelease {
                    version: waypoint_domain::Version::new("1.0.0").unwrap(),
                    release_notes: "Initial release".to_owned(),
                    dependencies: Vec::new(),
                    conflicts: Vec::new(),
                    targets: vec![GameTarget {
                        game_id: GameId::new("sample-game").unwrap(),
                        game_builds: vec!["build-1".to_owned()],
                        runtimes: vec!["mono".to_owned()],
                        operating_system: TargetOperatingSystem::Linux,
                        architecture: TargetArchitecture::X86_64,
                    }],
                    artifacts: vec![DownloadArtifact {
                        filename: "base-library.zip".to_owned(),
                        download_url: "https://downloads.example.org/base-library.zip".to_owned(),
                        size_bytes: 1_024,
                        sha256: Some("b".repeat(64)),
                        operating_system: TargetOperatingSystem::Linux,
                        architecture: TargetArchitecture::X86_64,
                    }],
                }],
            },
        ],
    }
}

#[test]
fn package_schema_drives_defaults_validation_and_reset() {
    use std::io::Write as _;
    let root = test_root("settings-schema");
    fs::create_dir_all(&root).unwrap();
    let file = root.join("settings.zip");
    let mut archive = ZipWriter::new(fs::File::create(&file).unwrap());
    archive
        .start_file(
            "waypoint.config.json",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
    archive
        .write_all(
            br#"{"schema_version":1,"fields":{"level":{"default":2,"minimum":0,"maximum":5}}}"#,
        )
        .unwrap();
    drop(archive.finish().unwrap());

    let client = ManagerClient::open(root.join("data"))
        .unwrap()
        .localized(|code| code.to_owned());
    client
        .request(json!({"type":"create-profile","name":"Demo"}))
        .unwrap();
    let review = client
        .request(json!({"type":"review-local-package","archive_path":file}))
        .unwrap();
    client.request(json!({"type":"import-local-package","review_id":review["review_id"],
        "profile_id":"demo","package_id":"example","version":"1.0.0","expected_revision":1,"confirmed":true})).unwrap();
    let list = || {
        client
            .request(json!({"type":"list-profile-mods","profile_id":"demo"}))
            .unwrap()
    };
    let read = || {
        serde_json::from_str::<Value>(list()["mods"][0]["config_json"].as_str().unwrap()).unwrap()
    };
    assert_eq!(read(), json!({"level":2}));
    let save = |level| {
        client.request(
            json!({"type":"set-profile-mod-config","profile_id":"demo","package_id":"example",
        "expected_revision":2,"config_json":json!({"level":level,"extra":[true]}).to_string()}),
        )
    };
    assert_eq!(save(6).unwrap_err(), "schema_value");
    assert_eq!(save(4).unwrap()["revision"], 3);
    assert_eq!(read(), json!({"level":4,"extra":[true]}));
    client.request(json!({"type":"clear-profile-mod-config","profile_id":"demo","package_id":"example","expected_revision":3})).unwrap();
    assert_eq!(read(), json!({"level":2}));
    drop(client);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_v1_profile_exports_portable_bundle_and_records_activity() {
    let root = test_root("legacy-v1-bundle");
    let data_root = root.join("app-data");
    let profile_dir = data_root.join("profiles/profiles/legacy");
    fs::create_dir_all(&profile_dir).unwrap();
    fs::write(
        profile_dir.join("revision-00000000000000000001.json"),
        serde_json::to_vec_pretty(&json!({
            "document_version": 1,
            "profile_id": "legacy",
            "revision": 1,
            "state": {
                "state": "present",
                "profile": {
                    "schema_version": 1,
                    "id": "legacy",
                    "name": "Legacy",
                    "mods": {},
                    "load_order": [],
                    "mod_config": {},
                    "assets": []
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let manager = ManagerClient::open(&data_root).unwrap();
    let bundle_path = root.join("legacy-export.zip");
    let exported = manager
        .request(json!({
            "type": "export-profile-bundle",
            "profile_id": "legacy",
            "archive_path": bundle_path,
            "selected": [],
            "expected_revision": 1
        }))
        .unwrap();
    assert_eq!(exported["profile_id"], "legacy");
    assert_eq!(exported["package_count"], 0);
    assert!(bundle_path.is_file());

    let preview = manager
        .request(json!({
            "type": "preview-profile-bundle",
            "archive_path": bundle_path
        }))
        .unwrap();
    assert_eq!(preview["profile_id"], "legacy");
    assert_eq!(preview["sha256"], exported["sha256"]);

    let activity = manager
        .request(json!({"type": "list-recent-activity", "limit": 10}))
        .unwrap();
    assert!(
        activity
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["code"] == "profile_bundle_exported")
    );

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn presentation_code_maps_all_manager_error_patterns_consistently() {
    use crate::protocol::errors::presentation_code;

    assert_eq!(
        presentation_code("profile name must contain 1 to 80 characters"),
        "profile_name"
    );
    assert_eq!(
        presentation_code("profile name must include an ASCII letter or digit"),
        "profile_name"
    );
    assert_eq!(presentation_code("manager unavailable"), "manager_busy");
    assert_eq!(
        presentation_code("catalog source custom is disabled"),
        "catalog_disabled"
    );
    assert_eq!(
        presentation_code("this package ID is already present in the selected profile"),
        "package_exists"
    );
    assert_eq!(
        presentation_code(
            "profile changed before dependency review (expected revision 1, current revision 2)"
        ),
        "review_changed"
    );
    assert_eq!(
        presentation_code("review and confirm the profile bundle first"),
        "confirmation"
    );
    assert_eq!(
        presentation_code("selected archive path is invalid"),
        "archive_invalid"
    );
    assert_eq!(
        presentation_code(
            "profile data is invalid: profile name must contain 1 to 80 visible characters"
        ),
        "profile_name"
    );
    assert_eq!(
        presentation_code(
            "profile data is invalid: version is empty or contains unsafe characters"
        ),
        "invalid_version"
    );
    assert_eq!(
        presentation_code(
            "package identity is invalid: version is empty or contains unsafe characters"
        ),
        "invalid_version"
    );
    assert_eq!(
        presentation_code("package operation is still in progress"),
        "package_error"
    );
    assert_eq!(
        presentation_code("removing profile mods requires explicit confirmation"),
        "confirmation"
    );
    assert_eq!(
        presentation_code("invalid launch options: unsupported shell character ';'"),
        "invalid_request"
    );
}

#[test]
fn updating_enabled_catalog_mod_with_new_dependency_reorders_profile_cleanly() {
    let catalog_id = CatalogId::new("official").unwrap();
    let mod_a = PackageId::new("mod-a").unwrap();
    let dep_b = PackageId::new("dep-b").unwrap();
    let mut profile = Profile::new(ProfileId::new("daily").unwrap(), "Daily").unwrap();
    profile
        .upsert_mod(
            mod_a.clone(),
            ModEntry {
                version: Version::new("1.0.0").unwrap(),
                enabled: true,
                source: PackageSource::Catalog {
                    catalog_id: catalog_id.clone(),
                },
                dependencies: Vec::new(),
                pinned_version: None,
                ignored_version: None,
            },
        )
        .unwrap();

    let artifact = |name: &str| DownloadArtifact {
        filename: format!("{name}.zip"),
        download_url: format!("https://downloads.example.org/{name}.zip"),
        size_bytes: 128,
        sha256: Some("a".repeat(64)),
        operating_system: TargetOperatingSystem::Linux,
        architecture: TargetArchitecture::X86_64,
    };
    let plan = vec![
        CatalogInstallArtifact {
            release: PlannedRelease {
                catalog_id: catalog_id.clone(),
                package_id: dep_b.clone(),
                version: Version::new("1.0.0").unwrap(),
            },
            artifact: artifact("dep-b"),
            dependencies: Vec::new(),
        },
        CatalogInstallArtifact {
            release: PlannedRelease {
                catalog_id,
                package_id: mod_a.clone(),
                version: Version::new("2.0.0").unwrap(),
            },
            artifact: artifact("mod-a"),
            dependencies: vec![dep_b.clone()],
        },
    ];

    let changed = apply_catalog_install_plan_to_profile(&mut profile, &plan)
        .expect("apply update plan with newly introduced dependency");
    assert!(changed);
    assert_eq!(profile.load_order, vec![dep_b, mod_a]);
    profile.validate().expect("updated profile validates");
}

#[test]
#[allow(unsafe_code)]
fn c_abi_handle_creates_dispatches_overview_and_frees_cleanly() {
    let root = test_root("c-abi-basic");
    let path_string = root.to_string_lossy().into_owned();
    let handle = unsafe { waypoint_core_create(path_string.as_ptr(), path_string.len()) };
    assert!(!handle.is_null());

    let request = serde_json::to_vec(&json!({
        "schema_version": ABI_VERSION,
        "request_id": "cabi-1",
        "command": {"type": "get-overview"}
    }))
    .unwrap();
    let buffer = unsafe { waypoint_core_dispatch(handle, request.as_ptr(), request.len()) };
    assert!(!buffer.data.is_null());
    assert!(buffer.length > 0);
    let response_bytes = unsafe { std::slice::from_raw_parts(buffer.data, buffer.length) };
    let response: Value = serde_json::from_slice(response_bytes).unwrap();
    assert_eq!(response["schema_version"], ABI_VERSION);
    assert_eq!(response["request_id"], "cabi-1");
    assert_eq!(response["success"], true);
    assert_eq!(response["result"]["data_directory_ready"], true);

    unsafe {
        waypoint_core_buffer_free(buffer);
        waypoint_core_destroy(handle);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn active_staging_operations_are_hidden_from_recovery_until_guard_drops() {
    let root = test_root("active-staging-recovery");
    let manager = ManagerClient::open(&root)
        .unwrap()
        .localized(|code| code.to_owned());
    let core = &manager.core;
    let operation_id = core.packages.reserve_operation_id();
    let staging_dir = root.join("packages/.staging").join(&operation_id);
    fs::create_dir_all(&staging_dir).unwrap();

    let guard = core.register_active_staging(operation_id.clone());
    let listed = manager
        .request(json!({"type": "list-package-recovery"}))
        .unwrap();
    assert_eq!(listed, json!([]));

    let preview_err = manager
        .request(json!({
            "type": "preview-package-recovery",
            "operation_id": operation_id
        }))
        .unwrap_err();
    assert_eq!(preview_err, "package_error");

    let discard_err = manager
        .request(json!({
            "type": "discard-package-recovery",
            "operation_id": operation_id,
            "confirmed": true
        }))
        .unwrap_err();
    assert_eq!(discard_err, "package_error");

    let restore_err = manager
        .request(json!({
            "type": "restore-package-recovery",
            "operation_id": operation_id,
            "confirmed": true
        }))
        .unwrap_err();
    assert_eq!(restore_err, "package_error");

    drop(guard);
    let listed_after = manager
        .request(json!({"type": "list-package-recovery"}))
        .unwrap();
    let entries = listed_after.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["operation_id"], operation_id);

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

fn write_custom_zip(path: &Path, entries: &[(&str, &[u8])]) {
    use std::io::Write as _;

    let file = fs::File::create(path).unwrap();
    let mut archive = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, bytes) in entries {
        archive.start_file(*name, options).unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();
}

fn import_local_zip(
    manager: &ManagerClient,
    profile_id: &str,
    expected_revision: u64,
    archive_path: &Path,
    package_id: &str,
    version: &str,
) -> u64 {
    let review = manager
        .request(json!({
            "type": "review-local-package",
            "archive_path": archive_path.to_string_lossy()
        }))
        .unwrap();
    let imported = manager
        .request(json!({
            "type": "import-local-package",
            "review_id": review["review_id"],
            "profile_id": profile_id,
            "expected_revision": expected_revision,
            "package_id": package_id,
            "version": version,
            "confirmed": true
        }))
        .unwrap();
    imported["revision"].as_u64().unwrap()
}

#[test]
fn cascade_bulk_reorder_conflicts_and_health_doctor_work_end_to_end() {
    let root = test_root("ffi-cascade-health");
    fs::create_dir_all(&root).unwrap();
    let manager = ManagerClient::open(root.join("app-data")).unwrap();

    manager
        .request(json!({"type": "create-profile", "name": "Primary"}))
        .unwrap();

    let lib_zip = root.join("base-lib.zip");
    write_custom_zip(&lib_zip, &[("shared/data.bin", b"v1")]);
    let mod_a_zip = root.join("mod-a.zip");
    write_custom_zip(&mod_a_zip, &[("shared/data.bin", b"v2-a")]);
    let mod_b_zip = root.join("mod-b.zip");
    write_custom_zip(&mod_b_zip, &[("unique/b.bin", b"b-only")]);

    let mut rev = 1;
    rev = import_local_zip(&manager, "primary", rev, &lib_zip, "base-lib", "1.0.0");
    rev = import_local_zip(&manager, "primary", rev, &mod_a_zip, "mod-a", "1.0.0");
    rev = import_local_zip(&manager, "primary", rev, &mod_b_zip, "mod-b", "1.0.0");

    // Add dependency edges: mod-a -> base-lib, broken-mod -> missing-dep (no files in store).
    {
        let state = manager.core.lock_state();
        let pid = ProfileId::new("primary").unwrap();
        let (mut profile, current_rev) = state.profiles.get(&pid).unwrap();
        assert_eq!(current_rev, rev);
        profile
            .mods
            .get_mut(&PackageId::new("mod-a").unwrap())
            .unwrap()
            .dependencies
            .push(PackageId::new("base-lib").unwrap());
        profile
            .upsert_mod(
                PackageId::new("broken-mod").unwrap(),
                ModEntry {
                    version: Version::new("1.0.0").unwrap(),
                    enabled: false,
                    source: PackageSource::Catalog {
                        catalog_id: CatalogId::new("waypoint-official").unwrap(),
                    },
                    dependencies: vec![PackageId::new("missing-dep").unwrap()],
                    pinned_version: None,
                    ignored_version: None,
                },
            )
            .unwrap();
        rev = state.profiles.save(profile, rev).unwrap();
    }

    let preview = manager
        .request(json!({
            "type": "preview-mod-toggle",
            "profile_id": "primary",
            "package_id": "mod-a",
            "enabled": true
        }))
        .unwrap();
    assert_eq!(preview["already_in_state"], false);
    assert_eq!(preview["dependencies_to_enable"], json!(["base-lib"]));
    assert_eq!(preview["missing_dependencies"], json!([]));

    let enabled = manager
        .request(json!({
            "type": "set-profile-mod-enabled",
            "profile_id": "primary",
            "package_id": "mod-a",
            "enabled": true,
            "expected_revision": rev,
            "cascade": true
        }))
        .unwrap();
    rev = enabled["revision"].as_u64().unwrap();
    assert_eq!(enabled["affected_packages"], json!(["base-lib", "mod-a"]));
    assert_eq!(enabled["load_order"], json!(["base-lib", "mod-a"]));

    // Enable all remaining eligible mods (mod-b enabled, broken-mod skipped).
    let bulk_on = manager
        .request(json!({
            "type": "set-all-profile-mods-enabled",
            "profile_id": "primary",
            "enabled": true,
            "expected_revision": rev
        }))
        .unwrap();
    rev = bulk_on["revision"].as_u64().unwrap();
    assert_eq!(bulk_on["changed_packages"], json!(["mod-b"]));
    assert_eq!(
        bulk_on["skipped_missing_dependencies"]["broken-mod"],
        json!(["missing-dep"])
    );
    assert_eq!(bulk_on["load_order"], json!(["base-lib", "mod-a", "mod-b"]));

    // Reorder mod-b to front; reject moving mod-a before base-lib.
    let moved = manager
        .request(json!({
            "type": "reorder-profile-mod",
            "profile_id": "primary",
            "package_id": "mod-b",
            "target_index": 0,
            "expected_revision": rev
        }))
        .unwrap();
    rev = moved["revision"].as_u64().unwrap();
    assert_eq!(moved["load_order"], json!(["mod-b", "base-lib", "mod-a"]));

    assert!(
        manager
            .request(json!({
                "type": "reorder-profile-mod",
                "profile_id": "primary",
                "package_id": "mod-a",
                "target_index": 0,
                "expected_revision": rev
            }))
            .is_err()
    );

    // File conflicts surfaced in list-profile-mods.
    let listed = manager
        .request(json!({"type": "list-profile-mods", "profile_id": "primary"}))
        .unwrap();
    assert_eq!(listed["load_order"], json!(["mod-b", "base-lib", "mod-a"]));
    let conflicts = listed["file_conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["relative_path"], "shared/data.bin");
    assert_eq!(conflicts[0]["winning_package_id"], "mod-a");
    assert_eq!(conflicts[0]["identical_content"], false);

    // Health doctor flags missing dep, missing files, conflict, and unassigned scope.
    let health = manager
        .request(json!({"type": "analyze-profile-health", "profile_id": "primary"}))
        .unwrap();
    assert_eq!(health["status"], "error");
    assert_eq!(health["missing_dependency_count"], 1);
    assert_eq!(health["file_conflict_count"], 1);
    assert!(health["error_count"].as_u64().unwrap() >= 2);
    assert!(health["warning_count"].as_u64().unwrap() >= 1);

    // Cascade disable base-lib also disables mod-a.
    let disable_preview = manager
        .request(json!({
            "type": "preview-mod-toggle",
            "profile_id": "primary",
            "package_id": "base-lib",
            "enabled": false
        }))
        .unwrap();
    assert_eq!(disable_preview["dependants_to_disable"], json!(["mod-a"]));

    let disabled = manager
        .request(json!({
            "type": "set-profile-mod-enabled",
            "profile_id": "primary",
            "package_id": "base-lib",
            "enabled": false,
            "expected_revision": rev,
            "cascade": true
        }))
        .unwrap();
    rev = disabled["revision"].as_u64().unwrap();
    assert_eq!(disabled["affected_packages"], json!(["mod-a", "base-lib"]));
    assert_eq!(disabled["load_order"], json!(["mod-b"]));

    let bulk_off = manager
        .request(json!({
            "type": "set-all-profile-mods-enabled",
            "profile_id": "primary",
            "enabled": false,
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(bulk_off["changed_packages"], json!(["mod-b"]));
    assert_eq!(bulk_off["load_order"], json!([]));

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn share_code_runtime_inspection_and_cfg_file_commands_round_trip() {
    let root = test_root("ffi-share-inspect-cfg");
    let game_dir = root.join("SampleUnityGame");
    fs::create_dir_all(game_dir.join("SampleUnityGame_Data/Managed")).unwrap();
    fs::create_dir_all(game_dir.join("BepInEx/core")).unwrap();
    let mut pe64 = vec![0_u8; 0x100];
    pe64[0] = b'M';
    pe64[1] = b'Z';
    pe64[60..64].copy_from_slice(&0x80_u32.to_le_bytes());
    pe64[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe64[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    pe64[0x94..0x96].copy_from_slice(&2_u16.to_le_bytes());
    pe64[0x96..0x98].copy_from_slice(&0x0002_u16.to_le_bytes());
    pe64[0x98..0x9a].copy_from_slice(&0x020b_u16.to_le_bytes());
    fs::write(game_dir.join("SampleUnityGame.exe"), pe64).unwrap();
    fs::write(
        game_dir.join("SampleUnityGame_Data/Managed/Assembly-CSharp.dll"),
        b"managed",
    )
    .unwrap();
    fs::write(game_dir.join("doorstop_config.ini"), b"[General]\n").unwrap();

    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap();

    let inspected = manager
        .request(json!({
            "type": "inspect-game-runtime",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(inspected["present"], true);
    assert_eq!(inspected["inspection"]["executable_format"], "pe64");
    assert_eq!(inspected["inspection"]["engine"], "unity-mono");
    assert_eq!(inspected["inspection"]["runtime"], "mono");
    assert_eq!(
        inspected["inspection"]["detected_loaders"],
        json!(["bepinex", "unity-doorstop"])
    );

    manager
        .request(json!({"type": "create-profile", "name": "ConfigProfile"}))
        .unwrap();
    let cfg_text = concat!(
        "[General]\n",
        "## Toggle feature\n",
        "# Setting type: Boolean\n",
        "# Default value: true\n",
        "Enabled = true\n",
    );
    let cfg_zip = root.join("cfg-mod.zip");
    write_custom_zip(
        &cfg_zip,
        &[("BepInEx/config/demo.cfg", cfg_text.as_bytes())],
    );
    let rev = import_local_zip(&manager, "configprofile", 1, &cfg_zip, "cfg-mod", "1.0.0");

    let listed_cfg = manager
        .request(json!({
            "type": "list-profile-config-files",
            "profile_id": "configprofile",
            "package_id": "cfg-mod"
        }))
        .unwrap();
    assert_eq!(listed_cfg["files"].as_array().unwrap().len(), 1);
    assert_eq!(listed_cfg["files"][0]["has_override"], false);
    assert_eq!(listed_cfg["files"][0]["entries"][0]["value"], "true");

    let saved_cfg = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": "configprofile",
            "package_id": "cfg-mod",
            "relative_path": "BepInEx/config/demo.cfg",
            "edits": {"General::Enabled": "false"},
            "expected_revision": rev
        }))
        .unwrap();
    let rev = saved_cfg["revision"].as_u64().unwrap();
    assert_eq!(saved_cfg["file"]["has_override"], true);
    assert_eq!(saved_cfg["file"]["entries"][0]["value"], "false");
    assert!(
        saved_cfg["file"]["raw_text"]
            .as_str()
            .unwrap()
            .contains("## Toggle feature\n")
    );

    let reset_cfg = manager
        .request(json!({
            "type": "reset-profile-config-file",
            "profile_id": "configprofile",
            "package_id": "cfg-mod",
            "relative_path": "BepInEx/config/demo.cfg",
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(reset_cfg["file"]["has_override"], false);
    assert_eq!(reset_cfg["file"]["entries"][0]["value"], "true");

    // Share code export, preview (with collision), and commit (keep-both).
    let exported = manager
        .request(json!({
            "type": "export-profile-code",
            "profile_id": "configprofile"
        }))
        .unwrap();
    let code = exported["code"].as_str().unwrap();
    assert!(code.starts_with("waypoint-profile:v1:"));

    let preview = manager
        .request(json!({
            "type": "preview-profile-code",
            "code": code
        }))
        .unwrap();
    assert_eq!(preview["profile_id"], "configprofile");
    assert_eq!(preview["profile_name"], "ConfigProfile");
    assert_eq!(preview["mod_count"], 1);
    assert_eq!(preview["enabled_count"], 0);
    assert_eq!(preview["collision"], true);

    let committed = manager
        .request(json!({
            "type": "commit-profile-code",
            "code": code,
            "resolution": {"type": "keep-both", "new_id": "configprofile-copy"}
        }))
        .unwrap();
    assert_eq!(committed["profile_id"], "configprofile-copy");
    assert_eq!(committed["revision"], 1);
    assert_eq!(committed["name"], "ConfigProfile");

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cfg_file_overrides_and_json_mod_config_remain_isolated() {
    let root = test_root("ffi-cfg-json-isolation");
    fs::create_dir_all(&root).unwrap();
    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    manager
        .request(json!({"type": "create-profile", "name": "Isolated"}))
        .unwrap();

    let schema_json =
        br#"{"schema_version":1,"fields":{"level":{"default":2,"minimum":0,"maximum":5}}}"#;
    let cfg_text = "[General]\n# Setting type: Boolean\nEnabled = true\n";
    let mod_zip = root.join("combo-mod.zip");
    write_custom_zip(
        &mod_zip,
        &[
            ("waypoint.config.json", schema_json),
            ("BepInEx/config/demo.cfg", cfg_text.as_bytes()),
        ],
    );
    let rev = import_local_zip(&manager, "isolated", 1, &mod_zip, "combo-mod", "1.0.0");

    // Empty edits with no existing override must be a no-op without bumping revision.
    let noop_cfg = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": "isolated",
            "package_id": "combo-mod",
            "relative_path": "BepInEx/config/demo.cfg",
            "edits": {},
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(noop_cfg["revision"], rev);
    assert_eq!(noop_cfg["file"]["has_override"], false);

    // Save a .cfg override and verify it does not leak into list-profile-mods.
    let saved_cfg = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": "isolated",
            "package_id": "combo-mod",
            "relative_path": "BepInEx/config/demo.cfg",
            "edits": {"General::Enabled": "false"},
            "expected_revision": rev
        }))
        .unwrap();
    let rev = saved_cfg["revision"].as_u64().unwrap();
    assert_eq!(saved_cfg["file"]["has_override"], true);

    let listed = manager
        .request(json!({"type": "list-profile-mods", "profile_id": "isolated"}))
        .unwrap();
    assert_eq!(listed["mods"][0]["has_config_override"], false);
    let listed_cfg: Value =
        serde_json::from_str(listed["mods"][0]["config_json"].as_str().unwrap()).unwrap();
    assert_eq!(listed_cfg, json!({"level": 2}));
    assert!(listed_cfg.get("__waypoint_cfg_files").is_none());

    // Reject reserved internal key in user JSON config.
    assert!(
        manager
            .request(json!({
                "type": "set-profile-mod-config",
                "profile_id": "isolated",
                "package_id": "combo-mod",
                "config_json": r#"{"level":3,"__waypoint_cfg_files":{}}"#,
                "expected_revision": rev
            }))
            .is_err()
    );

    // Setting JSON config preserves saved .cfg overrides and hides internal key.
    let saved_json = manager
        .request(json!({
            "type": "set-profile-mod-config",
            "profile_id": "isolated",
            "package_id": "combo-mod",
            "config_json": r#"{"level":4}"#,
            "expected_revision": rev
        }))
        .unwrap();
    let rev = saved_json["revision"].as_u64().unwrap();
    assert_eq!(saved_json["has_config_override"], true);

    let listed = manager
        .request(json!({"type": "list-profile-mods", "profile_id": "isolated"}))
        .unwrap();
    assert_eq!(listed["mods"][0]["has_config_override"], true);
    let listed_cfg: Value =
        serde_json::from_str(listed["mods"][0]["config_json"].as_str().unwrap()).unwrap();
    assert_eq!(listed_cfg, json!({"level": 4}));

    let cfg_files = manager
        .request(json!({
            "type": "list-profile-config-files",
            "profile_id": "isolated",
            "package_id": "combo-mod"
        }))
        .unwrap();
    assert_eq!(cfg_files["files"][0]["has_override"], true);
    assert_eq!(cfg_files["files"][0]["entries"][0]["value"], "false");

    // Clearing JSON config restores schema defaults while preserving .cfg overrides.
    let cleared = manager
        .request(json!({
            "type": "clear-profile-mod-config",
            "profile_id": "isolated",
            "package_id": "combo-mod",
            "expected_revision": rev
        }))
        .unwrap();
    let rev = cleared["revision"].as_u64().unwrap();
    assert_eq!(cleared["has_config_override"], false);

    let cleared_again = manager
        .request(json!({
            "type": "clear-profile-mod-config",
            "profile_id": "isolated",
            "package_id": "combo-mod",
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(cleared_again["revision"], rev);

    let cfg_files = manager
        .request(json!({
            "type": "list-profile-config-files",
            "profile_id": "isolated",
            "package_id": "combo-mod"
        }))
        .unwrap();
    assert_eq!(cfg_files["files"][0]["has_override"], true);
    assert_eq!(cfg_files["files"][0]["entries"][0]["value"], "false");

    // Resetting the last .cfg override cleans up the internal mod_config entry completely.
    let reset = manager
        .request(json!({
            "type": "reset-profile-config-file",
            "profile_id": "isolated",
            "package_id": "combo-mod",
            "relative_path": "BepInEx/config/demo.cfg",
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(reset["file"]["has_override"], false);
    assert_eq!(reset["file"]["entries"][0]["value"], "true");

    {
        let state = manager.core.lock_state();
        let pid = ProfileId::new("isolated").unwrap();
        let pkg = PackageId::new("combo-mod").unwrap();
        let (profile, _) = state.profiles.get(&pid).unwrap();
        assert!(!profile.mod_config.contains_key(&pkg));
    }

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn known_activity_codes_are_unique_sorted_and_valid() {
    assert!(!KNOWN_ACTIVITY_CODES.is_empty());
    let mut seen = BTreeSet::new();
    for code in KNOWN_ACTIVITY_CODES {
        assert_ne!(*code, "activity_cleared");
        assert!(
            !code.is_empty()
                && code.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                }),
            "invalid activity code {code}"
        );
        assert!(seen.insert(*code), "duplicate activity code {code}");
    }
    let sorted: Vec<&str> = seen.into_iter().collect();
    assert_eq!(KNOWN_ACTIVITY_CODES, sorted.as_slice());
}

#[test]
fn bulk_profile_mods_applies_enable_disable_and_remove_atomically() {
    let root = test_root("ffi-bulk-profile-mods");
    fs::create_dir_all(&root).unwrap();
    let manager = ManagerClient::open(root.join("app-data"))
        .unwrap()
        .localized(|code| code.to_owned());

    manager
        .request(json!({"type": "create-profile", "name": "Bulk"}))
        .unwrap();
    let base_zip = root.join("dep-base.zip");
    write_custom_zip(&base_zip, &[("plugins/base.dll", b"base")]);
    let mod_one_zip = root.join("mod-one.zip");
    write_custom_zip(&mod_one_zip, &[("plugins/one.dll", b"one")]);
    let mod_two_zip = root.join("mod-two.zip");
    write_custom_zip(&mod_two_zip, &[("plugins/two.dll", b"two")]);

    let mut rev = 1;
    rev = import_local_zip(&manager, "bulk", rev, &base_zip, "dep-base", "1.0.0");
    rev = import_local_zip(&manager, "bulk", rev, &mod_one_zip, "mod-one", "1.0.0");
    rev = import_local_zip(&manager, "bulk", rev, &mod_two_zip, "mod-two", "1.0.0");

    {
        let state = manager.core.lock_state();
        let pid = ProfileId::new("bulk").unwrap();
        let (mut profile, _) = state.profiles.get(&pid).unwrap();
        profile
            .mods
            .get_mut(&PackageId::new("mod-one").unwrap())
            .unwrap()
            .dependencies
            .push(PackageId::new("dep-base").unwrap());
        rev = state.profiles.save(profile, rev).unwrap();
    }

    let partial = manager
        .request(json!({
            "type": "bulk-profile-mods",
            "profile_id": "bulk",
            "action": "enable",
            "package_ids": ["mod-one", "mod-two"],
            "expected_revision": rev,
            "cascade": false
        }))
        .unwrap();
    assert_eq!(partial["revision"], rev + 1);
    rev += 1;
    assert_eq!(partial["changed_packages"], json!(["mod-two"]));
    assert_eq!(partial["affected_dependencies"], json!([]));
    assert_eq!(partial["skipped"]["mod-one"], "dependency-disabled");

    let cascaded = manager
        .request(json!({
            "type": "bulk-profile-mods",
            "profile_id": "bulk",
            "action": "enable",
            "package_ids": ["mod-one"],
            "expected_revision": rev,
            "cascade": true
        }))
        .unwrap();
    assert_eq!(cascaded["revision"], rev + 1);
    rev += 1;
    assert_eq!(cascaded["changed_packages"], json!(["dep-base", "mod-one"]));
    assert_eq!(cascaded["affected_dependencies"], json!(["dep-base"]));

    let disabled = manager
        .request(json!({
            "type": "bulk-profile-mods",
            "profile_id": "bulk",
            "action": "disable",
            "package_ids": ["dep-base"],
            "expected_revision": rev,
            "cascade": true
        }))
        .unwrap();
    assert_eq!(disabled["revision"], rev + 1);
    rev += 1;
    assert_eq!(disabled["changed_packages"], json!(["mod-one", "dep-base"]));
    assert_eq!(disabled["affected_dependencies"], json!(["mod-one"]));
    assert_eq!(disabled["load_order"], json!(["mod-two"]));

    let unconfirmed_remove = manager
        .request(json!({
            "type": "bulk-profile-mods",
            "profile_id": "bulk",
            "action": "remove",
            "package_ids": ["mod-two"],
            "expected_revision": rev,
            "confirmed": false
        }))
        .unwrap_err();
    assert_eq!(unconfirmed_remove, "confirmation");

    let blocked_remove = manager
        .request(json!({
            "type": "bulk-profile-mods",
            "profile_id": "bulk",
            "action": "remove",
            "package_ids": ["dep-base"],
            "expected_revision": rev,
            "cascade": false,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(blocked_remove["revision"], rev);
    assert_eq!(blocked_remove["changed_packages"], json!([]));
    assert_eq!(
        blocked_remove["skipped"]["dep-base"],
        "required-by-dependent"
    );

    let removed = manager
        .request(json!({
            "type": "bulk-profile-mods",
            "profile_id": "bulk",
            "action": "remove",
            "package_ids": ["dep-base", "mod-two"],
            "expected_revision": rev,
            "cascade": true,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(removed["revision"], rev + 1);
    assert_eq!(removed["affected_dependencies"], json!(["mod-one"]));
    assert_eq!(removed["load_order"], json!([]));

    let activity = manager
        .request(json!({"type": "list-recent-activity", "limit": 10}))
        .unwrap();
    let codes: Vec<&str> = activity
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["code"].as_str())
        .collect();
    assert!(codes.contains(&"profile_mods_bulk_enabled"));
    assert!(codes.contains(&"profile_mods_bulk_disabled"));
    assert!(codes.contains(&"profile_mods_bulk_removed"));

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn deployment_preview_apply_verify_override_and_vanilla_restore_round_trip() {
    let root = test_root("ffi-deployment-lifecycle");
    let game_dir = root.join("GameFolder");
    fs::create_dir_all(game_dir.join("BepInEx/config")).unwrap();
    fs::create_dir_all(game_dir.join("saves")).unwrap();
    let vanilla_cfg = "[General]\n# Setting type: Boolean\nEnabled = true\n";
    fs::write(game_dir.join("BepInEx/config/demo.cfg"), vanilla_cfg).unwrap();
    fs::write(game_dir.join("saves/slot1.sav"), b"player-save").unwrap();

    let manager = ManagerClient::open(root.join("app-data"))
        .unwrap()
        .localized(|code| code.to_owned());
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap().to_owned();
    manager
        .request(json!({
            "type": "select-game-installation",
            "installation_id": installation_id
        }))
        .unwrap();

    let profiles = manager.request(json!({"type": "open-mods"})).unwrap();
    let profile_id = profiles[0]["id"].as_str().unwrap().to_owned();

    let mod_zip = root.join("deploy-mod.zip");
    write_custom_zip(
        &mod_zip,
        &[
            ("plugins/sample.dll", b"mod-payload"),
            ("BepInEx/config/demo.cfg", vanilla_cfg.as_bytes()),
        ],
    );
    let mut rev = import_local_zip(&manager, &profile_id, 1, &mod_zip, "deploy-mod", "1.0.0");
    let enabled = manager
        .request(json!({
            "type": "set-profile-mod-enabled",
            "profile_id": profile_id,
            "package_id": "deploy-mod",
            "enabled": true,
            "expected_revision": rev
        }))
        .unwrap();
    rev = enabled["revision"].as_u64().unwrap();

    let saved_cfg = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": profile_id,
            "package_id": "deploy-mod",
            "relative_path": "BepInEx/config/demo.cfg",
            "edits": {"General::Enabled": "false"},
            "expected_revision": rev
        }))
        .unwrap();
    rev = saved_cfg["revision"].as_u64().unwrap();

    let initial_status = manager
        .request(json!({
            "type": "get-deployment-status",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(initial_status["has_deployment"], false);
    assert_eq!(initial_status["game_files_modified"], false);

    let preview = manager
        .request(json!({
            "type": "preview-profile-deployment",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(preview["file_count"], 2);
    assert_eq!(preview["backup_count"], 1);
    assert_eq!(preview["config_override_count"], 1);
    assert_eq!(preview["files_truncated"], false);

    let unconfirmed_deploy = manager
        .request(json!({
            "type": "deploy-profile-to-installation",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev,
            "confirmed": false
        }))
        .unwrap_err();
    assert_eq!(unconfirmed_deploy, "confirmation");

    let deployed = manager
        .request(json!({
            "type": "deploy-profile-to-installation",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(deployed["phase"], "committed");
    assert_eq!(deployed["deployed_file_count"], 2);
    assert_eq!(deployed["backup_count"], 1);
    assert_eq!(deployed["config_override_count"], 1);
    assert_eq!(deployed["game_files_modified"], true);
    assert_eq!(
        fs::read(game_dir.join("plugins/sample.dll")).unwrap(),
        b"mod-payload"
    );
    assert!(
        fs::read_to_string(game_dir.join("BepInEx/config/demo.cfg"))
            .unwrap()
            .contains("Enabled = false")
    );
    assert_eq!(
        fs::read(game_dir.join("saves/slot1.sav")).unwrap(),
        b"player-save"
    );

    let active_status = manager
        .request(json!({
            "type": "get-deployment-status",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(active_status["has_deployment"], true);
    assert_eq!(active_status["profile_id"], profile_id);
    assert_eq!(active_status["phase"], "committed");
    assert_eq!(active_status["deployed_file_count"], 2);
    assert_eq!(active_status["backup_count"], 1);
    assert_eq!(active_status["game_files_modified"], true);

    let verified = manager
        .request(json!({
            "type": "verify-profile-deployment",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(verified["has_deployment"], true);
    assert_eq!(verified["intact"], true);
    assert_eq!(verified["missing_files"], json!([]));
    assert_eq!(verified["modified_files"], json!([]));
    assert_eq!(verified["missing_backups"], json!([]));

    let unconfirmed_restore = manager
        .request(json!({
            "type": "restore-installation-vanilla",
            "installation_id": installation_id,
            "confirmed": false
        }))
        .unwrap_err();
    assert_eq!(unconfirmed_restore, "confirmation");

    let restored = manager
        .request(json!({
            "type": "restore-installation-vanilla",
            "installation_id": installation_id,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(restored["removed_files"], json!(["plugins/sample.dll"]));
    assert_eq!(
        restored["restored_backups"],
        json!(["BepInEx/config/demo.cfg"])
    );
    assert_eq!(restored["preserved_modified_files"], json!([]));
    assert_eq!(restored["game_files_modified"], false);
    assert!(!game_dir.join("plugins/sample.dll").exists());
    assert_eq!(
        fs::read_to_string(game_dir.join("BepInEx/config/demo.cfg")).unwrap(),
        vanilla_cfg
    );

    let final_status = manager
        .request(json!({
            "type": "get-deployment-status",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(final_status["has_deployment"], false);
    assert_eq!(final_status["phase"], "restored");
    assert_eq!(final_status["game_files_modified"], false);

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn live_installation_config_discovery_sync_and_open_config_folder() {
    let root = test_root("ffi-live-cfg-sync");
    let game_dir = root.join("RuntimeCfgGame");
    fs::create_dir_all(game_dir.join("BepInEx/config")).unwrap();
    let runtime_cfg = "[Runtime]\n# Setting type: Integer\nScale = 2\n";
    fs::write(game_dir.join("BepInEx/config/runtime.cfg"), runtime_cfg).unwrap();

    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap().to_owned();
    manager
        .request(json!({
            "type": "select-game-installation",
            "installation_id": installation_id
        }))
        .unwrap();

    let opened = manager
        .request(json!({
            "type": "open-config-folder",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(opened["relative_path"], "BepInEx/config");
    assert_eq!(opened["exists"], true);

    let profiles = manager.request(json!({"type": "open-mods"})).unwrap();
    let profile_id = profiles[0]["id"].as_str().unwrap().to_owned();
    let mod_zip = root.join("plain-mod.zip");
    write_custom_zip(&mod_zip, &[("plugins/plain.dll", b"plain")]);
    let rev = import_local_zip(&manager, &profile_id, 1, &mod_zip, "plain-mod", "1.0.0");

    let listed = manager
        .request(json!({
            "type": "list-profile-config-files",
            "profile_id": profile_id,
            "package_id": "plain-mod"
        }))
        .unwrap();
    assert_eq!(listed["config_folders"].as_array().unwrap().len(), 3);
    assert_eq!(listed["files"].as_array().unwrap().len(), 1);
    assert_eq!(
        listed["files"][0]["relative_path"],
        "BepInEx/config/runtime.cfg"
    );
    assert_eq!(listed["files"][0]["config_source"], "installation");
    assert_eq!(listed["files"][0]["has_override"], false);
    assert_eq!(listed["files"][0]["synced_with_installation"], true);

    let package_only = manager
        .request(json!({
            "type": "list-profile-config-files",
            "profile_id": profile_id,
            "package_id": "plain-mod",
            "include_installation_configs": false
        }))
        .unwrap();
    assert_eq!(package_only["files"].as_array().unwrap().len(), 0);

    let saved = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": profile_id,
            "package_id": "plain-mod",
            "relative_path": "BepInEx/config/runtime.cfg",
            "edits": {"Runtime::Scale": "5"},
            "expected_revision": rev,
            "sync_to_installation": true
        }))
        .unwrap();
    assert_eq!(saved["synced_to_installation"], true);
    assert_eq!(saved["file"]["has_override"], true);
    assert_eq!(saved["file"]["config_source"], "installation");
    assert_eq!(saved["file"]["synced_with_installation"], true);
    assert!(
        fs::read_to_string(game_dir.join("BepInEx/config/runtime.cfg"))
            .unwrap()
            .contains("Scale = 5")
    );

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn storage_cleanup_lists_and_prunes_unreferenced_packages() {
    let root = test_root("ffi-storage-cleanup");
    fs::create_dir_all(&root).unwrap();
    let manager = ManagerClient::open(root.join("app-data"))
        .unwrap()
        .localized(|code| code.to_owned());

    manager
        .request(json!({"type": "create-profile", "name": "Storage"}))
        .unwrap();
    let keep_zip = root.join("keep-mod.zip");
    write_custom_zip(&keep_zip, &[("plugins/keep.dll", b"keep-data")]);
    let drop_zip = root.join("drop-mod.zip");
    write_custom_zip(&drop_zip, &[("plugins/drop.dll", b"drop-data-bytes")]);

    let mut rev = 1;
    rev = import_local_zip(&manager, "storage", rev, &keep_zip, "keep-mod", "1.0.0");
    rev = import_local_zip(&manager, "storage", rev, &drop_zip, "drop-mod", "1.0.0");
    manager
        .request(json!({
            "type": "remove-profile-mod",
            "profile_id": "storage",
            "package_id": "drop-mod",
            "expected_revision": rev,
            "confirmed": true
        }))
        .unwrap();

    let strict_unused = manager
        .request(json!({
            "type": "list-unused-packages",
            "include_history_retained": false
        }))
        .unwrap();
    assert_eq!(strict_unused["total_stored_count"], 2);
    assert_eq!(strict_unused["packages"], json!([]));

    let history_unused = manager
        .request(json!({
            "type": "list-unused-packages",
            "include_history_retained": true
        }))
        .unwrap();
    let candidates = history_unused["packages"].as_array().unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["package_id"], "drop-mod");
    assert_eq!(candidates[0]["retained_for_history"], true);
    assert!(history_unused["total_reclaimable_bytes"].as_u64().unwrap() > 0);

    let unconfirmed = manager
        .request(json!({
            "type": "prune-unused-packages",
            "packages": [{"package_id": "drop-mod", "version": "1.0.0"}],
            "include_history_retained": true,
            "confirmed": false
        }))
        .unwrap_err();
    assert_eq!(unconfirmed, "confirmation");

    let pruned = manager
        .request(json!({
            "type": "prune-unused-packages",
            "packages": [
                {"package_id": "keep-mod", "version": "1.0.0"},
                {"package_id": "drop-mod", "version": "1.0.0"}
            ],
            "include_history_retained": true,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(pruned["removed"].as_array().unwrap().len(), 1);
    assert_eq!(pruned["removed"][0]["package_id"], "drop-mod");
    assert_eq!(pruned["skipped_referenced"].as_array().unwrap().len(), 1);
    assert_eq!(pruned["skipped_referenced"][0]["package_id"], "keep-mod");
    assert_eq!(pruned["skipped_modified"], json!([]));
    assert_eq!(pruned["pending_recovery"], json!([]));
    assert!(pruned["reclaimed_bytes"].as_u64().unwrap() > 0);

    let after = manager
        .request(json!({
            "type": "list-unused-packages",
            "include_history_retained": true
        }))
        .unwrap();
    assert_eq!(after["total_stored_count"], 1);
    assert_eq!(after["packages"], json!([]));

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn launch_options_and_launch_plan_round_trip() {
    let root = test_root("ffi-launch-plan");
    let game_dir = root.join("ProtonGame");
    fs::create_dir_all(game_dir.join("BepInEx/core")).unwrap();
    let mut pe64 = vec![0_u8; 0x100];
    pe64[0] = b'M';
    pe64[1] = b'Z';
    pe64[60..64].copy_from_slice(&0x80_u32.to_le_bytes());
    pe64[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe64[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    pe64[0x94..0x96].copy_from_slice(&2_u16.to_le_bytes());
    pe64[0x96..0x98].copy_from_slice(&0x0002_u16.to_le_bytes());
    pe64[0x98..0x9a].copy_from_slice(&0x020b_u16.to_le_bytes());
    fs::write(game_dir.join("ProtonGame.exe"), pe64).unwrap();
    fs::write(game_dir.join("doorstop_config.ini"), b"[General]\n").unwrap();

    let manager = ManagerClient::open(root.join("app-data"))
        .unwrap()
        .localized(|code| code.to_owned());
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap().to_owned();
    assert_eq!(installation["launch_options"]["custom_args"], "");
    assert!(installation["launch_options"]["proton_dll_override"].is_null());

    let invalid = manager
        .request(json!({
            "type": "set-installation-launch-options",
            "installation_id": installation_id,
            "custom_args": "; echo nope"
        }))
        .unwrap_err();
    assert_eq!(invalid, "invalid_request");

    let saved = manager
        .request(json!({
            "type": "set-installation-launch-options",
            "installation_id": installation_id,
            "custom_args": "FOO=bar gamemoderun %command% --windowed",
            "proton_dll_override": "winhttp.dll"
        }))
        .unwrap();
    assert_eq!(
        saved["launch_options"]["custom_args"],
        "FOO=bar gamemoderun %command% --windowed"
    );
    assert_eq!(saved["launch_options"]["proton_dll_override"], "winhttp");
    assert_eq!(saved["launch_plan"]["parsed_env"]["FOO"], "bar");
    assert_eq!(
        saved["launch_plan"]["parsed_prefix"],
        json!(["gamemoderun"])
    );
    assert_eq!(saved["launch_plan"]["parsed_args"], json!(["--windowed"]));
    assert_eq!(saved["launch_plan"]["modded_launch_available"], false);

    let plan = manager
        .request(json!({
            "type": "get-launch-plan",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(plan["installation_id"], installation_id);
    assert_eq!(plan["parsed_env"]["FOO"], "bar");
    assert_eq!(plan["parsed_prefix"], json!(["gamemoderun"]));
    assert_eq!(plan["parsed_args"], json!(["--windowed"]));
    assert!(
        plan["steam_launch_options_preview"]
            .as_str()
            .unwrap()
            .contains("--windowed")
    );
    if cfg!(target_os = "windows") {
        assert_eq!(plan["proton_detected"], false);
        assert!(plan["suggested_dll_override"].is_null());
    } else {
        assert_eq!(plan["proton_detected"], true);
        assert_eq!(plan["suggested_dll_override"], "winhttp");
        assert_eq!(plan["parsed_env"]["WINEDLLOVERRIDES"], "winhttp=n,b");
    }

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn deploy_replace_existing_fails_closed_on_modified_files_and_detects_override_conflicts() {
    let root = test_root("ffi-deploy-replace-conflict");
    let game_dir = root.join("GameFolder");
    fs::create_dir_all(game_dir.join("BepInEx/config")).unwrap();
    let vanilla_cfg = "[General]\n# Setting type: Boolean\nEnabled = true\n";
    fs::write(game_dir.join("BepInEx/config/shared.cfg"), vanilla_cfg).unwrap();

    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap().to_owned();
    manager
        .request(json!({
            "type": "select-game-installation",
            "installation_id": installation_id
        }))
        .unwrap();

    let profiles = manager.request(json!({"type": "open-mods"})).unwrap();
    let profile_id = profiles[0]["id"].as_str().unwrap().to_owned();

    let mod_a_zip = root.join("mod-a.zip");
    write_custom_zip(
        &mod_a_zip,
        &[
            ("plugins/a.dll", b"payload-a"),
            ("BepInEx/config/shared.cfg", vanilla_cfg.as_bytes()),
        ],
    );
    let mod_b_zip = root.join("mod-b.zip");
    write_custom_zip(&mod_b_zip, &[("plugins/b.dll", b"payload-b")]);

    let mut rev = import_local_zip(&manager, &profile_id, 1, &mod_a_zip, "mod-a", "1.0.0");
    rev = import_local_zip(&manager, &profile_id, rev, &mod_b_zip, "mod-b", "1.0.0");
    for package_id in ["mod-a", "mod-b"] {
        let enabled = manager
            .request(json!({
                "type": "set-profile-mod-enabled",
                "profile_id": profile_id,
                "package_id": package_id,
                "enabled": true,
                "expected_revision": rev
            }))
            .unwrap();
        rev = enabled["revision"].as_u64().unwrap();
    }

    let saved = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": profile_id,
            "package_id": "mod-b",
            "relative_path": "BepInEx/config/shared.cfg",
            "edits": {"General::Enabled": "false"},
            "expected_revision": rev,
            "sync_to_installation": false
        }))
        .unwrap();
    rev = saved["revision"].as_u64().unwrap();

    let preview = manager
        .request(json!({
            "type": "preview-profile-deployment",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(preview["conflict_count"], 1);
    let cfg_entry = preview["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["relative_path"] == "BepInEx/config/shared.cfg")
        .unwrap();
    assert_eq!(cfg_entry["is_config_override"], true);
    assert_eq!(cfg_entry["source_package_id"], "mod-b");
    assert_eq!(cfg_entry["has_conflict"], true);

    manager
        .request(json!({
            "type": "deploy-profile-to-installation",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev,
            "confirmed": true
        }))
        .unwrap();

    // User modifies one deployed file; replace_existing must fail closed without
    // tearing down unmodified files or transitioning the journal out of committed.
    fs::write(game_dir.join("plugins/a.dll"), b"user-edited").unwrap();
    let replace_err = manager
        .request(json!({
            "type": "deploy-profile-to-installation",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev,
            "replace_existing": true,
            "confirmed": true
        }))
        .unwrap_err();
    assert!(replace_err.contains("plugins/a.dll"));
    assert!(game_dir.join("plugins/b.dll").is_file());

    let status = manager
        .request(json!({
            "type": "get-deployment-status",
            "installation_id": installation_id
        }))
        .unwrap();
    assert_eq!(status["has_deployment"], true);
    assert_eq!(status["phase"], "committed");

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn config_sync_failure_preserves_revision_and_orphaned_override_resets_cleanly() {
    let root = test_root("ffi-cfg-sync-orphan");
    let game_dir = root.join("GameFolder");
    fs::create_dir_all(game_dir.join("BepInEx/config/pkg.cfg")).unwrap();
    let pkg_cfg = "[General]\n# Setting type: Boolean\nEnabled = true\n";
    let orphan_cfg = "[General]\n# Setting type: Boolean\nFlag = true\n";
    fs::write(game_dir.join("BepInEx/config/orphan.cfg"), orphan_cfg).unwrap();

    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap().to_owned();
    manager
        .request(json!({
            "type": "select-game-installation",
            "installation_id": installation_id
        }))
        .unwrap();

    let profiles = manager.request(json!({"type": "open-mods"})).unwrap();
    let profile_id = profiles[0]["id"].as_str().unwrap().to_owned();

    let mod_zip = root.join("cfg-sync-mod.zip");
    write_custom_zip(&mod_zip, &[("BepInEx/config/pkg.cfg", pkg_cfg.as_bytes())]);
    let rev = import_local_zip(&manager, &profile_id, 1, &mod_zip, "cfg-sync-mod", "1.0.0");

    // Installation sync fails because destination path is a directory; profile
    // revision must remain unchanged.
    assert!(
        manager
            .request(json!({
                "type": "save-profile-config-file",
                "profile_id": profile_id,
                "package_id": "cfg-sync-mod",
                "relative_path": "BepInEx/config/pkg.cfg",
                "edits": {"General::Enabled": "false"},
                "expected_revision": rev,
                "sync_to_installation": true
            }))
            .is_err()
    );
    let mods_after_fail = manager
        .request(json!({
            "type": "list-profile-mods",
            "profile_id": profile_id
        }))
        .unwrap();
    assert_eq!(mods_after_fail["revision"], rev);

    // Save an override for an installation-only config file, then remove that
    // file from the game folder and reset the orphaned override cleanly.
    let saved_orphan = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": profile_id,
            "package_id": "cfg-sync-mod",
            "relative_path": "BepInEx/config/orphan.cfg",
            "edits": {"General::Flag": "false"},
            "expected_revision": rev,
            "sync_to_installation": false
        }))
        .unwrap();
    let rev = saved_orphan["revision"].as_u64().unwrap();
    fs::remove_file(game_dir.join("BepInEx/config/orphan.cfg")).unwrap();

    let reset_orphan = manager
        .request(json!({
            "type": "reset-profile-config-file",
            "profile_id": profile_id,
            "package_id": "cfg-sync-mod",
            "relative_path": "BepInEx/config/orphan.cfg",
            "expected_revision": rev
        }))
        .unwrap();
    assert_eq!(reset_orphan["revision"], rev + 1);
    assert!(reset_orphan["file"].is_null());

    assert!(
        manager
            .request(json!({
                "type": "reset-profile-config-file",
                "profile_id": profile_id,
                "package_id": "cfg-sync-mod",
                "relative_path": "BepInEx/config/orphan.cfg",
                "expected_revision": rev + 1
            }))
            .is_err()
    );

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn prune_unused_packages_completes_batch_when_one_package_is_missing_or_tampered() {
    let root = test_root("ffi-prune-partial");
    fs::create_dir_all(&root).unwrap();
    let data_root = root.join("app-data");
    let manager = ManagerClient::open(&data_root).unwrap();

    manager
        .request(json!({"type": "create-profile", "name": "Cleanup"}))
        .unwrap();
    let good_zip = root.join("good-mod.zip");
    write_custom_zip(&good_zip, &[("plugins/good.dll", b"good-bytes")]);
    let tampered_zip = root.join("tampered-mod.zip");
    write_custom_zip(&tampered_zip, &[("plugins/tampered.dll", b"tampered")]);

    let mut rev = 1;
    rev = import_local_zip(&manager, "cleanup", rev, &good_zip, "good-mod", "1.0.0");
    rev = import_local_zip(
        &manager,
        "cleanup",
        rev,
        &tampered_zip,
        "tampered-mod",
        "1.0.0",
    );
    for package_id in ["good-mod", "tampered-mod"] {
        let removed = manager
            .request(json!({
                "type": "remove-profile-mod",
                "profile_id": "cleanup",
                "package_id": package_id,
                "expected_revision": rev,
                "confirmed": true
            }))
            .unwrap();
        rev = removed["revision"].as_u64().unwrap();
    }

    let version_dir = fs::read_dir(data_root.join("packages/tampered-mod"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(version_dir.join("unexpected.tmp"), b"extra").unwrap();

    let pruned = manager
        .request(json!({
            "type": "prune-unused-packages",
            "packages": [
                {"package_id": "ghost-mod", "version": "1.0.0"},
                {"package_id": "good-mod", "version": "1.0.0"},
                {"package_id": "tampered-mod", "version": "1.0.0"}
            ],
            "include_history_retained": true,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(pruned["removed"].as_array().unwrap().len(), 1);
    assert_eq!(pruned["removed"][0]["package_id"], "good-mod");
    assert_eq!(pruned["skipped_modified"].as_array().unwrap().len(), 1);
    assert_eq!(pruned["skipped_modified"][0]["package_id"], "tampered-mod");
    assert!(pruned["reclaimed_bytes"].as_u64().unwrap() > 0);

    let activity = manager
        .request(json!({"type": "list-recent-activity", "limit": 10}))
        .unwrap();
    assert!(
        activity
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["code"] == "unused_packages_pruned")
    );

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn userdata_mod_config_deploys_and_syncs_while_protected_saves_are_blocked() {
    let root = test_root("ffi-userdata-saves");
    let game_dir = root.join("MelonGame");
    fs::create_dir_all(game_dir.join("UserData/Saves")).unwrap();
    fs::create_dir_all(game_dir.join("saves")).unwrap();
    let save_cfg = game_dir.join("UserData/Saves/slot1.cfg");
    fs::write(save_cfg, "[Save]\nS = 1\n").unwrap();
    fs::write(game_dir.join("saves/slot1.dat"), b"player-save").unwrap();

    let manager = ManagerClient::open(root.join("app-data")).unwrap();
    let installation = manager
        .request(json!({
            "type": "add-game-installation",
            "path": game_dir.to_string_lossy()
        }))
        .unwrap();
    let installation_id = installation["id"].as_str().unwrap().to_owned();
    manager
        .request(json!({
            "type": "select-game-installation",
            "installation_id": installation_id
        }))
        .unwrap();

    let profiles = manager.request(json!({"type": "open-mods"})).unwrap();
    let profile_id = profiles[0]["id"].as_str().unwrap().to_owned();

    let mod_cfg = "[General]\n# Setting type: Boolean\nEnabled = true\n";
    let melon_zip = root.join("melon-mod.zip");
    write_custom_zip(
        &melon_zip,
        &[
            ("manifest.json", br#"{"name":"MelonMod"}"#),
            ("Mods/Sample.dll", b"melon-dll"),
            ("UserData/ModConfig.cfg", mod_cfg.as_bytes()),
        ],
    );
    let mut rev = import_local_zip(&manager, &profile_id, 1, &melon_zip, "melon-mod", "1.0.0");
    let enabled = manager
        .request(json!({
            "type": "set-profile-mod-enabled",
            "profile_id": profile_id,
            "package_id": "melon-mod",
            "enabled": true,
            "expected_revision": rev
        }))
        .unwrap();
    rev = enabled["revision"].as_u64().unwrap();

    // Installation config discovery skips UserData/Saves while exposing UserData/ModConfig.cfg.
    let listed = manager
        .request(json!({
            "type": "list-profile-config-files",
            "profile_id": profile_id,
            "package_id": "melon-mod"
        }))
        .unwrap();
    let cfg_paths: Vec<&str> = listed["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|file| file["relative_path"].as_str())
        .collect();
    assert_eq!(cfg_paths, vec!["UserData/ModConfig.cfg"]);

    let saved = manager
        .request(json!({
            "type": "save-profile-config-file",
            "profile_id": profile_id,
            "package_id": "melon-mod",
            "relative_path": "UserData/ModConfig.cfg",
            "edits": {"General::Enabled": "false"},
            "expected_revision": rev,
            "sync_to_installation": true
        }))
        .unwrap();
    rev = saved["revision"].as_u64().unwrap();
    assert_eq!(saved["synced_to_installation"], true);
    assert!(
        fs::read_to_string(game_dir.join("UserData/ModConfig.cfg"))
            .unwrap()
            .contains("Enabled = false")
    );

    let deployed = manager
        .request(json!({
            "type": "deploy-profile-to-installation",
            "profile_id": profile_id,
            "installation_id": installation_id,
            "expected_revision": rev,
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(deployed["phase"], "committed");
    assert_eq!(deployed["deployed_file_count"], 2);
    assert!(game_dir.join("Mods/Sample.dll").is_file());
    assert!(!game_dir.join("manifest.json").exists());

    // Packages targeting UserData/Saves or saves/ must be blocked during preview and deploy.
    let bad_zip = root.join("bad-save-mod.zip");
    write_custom_zip(
        &bad_zip,
        &[
            ("manifest.json", br#"{"name":"BadSave"}"#),
            ("UserData/Saves/slot1.cfg", b"[Save]\nS = 9\n"),
        ],
    );
    rev = import_local_zip(&manager, &profile_id, rev, &bad_zip, "bad-save", "1.0.0");
    let enabled_bad = manager
        .request(json!({
            "type": "set-profile-mod-enabled",
            "profile_id": profile_id,
            "package_id": "bad-save",
            "enabled": true,
            "expected_revision": rev
        }))
        .unwrap();
    rev = enabled_bad["revision"].as_u64().unwrap();
    assert!(
        manager
            .request(json!({
                "type": "preview-profile-deployment",
                "profile_id": profile_id,
                "installation_id": installation_id,
                "expected_revision": rev
            }))
            .is_err()
    );

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}
