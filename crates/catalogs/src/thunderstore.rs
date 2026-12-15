//! Streaming Thunderstore v1 community catalog adapter and curated presets.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    fmt,
    io::{BufReader, Read},
    time::{SystemTime, UNIX_EPOCH},
};

use semver::{Version as SemverVersion, VersionReq};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeSeed, SeqAccess, Visitor},
};
use url::Url;
use waypoint_domain::{GameId, PackageId, Version};

use crate::{
    CATALOG_SCHEMA_VERSION, CatalogError, CatalogFormat, CatalogIndex, CatalogSource,
    DownloadArtifact, GameTarget, MAX_CATALOG_ARTIFACT_BYTES, MAX_CATALOG_PACKAGES,
    PackageDependency, PackageListing, PackageRelease, THUNDERSTORE_REDIRECT_HOSTS,
    TargetArchitecture, TargetOperatingSystem, is_allowed_host, validation::validate_https_url,
};

pub const MAX_THUNDERSTORE_VERSIONS_PER_PACKAGE: usize = 5;
const MAX_THUNDERSTORE_CATEGORIES: usize = 32;
const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CatalogPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub community_slug: &'static str,
    pub game_id: &'static str,
    pub index_url: &'static str,
    pub catalog_format: CatalogFormat,
}

const CURATED_THUNDERSTORE_PRESETS: [CatalogPreset; 12] = [
    CatalogPreset {
        id: "thunderstore-lethal-company",
        name: "Thunderstore: Lethal Company",
        community_slug: "lethal-company",
        game_id: "lethal-company",
        index_url: "https://thunderstore.io/c/lethal-company/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-riskofrain2",
        name: "Thunderstore: Risk of Rain 2",
        community_slug: "riskofrain2",
        game_id: "riskofrain2",
        index_url: "https://thunderstore.io/c/riskofrain2/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-valheim",
        name: "Thunderstore: Valheim",
        community_slug: "valheim",
        game_id: "valheim",
        index_url: "https://thunderstore.io/c/valheim/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-content-warning",
        name: "Thunderstore: Content Warning",
        community_slug: "content-warning",
        game_id: "content-warning",
        index_url: "https://thunderstore.io/c/content-warning/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-subnautica",
        name: "Thunderstore: Subnautica",
        community_slug: "subnautica",
        game_id: "subnautica",
        index_url: "https://thunderstore.io/c/subnautica/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-hollow-knight",
        name: "Thunderstore: Hollow Knight",
        community_slug: "hollow-knight",
        game_id: "hollow-knight",
        index_url: "https://thunderstore.io/c/hollow-knight/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-balatro",
        name: "Thunderstore: Balatro",
        community_slug: "balatro",
        game_id: "balatro",
        index_url: "https://thunderstore.io/c/balatro/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-ultrakill",
        name: "Thunderstore: ULTRAKILL",
        community_slug: "ultrakill",
        game_id: "ultrakill",
        index_url: "https://thunderstore.io/c/ultrakill/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-gtfo",
        name: "Thunderstore: GTFO",
        community_slug: "gtfo",
        game_id: "gtfo",
        index_url: "https://thunderstore.io/c/gtfo/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-rounds",
        name: "Thunderstore: ROUNDS",
        community_slug: "rounds",
        game_id: "rounds",
        index_url: "https://thunderstore.io/c/rounds/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-dyson-sphere-program",
        name: "Thunderstore: Dyson Sphere Program",
        community_slug: "dyson-sphere-program",
        game_id: "dyson-sphere-program",
        index_url: "https://thunderstore.io/c/dyson-sphere-program/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
    CatalogPreset {
        id: "thunderstore-v-rising",
        name: "Thunderstore: V Rising",
        community_slug: "v-rising",
        game_id: "v-rising",
        index_url: "https://thunderstore.io/c/v-rising/api/v1/package/",
        catalog_format: CatalogFormat::ThunderstoreV1,
    },
];

pub fn curated_thunderstore_presets() -> &'static [CatalogPreset] {
    &CURATED_THUNDERSTORE_PRESETS
}

/// Detect whether a catalog URL targets the Thunderstore v1 package API.
pub fn detect_catalog_format(url: &Url) -> CatalogFormat {
    if url.scheme() != "https"
        || !url
            .host_str()
            .is_some_and(|host| host.eq_ignore_ascii_case("thunderstore.io"))
    {
        return CatalogFormat::WaypointV1;
    }
    let path = url.path().trim_end_matches('/');
    if path == "/api/v1/package" || extract_community_slug_from_path(path).is_some() {
        CatalogFormat::ThunderstoreV1
    } else {
        CatalogFormat::WaypointV1
    }
}

