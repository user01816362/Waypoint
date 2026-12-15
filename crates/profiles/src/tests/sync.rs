use super::*;

#[test]
fn folder_sync_publishes_pulls_and_preserves_divergent_conflict_copies() {
    let directory = TestDirectory::new();
    let shared = directory.0.join("shared");
    let first = profile_store(&directory.0.join("device-one"));
    let second = profile_store(&directory.0.join("device-two"));
    fs::create_dir(&shared).expect("create shared folder");
    let id = ProfileId::new("main").expect("valid ID");
    first
        .create(profile("main", "Initial"))
        .expect("create first profile");
    second
        .create(profile("main", "Initial"))
        .expect("create second profile");

    assert_eq!(
        first
            .sync_to_folder(&id, &shared)
            .expect("publish initial profile"),
        FolderSyncOutcome::Published { shared_revision: 1 }
    );
    assert_eq!(
        second
            .sync_to_folder(&id, &shared)
            .expect("establish second baseline"),
        FolderSyncOutcome::Unchanged { shared_revision: 1 }
    );

    first
        .rename(&id, "First update", 1)
        .expect("edit first profile");
    assert_eq!(
        first
            .sync_to_folder(&id, &shared)
            .expect("publish first update"),
        FolderSyncOutcome::Published { shared_revision: 2 }
    );
    assert_eq!(
        second
            .sync_to_folder(&id, &shared)
            .expect("pull first update"),
        FolderSyncOutcome::Pulled {
            shared_revision: 2,
            local_revision: 2
        }
    );
    assert_eq!(
        second.get(&id).expect("read second profile").0.name,
        "First update"
    );

    first
        .rename(&id, "First branch", 2)
        .expect("edit first branch");
    second
        .rename(&id, "Second branch", 2)
        .expect("edit second branch");
    first
        .sync_to_folder(&id, &shared)
        .expect("publish first branch");
    let competing_archive = new_sync_archive(3, profile("main", "Second branch"))
        .expect("prepare concurrent branch snapshot");
    write_shared_revision_snapshot(&shared.join("waypoint-sync"), &competing_archive)
        .expect("retain concurrent candidate");
    let outcome = second
        .sync_to_folder(&id, &shared)
        .expect("detect divergent edits");
    let FolderSyncOutcome::Conflict {
        shared_revision: Some(3),
        local_copy,
        shared_copy: Some(shared_copy),
    } = outcome
    else {
        panic!("expected conflict with both recovery copies");
    };
    assert!(local_copy.is_file());
    assert!(shared_copy.is_file());
    let shared_conflicts = fs::read_dir(shared.join("waypoint-sync"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("waypoint-profile-main.conflict-shared-")
        })
        .count();
    assert_eq!(shared_conflicts, 2);
    assert_eq!(
        second.get(&id).expect("local copy remains").0.name,
        "Second branch"
    );

    assert_eq!(
        second
            .resolve_folder_sync(&id, &shared, FolderSyncResolution::UseLocal)
            .expect("explicitly choose local branch"),
        FolderSyncOutcome::Published { shared_revision: 4 }
    );
    assert_eq!(
        second
            .sync_to_folder(&id, &shared)
            .expect("verify resolved baseline"),
        FolderSyncOutcome::Unchanged { shared_revision: 4 }
    );
    let archive_bytes = fs::read(shared.join("waypoint-sync/waypoint-profile-main.json"))
        .expect("read shared archive");
    let archive: FolderSyncArchive = serde_json::from_slice(&archive_bytes).unwrap();
    assert_eq!(archive.profile.name, "Second branch");
}

