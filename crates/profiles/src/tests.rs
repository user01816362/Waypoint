mod sync;

use super::*;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use waypoint_domain::{CatalogId, ModEntry, PackageSource, Version};

static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "waypoint-profile-tests-{}-{timestamp}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn profile(id: &str, name: &str) -> Profile {
    Profile::new(ProfileId::new(id).expect("valid ID"), name).expect("valid profile")
}

fn store(directory: &TestDirectory) -> FileProfileStore {
    FileProfileStore::open(&directory.0).expect("open profile store")
}

fn profile_store(path: &Path) -> FileProfileStore {
    FileProfileStore::open(path).expect("open profile store")
}

#[test]
fn profile_revisions_are_persisted_and_stale_writes_conflict() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    assert_eq!(store.create(profile("main", "Main")).expect("create"), 1);
    let (mut loaded, revision) = store.get(&id).expect("read profile");
    loaded.name = "Updated".to_owned();
    assert_eq!(store.save(loaded.clone(), revision).expect("save"), 2);
    assert!(matches!(
        store.save(loaded, revision),
        Err(ProfileStoreError::RevisionConflict { .. })
    ));
    assert_eq!(store.get(&id).expect("read latest").0.name, "Updated");
    let reopened = FileProfileStore::open(&directory.0).expect("reopen store");
    assert_eq!(reopened.get(&id).expect("read after reopen").1, 2);
}

#[test]
fn imports_preview_collisions_and_require_an_explicit_choice() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store.create(profile("main", "Original")).expect("create");
    let archive = serde_json::to_vec(&ProfileArchive {
        format_version: ARCHIVE_FORMAT_VERSION,
        profile: profile("main", "Imported"),
    })
    .expect("serialize archive");
    let preview = store.preview_import(&archive).expect("preview");
    assert_eq!(preview.existing_revision(), Some(1));
    assert!(matches!(
        store.commit_import(preview.clone(), ImportResolution::UseArchiveId),
        Err(ProfileStoreError::InvalidResolution(_))
    ));
    let (imported_id, revision) = store
        .commit_import(
            preview,
            ImportResolution::ReplaceExisting {
                expected_revision: 1,
            },
        )
        .expect("explicit replace");
    assert_eq!(imported_id, id);
    assert_eq!(revision, 2);
    assert_eq!(store.get(&id).expect("read").0.name, "Imported");
}

#[test]
fn archive_import_preserves_source_scope_and_commits_the_reviewed_local_target() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let mut imported = profile("shared", "Shared profile");
    imported.target = ProfileTarget::Installation {
        installation_id: "install-111111111111111111111111".to_owned(),
    };
    let archive = serde_json::to_vec(&ProfileArchive {
        format_version: ARCHIVE_FORMAT_VERSION,
        profile: imported,
    })
    .expect("serialize scoped archive");
    let local_target = ProfileTarget::Installation {
        installation_id: "install-222222222222222222222222".to_owned(),
    };

    let preview = store
        .preview_import_for_target(&archive, local_target.clone())
        .expect("review archive for local target");
    assert_eq!(
        preview.source_target(),
        &ProfileTarget::Installation {
            installation_id: "install-111111111111111111111111".to_owned(),
        }
    );
    assert_eq!(preview.profile().target, local_target);
    let (id, revision) = store
        .commit_import(preview, ImportResolution::UseArchiveId)
        .expect("commit reviewed archive");
    assert_eq!(revision, 1);
    assert_eq!(
        store.get(&id).expect("read imported profile").0.target,
        local_target
    );
}

#[test]
fn keep_both_creates_a_separate_profile_and_leaves_source_unchanged() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    store.create(profile("main", "Original")).expect("create");
    let archive = store
        .export(&ProfileId::new("main").expect("valid ID"))
        .expect("export");
    let preview = store.preview_import(&archive).expect("preview");
    let copy = ProfileId::new("main-copy").expect("valid ID");
    store
        .commit_import(preview, ImportResolution::KeepBoth(copy.clone()))
        .expect("keep both");
    assert_eq!(store.get(&copy).expect("copy exists").0.name, "Original");
    assert_eq!(store.list().expect("list").len(), 2);
}