/// Stream a Thunderstore v1 JSON array (`[{...}, ...]`) one package at a time
/// without buffering the entire raw response in memory.
pub fn parse_thunderstore_v1_reader<R: Read>(
    source: &CatalogSource,
    reader: R,
) -> Result<CatalogIndex, CatalogError> {
    let source_url = source.validate()?;
    let community_game_id = extract_community_game_id(&source_url);
    let buffered = BufReader::new(reader);
    let mut deserializer = serde_json::Deserializer::from_reader(buffered);
    let mut seed = ThunderstoreStreamSeed {
        community_game_id: community_game_id.as_ref(),
        seen_ids: BTreeSet::new(),
        packages: Vec::new(),
        too_many_packages: false,
    };
    if let Err(error) = DeserializeSeed::deserialize(&mut seed, &mut deserializer) {
        if seed.too_many_packages {
            return Err(CatalogError::TooManyPackages);
        }
        return Err(CatalogError::Json(error));
    }
    deserializer.end()?;

    let generated_at_unix_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let index = CatalogIndex {
        schema_version: CATALOG_SCHEMA_VERSION,
        format: CatalogFormat::ThunderstoreV1,
        catalog_id: source.id.clone(),
        generated_at_unix_seconds,
        packages: seed.packages,
    };
    index.validate()?;
    Ok(index)
}

struct ThunderstoreStreamSeed<'a> {
    community_game_id: Option<&'a GameId>,
    seen_ids: BTreeSet<PackageId>,
    packages: Vec<PackageListing>,
    too_many_packages: bool,
}

impl<'de> DeserializeSeed<'de> for &mut ThunderstoreStreamSeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for &mut ThunderstoreStreamSeed<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON array of Thunderstore v1 package objects")
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        while let Some(raw_value) = seq.next_element::<serde_json::Value>()? {
            let Some(listing) = convert_raw_package(raw_value, self.community_game_id) else {
                continue;
            };
            if !self.seen_ids.insert(listing.id.clone()) {
                continue;
            }
            if self.packages.len() >= MAX_CATALOG_PACKAGES {
                self.too_many_packages = true;
                return Err(serde::de::Error::custom(
                    "catalog contains too many packages",
                ));
            }
            self.packages.push(listing);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct RawThunderstorePackage {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    full_name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    owner: String,
    #[serde(default)]
    package_url: Option<String>,
    #[serde(default)]
    rating_score: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    is_deprecated: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    categories: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    versions: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawThunderstoreVersion {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    version_number: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    dependencies: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    download_url: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    downloads: u64,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(
        default = "default_true",
        deserialize_with = "deserialize_active_default"
    )]
    is_active: bool,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    file_size: u64,
}

fn default_true() -> bool {
    true
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let value = Option::<T>::deserialize(deserializer)?;
    Ok(value.unwrap_or_default())
}

fn deserialize_active_default<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<bool>::deserialize(deserializer)?;
    Ok(value.unwrap_or(true))
}

fn extract_community_slug_from_path(trimmed_path: &str) -> Option<&str> {
    let mut segments = trimmed_path.split('/');
    let empty = segments.next()?;
    let prefix = segments.next()?;
    let community = segments.next()?;
    let api = segments.next()?;
    let v1 = segments.next()?;
    let package = segments.next()?;
    if !empty.is_empty()
        || prefix != "c"
        || api != "api"
        || v1 != "v1"
        || package != "package"
        || segments.next().is_some()
    {
        return None;
    }
    let valid_slug = !community.is_empty()
        && community.len() <= 80
        && community
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    valid_slug.then_some(community)
}

fn extract_community_game_id(url: &Url) -> Option<GameId> {
    let path = url.path().trim_end_matches('/');
    let slug = extract_community_slug_from_path(path)?;
    GameId::new(slug.to_ascii_lowercase()).ok()
}

