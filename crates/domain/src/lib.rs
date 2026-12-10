//! Shared product types and invariants for Waypoint's manager workflows.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize};

pub const PROFILE_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdentifierError {
    kind: &'static str,
    value: String,
}

impl fmt::Display for IdentifierError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid {} identifier {:?}",
            self.kind, self.value
        )
    }
}

impl std::error::Error for IdentifierError {}

macro_rules! identifier_type {
    ($name:ident, $kind:literal) => {
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, IdentifierError> {
                let value = value.into();
                let valid = !value.is_empty()
                    && value.len() <= 80
                    && (value.as_bytes()[0].is_ascii_lowercase()
                        || value.as_bytes()[0].is_ascii_digit());
                let valid = valid
                    && value.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
                    });
                if !valid {
                    return Err(IdentifierError { kind: $kind, value });
                }
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdentifierError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::new(value)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::new(value).map_err(serde::de::Error::custom)
            }
        }
    };
}

identifier_type!(ProfileId, "profile");
identifier_type!(PackageId, "package");
identifier_type!(CatalogId, "catalog");
identifier_type!(GameId, "game");

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct Version(String);

impl Version {
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > 128
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !b"/\\".contains(&byte))
        {
            return Err(DomainError::InvalidVersion);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DomainError {
    InvalidVersion,
    InvalidProfileName,
    InvalidProfileData(&'static str),
    InvalidRelativePath,
    InvalidDigest,
    UnknownPackage,
    DuplicatePackage,
    InvalidLoadOrder,
}

impl fmt::Display for DomainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersion => {
                formatter.write_str("version is empty or contains unsafe characters")
            }
            Self::InvalidProfileName => {
                formatter.write_str("profile name must contain 1 to 80 visible characters")
            }
            Self::InvalidProfileData(reason) => write!(formatter, "invalid profile: {reason}"),
            Self::InvalidRelativePath => {
                formatter.write_str("asset path must be a safe relative slash-separated path")
            }
            Self::InvalidDigest => {
                formatter.write_str("SHA-256 digest must contain 64 hexadecimal characters")
            }
            Self::UnknownPackage => formatter.write_str("package is not present in the profile"),
            Self::DuplicatePackage => formatter.write_str("profile contains a duplicate package"),
            Self::InvalidLoadOrder => {
                formatter.write_str("load order must list each enabled package exactly once")
            }
        }
    }
}

