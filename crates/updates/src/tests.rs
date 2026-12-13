use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temporary_directory(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "waypoint-update-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    ))
}

fn available_linux_update(path: &Path, bytes: &[u8]) -> AvailableUpdate {
    AvailableUpdate {
        tag: "v1.2.0".to_owned(),
        version: Some(SemanticVersion::parse("1.2.0").expect("valid test version")),
        channel: UpdateChannel::Stable,
        release_notes: String::new(),
        published_at: "2026-02-01T00:00:00Z".to_owned(),
        asset: UpdateAsset {
            name: "Waypoint-linux-x86_64.AppImage".to_owned(),
            download_url: Url::parse(
                "https://github.com/user01816362/Waypoint/releases/download/v1.2.0/Waypoint-linux-x86_64.AppImage",
            )
            .expect("valid test URL"),
            size_bytes: bytes.len() as u64,
            sha256: digest_file(path, MAX_UPDATE_ASSET_BYTES).expect("hash test file"),
        },
    }
}

fn asset(name: &str) -> String {
    format!(
        "{{\"name\":\"{name}\",\"browser_download_url\":\"https://github.com/user01816362/Waypoint/releases/download/v1.2.0/{name}\",\"size\":12,\"digest\":\"sha256:{}\",\"state\":\"uploaded\"}}",
        "ab".repeat(32)
    )
}

#[test]
fn stable_check_selects_newest_matching_platform_asset_and_rejects_other_channels() {
    let older_name = "Waypoint-linux-x86_64.AppImage";
    let current_name = "Waypoint-linux-x86_64.AppImage";
    let body = format!(
        "[{{\"tag_name\":\"v1.1.0\",\"body\":\"old\",\"prerelease\":false,\"draft\":false,\"published_at\":\"2026-01-01T00:00:00Z\",\"assets\":[{}]}},{{\"tag_name\":\"v1.2.0\",\"body\":\"new\",\"prerelease\":false,\"draft\":false,\"published_at\":\"2026-02-01T00:00:00Z\",\"assets\":[{}]}},{{\"tag_name\":\"nightly-300-abcdef0\",\"body\":\"nightly\",\"prerelease\":true,\"draft\":false,\"published_at\":\"2026-03-01T00:00:00Z\",\"assets\":[{}]}}]",
        asset(older_name),
        asset(current_name),
        asset("Waypoint-linux-x86_64.AppImage")
    );
    let update = UpdateChecker::select_from_json(
        body.as_bytes(),
        UpdateChannel::Stable,
        "1.0.0",
        None,
        "linux-x86_64",
    )
    .expect("select stable update")
    .expect("newer stable release");
    assert_eq!(update.tag, "v1.2.0");
    assert_eq!(update.asset.name, current_name);
    assert_eq!(update.channel, UpdateChannel::Stable);
}

#[test]
fn nightly_updates_require_explicit_channel_and_newer_run_number() {
    let name = "Waypoint-linux-x86_64.AppImage";
    let body = format!(
        "[{{\"tag_name\":\"nightly-301-abcdef1\",\"body\":\"nightly\",\"prerelease\":true,\"draft\":false,\"published_at\":\"2026-03-02T00:00:00Z\",\"assets\":[{}]}}]",
        asset(name).replace("/v1.2.0/", "/nightly-301-abcdef1/")
    );
    let update = UpdateChecker::select_from_json(
        body.as_bytes(),
        UpdateChannel::Nightly,
        "0.1.0",
        Some(300),
        "linux-x86_64",
    )
    .expect("select nightly")
    .expect("new nightly run");
    assert_eq!(update.tag, "nightly-301-abcdef1");
    assert!(
        UpdateChecker::select_from_json(
            body.as_bytes(),
            UpdateChannel::Nightly,
            "0.1.0",
            Some(301),
            "linux-x86_64"
        )
        .expect("no newer nightly")
        .is_none()
    );
}

#[test]
fn release_asset_requires_github_url_and_sha256_metadata() {
    let name = "Waypoint-linux-x86_64.AppImage";
    let mut body = format!(
        "[{{\"tag_name\":\"v1.2.0\",\"body\":\"release\",\"prerelease\":false,\"draft\":false,\"published_at\":\"2026-02-01T00:00:00Z\",\"assets\":[{}]}}]",
        asset(name)
    );
    body = body.replace("https://github.com/", "https://evil.example/");
    assert!(matches!(
        UpdateChecker::select_from_json(
            body.as_bytes(),
            UpdateChannel::Stable,
            "1.0.0",
            None,
            "linux-x86_64"
        ),
        Err(UpdateError::InvalidRelease)
    ));
}

#[test]
fn existing_staged_update_is_reused_only_after_size_and_digest_verification() {
    let root = temporary_directory("reuse");
    fs::create_dir_all(&root).expect("create staging directory");
    let path = root.join("waypoint-update-linux-x86_64-v1.2.0.AppImage");
    let bytes = b"verified appimage bytes";
    fs::write(&path, bytes).expect("write staged package");
    let update = available_linux_update(&path, bytes);

    let reused = reuse_verified_staged(&path, &update, "linux-x86_64")
        .expect("verify existing package")
        .expect("reuse existing package");
    assert_eq!(reused.path, path);
    assert_eq!(reused.size_bytes, bytes.len() as u64);
    assert_eq!(reused.sha256, update.asset.sha256);

    fs::write(&path, b"modified package").expect("modify staged package");
    assert!(matches!(
        reuse_verified_staged(&path, &update, "linux-x86_64"),
        Err(UpdateError::IntegrityMismatch)
    ));
    assert!(
        reuse_or_quarantine_staged(&path, &update, "linux-x86_64")
            .expect("quarantine invalid staged package")
            .is_none()
    );
    assert!(!path.exists());
    let rejected_directories = fs::read_dir(&root)
        .expect("read staging directory")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .collect::<Vec<_>>();
    assert_eq!(rejected_directories.len(), 1);
    assert!(
        rejected_directories[0]
            .path()
            .join(path.file_name().unwrap())
            .is_file()
    );
    fs::remove_dir_all(root).expect("remove test staging directory");
}

#[cfg(unix)]
#[test]
fn invalid_staged_symlink_is_quarantined_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let root = temporary_directory("symlink");
    fs::create_dir_all(&root).expect("create staging directory");
    let target = root.join("user-file");
    let bytes = b"user-owned target bytes";
    fs::write(&target, bytes).expect("write target file");
    let path = root.join("waypoint-update-linux-x86_64-v1.2.0.AppImage");
    symlink(&target, &path).expect("create staged path symlink");
    let update = available_linux_update(&target, bytes);

    assert!(
        reuse_or_quarantine_staged(&path, &update, "linux-x86_64")
            .expect("quarantine staged symlink")
            .is_none()
    );
    assert!(!path.exists());
    assert_eq!(fs::read(&target).expect("read untouched target"), bytes);
    let rejected = fs::read_dir(&root)
        .expect("read staging directory")
        .filter_map(Result::ok)
        .find(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .expect("find quarantined entry directory");
    assert!(
        rejected
            .path()
            .join(path.file_name().unwrap())
            .symlink_metadata()
            .expect("inspect quarantined symlink")
            .file_type()
            .is_symlink()
    );
    fs::remove_dir_all(root).expect("remove test staging directory");
}