fn convert_raw_package(
    raw_value: serde_json::Value,
    community_game_id: Option<&GameId>,
) -> Option<PackageListing> {
    if !raw_value.is_object() {
        return None;
    }
    let raw: RawThunderstorePackage = serde_json::from_value(raw_value).ok()?;
    let name = sanitize_single_line_text(&raw.name, 256)?;
    let author = sanitize_single_line_text(&raw.owner, 128)?;
    let raw_full_name = if raw.full_name.trim().is_empty() {
        format!("{}-{}", raw.owner.trim(), raw.name.trim())
    } else {
        raw.full_name
    };
    let package_id = normalize_package_id(&raw_full_name)?;

    let mut total_downloads = 0_u64;
    let mut parsed_versions = Vec::new();
    for raw_version in raw.versions {
        let Ok(version) = serde_json::from_value::<RawThunderstoreVersion>(raw_version) else {
            continue;
        };
        total_downloads = total_downloads.saturating_add(version.downloads);
        if !version.is_active
            || version.file_size == 0
            || version.file_size > MAX_CATALOG_ARTIFACT_BYTES
        {
            continue;
        }
        let trimmed_download_url = version.download_url.trim();
        let Ok(download_url) = validate_https_url(trimmed_download_url) else {
            continue;
        };
        if !is_allowed_host(&download_url, THUNDERSTORE_REDIRECT_HOSTS) {
            continue;
        }
        let Some((semver, normalized_version)) =
            normalize_thunderstore_semver(&version.version_number)
        else {
            continue;
        };
        parsed_versions.push((
            semver,
            normalized_version,
            trimmed_download_url.to_owned(),
            version,
        ));
    }

    parsed_versions.sort_by(|left, right| {
        SemverVersion::cmp_precedence(&right.0, &left.0).then_with(|| right.1.cmp(&left.1))
    });

    let mut kept_versions = Vec::new();
    let mut seen_versions = BTreeSet::new();
    for entry in parsed_versions {
        if !seen_versions.insert(entry.1.clone()) {
            continue;
        }
        kept_versions.push(entry);
        if kept_versions.len() >= MAX_THUNDERSTORE_VERSIONS_PER_PACKAGE {
            break;
        }
    }
    if kept_versions.is_empty() {
        return None;
    }

    let newest = &kept_versions[0].3;
    let description = sanitize_description(&newest.description, 64 * 1024);
    let icon_url = optional_https_url(newest.icon.as_deref());
    let readme_url = optional_https_url(newest.website_url.as_deref());
    let package_url = optional_https_url(raw.package_url.as_deref());
    let categories = sanitize_categories(&raw.categories);
    let rating_score = raw.rating_score.and_then(|score| u32::try_from(score).ok());

    let mut releases = Vec::with_capacity(kept_versions.len());
    for (_, version, download_url, raw_version) in kept_versions {
        let dependencies = parse_dependencies(&raw_version.dependencies, &package_id);
        let filename = safe_artifact_filename(&author, &name, version.as_str());
        let targets = community_game_id
            .map(|game_id| {
                vec![GameTarget {
                    game_id: game_id.clone(),
                    game_builds: Vec::new(),
                    runtimes: Vec::new(),
                    operating_system: TargetOperatingSystem::Any,
                    architecture: TargetArchitecture::Any,
                }]
            })
            .unwrap_or_default();
        releases.push(PackageRelease {
            version,
            release_notes: String::new(),
            dependencies,
            conflicts: Vec::new(),
            targets,
            artifacts: vec![DownloadArtifact {
                filename,
                download_url,
                size_bytes: raw_version.file_size,
                sha256: None,
                operating_system: TargetOperatingSystem::Any,
                architecture: TargetArchitecture::Any,
            }],
        });
    }

    Some(PackageListing {
        id: package_id,
        name,
        author,
        description,
        readme_url,
        categories,
        is_deprecated: raw.is_deprecated,
        downloads: Some(total_downloads),
        rating_score,
        icon_url,
        package_url,
        releases,
    })
}

fn optional_https_url(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    validate_https_url(trimmed).ok()?;
    Some(trimmed.to_owned())
}

fn normalize_package_id(raw_full_name: &str) -> Option<PackageId> {
    if raw_full_name.trim().is_empty() {
        return None;
    }
    let mut normalized = String::with_capacity(raw_full_name.len().min(80));
    for character in raw_full_name.chars() {
        if character.is_ascii_alphanumeric() {
            normalized.push(character.to_ascii_lowercase());
        } else if matches!(character, '-' | '_' | '.') {
            normalized.push(character);
        } else {
            normalized.push('-');
        }
    }
    if normalized.is_empty() {
        return None;
    }
    let first = normalized.as_bytes()[0];
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        normalized.insert(0, 'p');
    }
    if normalized.len() > 80 {
        let hash = fnv1a_64(raw_full_name.as_bytes());
        normalized = format!("{}-{hash:016x}", &normalized[..63]);
    }
    PackageId::new(normalized).ok()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = FNV1A_64_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A_64_PRIME);
    }
    hash
}

fn normalize_thunderstore_semver(raw: &str) -> Option<(SemverVersion, Version)> {
    let trimmed = raw.trim();
    let trimmed = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if trimmed.is_empty() {
        return None;
    }
    if let (Ok(semver), Ok(version)) = (SemverVersion::parse(trimmed), Version::new(trimmed)) {
        return Some((semver, version));
    }

    let (before_build, explicit_build) = match trimmed.split_once('+') {
        Some((left, right)) => (left, Some(right)),
        None => (trimmed, None),
    };
    let (core, prerelease) = match before_build.split_once('-') {
        Some((left, right)) => (left, Some(right)),
        None => (before_build, None),
    };

    let mut components = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        components.push(part.parse::<u64>().ok()?);
    }
    if components.len() < 2 {
        return None;
    }

    let major = components[0];
    let minor = components[1];
    let patch = components.get(2).copied().unwrap_or(0);
    let mut normalized = format!("{major}.{minor}.{patch}");

    if let Some(pre) = prerelease {
        let pre_parts = normalize_prerelease_identifiers(pre)?;
        normalized.push('-');
        normalized.push_str(&pre_parts);
    }

    let mut build_parts = Vec::new();
    for extra in components.iter().skip(3) {
        build_parts.push(extra.to_string());
    }
    if let Some(build) = explicit_build {
        for part in build.split('.') {
            if !is_semver_identifier(part) {
                return None;
            }
            build_parts.push(part.to_owned());
        }
    }
    if !build_parts.is_empty() {
        normalized.push('+');
        normalized.push_str(&build_parts.join("."));
    }

    let semver = SemverVersion::parse(&normalized).ok()?;
    let version = Version::new(normalized).ok()?;
    Some((semver, version))
}