impl std::error::Error for DomainError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PackageSource {
    Catalog {
        catalog_id: CatalogId,
    },
    Local {
        sha256: String,
        original_filename: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModEntry {
    pub version: Version,
    pub enabled: bool,
    pub source: PackageSource,
    pub dependencies: Vec<PackageId>,
    pub pinned_version: Option<Version>,
    pub ignored_version: Option<Version>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileAsset {
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub schema_version: u32,
    pub id: ProfileId,
    pub name: String,
    pub mods: BTreeMap<PackageId, ModEntry>,
    pub load_order: Vec<PackageId>,
    pub mod_config: BTreeMap<PackageId, serde_json::Value>,
    pub assets: Vec<ProfileAsset>,
}

impl Profile {
    pub fn new(id: ProfileId, name: impl Into<String>) -> Result<Self, DomainError> {
        let profile = Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            id,
            name: name.into(),
            mods: BTreeMap::new(),
            load_order: Vec::new(),
            mod_config: BTreeMap::new(),
            assets: Vec::new(),
        };
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schema_version != PROFILE_SCHEMA_VERSION {
            return Err(DomainError::InvalidProfileData(
                "unsupported schema version",
            ));
        }
        validate_profile_name(&self.name)?;

        for (package_id, entry) in &self.mods {
            Version::new(entry.version.as_str())
                .map_err(|_| DomainError::InvalidProfileData("package has an invalid version"))?;
            if entry
                .dependencies
                .iter()
                .any(|dependency| dependency == package_id)
            {
                return Err(DomainError::InvalidProfileData("package depends on itself"));
            }
            let dependencies: BTreeSet<_> = entry.dependencies.iter().collect();
            if dependencies.len() != entry.dependencies.len() {
                return Err(DomainError::InvalidProfileData(
                    "package has duplicate dependencies",
                ));
            }
            if let Some(version) = &entry.pinned_version {
                Version::new(version.as_str()).map_err(|_| {
                    DomainError::InvalidProfileData("package has an invalid pinned version")
                })?;
            }
            if let Some(version) = &entry.ignored_version {
                Version::new(version.as_str()).map_err(|_| {
                    DomainError::InvalidProfileData("package has an invalid ignored version")
                })?;
            }
            if let PackageSource::Local {
                sha256,
                original_filename,
            } = &entry.source
            {
                validate_sha256(sha256)?;
                if original_filename.is_empty()
                    || original_filename.len() > 255
                    || original_filename
                        .chars()
                        .any(|character| matches!(character, '/' | '\\' | '\0'))
                {
                    return Err(DomainError::InvalidProfileData(
                        "local package filename is invalid",
                    ));
                }
            }
        }

        let enabled: BTreeSet<_> = self
            .mods
            .iter()
            .filter_map(|(package_id, entry)| entry.enabled.then_some(package_id))
            .collect();
        let order: BTreeSet<_> = self.load_order.iter().collect();
        if order.len() != self.load_order.len() || order != enabled {
            return Err(DomainError::InvalidLoadOrder);
        }
        let mut paths = BTreeSet::new();
        for asset in &self.assets {
            validate_relative_path(&asset.relative_path)?;
            validate_sha256(&asset.sha256)?;
            if !paths.insert(&asset.relative_path) {
                return Err(DomainError::InvalidProfileData(
                    "duplicate local asset path",
                ));
            }
        }
        Ok(())
    }

    pub fn upsert_mod(&mut self, package_id: PackageId, entry: ModEntry) {
        let should_enable = entry.enabled;
        self.mods.insert(package_id.clone(), entry);
        if should_enable && !self.load_order.contains(&package_id) {
            self.load_order.push(package_id);
        } else if !should_enable {
            self.load_order.retain(|id| id != &package_id);
        }
    }

    pub fn set_enabled(
        &mut self,
        package_id: &PackageId,
        enabled: bool,
    ) -> Result<(), DomainError> {
        let entry = self
            .mods
            .get_mut(package_id)
            .ok_or(DomainError::UnknownPackage)?;
        entry.enabled = enabled;
        if enabled {
            if !self.load_order.contains(package_id) {
                self.load_order.push(package_id.clone());
            }
        } else {
            self.load_order.retain(|id| id != package_id);
        }
        Ok(())
    }

    pub fn set_load_order(&mut self, order: Vec<PackageId>) -> Result<(), DomainError> {
        let enabled: BTreeSet<_> = self
            .mods
            .iter()
            .filter_map(|(id, entry)| entry.enabled.then_some(id))
            .collect();
        let supplied: BTreeSet<_> = order.iter().collect();
        if supplied.len() != order.len() || supplied != enabled {
            return Err(DomainError::InvalidLoadOrder);
        }
        self.load_order = order;
        Ok(())
    }

    pub fn remove_mod(&mut self, package_id: &PackageId) -> Result<ModEntry, DomainError> {
        if !self.mods.contains_key(package_id) {
            return Err(DomainError::UnknownPackage);
        }
        self.load_order.retain(|id| id != package_id);
        self.mods
            .remove(package_id)
            .ok_or(DomainError::UnknownPackage)
    }

    pub fn set_mod_config(
        &mut self,
        package_id: &PackageId,
        config: serde_json::Value,
    ) -> Result<(), DomainError> {
        if !self.mods.contains_key(package_id) {
            return Err(DomainError::UnknownPackage);
        }
        self.mod_config.insert(package_id.clone(), config);
        Ok(())
    }
}

pub fn validate_profile_name(name: &str) -> Result<(), DomainError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 80 || trimmed.chars().any(char::is_control) {
        return Err(DomainError::InvalidProfileName);
    }
    Ok(())
}

pub fn validate_relative_path(path: &str) -> Result<(), DomainError> {
    if path.is_empty()
        || path.len() > 1024
        || path.starts_with('/')
        || path
            .chars()
            .any(|character| matches!(character, '\\' | ':' | '\0'))
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(DomainError::InvalidRelativePath);
    }
    Ok(())
}

pub fn validate_sha256(digest: &str) -> Result<(), DomainError> {
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DomainError::InvalidDigest);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package_id(value: &str) -> PackageId {
        PackageId::new(value).expect("valid package ID")
    }

    fn entry(enabled: bool) -> ModEntry {
        ModEntry {
            version: Version::new("1.2.3").expect("valid version"),
            enabled,
            source: PackageSource::Catalog {
                catalog_id: CatalogId::new("main").expect("valid catalog ID"),
            },
            dependencies: Vec::new(),
            pinned_version: None,
            ignored_version: None,
        }
    }

    #[test]
    fn identifier_rejects_path_separators_and_uppercase() {
        assert!(ProfileId::new("../outside").is_err());
        assert!(PackageId::new("MixedCase").is_err());
        assert!(GameId::new("hollow-knight-silksong").is_ok());
    }

    #[test]
    fn profile_load_order_tracks_enabled_packages() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile.upsert_mod(id.clone(), entry(true));
        profile.validate().expect("valid enabled profile");
        profile.set_enabled(&id, false).expect("disable package");
        profile.validate().expect("valid disabled profile");
        assert!(profile.load_order.is_empty());
    }

    #[test]
    fn profile_rejects_order_with_missing_or_duplicate_packages() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile.upsert_mod(id.clone(), entry(true));
        assert!(profile.set_load_order(vec![id.clone(), id]).is_err());
    }

    #[test]
    fn profile_preserves_unknown_config_fields() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile.upsert_mod(id.clone(), entry(false));
        let config: serde_json::Value =
            serde_json::from_str(r#"{"known":true,"future":{"x":1}}"#).expect("valid JSON");
        profile.mod_config.insert(id, config.clone());
        let encoded = serde_json::to_vec(&profile).expect("profile serializes");
        let decoded: Profile = serde_json::from_slice(&encoded).expect("profile deserializes");
        assert_eq!(decoded.mod_config.values().next(), Some(&config));
    }

    #[test]
    fn profile_rejects_unsafe_asset_paths_and_invalid_hashes() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        profile.assets.push(ProfileAsset {
            relative_path: "../../save.dat".to_owned(),
            sha256: "0".repeat(64),
            size_bytes: 12,
        });
        assert!(profile.validate().is_err());
    }
}