#[test]
fn folder_sync_never_replaces_the_devices_installation_scope() {
    let directory = TestDirectory::new();
    let shared = directory.0.join("shared-scoped");
    let first = profile_store(&directory.0.join("scope-device-one"));
    let second = profile_store(&directory.0.join("scope-device-two"));
    fs::create_dir(&shared).expect("create shared folder");
    let id = ProfileId::new("shared-profile").expect("valid ID");
    let first_target = ProfileTarget::Installation {
        installation_id: "install-111111111111111111111111".to_owned(),
    };
    let second_target = ProfileTarget::Installation {
        installation_id: "install-222222222222222222222222".to_owned(),
    };
    let mut first_profile = profile("shared-profile", "Initial");
    first_profile.target = first_target;
    let mut second_profile = profile("shared-profile", "Initial");
    second_profile.target = second_target.clone();
    first.create(first_profile).expect("create first profile");
    second
        .create(second_profile)
        .expect("create second profile");
    first
        .sync_to_folder(&id, &shared)
        .expect("publish source profile");

    assert!(matches!(
        second
            .sync_to_folder(&id, &shared)
            .expect("report scope conflict"),
        FolderSyncOutcome::Conflict { .. }
    ));
    assert_eq!(
        second.get(&id).expect("scope remains local").0.target,
        second_target
    );
    second
        .resolve_folder_sync(&id, &shared, FolderSyncResolution::UseShared)
        .expect("adopt shared content within local scope");
    assert_eq!(
        second.get(&id).expect("scope remains local").0.target,
        second_target
    );
    assert_eq!(
        second
            .sync_to_folder(&id, &shared)
            .expect("verify synchronized scope"),
        FolderSyncOutcome::Unchanged { shared_revision: 2 }
    );
}

#[test]
fn folder_sync_rejects_symlinked_selected_directories_and_corrupt_shared_files() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store
        .create(profile("main", "Main"))
        .expect("create profile");
    let selected = directory.0.join("selected");
    fs::create_dir(&selected).expect("create selected folder");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let alias = directory.0.join("selected-alias");
        symlink(&selected, &alias).expect("create selected folder symlink");
        assert!(matches!(
            store.sync_to_folder(&id, alias),
            Err(ProfileStoreError::UnsafeSyncPath(_))
        ));
    }

    store
        .sync_to_folder(&id, &selected)
        .expect("publish profile");
    let remote = selected.join("waypoint-sync/waypoint-profile-main.json");
    fs::write(&remote, b"not a profile archive").expect("corrupt shared archive");
    assert!(matches!(
        store.sync_to_folder(&id, &selected),
        Err(ProfileStoreError::Json(_))
    ));
    assert_eq!(fs::read(remote).unwrap(), b"not a profile archive");
}

#[test]
fn folder_sync_remote_deletion_keeps_the_last_shared_copy_and_requires_choice() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    let selected = directory.0.join("selected");
    fs::create_dir(&selected).expect("create selected folder");
    store
        .create(profile("main", "Shared base"))
        .expect("create profile");
    store
        .sync_to_folder(&id, &selected)
        .expect("publish profile");
    store.rename(&id, "Local edit", 1).expect("edit profile");
    let shared = selected.join("waypoint-sync/waypoint-profile-main.json");
    fs::remove_file(&shared).expect("simulate removed shared file");
    let abandoned =
        new_sync_archive(2, profile("main", "Abandoned branch")).expect("prepare orphan revision");
    write_shared_revision_snapshot(&selected.join("waypoint-sync"), &abandoned)
        .expect("retain orphan revision");

    let outcome = store
        .sync_to_folder(&id, &selected)
        .expect("report deletion conflict");
    let FolderSyncOutcome::Conflict {
        shared_revision: Some(1),
        shared_copy: Some(shared_copy),
        ..
    } = outcome
    else {
        panic!("expected a deletion conflict with the retained shared copy");
    };
    let shared_archive: ProfileArchive =
        serde_json::from_slice(&fs::read(shared_copy).unwrap()).unwrap();
    assert_eq!(shared_archive.profile.name, "Shared base");

    assert!(matches!(
        store.resolve_folder_sync(&id, &selected, FolderSyncResolution::UseShared),
        Err(ProfileStoreError::InvalidResolution(_))
    ));
    assert_eq!(
        store
            .resolve_folder_sync(&id, &selected, FolderSyncResolution::UseLocal)
            .expect("explicitly republish local edit"),
        FolderSyncOutcome::Published { shared_revision: 3 }
    );
}

