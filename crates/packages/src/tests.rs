use super::*;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

fn temp_dir(name: &str) -> PathBuf {
    let unique = new_operation_id();
    let path = std::env::temp_dir().join(format!("waypoint-{name}-{unique}"));
    fs::create_dir(&path).expect("create temporary test directory");
    path
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let cursor = Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(cursor);
    for (name, contents) in entries {
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        writer.start_file(*name, options).expect("start zip entry");
        writer.write_all(contents).expect("write zip entry");
    }
    writer.finish().expect("finish zip archive").into_inner()
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    fs::write(path, make_zip(entries)).expect("write archive");
}

fn identity() -> (PackageId, Version) {
    (
        PackageId::new("sample-mod").expect("valid package ID"),
        Version::new("1.2.0+build.3").expect("valid version"),
    )
}

#[test]
fn local_metadata_is_optional_and_conflicts_do_not_invent_versions() {
    let root = temp_dir("metadata");
    let path = root.join("bundle.zip");
    let read = || local_suggestions(&path, &PackageStore::review_archive(&path).expect("review"));
    let manifest = br#"{"name":"Example","FullName":"Studio-Example","version_number":"1.2.3","author":"Studio","dependencies":["Base-1"]}"#;
    write_zip(&path, &[("Example/manifest.json", manifest)]);
    let info = read();
    assert_eq!(info.package_id, "studio-example");
    assert_eq!(info.version, "1.2.3");
    assert!(info.details.contains("Base-1"));
    write_zip(
        &path,
        &[("a/manifest.json", manifest), ("b/manifest.json", manifest)],
    );
    assert_eq!(read().package_id, "bundle");
    assert!(read().version.is_empty());
    write_zip(
        &path,
        &[("manifest.json", br#"{"version":"1","version_number":"2"}"#)],
    );
    assert!(read().version.is_empty());
    write_zip(&path, &[("manifest.json", b"invalid json")]);
    assert!(read().version.is_empty());
    fs::remove_dir_all(root).expect("clean fixture");
}

#[test]
fn loose_libraries_are_copied_only_after_matching_review() {
    for name in ["mod.DLL", "mod.dylib", "mod.so"] {
        let root = temp_dir("local-library");
        let path = root.join(name);
        fs::write(&path, b"original").expect("local package fixture");
        let store = PackageStore::open(root.join("managed")).expect("local package fixture");
        let preview = PackageStore::review_archive(&path).expect("local package fixture");
        let (id, version) = identity();
        fs::write(&path, b"modified").expect("local package fixture");
        assert!(
            store
                .stage_archive(&path, &preview, id.clone(), version.clone())
                .is_err()
        );
        fs::write(&path, b"original").expect("local package fixture");
        let staged = store
            .stage_archive(&path, &preview, id, version)
            .expect("local package fixture");
        let package = store.commit(staged).expect("local package fixture");
        assert_eq!(
            fs::read(package.installed_directory.join(name)).expect("local package fixture"),
            b"original"
        );
        assert!(path.is_file());
        fs::remove_dir_all(root).expect("local package fixture");
    }
}

#[test]
fn review_stage_commit_and_uninstall_are_ownership_limited() {
    let root = temp_dir("package-store");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("Assets/mod.json", b"{\"enabled\":true}")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review safe archive");
    assert_eq!(preview.entries.len(), 1);
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    let staged = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage reviewed archive");
    let committed = store.commit(staged).expect("commit immutable version");
    assert!(
        committed
            .installed_directory
            .join("Assets/mod.json")
            .is_file()
    );
    let result = store
        .uninstall(&package_id, &version)
        .expect("uninstall owned files");
    assert_eq!(result.removed_files, 1);
    assert!(!committed.installed_directory.exists());
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn catalog_cannot_replace_a_different_local_package_with_the_same_id_and_version() {
    let root = temp_dir("catalog-local-collision");
    let store = PackageStore::open(root.join("managed")).unwrap();
    let local = root.join("local.zip");
    write_zip(&local, &[("mod.json", b"local")]);
    let review = PackageStore::review_archive(&local).unwrap();
    let (id, version) = identity();
    let first = store
        .stage_archive(&local, &review, id.clone(), version.clone())
        .unwrap();
    let installed = store.commit(first).unwrap();
    let archive = make_zip(&[("mod.json", b"catalog")]);
    let staged = store
        .stage_catalog_download(
            id,
            version,
            archive.len() as u64,
            &sha256_hex(&archive),
            |writer| writer.write_all(&archive),
        )
        .unwrap();
    let staging = store.root.join(".staging").join(&staged.operation_id);
    assert!(matches!(
        store.commit_or_reuse(staged),
        Err(PackageError::AlreadyInstalled)
    ));
    assert!(!staging.exists());
    assert_eq!(
        fs::read(installed.installed_directory.join("mod.json")).unwrap(),
        b"local"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn identical_immutable_versions_can_be_reused_across_profiles() {
    let root = temp_dir("package-reuse");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("Assets/mod.json", b"{\"enabled\":true}")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review archive");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();

    let first = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage first version");
    let first_commit = store.commit(first).expect("commit first version");
    let second = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage second copy");
    let (second_commit, reused) = store
        .commit_or_reuse(second)
        .expect("reuse identical immutable version");

    assert!(reused);
    assert_eq!(
        second_commit.installed_directory,
        first_commit.installed_directory
    );
    assert!(!second_commit.cleanup_pending);
    store
        .uninstall(&package_id, &version)
        .expect("remove test package");
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn discard_staged_removes_only_the_uncommitted_operation() {
    let root = temp_dir("discard-staged");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("Assets/mod.json", b"{}")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review archive");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    let staged = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage package");

    assert_eq!(
        store
            .pending_operations()
            .expect("list staging operations")
            .len(),
        1
    );
    let mut operation_ids = store.pending_operations().expect("list staging operations");
    let operation_id = operation_ids.remove(0);
    let mut summaries = store
        .pending_operation_summaries()
        .expect("list recovery summaries");
    let summary = summaries.remove(0);
    assert_eq!(summary.reason_code.as_deref(), Some("incomplete-staging"));
    let recovery = store
        .preview_pending_operation(&operation_id)
        .expect("preview incomplete package staging");
    assert_eq!(recovery.kind, "incomplete-staging");
    assert_eq!(recovery.package_id.as_ref(), Some(&package_id));
    assert_eq!(recovery.affected_files, vec!["Assets/mod.json".to_owned()]);
    assert!(!recovery.can_restore);
    store
        .discard_staged(staged)
        .expect("discard staged package");
    assert!(
        store
            .pending_operations()
            .expect("list staging operations")
            .is_empty()
    );
    assert!(!store.package_directory(&package_id, &version).exists());
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn catalog_download_streams_into_staging_and_is_extractable() {
    let root = temp_dir("catalog-stream");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let archive = make_zip(&[("Assets/mod.json", b"{\"enabled\":true}")]);
    let expected_sha256 = sha256_hex(&archive);
    let (package_id, version) = identity();

    let staged = store
        .stage_catalog_download(
            package_id.clone(),
            version.clone(),
            archive.len() as u64,
            &expected_sha256,
            |writer| writer.write_all(&archive),
        )
        .expect("stream and stage reviewed catalog package");

    assert_eq!(staged.package_id, package_id);
    assert_eq!(staged.version, version);
    assert_eq!(staged.manifest.files.len(), 1);
    assert_eq!(staged.manifest.files[0].relative_path, "Assets/mod.json");
    assert!(
        store
            .root
            .join(".staging")
            .join(&staged.operation_id)
            .join("payload/Assets/mod.json")
            .is_file()
    );
    assert!(
        !store
            .root
            .join(".staging")
            .join(&staged.operation_id)
            .join("source.zip")
            .exists()
    );

    store
        .discard_staged(staged)
        .expect("discard staged package");
    assert!(
        store
            .pending_operations()
            .expect("list remaining operations")
            .is_empty()
    );
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn catalog_download_rejects_size_or_digest_mismatch_and_cleans_staging() {
    let root = temp_dir("catalog-integrity");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let archive = make_zip(&[("mod.json", b"safe")]);
    let expected_sha256 = sha256_hex(&archive);
    let (package_id, version) = identity();

    let too_short = store.stage_catalog_download(
        package_id.clone(),
        version.clone(),
        archive.len() as u64 - 1,
        &expected_sha256,
        |writer| writer.write_all(&archive),
    );
    assert!(matches!(too_short, Err(PackageError::DownloadFailed(_))));
    assert!(
        store
            .pending_operations()
            .expect("read staging after size rejection")
            .is_empty()
    );

    let wrong_digest = "0".repeat(64);
    let rejected = store.stage_catalog_download(
        package_id,
        version,
        archive.len() as u64,
        &wrong_digest,
        |writer| writer.write_all(&archive),
    );
    assert!(matches!(rejected, Err(PackageError::IntegrityMismatch)));
    assert!(
        store
            .pending_operations()
            .expect("read staging after digest rejection")
            .is_empty()
    );
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn recovery_preview_allows_restore_only_for_verified_interrupted_uninstall() {
    let root = temp_dir("preview-uninstall");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("mod.json", b"original")]);
    let archive = PackageStore::review_archive(&archive_path).expect("review archive");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    let staged = store
        .stage_archive(&archive_path, &archive, package_id.clone(), version.clone())
        .expect("stage package");
    let committed = store.commit(staged).expect("commit package");

    let operation_id = "uninstall-test-1";
    let operation_path = store.root.join(".staging").join(operation_id);
    fs::rename(&committed.installed_directory, &operation_path)
        .expect("simulate interrupted uninstall move");
    let mut summaries = store
        .pending_operation_summaries()
        .expect("list recovery summaries");
    let summary = summaries.remove(0);
    assert_eq!(summary.kind, "interrupted-uninstall");
    assert!(summary.can_restore);
    assert_eq!(
        summary.reason_code.as_deref(),
        Some("verification-required")
    );
    let preview = store
        .preview_pending_operation(operation_id)
        .expect("preview interrupted uninstall");
    assert_eq!(preview.kind, "interrupted-uninstall");
    assert_eq!(preview.package_id.as_ref(), Some(&package_id));
    assert!(preview.can_restore);
    assert_eq!(preview.affected_files, vec!["mod.json".to_owned()]);

    store
        .restore_pending_uninstall(operation_id)
        .expect("restore verified package");
    assert!(store.package_directory(&package_id, &version).is_dir());
    assert!(store.pending_operations().expect("list pending").is_empty());
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn archive_change_after_review_is_rejected_and_staging_is_cleaned() {
    let root = temp_dir("review-change");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("mod.json", b"first")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review archive");
    write_zip(&archive_path, &[("mod.json", b"changed")]);
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    assert!(matches!(
        store.stage_archive(&archive_path, &preview, package_id, version),
        Err(PackageError::IntegrityMismatch)
    ));
    assert!(
        store
            .pending_operations()
            .expect("read pending state")
            .is_empty()
    );
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn traversal_and_windows_path_entries_are_rejected_before_extraction() {
    let root = temp_dir("unsafe-path");
    let archive_path = root.join("bad.zip");
    write_zip(&archive_path, &[("../escape.txt", b"unsafe")]);
    assert!(matches!(
        PackageStore::review_archive(&archive_path),
        Err(PackageError::InvalidArchive(_))
    ));
    write_zip(&archive_path, &[("C:/outside.txt", b"unsafe")]);
    assert!(matches!(
        PackageStore::review_archive(&archive_path),
        Err(PackageError::InvalidArchive(_))
    ));
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn file_and_directory_path_collisions_are_rejected_in_either_archive_order() {
    let root = temp_dir("path-collision");
    let archive_path = root.join("collision.zip");
    for entries in [
        vec![("node", b"file".as_slice()), ("node/child.txt", b"child")],
        vec![("node/child.txt", b"child".as_slice()), ("node", b"file")],
    ] {
        write_zip(&archive_path, &entries);
        assert!(matches!(
            PackageStore::review_archive(&archive_path),
            Err(PackageError::InvalidArchive(_))
        ));
    }
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn modified_owned_file_is_preserved_on_uninstall() {
    let root = temp_dir("modified-file");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("mod.json", b"original")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review archive");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    let staged = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage archive");
    let committed = store.commit(staged).expect("commit package");
    fs::write(committed.installed_directory.join("mod.json"), b"user edit")
        .expect("change owned file");
    assert!(matches!(
        store.uninstall(&package_id, &version),
        Err(PackageError::ModifiedOwnedFiles(_))
    ));
    assert!(committed.installed_directory.join("mod.json").exists());
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn interrupted_uninstall_can_restore_the_complete_owned_tree() {
    let root = temp_dir("restore-uninstall");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("mod.json", b"original")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review archive");
    let store_root = root.join("managed");
    let store = PackageStore::open(&store_root).expect("open store");
    let (package_id, version) = identity();
    let staged = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage archive");
    let committed = store.commit(staged).expect("commit package");
    let operation_id = format!("uninstall-{}", new_operation_id());
    let pending = store_root.join(".staging").join(&operation_id);
    fs::rename(&committed.installed_directory, &pending).expect("quarantine uninstall");

    assert_eq!(
        store
            .pending_operations()
            .expect("list recovery operations"),
        vec![operation_id.clone()]
    );
    store
        .restore_pending_uninstall(&operation_id)
        .expect("restore intact package");
    assert!(committed.installed_directory.join("mod.json").is_file());
    assert!(
        store
            .pending_operations()
            .expect("list remaining recovery operations")
            .is_empty()
    );
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn pending_operations_ignores_benign_os_metadata_files_in_staging() {
    let root = temp_dir("staging-metadata-files");
    let store_root = root.join("managed");
    let store = PackageStore::open(&store_root).expect("open store");
    fs::write(store_root.join(".staging/.DS_Store"), b"finder").expect("write .DS_Store");
    fs::write(store_root.join(".staging/Thumbs.db"), b"explorer").expect("write Thumbs.db");
    fs::write(store_root.join(".staging/desktop.ini"), b"shell").expect("write desktop.ini");

    assert!(
        store
            .pending_operations()
            .expect("ignore OS metadata files")
            .is_empty()
    );
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn local_suggestions_normalizes_punctuation_in_names_and_filenames() {
    let root = temp_dir("punctuation-suggestions");
    let path = root.join("Cool Mod! (v2).zip");
    write_zip(&path, &[("mod.json", b"{}")]);
    let preview = PackageStore::review_archive(&path).expect("review archive");
    let suggestions = local_suggestions(&path, &preview);
    assert_eq!(suggestions.package_id, "cool-mod-v2");
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn zip_preflight_rejects_mismatched_central_directory_offset() {
    let root = temp_dir("zip-offset-mismatch");
    let path = root.join("decoy.zip");
    let mut bytes = make_zip(&[("mod.json", b"safe payload")]);
    // Corrupt EOCD central-directory offset (bytes [len-6..len-2] for comment_len == 0)
    // so it points to offset 0 instead of the actual central directory.
    let eocd_start = bytes.len() - 22;
    assert_eq!(
        &bytes[eocd_start..eocd_start + 4],
        &[0x50, 0x4b, 0x05, 0x06]
    );
    bytes[eocd_start + 16..eocd_start + 20].copy_from_slice(&0_u32.to_le_bytes());
    fs::write(&path, &bytes).expect("write tampered zip");

    assert!(matches!(
        PackageStore::review_archive(&path),
        Err(PackageError::InvalidArchive(_))
    ));
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn uninstall_reports_missing_owned_file_as_modified() {
    let root = temp_dir("missing-owned-file");
    let archive_path = root.join("mod.zip");
    write_zip(&archive_path, &[("mod.json", b"original")]);
    let preview = PackageStore::review_archive(&archive_path).expect("review archive");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    let staged = store
        .stage_archive(&archive_path, &preview, package_id.clone(), version.clone())
        .expect("stage archive");
    let committed = store.commit(staged).expect("commit package");
    fs::remove_file(committed.installed_directory.join("mod.json")).expect("remove owned file");

    assert!(matches!(
        store.uninstall(&package_id, &version),
        Err(PackageError::ModifiedOwnedFiles(files)) if files == vec!["mod.json".to_owned()]
    ));
    fs::remove_dir_all(root).expect("clean test data");
}