#[test]
fn restore_appends_a_new_revision_without_erasing_history() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store.create(profile("main", "Before")).expect("create");
    store.rename(&id, "After", 1).expect("rename");
    assert_eq!(store.restore(&id, 1, 2).expect("restore"), 3);
    assert_eq!(store.get(&id).expect("read").0.name, "Before");
    assert_eq!(store.history(&id).expect("history").len(), 3);
}

#[test]
fn profile_history_keeps_a_bounded_recent_window() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store.create(profile("main", "Revision 1")).expect("create");
    for revision in 1..=MAX_PROFILE_HISTORY_REVISIONS + 4 {
        store
            .rename(&id, format!("Revision {}", revision + 1), revision as u64)
            .expect("save next revision");
    }
    let history = store.history(&id).expect("read recent history");
    assert_eq!(history.len(), MAX_PROFILE_HISTORY_REVISIONS);
    assert!(history[0].revision > 1);
    assert_eq!(
        store.get(&id).expect("read latest").1,
        (MAX_PROFILE_HISTORY_REVISIONS + 5) as u64
    );
}

#[test]
fn deleting_a_profile_does_not_touch_sibling_game_data() {
    let directory = TestDirectory::new();
    let outside = directory.0.join("game-save.dat");
    fs::write(&outside, b"player save").expect("write sentinel");
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store.create(profile("main", "Main")).expect("create");
    store.delete(&id, 1).expect("delete profile");
    assert_eq!(fs::read(outside).expect("save remains"), b"player save");
    assert!(store.get(&id).is_err());
}

#[test]
fn selecting_and_deleting_the_active_profile_clears_selection() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store.create(profile("main", "Main")).expect("create");
    store.select(&id).expect("select");
    assert!(store.active_profile().expect("active query").is_some());
    store.delete(&id, 1).expect("delete");
    assert!(store.active_profile().expect("active query").is_none());
}

#[test]
fn active_profiles_are_isolated_by_target_and_legacy_selection_stays_unassigned() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let first_target = ProfileTarget::Installation {
        installation_id: format!("install-{}", "a".repeat(24)),
    };
    let second_target = ProfileTarget::Installation {
        installation_id: format!("install-{}", "b".repeat(24)),
    };
    let first_id = ProfileId::new("first-game").expect("valid ID");
    let second_id = ProfileId::new("second-game").expect("valid ID");
    let mut first = profile("first-game", "First game");
    first.target = first_target.clone();
    let mut second = profile("second-game", "Second game");
    second.target = second_target.clone();
    store.create(first).expect("create first target profile");
    store.create(second).expect("create second target profile");

    store.select(&first_id).expect("select first target");
    store.select(&second_id).expect("select second target");
    assert_eq!(
        store
            .active_profile_for(&first_target)
            .expect("query first target")
            .expect("first profile remains active")
            .0
            .id,
        first_id
    );
    assert_eq!(
        store
            .active_profile_for(&second_target)
            .expect("query second target")
            .expect("second profile active")
            .0
            .id,
        second_id
    );
    assert_eq!(
        store
            .list()
            .expect("list profiles")
            .into_iter()
            .filter(|summary| summary.is_active)
            .count(),
        2
    );

    let unassigned_id = ProfileId::new("legacy-profile").expect("valid ID");
    store
        .create(profile("legacy-profile", "Legacy profile"))
        .expect("create legacy profile");
    fs::write(
        store.active_dir.join("selection-00000000000000000003.json"),
        format!("{{\"document_version\":1,\"sequence\":3,\"profile_id\":\"{unassigned_id}\"}}"),
    )
    .expect("write pre-scope selection record");
    assert_eq!(
        store
            .active_profile_for(&ProfileTarget::Unassigned)
            .expect("legacy selection query")
            .expect("legacy selection migrates to unassigned")
            .0
            .id,
        unassigned_id
    );
    assert!(
        store
            .active_profile_for(&first_target)
            .expect("first target remains independent")
            .is_some()
    );
}

