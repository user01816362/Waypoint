//! Release checks and integrity-verified update downloads from Waypoint Releases.
//!
//! This crate never installs or replaces the running application. Native,
//! platform-signed installer handoff is a separate OS integration boundary.

use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use semver::Version as SemanticVersion;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;
use waypoint_domain::validate_sha256;
use waypoint_network::{HttpsClient, NetworkError};
use waypoint_settings::UpdateChannel;

const RELEASES_URL: &str =
    "https://api.github.com/repos/user01816362/Waypoint/releases?per_page=100";
const MAX_RELEASES_JSON_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_UPDATE_ASSET_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_RELEASE_NOTES_BYTES: usize = 512 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const REDIRECT_HOSTS: &[&str] = &[
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

#[derive(Debug)]
pub enum UpdateError {
    Network(NetworkError),
    Json(serde_json::Error),
    InvalidVersion,
    InvalidTarget,
    InvalidRelease,
    PlatformAssetMissing,
    IntegrityRecordMissing,
    IntegrityMismatch,
    TooLarge { actual: u64, limit: u64 },
    Io(io::Error),
    UnsafeStagingPath,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(error) => write!(formatter, "update service is unavailable: {error}"),
            Self::Json(error) => write!(formatter, "update release metadata is invalid: {error}"),
            Self::InvalidVersion => formatter.write_str("installed Waypoint version is invalid"),
            Self::InvalidTarget => formatter.write_str("update platform target is invalid"),
            Self::InvalidRelease => formatter.write_str("update release metadata is invalid"),
            Self::PlatformAssetMissing => {
                formatter.write_str("update release has no package for this platform")
            }
            Self::IntegrityRecordMissing => {
                formatter.write_str("update package has no SHA-256 integrity record")
            }
            Self::IntegrityMismatch => {
                formatter.write_str("update package failed its SHA-256 integrity check")
            }
            Self::TooLarge { actual, limit } => {
                write!(formatter, "update data is {actual} bytes; limit is {limit}")
            }
            Self::Io(error) => write!(formatter, "update staging failed: {error}"),
            Self::UnsafeStagingPath => formatter.write_str("update staging directory is not safe"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<NetworkError> for UpdateError {
    fn from(error: NetworkError) -> Self {
        Self::Network(error)
    }
}

impl From<serde_json::Error> for UpdateError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<io::Error> for UpdateError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateAsset {
    pub name: String,
    pub download_url: Url,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AvailableUpdate {
    pub tag: String,
    pub version: Option<SemanticVersion>,
    pub channel: UpdateChannel,
    pub release_notes: String,
    pub published_at: String,
    pub asset: UpdateAsset,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedUpdate {
    pub tag: String,
    pub platform_target: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    body: Option<String>,
    prerelease: bool,
    draft: bool,
    published_at: Option<String>,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
    state: String,
}

pub struct UpdateChecker {
    metadata_client: HttpsClient,
    download_client: HttpsClient,
}

impl UpdateChecker {
    pub fn new() -> Result<Self, UpdateError> {
        Ok(Self {
            metadata_client: HttpsClient::new()?,
            download_client: HttpsClient::with_timeouts(CONNECT_TIMEOUT, DOWNLOAD_TIMEOUT)?,
        })
    }

    /// A check is independent of game detection and compatibility state.
    pub fn check(
        &self,
        channel: UpdateChannel,
        installed_version: &str,
        installed_nightly_run: Option<u64>,
        platform_target: &str,
    ) -> Result<Option<AvailableUpdate>, UpdateError> {
        let url = Url::parse(RELEASES_URL).map_err(|_| UpdateError::InvalidRelease)?;
        let bytes = self
            .metadata_client
            .get_bounded(&url, MAX_RELEASES_JSON_BYTES)?;
        Self::select_from_json(
            &bytes,
            channel,
            installed_version,
            installed_nightly_run,
            platform_target,
        )
    }

    pub fn select_from_json(
        bytes: &[u8],
        channel: UpdateChannel,
        installed_version: &str,
        installed_nightly_run: Option<u64>,
        platform_target: &str,
    ) -> Result<Option<AvailableUpdate>, UpdateError> {
        if bytes.len() as u64 > MAX_RELEASES_JSON_BYTES {
            return Err(UpdateError::TooLarge {
                actual: bytes.len() as u64,
                limit: MAX_RELEASES_JSON_BYTES,
            });
        }
        validate_target(platform_target)?;
        let installed_semver = if channel == UpdateChannel::Stable {
            Some(parse_stable_version(installed_version).ok_or(UpdateError::InvalidVersion)?)
        } else {
            None
        };
        let releases: Vec<GithubRelease> = serde_json::from_slice(bytes)?;
        let mut candidates = Vec::new();
        for release in releases {
            if release.draft || release.published_at.as_deref().is_none_or(str::is_empty) {
                continue;
            }
            let (version, nightly_run) = match channel {
                UpdateChannel::Stable if !release.prerelease => {
                    let Some(version) = parse_stable_tag(&release.tag_name) else {
                        continue;
                    };
                    if installed_semver
                        .as_ref()
                        .is_some_and(|current| &version <= current)
                    {
                        continue;
                    }
                    (Some(version), None)
                }
                UpdateChannel::Nightly if release.prerelease => {
                    let Some(run) = parse_nightly_run(&release.tag_name) else {
                        continue;
                    };
                    if installed_nightly_run.is_some_and(|current| run <= current) {
                        continue;
                    }
                    (None, Some(run))
                }
                _ => continue,
            };
            candidates.push((version, nightly_run, release));
        }
        candidates.sort_by(|left, right| match channel {
            UpdateChannel::Stable => left.0.cmp(&right.0),
            UpdateChannel::Nightly => left.1.cmp(&right.1),
        });
        let Some((version, _, release)) = candidates.pop() else {
            return Ok(None);
        };
        let expected_asset = format!("waypoint-{platform_target}-{}.zip", release.tag_name);
        let asset = release
            .assets
            .into_iter()
            .find(|asset| asset.name == expected_asset && asset.state == "uploaded")
            .ok_or(UpdateError::PlatformAssetMissing)?;
        if asset.size == 0 || asset.size > MAX_UPDATE_ASSET_BYTES {
            return Err(UpdateError::TooLarge {
                actual: asset.size,
                limit: MAX_UPDATE_ASSET_BYTES,
            });
        }
        let sha256 = asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .ok_or(UpdateError::IntegrityRecordMissing)?
            .to_ascii_lowercase();
        validate_sha256(&sha256).map_err(|_| UpdateError::IntegrityRecordMissing)?;
        let download_url =
            Url::parse(&asset.browser_download_url).map_err(|_| UpdateError::InvalidRelease)?;
        if download_url.scheme() != "https"
            || download_url.host_str() != Some("github.com")
            || !download_url.username().is_empty()
            || download_url.password().is_some()
            || download_url.fragment().is_some()
        {
            return Err(UpdateError::InvalidRelease);
        }
        let release_notes = release.body.unwrap_or_default();
        if release_notes.len() > MAX_RELEASE_NOTES_BYTES {
            return Err(UpdateError::InvalidRelease);
        }
        Ok(Some(AvailableUpdate {
            tag: release.tag_name,
            version,
            channel,
            release_notes,
            published_at: release.published_at.ok_or(UpdateError::InvalidRelease)?,
            asset: UpdateAsset {
                name: asset.name,
                download_url,
                size_bytes: asset.size,
                sha256,
            },
        }))
    }

    /// Stream an update into private staging and verify exact size and SHA-256.
    /// This does not execute or install the package.
    pub fn stage_download(
        &self,
        update: &AvailableUpdate,
        staging_root: impl AsRef<Path>,
        platform_target: &str,
    ) -> Result<StagedUpdate, UpdateError> {
        validate_target(platform_target)?;
        validate_release_tag(&update.tag, update.channel)?;
        if update.asset.size_bytes == 0 || update.asset.size_bytes > MAX_UPDATE_ASSET_BYTES {
            return Err(UpdateError::TooLarge {
                actual: update.asset.size_bytes,
                limit: MAX_UPDATE_ASSET_BYTES,
            });
        }
        if update.asset.name != format!("waypoint-{platform_target}-{}.zip", update.tag) {
            return Err(UpdateError::InvalidRelease);
        }
        validate_sha256(&update.asset.sha256).map_err(|_| UpdateError::IntegrityRecordMissing)?;
        let staging_root = staging_root.as_ref();
        fs::create_dir_all(staging_root)?;
        let metadata = fs::symlink_metadata(staging_root)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(UpdateError::UnsafeStagingPath);
        }
        let root = fs::canonicalize(staging_root)?;
        let path = root.join(format!(
            "waypoint-update-{platform_target}-{}.zip",
            update.tag
        ));
        if path.exists() || fs::symlink_metadata(&path).is_ok() {
            return Err(UpdateError::UnsafeStagingPath);
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let downloaded = self.download_client.get_bounded_to(
            &update.asset.download_url,
            update.asset.size_bytes,
            REDIRECT_HOSTS,
            &mut file,
        );
        let downloaded = match downloaded {
            Ok(bytes) => bytes,
            Err(error) => {
                drop(file);
                let _ = fs::remove_file(&path);
                return Err(UpdateError::Network(error));
            }
        };
        if let Err(error) = file.sync_all() {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(UpdateError::Io(error));
        }
        drop(file);
        if downloaded != update.asset.size_bytes {
            let _ = fs::remove_file(&path);
            return Err(UpdateError::IntegrityMismatch);
        }
        let actual_digest = digest_file(&path, MAX_UPDATE_ASSET_BYTES)?;
        if actual_digest != update.asset.sha256 {
            let _ = fs::remove_file(&path);
            return Err(UpdateError::IntegrityMismatch);
        }
        Ok(StagedUpdate {
            tag: update.tag.clone(),
            platform_target: platform_target.to_owned(),
            path,
            size_bytes: downloaded,
            sha256: actual_digest,
        })
    }
}

fn parse_stable_version(version: &str) -> Option<SemanticVersion> {
    SemanticVersion::parse(version).ok()
}

fn parse_stable_tag(tag: &str) -> Option<SemanticVersion> {
    SemanticVersion::parse(tag.strip_prefix('v')?).ok()
}

fn parse_nightly_run(tag: &str) -> Option<u64> {
    let mut pieces = tag.split('-');
    if pieces.next()? != "nightly" {
        return None;
    }
    let run = pieces.next()?.parse().ok()?;
    let short_sha = pieces.next()?;
    if pieces.next().is_some()
        || short_sha.len() != 7
        || !short_sha.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    Some(run)
}

fn validate_release_tag(tag: &str, channel: UpdateChannel) -> Result<(), UpdateError> {
    let valid = match channel {
        UpdateChannel::Stable => parse_stable_tag(tag).is_some(),
        UpdateChannel::Nightly => parse_nightly_run(tag).is_some(),
    };
    if valid {
        Ok(())
    } else {
        Err(UpdateError::InvalidRelease)
    }
}

fn validate_target(target: &str) -> Result<(), UpdateError> {
    if target.is_empty()
        || target.len() > 64
        || !target.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
    {
        return Err(UpdateError::InvalidTarget);
    }
    Ok(())
}

fn digest_file(path: &Path, limit: u64) -> Result<String, UpdateError> {
    let mut file = File::open(path)?;
    let mut total = 0_u64;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(UpdateError::TooLarge {
                actual: u64::MAX,
                limit,
            })?;
        if total > limit {
            return Err(UpdateError::TooLarge {
                actual: total,
                limit,
            });
        }
        digest.update(&buffer[..read]);
    }
    let mut output = String::with_capacity(64);
    for byte in digest.finalize() {
        use fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> String {
        format!(
            "{{\"name\":\"{name}\",\"browser_download_url\":\"https://github.com/user01816362/Waypoint/releases/download/v1.2.0/{name}\",\"size\":12,\"digest\":\"sha256:{}\",\"state\":\"uploaded\"}}",
            "ab".repeat(32)
        )
    }

    #[test]
    fn stable_check_selects_newest_matching_platform_asset_and_rejects_other_channels() {
        let older_name = "waypoint-linux-x86_64-v1.1.0.zip";
        let current_name = "waypoint-linux-x86_64-v1.2.0.zip";
        let body = format!(
            "[{{\"tag_name\":\"v1.1.0\",\"body\":\"old\",\"prerelease\":false,\"draft\":false,\"published_at\":\"2026-01-01T00:00:00Z\",\"assets\":[{}]}},{{\"tag_name\":\"v1.2.0\",\"body\":\"new\",\"prerelease\":false,\"draft\":false,\"published_at\":\"2026-02-01T00:00:00Z\",\"assets\":[{}]}},{{\"tag_name\":\"nightly-300-abcdef0\",\"body\":\"nightly\",\"prerelease\":true,\"draft\":false,\"published_at\":\"2026-03-01T00:00:00Z\",\"assets\":[{}]}}]",
            asset(older_name),
            asset(current_name),
            asset("waypoint-linux-x86_64-nightly-300-abcdef0.zip")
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
        let name = "waypoint-linux-x86_64-nightly-301-abcdef1.zip";
        let body = format!(
            "[{{\"tag_name\":\"nightly-301-abcdef1\",\"body\":\"nightly\",\"prerelease\":true,\"draft\":false,\"published_at\":\"2026-03-02T00:00:00Z\",\"assets\":[{}]}}]",
            asset(name)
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
        let name = "waypoint-linux-x86_64-v1.2.0.zip";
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
}