fn is_semver_identifier(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn normalize_prerelease_identifiers(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in raw.split('.') {
        if !is_semver_identifier(part) {
            return None;
        }
        if part.bytes().all(|byte| byte.is_ascii_digit()) {
            let stripped = part.trim_start_matches('0');
            parts.push(if stripped.is_empty() { "0" } else { stripped });
        } else {
            parts.push(part);
        }
    }
    (!parts.is_empty()).then(|| parts.join("."))
}

fn parse_dependencies(raw_deps: &[String], owner_id: &PackageId) -> Vec<PackageDependency> {
    let mut deduped: BTreeMap<PackageId, SemverVersion> = BTreeMap::new();
    for raw in raw_deps {
        let Some((dep_id, semver)) = parse_thunderstore_dependency(raw) else {
            continue;
        };
        if &dep_id == owner_id {
            continue;
        }
        match deduped.entry(dep_id) {
            Entry::Vacant(slot) => {
                slot.insert(semver);
            }
            Entry::Occupied(mut slot) => {
                if SemverVersion::cmp_precedence(&semver, slot.get()) == Ordering::Greater {
                    slot.insert(semver);
                }
            }
        }
    }
    deduped
        .into_iter()
        .filter_map(|(package_id, semver)| {
            let requirement = format!(">={semver}");
            if requirement.len() > 128 || VersionReq::parse(&requirement).is_err() {
                return None;
            }
            Some(PackageDependency {
                package_id,
                version_requirement: requirement,
            })
        })
        .collect()
}

fn parse_thunderstore_dependency(raw: &str) -> Option<(PackageId, SemverVersion)> {
    let trimmed = raw.trim();
    for (idx, _) in trimmed.rmatch_indices('-') {
        let prefix = &trimmed[..idx];
        let version_part = &trimmed[idx + 1..];
        let inner = prefix.trim_start_matches('-').trim_end_matches('-');
        if !inner.contains('-') {
            continue;
        }
        let Some((semver, _)) = normalize_thunderstore_semver(version_part) else {
            continue;
        };
        let package_id = normalize_package_id(prefix)?;
        return Some((package_id, semver));
    }
    None
}

fn sanitize_single_line_text(value: &str, max_bytes: usize) -> Option<String> {
    let cleaned: String = value
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated = truncate_utf8(trimmed, max_bytes).trim();
    (!truncated.is_empty()).then(|| truncated.to_owned())
}

fn sanitize_description(value: &str, max_bytes: usize) -> String {
    let cleaned: String = value
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect();
    truncate_utf8(cleaned.trim(), max_bytes).to_owned()
}

fn sanitize_categories(raw_categories: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut categories = Vec::new();
    for category in raw_categories {
        let Some(clean) = sanitize_single_line_text(category, 64) else {
            continue;
        };
        if seen.insert(clean.to_ascii_lowercase()) {
            categories.push(clean);
            if categories.len() >= MAX_THUNDERSTORE_CATEGORIES {
                break;
            }
        }
    }
    categories
}

fn safe_artifact_filename(owner: &str, name: &str, version: &str) -> String {
    let sanitize_part = |part: &str| -> String {
        let cleaned: String = part
            .trim_end_matches(['.', ' '])
            .chars()
            .map(|character| {
                if matches!(
                    character,
                    '/' | '\\' | ':' | '\0' | '<' | '>' | '"' | '|' | '?' | '*'
                ) || character.is_control()
                    || character.is_whitespace()
                {
                    '-'
                } else {
                    character
                }
            })
            .collect();
        cleaned.trim_end_matches(['.', ' ']).to_owned()
    };
    let prefix = format!("{}-{}", sanitize_part(owner), sanitize_part(name));
    let suffix = format!("-{version}.zip");
    let max_prefix = 255_usize.saturating_sub(suffix.len());
    let truncated = truncate_utf8(&prefix, max_prefix).trim_end_matches(['.', ' ']);
    format!("{truncated}{suffix}")
}

fn truncate_utf8(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}