#[test]
fn profile_mod_state_serializes_dependency_and_update_preferences() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let mut profile = profile("main", "Main");
    let package = waypoint_domain::PackageId::new("sample-mod").expect("valid package ID");
    profile
        .upsert_mod(
            package,
            ModEntry {
                version: Version::new("1.0.0").expect("version"),
                enabled: true,
                source: PackageSource::Catalog {
                    catalog_id: CatalogId::new("official").expect("catalog"),
                },
                dependencies: Vec::new(),
                pinned_version: Some(Version::new("1.0.0").expect("version")),
                ignored_version: None,
            },
        )
        .expect("upsert enabled package");
    profile.validate().expect("valid profile");
    store.create(profile).expect("create");
    assert_eq!(store.list().expect("list")[0].enabled_package_count, 1);
}

#[test]
fn reimporting_a_previously_deleted_profile_id_appends_a_new_active_revision() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("reborn").expect("valid ID");
    store.create(profile("reborn", "Original")).expect("create");
    let exported = store.export(&id).expect("export before delete");
    assert_eq!(store.delete(&id, 1).expect("delete profile"), 2);
    assert!(store.get(&id).is_err());

    let preview = store.preview_import(&exported).expect("preview reimport");
    assert_eq!(preview.existing_revision(), None);
    let (imported_id, revision) = store
        .commit_import(preview, ImportResolution::UseArchiveId)
        .expect("reimport deleted profile ID");
    assert_eq!(imported_id, id);
    assert_eq!(revision, 3);
    assert_eq!(store.get(&id).expect("read reborn").0.name, "Original");
}

#[test]
fn active_selection_pruning_bounds_history_without_losing_other_scopes() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let target_a = ProfileTarget::Installation {
        installation_id: format!("install-{}", "a".repeat(24)),
    };
    let target_b = ProfileTarget::Installation {
        installation_id: format!("install-{}", "b".repeat(24)),
    };
    let id_a = ProfileId::new("alpha").expect("valid ID");
    let id_b = ProfileId::new("beta").expect("valid ID");
    let mut profile_a = profile("alpha", "Alpha");
    profile_a.target = target_a.clone();
    let mut profile_b = profile("beta", "Beta");
    profile_b.target = target_b.clone();
    store.create(profile_a).expect("create alpha");
    store.create(profile_b).expect("create beta");

    store.select(&id_b).expect("select beta once");
    for _ in 0..45 {
        store.select(&id_a).expect("re-select alpha");
    }

    let file_count = fs::read_dir(&store.active_dir)
        .expect("read active directory")
        .count();
    assert!(file_count <= 33);
    assert_eq!(
        store
            .active_profile_for(&target_a)
            .expect("query alpha")
            .expect("alpha active")
            .0
            .id,
        id_a
    );
    assert_eq!(
        store
            .active_profile_for(&target_b)
            .expect("query beta")
            .expect("beta still active")
            .0
            .id,
        id_b
    );
}