#[test]
fn initial_folder_sync_inspects_saved_branches_before_publishing() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    let selected = directory.0.join("selected");
    fs::create_dir(&selected).expect("create selected folder");
    let sync_directory = selected.join("waypoint-sync");
    fs::create_dir(&sync_directory).expect("create sync storage");
    store
        .create(profile("main", "Local choice"))
        .expect("create profile");
    let abandoned =
        new_sync_archive(1, profile("main", "Saved branch")).expect("prepare candidate");
    write_shared_revision_snapshot(&sync_directory, &abandoned)
        .expect("retain candidate before first sync");

    assert!(matches!(
        store
            .sync_to_folder(&id, &selected)
            .expect("detect saved branch"),
        FolderSyncOutcome::Conflict {
            shared_revision: None,
            ..
        }
    ));
    assert_eq!(
        store
            .resolve_folder_sync(&id, &selected, FolderSyncResolution::UseLocal)
            .expect("publish chosen local branch above candidate"),
        FolderSyncOutcome::Published { shared_revision: 2 }
    );
}

#[test]
fn folder_sync_detects_and_supersedes_an_uncommitted_future_revision() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    let selected = directory.0.join("selected");
    fs::create_dir(&selected).expect("create selected folder");
    store
        .create(profile("main", "Base"))
        .expect("create profile");
    store.sync_to_folder(&id, &selected).expect("publish base");
    store
        .rename(&id, "Local choice", 1)
        .expect("edit local profile");

    let abandoned = new_sync_archive(2, profile("main", "Abandoned branch"))
        .expect("prepare interrupted candidate");
    write_shared_revision_snapshot(&selected.join("waypoint-sync"), &abandoned)
        .expect("retain interrupted candidate");

    let outcome = store
        .sync_to_folder(&id, &selected)
        .expect("detect pending candidate");
    assert!(matches!(
        outcome,
        FolderSyncOutcome::Conflict {
            shared_revision: Some(1),
            ..
        }
    ));
    assert_eq!(
        store
            .resolve_folder_sync(&id, &selected, FolderSyncResolution::UseLocal)
            .expect("choose local branch and advance past candidate"),
        FolderSyncOutcome::Published { shared_revision: 3 }
    );
    assert_eq!(
        store
            .sync_to_folder(&id, &selected)
            .expect("confirm resolved head"),
        FolderSyncOutcome::Unchanged { shared_revision: 3 }
    );
    let remote = selected.join("waypoint-sync/waypoint-profile-main.json");
    let archive: FolderSyncArchive = serde_json::from_slice(&fs::read(remote).unwrap()).unwrap();
    assert_eq!(archive.profile.name, "Local choice");
}

