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
        catalog_id,
        generated_at_unix_seconds: now_unix_seconds(),
        packages: vec![
            PackageListing {
                id: PackageId::new("sample-mod").unwrap(),
                name: "Sample Mod".to_owned(),
                author: "Waypoint team".to_owned(),
                description: "A catalog package used to verify the manager contract.".to_owned(),
                readme_url: Some("https://mods.example.org/sample-mod/readme".to_owned()),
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
                        sha256: "a".repeat(64),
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
                        sha256: "b".repeat(64),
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
        sha256: "a".repeat(64),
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
    let response_bytes = unsafe { slice::from_raw_parts(buffer.data, buffer.length) };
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