#[test]
fn share_code_round_trips_deterministically_and_handles_import_resolutions() {
    let source_dir = TestDirectory::new();
    let source_store = store(&source_dir);
    let mut source_profile = profile("shared-run", "Shared Run");
    let mod_id = waypoint_domain::PackageId::new("quality-mod").expect("valid package ID");
    source_profile
        .upsert_mod(
            mod_id.clone(),
            ModEntry {
                version: Version::new("2.1.0").expect("valid version"),
                enabled: true,
                source: PackageSource::Catalog {
                    catalog_id: CatalogId::new("official").expect("valid catalog ID"),
                },
                dependencies: Vec::new(),
                pinned_version: None,
                ignored_version: None,
            },
        )
        .expect("upsert mod");
    source_store
        .create(source_profile.clone())
        .expect("create source profile");

    let code_one = source_store
        .export_share_code(&source_profile.id)
        .expect("export share code");
    let code_two = source_store
        .export_share_code(&source_profile.id)
        .expect("export deterministic share code");
    assert_eq!(code_one, code_two);
    assert!(code_one.starts_with(SHARE_CODE_PREFIX));

    let dest_dir = TestDirectory::new();
    let dest_store = store(&dest_dir);
    let preview = dest_store
        .preview_share_code(&format!("  {code_one}\n"))
        .expect("preview share code");
    assert_eq!(preview.profile().id, source_profile.id);
    assert_eq!(preview.profile().name, "Shared Run");
    assert_eq!(preview.profile().mods.len(), 1);
    assert_eq!(preview.existing_revision(), None);

    let (imported, revision) = dest_store
        .commit_share_code(&code_one, ImportResolution::UseArchiveId)
        .expect("commit share code cleanly");
    assert_eq!(revision, 1);
    assert_eq!(imported.id, source_profile.id);
    assert!(imported.mods[&mod_id].enabled);

    let collision_preview = dest_store
        .preview_share_code(&code_one)
        .expect("preview collision");
    assert_eq!(collision_preview.existing_revision(), Some(1));
    assert!(matches!(
        dest_store.commit_share_code(&code_one, ImportResolution::UseArchiveId),
        Err(ProfileStoreError::InvalidResolution(_))
    ));

    let copy_id = ProfileId::new("shared-run-copy").expect("valid copy ID");
    let (copied, copy_revision) = dest_store
        .commit_share_code(&code_one, ImportResolution::KeepBoth(copy_id.clone()))
        .expect("keep both");
    assert_eq!(copied.id, copy_id);
    assert_eq!(copy_revision, 1);

    let (replaced, replace_revision) = dest_store
        .commit_share_code(
            &code_one,
            ImportResolution::ReplaceExisting {
                expected_revision: 1,
            },
        )
        .expect("replace existing");
    assert_eq!(replaced.id, source_profile.id);
    assert_eq!(replace_revision, 2);
}

