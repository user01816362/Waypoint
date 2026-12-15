use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    DiscoveryError, GameIdentityAdapter, IdentityEvidence, IdentityStatus, InstallSource,
    InstallationRegistry, ProviderObservation, hex_lower, installation_id, is_valid_product_id,
    validate_record,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use waypoint_domain::GameId;

static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn temporary_root(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "waypoint-discovery-{label}-{}-{}",
        std::process::id(),
        TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).expect("create test root");
    path
}

#[test]
fn library_scan_groups_programs_and_stops_at_application_bundles() {
    let root = temporary_root("collection");
    let games = root.join("Games");
    let app = games.join("Example/Example.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/Info.plist"), b"fixture").unwrap();
    fs::create_dir_all(games.join("Another")).unwrap();
    for exe in ["Another.exe", "launcher.exe"] {
        fs::write(games.join("Another").join(exe), b"fixture").unwrap();
    }
    let mut registry = InstallationRegistry::open(root.join("data")).unwrap();
    registry.add_manual(&games).unwrap();
    let direct = registry.add_manual(&app).unwrap();
    assert_eq!(direct.display_name, "Example");
    assert_eq!(registry.list().len(), 2);
    assert!(registry.list().iter().all(|item| item.game_id.is_none()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn manual_folders_remain_unidentified_and_removal_only_changes_waypoint_data() {
    let root = temporary_root("registry");
    let game = root.join("game");
    fs::create_dir(&game).expect("create game directory");
    fs::write(game.join("game.bin"), b"fixture").expect("write game fixture");

    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let installation = registry.add_manual(&game).expect("add game install");
    assert!(installation.is_present());
    assert_eq!(installation.identity_status, IdentityStatus::Unidentified);
    assert_eq!(installation.game_id, None);
    assert_eq!(registry.selected_id(), None);
    registry
        .select(&installation.id)
        .expect("select installation");

    let mut reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
    assert_eq!(reloaded.selected_id(), Some(installation.id.as_str()));
    assert!(
        reloaded
            .remove(&installation.id)
            .expect("remove registry entry")
    );
    assert!(
        game.join("game.bin").is_file(),
        "removing a library entry must leave game files untouched"
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn bundled_identity_adapter_can_promote_and_revoke_identity_with_provenance() {
    struct ExampleAdapter(bool);

    impl GameIdentityAdapter for ExampleAdapter {
        fn id(&self) -> &str {
            "example-adapter"
        }

        fn version(&self) -> &str {
            "1.2.3"
        }

        fn identify(&self, _installation_path: &std::path::Path) -> Option<GameId> {
            self.0
                .then(|| GameId::new("example-game").expect("valid game ID"))
        }
    }

    let root = temporary_root("adapter-identity");
    let game = root.join("game");
    fs::create_dir(&game).expect("create game directory");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let source = InstallSource::provider("test-store").expect("valid source");
    let installation = registry
        .record_provider_observations([ProviderObservation {
            source: source.clone(),
            product_id: "product-42".to_owned(),
            display_name: "Example title".to_owned(),
            path: game.clone(),
            build_id: None,
        }])
        .expect("record provider installation")
        .remove(0);
    let identified = registry
        .identify_with_adapter(&installation.id, &ExampleAdapter(true))
        .expect("adapter identity is persisted");
    assert_eq!(identified.game_id.as_deref(), Some("example-game"));
    assert_eq!(identified.identity_status, IdentityStatus::GameValidated);
    assert!(
        identified
            .identity_evidence
            .contains(&IdentityEvidence::GameAdapterMatch)
    );
    assert_eq!(
        identified.identity_adapter.as_ref().unwrap().adapter_id,
        "example-adapter"
    );
    assert!(validate_record(&identified).is_ok());

    let persisted =
        InstallationRegistry::open(root.join("data")).expect("reload verified identity");
    assert_eq!(persisted.list(), [identified]);

    let mut registry = persisted;
    let rediscovered = registry
        .record_provider_observations([ProviderObservation {
            source: source.clone(),
            product_id: "product-42".to_owned(),
            display_name: "Example title".to_owned(),
            path: game.clone(),
            build_id: Some("build-2".to_owned()),
        }])
        .expect("refresh store metadata");
    assert_eq!(
        rediscovered[0].identity_status,
        IdentityStatus::GameValidated
    );
    assert_eq!(rediscovered[0].game_id.as_deref(), Some("example-game"));

    let reset = registry
        .identify_with_adapter(&installation.id, &ExampleAdapter(false))
        .expect("stale identity is cleared");
    assert_eq!(reset.identity_status, IdentityStatus::ProviderReported);
    assert_eq!(reset.game_id, None);
    assert_eq!(reset.identity_adapter, None);
    assert!(
        !reset
            .identity_evidence
            .contains(&IdentityEvidence::GameAdapterMatch)
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn provider_observations_use_validated_provider_neutral_ids() {
    let root = temporary_root("provider-id");
    let game = root.join("install");
    fs::create_dir(&game).expect("create game directory");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let source = InstallSource::provider("gog-galaxy").expect("valid provider id");
    let discovered = registry
        .record_provider_observations([ProviderObservation {
            source,
            product_id: "product-42".to_owned(),
            display_name: "Example title".to_owned(),
            path: game.clone(),
            build_id: None,
        }])
        .expect("record provider observation");
    assert_eq!(discovered.len(), 1);
    let installation = &discovered[0];
    assert!(validate_record(installation).is_ok());
    assert_ne!(
        installation.id,
        installation_id("steam", &installation.path)
    );
    assert_eq!(installation.game_id, None);
    assert_eq!(
        installation.identity_status,
        IdentityStatus::ProviderReported
    );
    assert!(!is_valid_product_id("product id", "gog-galaxy"));
    assert!(InstallSource::provider("Bad Source").is_none());
    assert!(InstallSource::provider("manual").is_none());

    let mut reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
    assert_eq!(reloaded.list(), discovered);
    assert!(matches!(
        reloaded.record_provider_observations([ProviderObservation {
            source: InstallSource::provider("epic").expect("valid provider"),
            product_id: "bad id".to_owned(),
            display_name: "Invalid product".to_owned(),
            path: game,
            build_id: None,
        }]),
        Err(DiscoveryError::InvalidProviderObservation)
    ));
    assert_eq!(
        reloaded.list(),
        discovered,
        "invalid scans do not change the registry"
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn registry_migrates_the_previous_schema_without_preserving_unverified_identity_claims() {
    let root = temporary_root("migration");
    let data = root.join("data");
    fs::create_dir(&data).expect("create data directory");
    let game = root.join("selected-game");
    fs::create_dir(&game).expect("create selected folder");
    let old_id = format!(
        "legacy-install-{}",
        &hex_lower(&Sha256::digest(game.to_string_lossy().as_bytes()))[..24]
    );
    let old_record = json!({
        "schema_version": 1,
        "installations": [{
            "id": old_id,
            "game_id": "example-game",
            "display_name": "Example Game",
            "path": game,
            "source": "manual",
            "steam_app_id": null,
            "game_build": null,
            "identity_evidence": ["expected-executable-filename", "unity-data-directory"]
        }],
        "selected_installation_id": old_id
    });
    fs::write(
        data.join("installations.json"),
        serde_json::to_vec(&old_record).expect("encode v1 registry"),
    )
    .expect("write v1 registry");

    let mut registry = InstallationRegistry::open(&data).expect("open migrated registry");
    let installations = registry.list();
    assert_eq!(installations.len(), 1);
    let migrated = &installations[0];
    assert_eq!(migrated.id, installation_id("manual", &game));
    assert_eq!(migrated.game_id, None);
    assert_eq!(migrated.identity_status, IdentityStatus::Unidentified);
    assert_eq!(registry.selected_id(), Some(migrated.id.as_str()));
    registry
        .select(&migrated.id)
        .expect("persist migrated registry");
    let saved: serde_json::Value = serde_json::from_slice(
        &fs::read(data.join("installations.json")).expect("read migrated registry"),
    )
    .expect("parse migrated registry");
    assert_eq!(
        saved
            .get("schema_version")
            .and_then(serde_json::Value::as_u64),
        Some(4)
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn manual_selection_rejects_files_and_symlink_directories() {
    let root = temporary_root("invalid");
    let file_path = root.join("not-a-folder");
    fs::write(&file_path, b"file").expect("write fixture file");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    assert!(matches!(
        registry.add_manual(&file_path),
        Err(DiscoveryError::InvalidPath)
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let target = root.join("target");
        let link = root.join("link");
        fs::create_dir(&target).expect("create target");
        symlink(&target, &link).expect("create symlink");
        assert!(matches!(
            registry.add_manual(&link),
            Err(DiscoveryError::InvalidPath)
        ));
    }
    fs::remove_dir_all(root).expect("remove test root");
}

#[cfg(unix)]
#[test]
fn registry_root_rejects_symlinks() {
    use std::os::unix::fs::symlink;

    let root = temporary_root("symlink");
    let target = root.join("target");
    let redirected = root.join("redirected");
    fs::create_dir(&target).expect("create target directory");
    symlink(&target, &redirected).expect("create registry symlink");

    assert!(matches!(
        InstallationRegistry::open(&redirected),
        Err(DiscoveryError::UnsafeRegistry)
    ));
    assert_eq!(fs::read_dir(&target).expect("read target").count(), 0);

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn manual_path_length_is_rejected_before_filesystem_access() {
    let root = temporary_root("long-path");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let oversized = PathBuf::from(format!("/{}", "a".repeat(32 * 1024)));
    assert!(matches!(
        registry.add_manual(oversized),
        Err(DiscoveryError::InvalidPath)
    ));
    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn multibyte_display_names_truncate_within_byte_limit_and_duplicate_paths_merge() {
    let root = temporary_root("utf8-and-dup");
    let game = root.join("unicode-game");
    fs::create_dir(&game).expect("create game directory");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let long_japanese = "ゲームタイトル".repeat(30);
    assert!(long_japanese.len() > 256);

    let source = InstallSource::provider("test-store").expect("valid source");
    let discovered = registry
        .record_provider_observations([
            ProviderObservation {
                source: source.clone(),
                product_id: "prod-1".to_owned(),
                display_name: long_japanese.clone(),
                path: game.clone(),
                build_id: None,
            },
            ProviderObservation {
                source,
                product_id: "prod-1".to_owned(),
                display_name: long_japanese,
                path: game,
                build_id: Some("build-9".to_owned()),
            },
        ])
        .expect("merge duplicate path observations and truncate multibyte name");
    assert_eq!(discovered.len(), 1);
    assert!(discovered[0].display_name.len() <= 256);
    assert_eq!(discovered[0].provider_build_id.as_deref(), Some("build-9"));
    assert!(validate_record(&discovered[0]).is_ok());

    fs::remove_dir_all(root).expect("remove test root");
}

#[cfg(unix)]
#[test]
fn manual_folder_scan_detects_macho_executables() {
    use std::os::unix::fs::PermissionsExt;

    let root = temporary_root("macho-scan");
    let collection = root.join("Games");
    let game_dir = collection.join("MachoGame");
    fs::create_dir_all(&game_dir).expect("create game dir");
    let binary = game_dir.join("MachoGame");
    fs::write(&binary, [0xcf, 0xfa, 0xed, 0xfe, 0x00, 0x00, 0x00, 0x00]).expect("write macho");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).expect("chmod executable");

    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let added = registry.add_manual(&collection).expect("scan collection");
    assert_eq!(added.display_name, "MachoGame");
    assert_eq!(registry.list().len(), 1);

    fs::remove_dir_all(root).expect("remove test root");
}