#[test]
fn two_device_folder_sync_converges_without_target_ping_pong() {
    let directory = TestDirectory::new();
    let shared = directory.0.join("shared-two-devices");
    let device_a = profile_store(&directory.0.join("device-a"));
    let device_b = profile_store(&directory.0.join("device-b"));
    fs::create_dir(&shared).expect("create shared folder");

    let id = ProfileId::new("shared-profile").expect("valid ID");
    let target_a = ProfileTarget::Installation {
        installation_id: "install-aaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
    };
    let target_b = ProfileTarget::Installation {
        installation_id: "install-bbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
    };
    let mut profile_a = profile("shared-profile", "Initial");
    profile_a.target = target_a.clone();
    let mut profile_b = profile("shared-profile", "Initial");
    profile_b.target = target_b.clone();
    device_a.create(profile_a).expect("create profile on A");
    device_b.create(profile_b).expect("create profile on B");

    assert_eq!(
        device_a.sync_to_folder(&id, &shared).expect("A publishes"),
        FolderSyncOutcome::Published { shared_revision: 1 }
    );
    assert!(matches!(
        device_b
            .sync_to_folder(&id, &shared)
            .expect("B reviews initial cross-device scope"),
        FolderSyncOutcome::Conflict { .. }
    ));
    assert_eq!(
        device_b
            .resolve_folder_sync(&id, &shared, FolderSyncResolution::UseShared)
            .expect("B adopts shared content"),
        FolderSyncOutcome::Published { shared_revision: 2 }
    );
    assert_eq!(
        device_b
            .sync_to_folder(&id, &shared)
            .expect("B stays converged"),
        FolderSyncOutcome::Unchanged { shared_revision: 2 }
    );
    // Device A must converge cleanly without bouncing into a target conflict.
    assert_eq!(
        device_a
            .sync_to_folder(&id, &shared)
            .expect("A converges without ping-pong"),
        FolderSyncOutcome::Unchanged { shared_revision: 2 }
    );
    assert_eq!(device_a.get(&id).expect("A profile").0.target, target_a);
    assert_eq!(device_b.get(&id).expect("B profile").0.target, target_b);

    // Subsequent edits propagate in both directions while keeping local targets.
    let (_, rev_a) = device_a.get(&id).expect("read A");
    device_a.rename(&id, "Edited on A", rev_a).expect("edit A");
    assert_eq!(
        device_a
            .sync_to_folder(&id, &shared)
            .expect("A publishes edit"),
        FolderSyncOutcome::Published { shared_revision: 3 }
    );
    assert!(matches!(
        device_b
            .sync_to_folder(&id, &shared)
            .expect("B pulls edit from A"),
        FolderSyncOutcome::Pulled {
            shared_revision: 3,
            ..
        }
    ));
    let (loaded_b, rev_b) = device_b.get(&id).expect("read B after pull");
    assert_eq!(loaded_b.name, "Edited on A");
    assert_eq!(loaded_b.target, target_b);

    device_b.rename(&id, "Edited on B", rev_b).expect("edit B");
    assert_eq!(
        device_b
            .sync_to_folder(&id, &shared)
            .expect("B publishes edit"),
        FolderSyncOutcome::Published { shared_revision: 4 }
    );
    assert!(matches!(
        device_a
            .sync_to_folder(&id, &shared)
            .expect("A pulls edit from B"),
        FolderSyncOutcome::Pulled {
            shared_revision: 4,
            ..
        }
    ));
    let (loaded_a, _) = device_a.get(&id).expect("read A after pull");
    assert_eq!(loaded_a.name, "Edited on B");
    assert_eq!(loaded_a.target, target_a);
}

#[test]
fn stale_sync_lock_is_reclaimed_while_fresh_lock_blocks_concurrent_sync() {
    let directory = TestDirectory::new();
    let store = store(&directory);
    let id = ProfileId::new("main").expect("valid ID");
    store
        .create(profile("main", "Main"))
        .expect("create profile");
    let selected = directory.0.join("selected");
    let sync_dir = selected.join("waypoint-sync");
    fs::create_dir_all(&sync_dir).expect("create sync folder");
    let lock_path = sync_dir.join(".waypoint-profile-main.lock");

    // Fresh lock (current timestamp) must return SyncBusy.
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_secs();
    fs::write(&lock_path, format!("99999:{now_secs}\n")).expect("write fresh lock");
    assert!(matches!(
        store.sync_to_folder(&id, &selected),
        Err(ProfileStoreError::SyncBusy(_))
    ));

    // Stale lock (> 5 minutes old) must be reclaimed automatically.
    let stale_secs = now_secs.saturating_sub(600);
    fs::write(&lock_path, format!("99999:{stale_secs}\n")).expect("write stale lock");
    assert_eq!(
        store
            .sync_to_folder(&id, &selected)
            .expect("reclaim stale lock and publish"),
        FolderSyncOutcome::Published { shared_revision: 1 }
    );
}
