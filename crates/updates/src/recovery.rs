//! Offline access to previously staged releases. Receipts never supply paths.

use std::{
    cmp::Ordering as CmpOrdering,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use waypoint_domain::{fs_atomic, sha256_eq, validate_sha256};

use super::{
    MAX_UPDATE_ASSET_BYTES, StagedUpdate, UpdateError, digest_file, expected_asset_name,
    parse_nightly_run, parse_stable_tag, validate_target,
};

const MAX_RECEIPT_BYTES: u64 = 4096;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema_version: u32,
    tag: String,
    platform_target: String,
    size_bytes: u64,
    sha256: String,
}

fn valid_tag(tag: &str) -> bool {
    tag.len() <= 80 && (parse_stable_tag(tag).is_some() || parse_nightly_run(tag).is_some())
}

pub(super) fn package_path(root: &Path, target: &str, tag: &str) -> Result<PathBuf, UpdateError> {
    if !valid_tag(tag) {
        return Err(UpdateError::InvalidRelease);
    }
    let (_, extension) = expected_asset_name(target)?
        .rsplit_once('.')
        .ok_or(UpdateError::InvalidTarget)?;
    Ok(root.join(format!("waypoint-update-{target}-{tag}.{extension}")))
}

pub(super) fn temporary_path(path: &Path) -> PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let serial = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".pending-{}-{now}-{serial}", std::process::id()))
}

pub(super) fn publish_receipt(staged: StagedUpdate) -> Result<StagedUpdate, UpdateError> {
    let receipt = Receipt {
        schema_version: 1,
        tag: staged.tag.clone(),
        platform_target: staged.platform_target.clone(),
        size_bytes: staged.size_bytes,
        sha256: staged.sha256.clone(),
    };
    let bytes = serde_json::to_vec(&receipt)?;
    let path = staged.path.with_extension("receipt.json");
    fs_atomic::write_atomic(&path, &bytes)?;
    Ok(staged)
}

fn checked_root(root: &Path) -> Result<PathBuf, UpdateError> {
    let metadata = fs::symlink_metadata(root)?;
    if !fs_atomic::is_non_symlink_directory(&metadata) {
        return Err(UpdateError::UnsafeStagingPath);
    }
    Ok(fs::canonicalize(root)?)
}

/// List candidate versions without hashing large files. Revalidate the selected
/// version with recover_staged_update before presenting a path for handoff.
pub fn staged_update_tags(root: &Path, target: &str) -> Result<Vec<String>, UpdateError> {
    validate_target(target)?;
    let root = match checked_root(root) {
        Err(UpdateError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(vec![]);
        }
        result => result?,
    };
    let prefix = format!("waypoint-update-{target}-");
    let mut tags = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(tag) = name
            .to_str()
            .and_then(|name| name.strip_prefix(&prefix))
            .and_then(|name| name.strip_suffix(".receipt.json"))
            .filter(|tag| valid_tag(tag))
        else {
            continue;
        };
        if entry.file_type()?.is_file()
            && fs::symlink_metadata(package_path(&root, target, tag)?)
                .is_ok_and(|m| fs_atomic::is_non_symlink_regular_file(&m))
        {
            tags.push(tag.to_owned());
        }
    }
    tags.sort_unstable_by(|left, right| compare_tags_newest_first(left, right));
    Ok(tags)
}

fn compare_tags_newest_first(left: &str, right: &str) -> CmpOrdering {
    match (parse_stable_tag(left), parse_stable_tag(right)) {
        (Some(left_ver), Some(right_ver)) => right_ver.cmp(&left_ver).then_with(|| right.cmp(left)),
        (Some(_), None) => CmpOrdering::Less,
        (None, Some(_)) => CmpOrdering::Greater,
        (None, None) => match (parse_nightly_run(left), parse_nightly_run(right)) {
            (Some(left_run), Some(right_run)) => {
                right_run.cmp(&left_run).then_with(|| right.cmp(left))
            }
            (Some(_), None) => CmpOrdering::Less,
            (None, Some(_)) => CmpOrdering::Greater,
            (None, None) => right.cmp(left),
        },
    }
}

/// Recheck a retained package offline. This is an integrity check against a
/// local receipt, never authorization to execute an unsigned application.
pub fn recover_staged_update(
    root: &Path,
    target: &str,
    tag: &str,
) -> Result<StagedUpdate, UpdateError> {
    let path = package_path(&checked_root(root)?, target, tag)?;
    let receipt_path = path.with_extension("receipt.json");
    let metadata = fs::symlink_metadata(&receipt_path)?;
    if !fs_atomic::is_non_symlink_regular_file(&metadata) || metadata.len() > MAX_RECEIPT_BYTES {
        return Err(UpdateError::UnsafeStagingPath);
    }
    let mut bytes = Vec::new();
    fs_atomic::open_regular_file_nofollow(&receipt_path)?
        .take(MAX_RECEIPT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(UpdateError::InvalidRelease);
    }
    let receipt: Receipt = serde_json::from_slice(&bytes)?;
    if receipt.schema_version != 1
        || receipt.tag != tag
        || receipt.platform_target != target
        || !(1..=MAX_UPDATE_ASSET_BYTES).contains(&receipt.size_bytes)
        || validate_sha256(&receipt.sha256).is_err()
    {
        return Err(UpdateError::InvalidRelease);
    }
    let metadata = fs::symlink_metadata(&path)?;
    if !fs_atomic::is_non_symlink_regular_file(&metadata)
        || metadata.len() != receipt.size_bytes
        || !sha256_eq(&digest_file(&path, receipt.size_bytes)?, &receipt.sha256)
    {
        return Err(UpdateError::IntegrityMismatch);
    }
    Ok(StagedUpdate {
        tag: receipt.tag,
        platform_target: receipt.platform_target,
        path,
        size_bytes: receipt.size_bytes,
        sha256: receipt.sha256,
    })
}