#[test]
fn share_code_decoder_rejects_bad_prefix_tampering_oversized_and_zip_bombs() {
    use std::io::Cursor;
    use zip::{CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

    let directory = TestDirectory::new();
    let store = store(&directory);

    assert!(store.preview_share_code("wrong-prefix:AAAA").is_err());
    assert!(
        store
            .preview_share_code(&format!("{SHARE_CODE_PREFIX}abc="))
            .is_err()
    );
    assert!(
        store
            .preview_share_code(&format!("{SHARE_CODE_PREFIX}a"))
            .is_err()
    );

    let oversized = format!("{SHARE_CODE_PREFIX}{}", "A".repeat(MAX_SHARE_CODE_BYTES));
    assert!(matches!(
        store.preview_share_code(&oversized),
        Err(ProfileStoreError::TooLarge { .. })
    ));

    // Tampered valid profile share code fails cleanly.
    store.create(profile("orig", "Original")).expect("create");
    let valid = store
        .export_share_code(&ProfileId::new("orig").expect("valid ID"))
        .expect("export");
    let mut tampered = valid.into_bytes();
    let last_index = tampered.len() - 2;
    tampered[last_index] = if tampered[last_index] == b'A' {
        b'B'
    } else {
        b'A'
    };
    let tampered = String::from_utf8(tampered).expect("utf8");
    assert!(store.preview_share_code(&tampered).is_err());

    // Zip bomb: highly compressible zeros exceeding MAX_SHARE_CODE_DECOMPRESSED_BYTES.
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    writer
        .start_file("profile.json", options)
        .expect("start bomb entry");
    let bomb_bytes = vec![b' '; MAX_SHARE_CODE_DECOMPRESSED_BYTES + 1024];
    writer.write_all(&bomb_bytes).expect("write bomb payload");
    let zip_bytes = writer.finish().expect("finish bomb").into_inner();
    let encoded_bomb = format!(
        "{SHARE_CODE_PREFIX}{}",
        share_code::encode_base64url(&zip_bytes)
    );
    assert!(encoded_bomb.len() < MAX_SHARE_CODE_BYTES);
    assert!(matches!(
        store.preview_share_code(&encoded_bomb),
        Err(ProfileStoreError::TooLarge { .. })
    ));

    // Wrong entry name inside ZIP is rejected.
    let mut wrong_writer = ZipWriter::new(Cursor::new(Vec::new()));
    wrong_writer
        .start_file("other.json", options)
        .expect("start wrong entry");
    wrong_writer.write_all(b"{}").expect("write");
    let wrong_zip = wrong_writer.finish().expect("finish").into_inner();
    let wrong_code = format!(
        "{SHARE_CODE_PREFIX}{}",
        share_code::encode_base64url(&wrong_zip)
    );
    assert!(store.preview_share_code(&wrong_code).is_err());
}

#[test]
fn referenced_package_versions_separates_current_and_history_only_references() {
    let make_mod = |version: &str| ModEntry {
        version: Version::new(version).expect("valid version"),
        enabled: true,
        source: PackageSource::Catalog {
            catalog_id: CatalogId::new("main").expect("valid catalog"),
        },
        dependencies: Vec::new(),
        pinned_version: None,
        ignored_version: None,
    };

    let directory = TestDirectory::new();
    let store = store(&directory);
    let mod_a = PackageId::new("mod-a").expect("valid id");
    let mod_b = PackageId::new("mod-b").expect("valid id");
    let mod_c = PackageId::new("mod-c").expect("valid id");
    let v1 = Version::new("1.0.0").expect("valid version");
    let v2 = Version::new("2.0.0").expect("valid version");

    // Profile 1 starts with mod-a@1.0.0 and mod-b@1.0.0, then upgrades mod-a to 2.0.0.
    let mut p1 = profile("alpha", "Alpha");
    p1.upsert_mod(mod_a.clone(), make_mod("1.0.0"))
        .expect("add mod-a v1");
    p1.upsert_mod(mod_b.clone(), make_mod("1.0.0"))
        .expect("add mod-b v1");
    let rev1 = store.create(p1.clone()).expect("create alpha");
    p1.upsert_mod(mod_a.clone(), make_mod("2.0.0"))
        .expect("upgrade mod-a v2");
    store.save(p1, rev1).expect("save alpha rev 2");

    // Profile 2 still actively uses mod-b@1.0.0 (so it must stay in current_refs).
    let mut p2 = profile("beta", "Beta");
    p2.upsert_mod(mod_b.clone(), make_mod("1.0.0"))
        .expect("add mod-b v1");
    store.create(p2).expect("create beta");

    // Profile 3 used mod-c@1.0.0 and is then deleted (moves mod-c to history_only_refs).
    let mut p3 = profile("gamma", "Gamma");
    p3.upsert_mod(mod_c.clone(), make_mod("1.0.0"))
        .expect("add mod-c v1");
    let p3_id = p3.id.clone();
    let p3_rev = store.create(p3).expect("create gamma");
    store.delete(&p3_id, p3_rev).expect("delete gamma");

    let (current_refs, history_only_refs) = store
        .referenced_package_versions()
        .expect("collect package references");
    assert!(current_refs.is_disjoint(&history_only_refs));
    assert_eq!(
        current_refs,
        BTreeSet::from([(mod_a.clone(), v2), (mod_b, v1.clone())])
    );
    assert_eq!(
        history_only_refs,
        BTreeSet::from([(mod_a, v1.clone()), (mod_c, v1)])
    );
}
