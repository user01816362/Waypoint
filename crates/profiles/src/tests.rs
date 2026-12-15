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
