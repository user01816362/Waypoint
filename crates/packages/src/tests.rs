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

#[test]
fn profile_file_conflicts_detects_case_folded_overlaps_and_identical_content() {
    let root = temp_dir("file-conflicts");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let version = Version::new("1.0.0").expect("valid version");

    let mod_a = PackageId::new("mod-a").expect("valid id");
    let mod_b = PackageId::new("mod-b").expect("valid id");
    let missing_mod = PackageId::new("missing-mod").expect("valid id");

    let zip_a = root.join("mod-a.zip");
    write_zip(
        &zip_a,
        &[
            ("Assets/Texture.png", b"texture-v1"),
            ("Shared/Common.txt", b"same-bytes"),
            ("OnlyA/info.txt", b"a"),
        ],
    );
    let zip_b = root.join("mod-b.zip");
    write_zip(
        &zip_b,
        &[
            ("assets/texture.png", b"texture-v2"),
            ("Shared/Common.txt", b"same-bytes"),
            ("OnlyB/info.txt", b"b"),
        ],
    );

    for (id, zip_path) in [(&mod_a, &zip_a), (&mod_b, &zip_b)] {
        let preview = PackageStore::review_archive(zip_path).expect("review");
        let staged = store
            .stage_archive(zip_path, &preview, id.clone(), version.clone())
            .expect("stage");
        store.commit(staged).expect("commit");
    }

    store
        .verify_installed_package(&mod_a, &version)
        .expect("mod-a intact");
    assert!(
        store
            .verify_installed_package(&missing_mod, &version)
            .is_err()
    );

    let conflicts = store.profile_file_conflicts(&[
        (mod_a.clone(), version.clone()),
        (missing_mod, version.clone()),
        (mod_b.clone(), version.clone()),
    ]);
    assert_eq!(conflicts.len(), 2);
    assert_eq!(conflicts[0].relative_path, "Assets/Texture.png");
    assert_eq!(conflicts[0].packages, vec![mod_a.clone(), mod_b.clone()]);
    assert_eq!(conflicts[0].winning_package_id, mod_b);
    assert!(!conflicts[0].identical_content);

    assert_eq!(conflicts[1].relative_path, "Shared/Common.txt");
    assert_eq!(conflicts[1].packages, vec![mod_a.clone(), mod_b.clone()]);
    assert_eq!(conflicts[1].winning_package_id, mod_b);
    assert!(conflicts[1].identical_content);

    let installed_dir = store.package_directory(&mod_a, &version);
    fs::write(installed_dir.join("OnlyA/info.txt"), b"tampered").expect("tamper");
    assert!(store.verify_installed_package(&mod_a, &version).is_err());

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn cfg_ini_parser_and_lossless_editor_preserve_comments_crlf_and_validate_types() {
    let original = concat!(
        "## Settings file was created by plugin Example v1.0.0\r\n",
        "\r\n",
        "[General]\r\n",
        "\r\n",
        "## Enable the overlay.\r\n",
        "# Setting type: Boolean\r\n",
        "# Default value: true\r\n",
        "Enabled = true\r\n",
        "\r\n",
        "## Movement multiplier.\r\n",
        "# Setting type: Single\r\n",
        "# Default value: 1.5\r\n",
        "# Acceptable values: Range from 0.5 to 5.0\r\n",
        "Speed = 1.5\r\n",
        "\r\n",
        "## Difficulty preset.\r\n",
        "# Setting type: Difficulty\r\n",
        "# Default value: Normal\r\n",
        "# Acceptable values: Easy, Normal, Hard\r\n",
        "Mode = Normal\r\n",
        "\r\n",
        "[Untouched]\r\n",
        "; Keep this INI comment byte-for-byte\r\n",
        "RetryCount=3\r\n",
    );

    let parsed = parse_cfg_ini("BepInEx/config/example.cfg", original).expect("parse cfg");
    assert_eq!(parsed.format, "cfg");
    assert_eq!(parsed.entries.len(), 4);
    assert_eq!(parsed.entries[0].value_kind, ConfigValueKind::Boolean);
    assert_eq!(parsed.entries[0].default_value.as_deref(), Some("true"));
    assert_eq!(parsed.entries[1].value_kind, ConfigValueKind::Float);
    assert_eq!(parsed.entries[1].min_value, Some(0.5));
    assert_eq!(parsed.entries[1].max_value, Some(5.0));
    assert_eq!(parsed.entries[2].value_kind, ConfigValueKind::Enum);
    assert_eq!(
        parsed.entries[2].acceptable_values,
        vec!["Easy", "Normal", "Hard"]
    );
    assert_eq!(parsed.entries[3].value_kind, ConfigValueKind::Integer);

    let mut edits = BTreeMap::new();
    edits.insert("General::Enabled".to_owned(), "false".to_owned());
    edits.insert("General::Speed".to_owned(), "2.25".to_owned());
    edits.insert("General::Mode".to_owned(), "Hard".to_owned());
    let updated = apply_cfg_ini_edits(original, &edits).expect("apply valid edits");

    assert!(updated.contains("Enabled = false\r\n"));
    assert!(updated.contains("Speed = 2.25\r\n"));
    assert!(updated.contains("Mode = Hard\r\n"));
    let header_line = "## Settings file was created by plugin Example v1.0.0\r\n";
    let untouched_block = "; Keep this INI comment byte-for-byte\r\nRetryCount=3\r\n";
    assert!(updated.contains(header_line));
    assert!(updated.contains(untouched_block));

    let mut bad_bool = BTreeMap::new();
    bad_bool.insert("General::Enabled".to_owned(), "yes".to_owned());
    assert!(apply_cfg_ini_edits(original, &bad_bool).is_err());

    let mut out_of_range = BTreeMap::new();
    out_of_range.insert("General::Speed".to_owned(), "9.5".to_owned());
    assert!(apply_cfg_ini_edits(original, &out_of_range).is_err());

    let mut bad_enum = BTreeMap::new();
    bad_enum.insert("General::Mode".to_owned(), "Nightmare".to_owned());
    assert!(apply_cfg_ini_edits(original, &bad_enum).is_err());

    let mut line_injection = BTreeMap::new();
    line_injection.insert(
        "General::Mode".to_owned(),
        "Hard\nInjected = true".to_owned(),
    );
    assert!(apply_cfg_ini_edits(original, &line_injection).is_err());

    let root = temp_dir("package-cfg-files");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let archive = root.join("cfg-mod.zip");
    write_zip(
        &archive,
        &[
            ("BepInEx/config/mod.cfg", original.as_bytes()),
            ("settings.ini", b"[UI]\nScale = 2\n"),
            ("readme.txt", b"ignored"),
        ],
    );
    let (package_id, version) = identity();
    let review = PackageStore::review_archive(&archive).expect("review");
    let staged = store
        .stage_archive(&archive, &review, package_id.clone(), version.clone())
        .expect("stage");
    store.commit(staged).expect("commit");

    let listed = store
        .list_package_config_files(&package_id, &version)
        .expect("list config files");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].relative_path, "BepInEx/config/mod.cfg");
    assert_eq!(listed[1].relative_path, "settings.ini");
    assert_eq!(listed[1].format, "ini");
    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn deployment_engine_applies_verifies_restores_and_recovers_interrupted_transactions() {
    let root = temp_dir("deploy-engine");
    let target = root.join("game");
    let rollback = root.join("rollback");
    let sources = root.join("sources");
    fs::create_dir_all(target.join("Data")).expect("create target");
    fs::create_dir_all(&sources).expect("create sources");

    let vanilla_bytes = b"vanilla-assembly";
    fs::write(target.join("Data/existing.dll"), vanilla_bytes).expect("write vanilla file");

    let replacement_bytes = b"modded-assembly";
    let replacement_src = sources.join("existing.dll");
    fs::write(&replacement_src, replacement_bytes).expect("write replacement source");

    let added_bytes = b"brand-new-plugin";
    let added_src = sources.join("plugin.dll");
    fs::write(&added_src, added_bytes).expect("write added source");

    let user_cfg_bytes = b"default=1";
    let user_cfg_src = sources.join("user.cfg");
    fs::write(&user_cfg_src, user_cfg_bytes).expect("write cfg source");

    // Protected prefix must be rejected before mutating target_root.
    let protected_plan = DeploymentPlan {
        operation_id: "deploy-protected".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: vec!["Saves".to_owned()],
        files: vec![DeploymentFile {
            relative_path: "saves/slot1.dat".to_owned(),
            source_path: added_src.clone(),
            expected_sha256: sha256_hex(added_bytes),
            size_bytes: added_bytes.len() as u64,
        }],
    };
    assert!(DeploymentEngine::apply(&protected_plan).is_err());
    assert!(!target.join("saves/slot1.dat").exists());

    // Source digest mismatch must be rejected before mutating target_root.
    let bad_hash_plan = DeploymentPlan {
        operation_id: "deploy-bad-hash".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: Vec::new(),
        files: vec![DeploymentFile {
            relative_path: "BepInEx/plugins/plugin.dll".to_owned(),
            source_path: added_src.clone(),
            expected_sha256: "0".repeat(64),
            size_bytes: added_bytes.len() as u64,
        }],
    };
    assert!(matches!(
        DeploymentEngine::apply(&bad_hash_plan),
        Err(PackageError::IntegrityMismatch)
    ));

    let plan = DeploymentPlan {
        operation_id: "deploy-1".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: vec!["Saves".to_owned()],
        files: vec![
            DeploymentFile {
                relative_path: "Data/existing.dll".to_owned(),
                source_path: replacement_src.clone(),
                expected_sha256: sha256_hex(replacement_bytes),
                size_bytes: replacement_bytes.len() as u64,
            },
            DeploymentFile {
                relative_path: "BepInEx/plugins/plugin.dll".to_owned(),
                source_path: added_src.clone(),
                expected_sha256: sha256_hex(added_bytes),
                size_bytes: added_bytes.len() as u64,
            },
            DeploymentFile {
                relative_path: "BepInEx/config/user.cfg".to_owned(),
                source_path: user_cfg_src,
                expected_sha256: sha256_hex(user_cfg_bytes),
                size_bytes: user_cfg_bytes.len() as u64,
            },
        ],
    };

    let journal = DeploymentEngine::apply(&plan).expect("apply deployment plan");
    assert_eq!(journal.phase, DeploymentPhase::Committed);
    assert_eq!(journal.backups.len(), 1);
    assert_eq!(
        fs::read(target.join("Data/existing.dll")).expect("read deployed"),
        replacement_bytes
    );

    let verified = DeploymentEngine::verify(&target, &rollback).expect("verify deployed");
    assert!(verified.intact);
    assert!(verified.missing_files.is_empty());
    assert!(verified.modified_files.is_empty());
    assert!(verified.missing_backups.is_empty());

    // Simulate user editing a deployed config file after deployment.
    fs::write(target.join("BepInEx/config/user.cfg"), b"default=99").expect("user edit");
    let modified_check = DeploymentEngine::verify(&target, &rollback).expect("verify modified");
    assert!(!modified_check.intact);
    assert_eq!(
        modified_check.modified_files,
        vec!["BepInEx/config/user.cfg".to_owned()]
    );

    let outcome = DeploymentEngine::restore_vanilla(&target, &rollback).expect("restore vanilla");
    assert_eq!(
        outcome.removed_files,
        vec!["BepInEx/plugins/plugin.dll".to_owned()]
    );
    assert_eq!(
        outcome.restored_backups,
        vec!["Data/existing.dll".to_owned()]
    );
    assert_eq!(
        outcome.preserved_modified_files,
        vec!["BepInEx/config/user.cfg".to_owned()]
    );
    assert_eq!(
        fs::read(target.join("Data/existing.dll")).expect("read restored vanilla"),
        vanilla_bytes
    );
    assert!(!target.join("BepInEx/plugins/plugin.dll").exists());
    assert!(!target.join("BepInEx/plugins").exists());
    assert_eq!(
        fs::read(target.join("BepInEx/config/user.cfg")).expect("user edit preserved"),
        b"default=99"
    );

    // Simulate an interrupted Deploying transaction and verify crash recovery.
    let rollback_interrupted = root.join("rollback-interrupted");
    let plan2 = DeploymentPlan {
        operation_id: "deploy-2".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback_interrupted.clone(),
        protected_prefixes: Vec::new(),
        files: vec![
            DeploymentFile {
                relative_path: "Data/existing.dll".to_owned(),
                source_path: replacement_src,
                expected_sha256: sha256_hex(replacement_bytes),
                size_bytes: replacement_bytes.len() as u64,
            },
            DeploymentFile {
                relative_path: "TempMod/extra.dll".to_owned(),
                source_path: added_src,
                expected_sha256: sha256_hex(added_bytes),
                size_bytes: added_bytes.len() as u64,
            },
        ],
    };
    let mut interrupted_journal = DeploymentEngine::apply(&plan2).expect("apply second plan");
    interrupted_journal.phase = DeploymentPhase::Deploying;
    fs::write(
        rollback_interrupted.join("journal.json"),
        serde_json::to_vec_pretty(&interrupted_journal).expect("serialize journal"),
    )
    .expect("simulate interrupted journal");

    let recovered = DeploymentEngine::recover_interrupted(&target, &rollback_interrupted)
        .expect("recover interrupted");
    assert_eq!(
        recovered.restored_backups,
        vec!["Data/existing.dll".to_owned()]
    );
    assert_eq!(
        recovered.removed_files,
        vec!["TempMod/extra.dll".to_owned()]
    );
    assert_eq!(
        fs::read(target.join("Data/existing.dll")).expect("vanilla restored"),
        vanilla_bytes
    );
    assert!(!target.join("TempMod").exists());

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn cfg_ini_handles_case_insensitive_bools_bare_cr_brackets_and_typed_acceptable_values() {
    let bare_cr = concat!(
        "[General]\r",
        "# Setting type: Boolean\r",
        "Enabled = True\r",
        "# Setting type: Int32\r",
        "# Acceptable values: 30, 60, 120\r",
        "FpsLimit = 60\r",
        "[BracketKey] = [BracketVal]\r",
    );

    let parsed = parse_cfg_ini("demo.cfg", bare_cr).expect("parse bare CR cfg");
    assert!(!parsed.raw_text.contains('\r'));
    assert_eq!(parsed.entries.len(), 3);
    assert_eq!(parsed.entries[0].key, "Enabled");
    assert_eq!(parsed.entries[0].value_kind, ConfigValueKind::Boolean);
    assert_eq!(parsed.entries[1].key, "FpsLimit");
    assert_eq!(parsed.entries[1].value_kind, ConfigValueKind::Integer);
    let expected_fps = vec!["30", "60", "120"];
    assert_eq!(parsed.entries[1].acceptable_values, expected_fps);
    assert_eq!(parsed.entries[2].section, "General");
    assert_eq!(parsed.entries[2].key, "[BracketKey]");
    assert_eq!(parsed.entries[2].value, "[BracketVal]");

    let mut valid_edits = BTreeMap::new();
    valid_edits.insert("General::Enabled".to_owned(), "FALSE".to_owned());
    valid_edits.insert("General::FpsLimit".to_owned(), "120".to_owned());
    let updated = apply_cfg_ini_edits(bare_cr, &valid_edits).expect("apply valid edits");
    assert!(!updated.contains('\r'));
    assert!(updated.contains("Enabled = FALSE\n"));
    assert!(updated.contains("FpsLimit = 120\n"));
    assert!(updated.contains("[BracketKey] = [BracketVal]\n"));

    let mut bad_fps = BTreeMap::new();
    bad_fps.insert("General::FpsLimit".to_owned(), "45".to_owned());
    assert!(apply_cfg_ini_edits(bare_cr, &bad_fps).is_err());
}

#[cfg(unix)]
#[test]
fn deployment_rollback_rejects_intermediate_symlink_during_directory_cleanup() {
    use std::os::unix::fs::symlink;

    let root = temp_dir("deploy-symlink-cleanup");
    let target = root.join("game");
    let rollback = root.join("rollback");
    let sources = root.join("sources");
    let outside = root.join("outside");
    let outside_plugins = outside.join("plugins");
    fs::create_dir_all(&target).expect("create target");
    fs::create_dir_all(&sources).expect("create sources");
    fs::create_dir_all(&outside_plugins).expect("create outside dir");

    let payload = b"plugin-bytes";
    let src = sources.join("plugin.dll");
    fs::write(&src, payload).expect("write source");

    let plan = DeploymentPlan {
        operation_id: "deploy-symlink-test".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: Vec::new(),
        files: vec![DeploymentFile {
            relative_path: "BepInEx/plugins/plugin.dll".to_owned(),
            source_path: src,
            expected_sha256: sha256_hex(payload),
            size_bytes: payload.len() as u64,
        }],
    };
    let mut journal = DeploymentEngine::apply(&plan).expect("apply plan");
    assert!(target.join("BepInEx/plugins/plugin.dll").is_file());

    // Replace BepInEx inside target_root with a symlink pointing outside target_root.
    fs::remove_dir_all(target.join("BepInEx")).expect("remove real dir");
    symlink(&outside, target.join("BepInEx")).expect("create intermediate symlink");

    // Simulate an interrupted journal with no deployed files so directory cleanup runs directly.
    journal.phase = DeploymentPhase::Deploying;
    journal.deployed_files.clear();
    let bytes = serde_json::to_vec_pretty(&journal).expect("encode journal");
    fs::write(rollback.join("journal.json"), bytes).expect("write journal");

    let result = DeploymentEngine::recover_interrupted(&target, &rollback);
    assert!(matches!(result, Err(PackageError::InvalidStorePath)));
    assert!(outside_plugins.is_dir());

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn streaming_deployment_and_rollback_handle_multi_chunk_payloads() {
    let root = temp_dir("deploy-streaming");
    let target = root.join("game");
    let rollback = root.join("rollback");
    let sources = root.join("sources");
    fs::create_dir_all(target.join("Data")).expect("create target");
    fs::create_dir_all(&sources).expect("create sources");

    // Exceeds the 64 KiB streaming buffer so multiple read/write chunks run.
    let vanilla_large = vec![b'V'; 196 * 1024 + 37];
    let modded_large = vec![b'M'; 210 * 1024 + 19];
    fs::write(target.join("Data/big.pak"), &vanilla_large).expect("write large vanilla");
    let modded_src = sources.join("big.pak");
    fs::write(&modded_src, &modded_large).expect("write large modded");

    let plan = DeploymentPlan {
        operation_id: "deploy-stream-1".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: Vec::new(),
        files: vec![DeploymentFile {
            relative_path: "Data/big.pak".to_owned(),
            source_path: modded_src,
            expected_sha256: sha256_hex(&modded_large),
            size_bytes: modded_large.len() as u64,
        }],
    };
    let journal = DeploymentEngine::apply(&plan).expect("stream deploy");
    assert_eq!(journal.phase, DeploymentPhase::Committed);
    assert_eq!(
        fs::read(target.join("Data/big.pak")).expect("read deployed"),
        modded_large
    );

    let verified = DeploymentEngine::verify(&target, &rollback).expect("verify deployed");
    assert!(verified.intact);

    let restored = DeploymentEngine::restore_vanilla(&target, &rollback).expect("stream restore");
    assert_eq!(restored.restored_backups, vec!["Data/big.pak".to_owned()]);
    assert_eq!(
        fs::read(target.join("Data/big.pak")).expect("read restored"),
        vanilla_large
    );

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn list_installed_versions_and_verified_deployment_entries_reflect_store_contents() {
    let root = temp_dir("store-inventory");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let alpha = PackageId::new("alpha-mod").expect("valid id");
    let beta = PackageId::new("beta-mod").expect("valid id");
    let v1 = Version::new("1.0.0").expect("valid version");
    let v2 = Version::new("2.0.0").expect("valid version");

    let zip_b = root.join("beta.zip");
    write_zip(&zip_b, &[("BepInEx/plugins/beta.dll", b"beta-payload")]);
    let zip_a2 = root.join("alpha-2.zip");
    write_zip(
        &zip_a2,
        &[
            ("BepInEx/plugins/alpha.dll", b"alpha-v2"),
            ("BepInEx/config/alpha.cfg", b"[General]\nEnabled = true\n"),
        ],
    );
    let zip_a1 = root.join("alpha-1.zip");
    write_zip(&zip_a1, &[("BepInEx/plugins/alpha.dll", b"alpha-v1")]);

    for (id, ver, path) in [
        (&beta, &v1, &zip_b),
        (&alpha, &v2, &zip_a2),
        (&alpha, &v1, &zip_a1),
    ] {
        let review = PackageStore::review_archive(path).expect("review");
        let staged = store
            .stage_archive(path, &review, id.clone(), ver.clone())
            .expect("stage");
        store.commit(staged).expect("commit");
    }

    // Hidden directories and OS metadata files are skipped.
    fs::create_dir_all(store.root.join(".hidden-cache")).expect("create hidden dir");

    let inventory = store.list_installed_versions().expect("list versions");
    assert_eq!(inventory.len(), 3);
    assert_eq!(inventory[0].package_id, alpha);
    assert_eq!(inventory[0].version, v1);
    assert_eq!(inventory[0].file_count, 1);
    assert_eq!(inventory[0].total_bytes, 8);
    assert_eq!(inventory[1].package_id, alpha);
    assert_eq!(inventory[1].version, v2);
    assert_eq!(inventory[1].file_count, 2);
    assert_eq!(inventory[1].total_bytes, 8 + 25);
    assert_eq!(inventory[2].package_id, beta);
    assert_eq!(inventory[2].version, v1);

    let entries = store
        .verified_deployment_entries(&alpha, &v2)
        .expect("verified deployment entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].relative_path, "BepInEx/config/alpha.cfg");
    assert_eq!(entries[1].relative_path, "BepInEx/plugins/alpha.dll");
    assert!(entries.iter().all(|entry| entry.source_path.is_file()));
    assert!(
        entries
            .iter()
            .all(|entry| !entry.relative_path.eq_ignore_ascii_case(OWNERSHIP_FILE))
    );

    // Tampering with an owned file causes verified_deployment_entries to fail.
    fs::write(
        store
            .package_directory(&alpha, &v2)
            .join("BepInEx/plugins/alpha.dll"),
        b"tampered",
    )
    .expect("tamper");
    assert!(store.verified_deployment_entries(&alpha, &v2).is_err());

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn stage_catalog_download_with_optional_sha256_enforces_bounds_and_validation() {
    let root = temp_dir("optional-sha256");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let (package_id, version) = identity();
    let archive = make_zip(&[("BepInEx/plugins/mod.dll", b"payload-bytes")]);
    let expected_sha256 = sha256_hex(&archive);

    // Succeeds without a pre-download SHA-256 while still computing per-file digests.
    let staged_none = store
        .stage_catalog_download_with_optional_sha256(
            &package_id,
            &version,
            archive.len() as u64,
            None,
            Cursor::new(&archive),
        )
        .expect("stage without expected sha256");
    assert_eq!(staged_none.manifest.files.len(), 1);
    assert_eq!(
        staged_none.manifest.files[0].sha256,
        sha256_hex(b"payload-bytes")
    );
    store.discard_staged(staged_none).expect("discard staged");

    // Still enforces exact archive byte count when SHA-256 is omitted.
    assert!(matches!(
        store.stage_catalog_download_with_optional_sha256(
            &package_id,
            &version,
            archive.len() as u64 + 1,
            None,
            Cursor::new(&archive),
        ),
        Err(PackageError::IntegrityMismatch)
    ));
    assert!(matches!(
        store.stage_catalog_download_with_optional_sha256(
            &package_id,
            &version,
            archive.len() as u64 - 1,
            None,
            Cursor::new(&archive),
        ),
        Err(PackageError::DownloadFailed(_))
    ));

    // Rejects traversal archives even when SHA-256 is omitted.
    let bad_zip = make_zip(&[("../escape.dll", b"nope")]);
    assert!(matches!(
        store.stage_catalog_download_with_optional_sha256(
            &package_id,
            &version,
            bad_zip.len() as u64,
            None,
            Cursor::new(&bad_zip),
        ),
        Err(PackageError::InvalidArchive(_))
    ));

    // Enforces matching SHA-256 when provided.
    let staged_some = store
        .stage_catalog_download_with_optional_sha256(
            &package_id,
            &version,
            archive.len() as u64,
            Some(&expected_sha256),
            Cursor::new(&archive),
        )
        .expect("stage with matching sha256");
    store.discard_staged(staged_some).expect("discard staged");

    let wrong = "f".repeat(64);
    assert!(matches!(
        store.stage_catalog_download_with_optional_sha256(
            &package_id,
            &version,
            archive.len() as u64,
            Some(&wrong),
            Cursor::new(&archive),
        ),
        Err(PackageError::IntegrityMismatch)
    ));

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn installation_config_discovery_and_atomic_write_enforce_bounds_and_allowlist() {
    let root = temp_dir("install-configs");
    let install = root.join("game");
    fs::create_dir_all(install.join("BepInEx/config/nested/sub/deep")).expect("create nested");
    fs::create_dir_all(install.join("UserData")).expect("create userdata");

    // Valid configs within depth 3.
    fs::write(
        install.join("BepInEx/config/alpha.cfg"),
        "[General]\nEnabled = true\n",
    )
    .expect("write alpha");
    fs::write(
        install.join("BepInEx/config/nested/beta.ini"),
        "[Audio]\nVolume = 80\n",
    )
    .expect("write beta");
    // Depth 4 relative to BepInEx/config should not be traversed.
    fs::create_dir_all(install.join("BepInEx/config/d1/d2/d3/d4")).expect("create deep dir");
    fs::write(
        install.join("BepInEx/config/d1/d2/d3/d4/too_deep.cfg"),
        "[Deep]\nKey = 1\n",
    )
    .expect("write deep");
    // Non-UTF-8, oversized, and non-cfg files are skipped gracefully.
    let bad_utf8 = install.join("UserData/invalid_utf8.cfg");
    fs::write(bad_utf8, [0xff, 0xfe, 0xfd]).expect("write bin");
    fs::write(
        install.join("UserData/oversized.cfg"),
        vec![b'a'; waypoint_domain::MAX_MOD_CONFIG_BYTES + 16],
    )
    .expect("write oversized");
    fs::write(install.join("UserData/notes.txt"), b"ignored").expect("write txt");
    fs::write(install.join("UserData/gamma.cfg"), "[UI]\nScale = 1.5\n").expect("write gamma");

    let listed = list_directory_config_files(&install, ALLOWED_INSTALLATION_CONFIG_DIRS, 128)
        .expect("list live configs");
    let paths: Vec<&str> = listed
        .iter()
        .map(|item| item.relative_path.as_str())
        .collect();
    assert_eq!(
        paths,
        vec![
            "BepInEx/config/alpha.cfg",
            "BepInEx/config/nested/beta.ini",
            "UserData/gamma.cfg",
        ]
    );

    let limited = list_directory_config_files(&install, ALLOWED_INSTALLATION_CONFIG_DIRS, 1)
        .expect("respect limit");
    assert_eq!(limited.len(), 1);

    // Atomic write succeeds for allowed config dirs and creates missing subdirectories.
    write_installation_config_file(
        &install,
        "config/mod_settings.ini",
        "[Graphics]\nVSync = false\n",
    )
    .expect("write allowed config");
    assert_eq!(
        fs::read_to_string(install.join("config/mod_settings.ini")).expect("read written"),
        "[Graphics]\nVSync = false\n"
    );

    // Reject disallowed directories, extensions, traversal, and null bytes.
    let write_cfg = |rel, text| write_installation_config_file(&install, rel, text);
    assert!(write_cfg("Saves/slot1.cfg", "[S]\nA = 1\n").is_err());
    assert!(write_cfg("config_evil/bad.cfg", "[S]\nA = 1\n").is_err());
    assert!(write_cfg("BepInEx/config/evil.dll", "nope").is_err());
    assert!(write_cfg("BepInEx/config/../escape.cfg", "[S]\nA = 1\n").is_err());
    assert!(write_cfg("BepInEx/config/null.cfg", "a = \0").is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = root.join("outside.cfg");
        fs::write(&outside, "[Out]\nA = 1\n").expect("write outside");
        symlink(&outside, install.join("UserData/link.cfg")).expect("create file symlink");
        assert!(write_cfg("UserData/link.cfg", "[Out]\nA = 2\n").is_err());
        // Listing skips symlinked config files safely.
        let after_link =
            list_directory_config_files(&install, &["UserData"], 128).expect("list skips symlink");
        assert_eq!(after_link.len(), 1);
        assert_eq!(after_link[0].relative_path, "UserData/gamma.cfg");
    }

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn reused_rollback_dir_clears_stale_vanilla_and_override_subdirectories() {
    let root = temp_dir("deploy-reuse-rollback");
    let target = root.join("game");
    let rollback = root.join("rollback");
    let sources = root.join("sources");
    fs::create_dir_all(target.join("Data")).expect("create target");
    fs::create_dir_all(&sources).expect("create sources");

    let vanilla_v1 = b"vanilla-file";
    fs::write(target.join("Data/item"), vanilla_v1).expect("write vanilla v1");
    let mod_v1 = b"modded-v1";
    let src_v1 = sources.join("v1.bin");
    fs::write(&src_v1, mod_v1).expect("write v1 source");

    let plan1 = DeploymentPlan {
        operation_id: "deploy-reuse-1".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: Vec::new(),
        files: vec![DeploymentFile {
            relative_path: "Data/item".to_owned(),
            source_path: src_v1,
            expected_sha256: sha256_hex(mod_v1),
            size_bytes: mod_v1.len() as u64,
        }],
    };
    DeploymentEngine::apply(&plan1).expect("apply first deployment");
    DeploymentEngine::restore_vanilla(&target, &rollback).expect("restore first deployment");

    // Simulate leftover stale files in vanilla/ and overrides/ from a prior run,
    // including a file at vanilla/Data/item that would block creating a directory.
    fs::create_dir_all(rollback.join("vanilla/Data")).expect("create stale vanilla dir");
    fs::write(rollback.join("vanilla/Data/item"), b"stale-backup").expect("write stale backup");
    fs::create_dir_all(rollback.join("overrides")).expect("create stale overrides dir");
    fs::write(rollback.join("overrides/stale.cfg"), b"old=1").expect("write stale override");

    fs::remove_file(target.join("Data/item")).expect("remove old vanilla file");
    fs::create_dir_all(target.join("Data/item")).expect("create vanilla dir");
    let vanilla_v2 = b"nested-vanilla";
    fs::write(target.join("Data/item/nested.bin"), vanilla_v2).expect("write nested vanilla");

    let mod_v2 = b"nested-modded";
    let src_v2 = sources.join("v2.bin");
    fs::write(&src_v2, mod_v2).expect("write v2 source");

    let plan2 = DeploymentPlan {
        operation_id: "deploy-reuse-2".to_owned(),
        target_root: target.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes: Vec::new(),
        files: vec![DeploymentFile {
            relative_path: "Data/item/nested.bin".to_owned(),
            source_path: src_v2,
            expected_sha256: sha256_hex(mod_v2),
            size_bytes: mod_v2.len() as u64,
        }],
    };
    let journal2 = DeploymentEngine::apply(&plan2).expect("reapply into reused rollback dir");
    assert_eq!(journal2.phase, DeploymentPhase::Committed);
    assert!(!rollback.join("overrides/stale.cfg").exists());
    assert_eq!(
        fs::read(target.join("Data/item/nested.bin")).expect("read deployed v2"),
        mod_v2
    );

    DeploymentEngine::restore_vanilla(&target, &rollback).expect("restore second deployment");
    assert_eq!(
        fs::read(target.join("Data/item/nested.bin")).expect("read restored v2"),
        vanilla_v2
    );

    fs::remove_dir_all(root).expect("clean test data");
}

fn owned_fixture(paths: &[&str]) -> Vec<OwnedFile> {
    let digest = "a".repeat(64);
    paths
        .iter()
        .map(|path| OwnedFile {
            relative_path: (*path).to_owned(),
            size_bytes: 1,
            sha256: digest.clone(),
        })
        .collect()
}

#[test]
fn thunderstore_layout_maps_bepinex_pack_plugins_config_melonloader_and_verbatim() {
    let mod_id = PackageId::new("author-coolmod").expect("valid package ID");
    let reserved_id = PackageId::new("con").expect("valid package ID");

    // Non-Thunderstore archives stay verbatim.
    let verbatim_files = owned_fixture(&["plugins/sample.dll", "BepInEx/config/mod.cfg"]);
    let verbatim = PackageLayout::detect(&verbatim_files);
    assert_eq!(verbatim, PackageLayout::Verbatim);
    assert_eq!(
        verbatim.map_deploy_path(&mod_id, "plugins/sample.dll"),
        Some("plugins/sample.dll".to_owned())
    );
    assert_eq!(verbatim.map_deploy_path(&mod_id, OWNERSHIP_FILE), None);

    // BepInExPack and variant prefixes unwrap verbatim even without manifest.json.
    let pack_files = owned_fixture(&[
        "BepInExPack_Valheim/doorstop_config.ini",
        "BepInExPack_Valheim/BepInEx/core/BepInEx.dll",
        "BepInExPack/winhttp.dll",
    ]);
    let pack_layout = PackageLayout::detect(&pack_files);
    assert!(matches!(pack_layout, PackageLayout::Thunderstore { .. }));
    assert_eq!(
        pack_layout.map_deploy_path(&mod_id, "BepInExPack_Valheim/doorstop_config.ini"),
        Some("doorstop_config.ini".to_owned())
    );
    assert_eq!(
        pack_layout.map_deploy_path(&mod_id, "BepInExPack_Valheim/BepInEx/core/BepInEx.dll"),
        Some("BepInEx/core/BepInEx.dll".to_owned())
    );
    assert_eq!(
        pack_layout.map_deploy_path(&mod_id, "BepInExPack/winhttp.dll"),
        Some("winhttp.dll".to_owned())
    );

    // Standard Thunderstore BepInEx package rules.
    let ts_files = owned_fixture(&[
        "manifest.json",
        "icon.png",
        "README.md",
        "CHANGELOG.md",
        "LICENSE",
        "LICENSE.md",
        "license.txt",
        "plugins/Mod.dll",
        "config/mod.cfg",
        "core/Preload.dll",
        "RootPlugin.dll",
        "Hook.mm.dll",
        "BepInEx/plugins/author-coolmod/AlreadyNested.dll",
        "BepInEx/patchers/Patch.dll",
        "BepInEx/core/CoreLib.dll",
        "BepInEx/config/explicit.cfg",
        "BepInEx/custom/data.bin",
        "BepInEx/top.txt",
    ]);
    let ts_layout = PackageLayout::detect(&ts_files);
    assert_eq!(
        ts_layout,
        PackageLayout::Thunderstore {
            has_bepinex_root: true,
            has_melonloader_root: false,
            has_melonloader_markers: false,
        }
    );
    for excluded in [
        "manifest.json",
        "icon.png",
        "README.md",
        "CHANGELOG.md",
        "LICENSE",
        "LICENSE.md",
        "license.txt",
    ] {
        assert_eq!(ts_layout.map_deploy_path(&mod_id, excluded), None);
    }
    let map_ts = |path| ts_layout.map_deploy_path(&mod_id, path);
    assert_eq!(
        map_ts("plugins/Mod.dll"),
        Some("BepInEx/plugins/author-coolmod/Mod.dll".to_owned())
    );
    assert_eq!(
        map_ts("config/mod.cfg"),
        Some("BepInEx/config/mod.cfg".to_owned())
    );
    assert_eq!(
        map_ts("core/Preload.dll"),
        Some("BepInEx/core/Preload.dll".to_owned())
    );
    assert_eq!(
        map_ts("RootPlugin.dll"),
        Some("BepInEx/plugins/author-coolmod/RootPlugin.dll".to_owned())
    );
    assert_eq!(
        ts_layout.map_deploy_path(&reserved_id, "RootPlugin.dll"),
        Some("BepInEx/plugins/pkg-con/RootPlugin.dll".to_owned())
    );
    assert_eq!(
        map_ts("Hook.mm.dll"),
        Some("BepInEx/monomod/author-coolmod/Hook.mm.dll".to_owned())
    );
    assert_eq!(
        map_ts("BepInEx/plugins/author-coolmod/AlreadyNested.dll"),
        Some("BepInEx/plugins/author-coolmod/AlreadyNested.dll".to_owned())
    );
    assert_eq!(
        map_ts("BepInEx/patchers/Patch.dll"),
        Some("BepInEx/patchers/author-coolmod/Patch.dll".to_owned())
    );
    assert_eq!(
        map_ts("BepInEx/core/CoreLib.dll"),
        Some("BepInEx/core/CoreLib.dll".to_owned())
    );
    assert_eq!(
        map_ts("BepInEx/config/explicit.cfg"),
        Some("BepInEx/config/explicit.cfg".to_owned())
    );
    assert_eq!(
        map_ts("BepInEx/custom/data.bin"),
        Some("BepInEx/custom/data.bin".to_owned())
    );
    assert_eq!(
        map_ts("BepInEx/top.txt"),
        Some("BepInEx/top.txt".to_owned())
    );

    // MelonLoader Thunderstore package rules.
    let ml_files = owned_fixture(&[
        "manifest.json",
        "MelonLoader/Dependencies/Support.dll",
        "Mods/Core.dll",
        "UserData/ModConfig.cfg",
        "Plugins/Boot.dll",
        "dobby.dll",
        "Helper.lib.dll",
        "Bridge.managed.dll",
        "Loose.dll",
    ]);
    let ml_layout = PackageLayout::detect(&ml_files);
    assert_eq!(
        ml_layout,
        PackageLayout::Thunderstore {
            has_bepinex_root: false,
            has_melonloader_root: true,
            has_melonloader_markers: true,
        }
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "Mods/Core.dll"),
        Some("Mods/Core.dll".to_owned())
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "UserData/ModConfig.cfg"),
        Some("UserData/ModConfig.cfg".to_owned())
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "Plugins/Boot.dll"),
        Some("Plugins/Boot.dll".to_owned())
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "dobby.dll"),
        Some("dobby.dll".to_owned())
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "Helper.lib.dll"),
        Some("UserLibs/Helper.lib.dll".to_owned())
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "Bridge.managed.dll"),
        Some("MelonLoader/Managed/Bridge.managed.dll".to_owned())
    );
    assert_eq!(
        ml_layout.map_deploy_path(&mod_id, "Loose.dll"),
        Some("Mods/Loose.dll".to_owned())
    );
}

#[test]
fn thunderstore_deploy_conflicts_and_configs_use_normalized_paths_without_false_conflicts() {
    let root = temp_dir("thunderstore-store-integration");
    let store = PackageStore::open(root.join("managed")).expect("open store");
    let version = Version::new("1.0.0").expect("valid version");
    let alpha = PackageId::new("author-alpha").expect("valid package ID");
    let beta = PackageId::new("author-beta").expect("valid package ID");
    let dup = PackageId::new("author-dup").expect("valid package ID");

    let zip_alpha = root.join("alpha.zip");
    write_zip(
        &zip_alpha,
        &[
            ("manifest.json", br#"{"name":"Alpha"}"#),
            ("icon.png", b"alpha-icon"),
            ("README.md", b"# Alpha"),
            ("Mod.dll", b"alpha-dll"),
            ("config/alpha.cfg", b"[General]\nEnabled = true\n"),
            ("config/shared.cfg", b"[Shared]\nMode = 1\n"),
        ],
    );
    let zip_beta = root.join("beta.zip");
    write_zip(
        &zip_beta,
        &[
            ("manifest.json", br#"{"name":"Beta"}"#),
            ("icon.png", b"beta-icon"),
            ("README.md", b"# Beta"),
            ("Mod.dll", b"beta-dll"),
            ("BepInEx/config/shared.cfg", b"[Shared]\nMode = 2\n"),
        ],
    );
    let zip_dup = root.join("dup.zip");
    write_zip(
        &zip_dup,
        &[
            ("manifest.json", br#"{"name":"Dup"}"#),
            ("plugins/Same.dll", b"one"),
            ("BepInEx/plugins/Same.dll", b"two"),
        ],
    );

    for (id, path) in [(&alpha, &zip_alpha), (&beta, &zip_beta), (&dup, &zip_dup)] {
        let review = PackageStore::review_archive(path).expect("review archive");
        let staged = store
            .stage_archive(path, &review, id.clone(), version.clone())
            .expect("stage archive");
        store.commit(staged).expect("commit archive");
    }

    let entries = store
        .verified_deployment_entries(&alpha, &version)
        .expect("verified deployment entries");
    let deploy_paths: Vec<&str> = entries
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect();
    assert_eq!(
        deploy_paths,
        vec![
            "BepInEx/config/alpha.cfg",
            "BepInEx/config/shared.cfg",
            "BepInEx/plugins/author-alpha/Mod.dll",
        ]
    );
    assert!(entries.iter().all(|entry| entry.source_path.is_file()));

    // No false conflicts on manifest.json, icon.png, README.md, or root Mod.dll.
    let load_order = [(alpha.clone(), version.clone()), (beta, version.clone())];
    let conflicts = store.profile_file_conflicts(&load_order);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].relative_path, "BepInEx/config/shared.cfg");
    assert!(!conflicts[0].identical_content);

    // Config listing uses mapped deploy paths and reads raw stored sources.
    let configs = store
        .list_package_config_files(&alpha, &version)
        .expect("list normalized config files");
    let config_paths: Vec<&str> = configs
        .iter()
        .map(|cfg| cfg.relative_path.as_str())
        .collect();
    assert_eq!(
        config_paths,
        vec!["BepInEx/config/alpha.cfg", "BepInEx/config/shared.cfg"]
    );

    // Intra-package mapped path collisions are rejected.
    assert!(matches!(
        store.verified_deployment_entries(&dup, &version),
        Err(PackageError::InvalidArchive(_))
    ));

    fs::remove_dir_all(root).expect("clean test data");
}

#[test]
fn userdata_mod_configs_deploy_and_sync_while_protected_saves_stay_blocked() {
    assert!(!is_protected_save_path("UserData/ModConfig.cfg"));
    assert!(!is_protected_save_path("BepInEx/config/saves.cfg"));
    assert!(!is_protected_save_path("UserData/saves_backup/mod.cfg"));
    assert!(is_protected_save_path("UserData/Saves/slot1.cfg"));
    assert!(is_protected_save_path("userdata/savedata/slot2.ini"));
    assert!(is_protected_save_path("UserData/Save/slot3.cfg"));
    assert!(is_protected_save_path("saves/slot1.dat"));
    assert!(is_protected_save_path("SaveData/world.sav"));

    let root = temp_dir("userdata-vs-saves");
    let install = root.join("game");
    let rollback = root.join("rollback");
    let sources = root.join("sources");
    fs::create_dir_all(install.join("UserData/Saves")).expect("create saves dir");
    fs::create_dir_all(install.join("UserData/SaveData")).expect("create savedata dir");
    fs::create_dir_all(install.join("saves")).expect("create root saves dir");
    fs::create_dir_all(&sources).expect("create sources dir");

    fs::write(
        install.join("UserData/ModConfig.cfg"),
        "[Mod]\nEnabled = true\n",
    )
    .expect("write mod cfg");
    fs::write(
        install.join("UserData/Saves/slot1.cfg"),
        "[Save]\nSlot = 1\n",
    )
    .expect("write save cfg");
    fs::write(
        install.join("UserData/SaveData/slot2.ini"),
        "[Save]\nSlot = 2\n",
    )
    .expect("write savedata ini");
    fs::write(install.join("saves/slot1.cfg"), "[Save]\nRoot = 1\n").expect("write save");

    let listed = list_directory_config_files(&install, ALLOWED_INSTALLATION_CONFIG_DIRS, 64)
        .expect("list allowed configs");
    let listed_paths: Vec<&str> = listed
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    assert_eq!(listed_paths, vec!["UserData/ModConfig.cfg"]);

    let write_cfg = |rel, text| write_installation_config_file(&install, rel, text);
    write_cfg("UserData/ModConfig.cfg", "[Mod]\nEnabled = false\n")
        .expect("sync UserData mod config");
    assert_eq!(
        fs::read_to_string(install.join("UserData/ModConfig.cfg")).expect("read synced config"),
        "[Mod]\nEnabled = false\n"
    );

    for blocked in [
        "UserData/Saves/slot1.cfg",
        "UserData/SaveData/slot2.ini",
        "saves/slot1.cfg",
    ] {
        assert!(matches!(
            write_cfg(blocked, "[Save]\nSlot = 9\n"),
            Err(PackageError::InvalidStorePath)
        ));
    }

    let protected_prefixes: Vec<String> = PROTECTED_SAVE_PREFIXES
        .iter()
        .map(|prefix| (*prefix).to_owned())
        .collect();
    let payload = b"[Mod]\nDeployed = true\n";
    let src = sources.join("mod.cfg");
    fs::write(&src, payload).expect("write source");

    for blocked in ["UserData/Saves/slot1.cfg", "saves/slot1.dat"] {
        let blocked_plan = DeploymentPlan {
            operation_id: "deploy-blocked-save".to_owned(),
            target_root: install.clone(),
            rollback_dir: rollback.clone(),
            protected_prefixes: protected_prefixes.clone(),
            files: vec![DeploymentFile {
                relative_path: blocked.to_owned(),
                source_path: src.clone(),
                expected_sha256: sha256_hex(payload),
                size_bytes: payload.len() as u64,
            }],
        };
        assert!(matches!(
            DeploymentEngine::apply(&blocked_plan),
            Err(PackageError::InvalidStorePath)
        ));
    }
    assert!(!install.join("saves/slot1.dat").exists());

    let allowed_plan = DeploymentPlan {
        operation_id: "deploy-userdata-mod".to_owned(),
        target_root: install.clone(),
        rollback_dir: rollback.clone(),
        protected_prefixes,
        files: vec![DeploymentFile {
            relative_path: "UserData/ModConfig.cfg".to_owned(),
            source_path: src,
            expected_sha256: sha256_hex(payload),
            size_bytes: payload.len() as u64,
        }],
    };
    let journal = DeploymentEngine::apply(&allowed_plan).expect("deploy UserData/ModConfig.cfg");
    assert_eq!(journal.phase, DeploymentPhase::Committed);
    assert_eq!(
        fs::read(install.join("UserData/ModConfig.cfg")).expect("read deployed cfg"),
        payload
    );

    let store = PackageStore::open(root.join("managed")).expect("open store");
    let ml_pkg = PackageId::new("author-melon").expect("valid package ID");
    let ml_ver = Version::new("1.0.0").expect("valid version");
    let ml_zip = root.join("melon.zip");
    write_zip(
        &ml_zip,
        &[
            ("manifest.json", br#"{"name":"Melon"}"#),
            ("UserData/ModConfig.cfg", b"[Mod]\nEnabled = true\n"),
            ("UserData/Saves/slot1.cfg", b"[Save]\nSlot = 1\n"),
        ],
    );
    let review = PackageStore::review_archive(&ml_zip).expect("review melon archive");
    let staged = store
        .stage_archive(&ml_zip, &review, ml_pkg.clone(), ml_ver.clone())
        .expect("stage melon archive");
    store.commit(staged).expect("commit melon archive");
    let pkg_configs = store
        .list_package_config_files(&ml_pkg, &ml_ver)
        .expect("list package config files");
    let pkg_config_paths: Vec<&str> = pkg_configs
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    assert_eq!(pkg_config_paths, vec!["UserData/ModConfig.cfg"]);

    fs::remove_dir_all(root).expect("clean test data");
}
