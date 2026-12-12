//! Shared product types and invariants for Waypoint's manager workflows.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize};

pub const PROFILE_SCHEMA_VERSION: u32 = 2;
pub const MAX_MOD_CONFIG_BYTES: usize = 1024 * 1024;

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

/// Profile ownership is independent from runtime compatibility. Installation
/// scope is the safe default until a verified game identity can be matched.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ProfileTarget {
    Unassigned,
    Installation { installation_id: String },
    Game { game_id: GameId },
}

impl Default for ProfileTarget {
    fn default() -> Self {
        Self::Unassigned
    }
}

impl ProfileTarget {
    pub fn is_unassigned(target: &Self) -> bool {
        matches!(target, Self::Unassigned)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if let Self::Installation { installation_id } = self {
            let Some(digest) = installation_id.strip_prefix("install-") else {
                return Err(DomainError::InvalidProfileData(
                    "profile installation target is invalid",
                ));
            };
            if digest.len() != 24
                || !digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(DomainError::InvalidProfileData(
                    "profile installation target is invalid",
                ));
            }
        }
        Ok(())
    }

    pub fn selection_key(&self) -> String {
        match self {
            Self::Unassigned => "unassigned".to_owned(),
            Self::Installation { installation_id } => {
                format!("installation:{installation_id}")
            }
            Self::Game { game_id } => format!("game:{game_id}"),
        }
    }
}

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
    MissingDependency(PackageId),
    DependencyDisabled(PackageId),
    DependencyOrder,
    PackageRequiredBy(PackageId),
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
            Self::MissingDependency(id) => {
                write!(
                    formatter,
                    "required package {id} is not present in the profile"
                )
            }
            Self::DependencyDisabled(id) => {
                write!(formatter, "required package {id} must be enabled first")
            }
            Self::DependencyOrder => formatter.write_str(
                "a package dependency must appear before its dependent in the load order",
            ),
            Self::PackageRequiredBy(id) => {
                write!(formatter, "package is still required by {id}")
            }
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
    #[serde(default, skip_serializing_if = "ProfileTarget::is_unassigned")]
    pub target: ProfileTarget,
    pub mods: BTreeMap<PackageId, ModEntry>,
    pub load_order: Vec<PackageId>,
    pub mod_config: BTreeMap<PackageId, serde_json::Value>,
    pub assets: Vec<ProfileAsset>,
}

fn validate_mod_entry(package_id: &PackageId, entry: &ModEntry) -> Result<(), DomainError> {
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
    Ok(())
}

impl Profile {
    pub fn new(id: ProfileId, name: impl Into<String>) -> Result<Self, DomainError> {
        let profile = Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            id,
            name: name.into(),
            target: ProfileTarget::Unassigned,
            mods: BTreeMap::new(),
            load_order: Vec::new(),
            mod_config: BTreeMap::new(),
            assets: Vec::new(),
        };
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if !matches!(self.schema_version, 1 | PROFILE_SCHEMA_VERSION) {
            return Err(DomainError::InvalidProfileData(
                "unsupported schema version",
            ));
        }
        self.target.validate()?;
        if self.schema_version == 1 && self.target != ProfileTarget::Unassigned {
            return Err(DomainError::InvalidProfileData(
                "legacy profiles cannot claim a game or installation target",
            ));
        }
        validate_profile_name(&self.name)?;

        for (package_id, entry) in &self.mods {
            validate_mod_entry(package_id, entry)?;
        }

        for (package_id, config) in &self.mod_config {
            if !self.mods.contains_key(package_id) {
                return Err(DomainError::InvalidProfileData(
                    "configuration refers to a package outside the profile",
                ));
            }
            let config_bytes = serde_json::to_vec(config)
                .map_err(|_| DomainError::InvalidProfileData("configuration is not valid JSON"))?;
            if config_bytes.len() > MAX_MOD_CONFIG_BYTES {
                return Err(DomainError::InvalidProfileData(
                    "a package configuration exceeds the 1 MiB limit",
                ));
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

    pub fn upsert_mod(
        &mut self,
        package_id: PackageId,
        entry: ModEntry,
    ) -> Result<(), DomainError> {
        validate_mod_entry(&package_id, &entry)?;
        let mut order = self.load_order.clone();
        let should_enable = entry.enabled;
        if should_enable && !order.contains(&package_id) {
            order.push(package_id.clone());
        } else if !should_enable {
            order.retain(|id| id != &package_id);
        }
        self.validate_enabled_dependencies_with(Some((&package_id, &entry)), &order)?;
        self.mods.insert(package_id, entry);
        self.load_order = order;
        Ok(())
    }

    pub fn set_enabled(
        &mut self,
        package_id: &PackageId,
        enabled: bool,
    ) -> Result<(), DomainError> {
        let previously_enabled = self
            .mods
            .get(package_id)
            .ok_or(DomainError::UnknownPackage)?
            .enabled;
        if previously_enabled == enabled {
            return Ok(());
        }
        if !enabled {
            if let Some((dependent, _)) = self
                .mods
                .iter()
                .find(|(_, entry)| entry.enabled && entry.dependencies.contains(package_id))
            {
                return Err(DomainError::PackageRequiredBy(dependent.clone()));
            }
        }
        let mut replacement = self
            .mods
            .get(package_id)
            .cloned()
            .ok_or(DomainError::UnknownPackage)?;
        replacement.enabled = enabled;
        let mut order = self.load_order.clone();
        if enabled {
            if !order.contains(package_id) {
                order.push(package_id.clone());
            }
        } else {
            order.retain(|id| id != package_id);
        }
        self.validate_enabled_dependencies_with(Some((package_id, &replacement)), &order)?;
        self.mods
            .get_mut(package_id)
            .ok_or(DomainError::UnknownPackage)?
            .enabled = enabled;
        self.load_order = order;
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
        self.validate_enabled_dependencies_with(None, &order)?;
        self.load_order = order;
        Ok(())
    }

    fn validate_enabled_dependencies_with(
        &self,
        replacement: Option<(&PackageId, &ModEntry)>,
        order: &[PackageId],
    ) -> Result<(), DomainError> {
        let positions = order
            .iter()
            .enumerate()
            .map(|(index, package_id)| (package_id, index))
            .collect::<BTreeMap<_, _>>();
        let mut replacement_checked = false;
        for (package_id, existing_entry) in &self.mods {
            let entry = if let Some((replacement_id, replacement_entry)) = replacement {
                if replacement_id == package_id {
                    replacement_checked = true;
                    replacement_entry
                } else {
                    existing_entry
                }
            } else {
                existing_entry
            };
            if !entry.enabled {
                continue;
            }
            let package_position = positions
                .get(package_id)
                .copied()
                .ok_or(DomainError::InvalidLoadOrder)?;
            for dependency in &entry.dependencies {
                let dependency_entry = match replacement {
                    Some((replacement_id, replacement_entry)) if replacement_id == dependency => {
                        Some(replacement_entry)
                    }
                    _ => self.mods.get(dependency),
                };
                let Some(dependency_entry) = dependency_entry else {
                    return Err(DomainError::MissingDependency(dependency.clone()));
                };
                if !dependency_entry.enabled {
                    return Err(DomainError::DependencyDisabled(dependency.clone()));
                }
                if positions.get(dependency).copied().unwrap_or(usize::MAX) >= package_position {
                    return Err(DomainError::DependencyOrder);
                }
            }
        }
        if let Some((package_id, entry)) = replacement.filter(|_| !replacement_checked) {
            if entry.enabled {
                let package_position = positions
                    .get(package_id)
                    .copied()
                    .ok_or(DomainError::InvalidLoadOrder)?;
                for dependency in &entry.dependencies {
                    let dependency_entry = match replacement {
                        Some((replacement_id, replacement_entry))
                            if replacement_id == dependency =>
                        {
                            Some(replacement_entry)
                        }
                        _ => self.mods.get(dependency),
                    }
                    .ok_or_else(|| DomainError::MissingDependency(dependency.clone()))?;
                    if !dependency_entry.enabled {
                        return Err(DomainError::DependencyDisabled(dependency.clone()));
                    }
                    if positions.get(dependency).copied().unwrap_or(usize::MAX) >= package_position
                    {
                        return Err(DomainError::DependencyOrder);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn remove_mod(&mut self, package_id: &PackageId) -> Result<ModEntry, DomainError> {
        if !self.mods.contains_key(package_id) {
            return Err(DomainError::UnknownPackage);
        }
        if let Some((dependent, _)) = self
            .mods
            .iter()
            .find(|(id, entry)| *id != package_id && entry.dependencies.contains(package_id))
        {
            return Err(DomainError::PackageRequiredBy(dependent.clone()));
        }
        self.load_order.retain(|id| id != package_id);
        let removed = self
            .mods
            .remove(package_id)
            .ok_or(DomainError::UnknownPackage)?;
        self.mod_config.remove(package_id);
        Ok(removed)
    }

    pub fn set_mod_config(
        &mut self,
        package_id: &PackageId,
        config: serde_json::Value,
    ) -> Result<(), DomainError> {
        if !self.mods.contains_key(package_id) {
            return Err(DomainError::UnknownPackage);
        }
        let config_bytes = serde_json::to_vec(&config)
            .map_err(|_| DomainError::InvalidProfileData("configuration is not valid JSON"))?;
        if config_bytes.len() > MAX_MOD_CONFIG_BYTES {
            return Err(DomainError::InvalidProfileData(
                "a package configuration exceeds the 1 MiB limit",
            ));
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
        assert!(GameId::new("example-game").is_ok());
    }

    #[test]
    fn profile_load_order_tracks_enabled_packages() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile
            .upsert_mod(id.clone(), entry(true))
            .expect("upsert enabled mod");
        profile.validate().expect("valid enabled profile");
        profile.set_enabled(&id, false).expect("disable package");
        profile.validate().expect("valid disabled profile");
        assert!(profile.load_order.is_empty());
    }

    #[test]
    fn profiles_default_to_unassigned_and_reject_malformed_installation_targets() {
        let profile = Profile::new(ProfileId::new("general").expect("valid ID"), "General")
            .expect("valid profile");
        assert_eq!(profile.target, ProfileTarget::Unassigned);

        let mut profile = profile;
        profile.target = ProfileTarget::Installation {
            installation_id: "install-not-a-valid-id".to_owned(),
        };
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        assert!(profile.validate().is_err());
    }

    #[test]
    fn legacy_profile_documents_remain_unassigned() {
        let legacy = Profile {
            schema_version: 1,
            id: ProfileId::new("legacy").expect("valid ID"),
            name: "Legacy".to_owned(),
            target: ProfileTarget::Unassigned,
            mods: BTreeMap::new(),
            load_order: Vec::new(),
            mod_config: BTreeMap::new(),
            assets: Vec::new(),
        };
        legacy.validate().expect("legacy profile remains valid");

        let assigned = Profile {
            target: ProfileTarget::Installation {
                installation_id: format!("install-{}", "a".repeat(24)),
            },
            ..legacy
        };
        assert!(assigned.validate().is_err());
    }

    #[test]
    fn profile_dependency_rules_guard_enable_disable_remove_and_order() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let library_id = package_id("library");
        let mod_id = package_id("feature-mod");
        profile
            .upsert_mod(library_id.clone(), entry(false))
            .expect("upsert dependency");
        let mut feature = entry(false);
        feature.dependencies.push(library_id.clone());
        profile
            .upsert_mod(mod_id.clone(), feature)
            .expect("upsert dependent mod");

        assert_eq!(
            profile.set_enabled(&mod_id, true),
            Err(DomainError::DependencyDisabled(library_id.clone()))
        );
        profile
            .set_enabled(&library_id, true)
            .expect("enable required library first");
        profile
            .set_enabled(&mod_id, true)
            .expect("enable feature after its dependency");
        assert_eq!(profile.load_order, vec![library_id.clone(), mod_id.clone()]);
        profile.validate().expect("dependency order is valid");

        assert_eq!(
            profile.set_load_order(vec![mod_id.clone(), library_id.clone()]),
            Err(DomainError::DependencyOrder)
        );
        assert_eq!(
            profile.set_enabled(&library_id, false),
            Err(DomainError::PackageRequiredBy(mod_id.clone()))
        );
        assert_eq!(
            profile.remove_mod(&library_id),
            Err(DomainError::PackageRequiredBy(mod_id.clone()))
        );

        profile
            .set_enabled(&mod_id, false)
            .expect("disable dependent first");
        profile
            .remove_mod(&mod_id)
            .expect("remove dependent before dependency");
        profile
            .set_enabled(&library_id, false)
            .expect("disable dependency after dependents");
        profile
            .remove_mod(&library_id)
            .expect("remove dependency after dependents");
        profile.validate().expect("empty profile remains valid");
    }

    #[test]
    fn profile_cannot_enable_a_package_with_a_missing_dependency() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let mod_id = package_id("feature-mod");
        let missing_id = package_id("missing-library");
        let mut feature = entry(false);
        feature.dependencies.push(missing_id.clone());
        profile
            .upsert_mod(mod_id.clone(), feature)
            .expect("upsert disabled mod with unresolved dependency");

        assert_eq!(
            profile.set_enabled(&mod_id, true),
            Err(DomainError::MissingDependency(missing_id))
        );
        assert!(!profile.mods[&mod_id].enabled);
        profile
            .validate()
            .expect("disabled unresolved entries can be reviewed");
    }

    #[test]
    fn profile_enabled_mutations_check_transitive_dependencies_and_preserve_state() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let root_id = package_id("root-mod");
        let library_id = package_id("library");
        let missing_id = package_id("missing-library");

        let mut root = entry(false);
        root.dependencies.push(library_id.clone());
        profile
            .upsert_mod(root_id.clone(), root)
            .expect("upsert root mod");
        let mut library = entry(false);
        library.dependencies.push(missing_id.clone());
        profile
            .upsert_mod(library_id.clone(), library)
            .expect("upsert disabled library");

        // Simulate an older profile saved before dependency invariants existed.
        profile
            .mods
            .get_mut(&library_id)
            .expect("library exists")
            .enabled = true;
        profile.load_order.push(library_id.clone());
        let before = profile.clone();
        assert_eq!(
            profile.set_enabled(&root_id, true),
            Err(DomainError::MissingDependency(missing_id))
        );
        assert_eq!(profile.mods, before.mods);
        assert_eq!(profile.load_order, before.load_order);
    }

    #[test]
    fn profile_upsert_rejects_invalid_enabled_dependencies_without_mutating_state() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let mod_id = package_id("feature-mod");
        let missing_id = package_id("missing-library");
        let mut feature = entry(true);
        feature.dependencies.push(missing_id.clone());
        let before = profile.clone();

        assert_eq!(
            profile.upsert_mod(mod_id, feature),
            Err(DomainError::MissingDependency(missing_id))
        );
        assert_eq!(profile.mods, before.mods);
        assert_eq!(profile.load_order, before.load_order);
    }

    #[test]
    fn profile_upsert_rejects_malformed_dependency_lists() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let mod_id = package_id("feature-mod");
        let dependency_id = package_id("library");
        let mut feature = entry(false);
        feature.dependencies = vec![dependency_id.clone(), dependency_id];

        assert_eq!(
            profile.upsert_mod(mod_id, feature),
            Err(DomainError::InvalidProfileData(
                "package has duplicate dependencies"
            ))
        );
        assert!(profile.mods.is_empty());
    }

    #[test]
    fn profile_rejects_order_with_missing_or_duplicate_packages() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile
            .upsert_mod(id.clone(), entry(true))
            .expect("upsert enabled mod");
        assert!(profile.set_load_order(vec![id.clone(), id]).is_err());
    }

    #[test]
    fn profile_preserves_unknown_config_fields() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile
            .upsert_mod(id.clone(), entry(false))
            .expect("upsert disabled mod");
        let config: serde_json::Value =
            serde_json::from_str(r#"{"known":true,"future":{"x":1}}"#).expect("valid JSON");
        profile
            .set_mod_config(&id, config.clone())
            .expect("configuration belongs to the profile mod");
        profile.validate().expect("profile with config is valid");
        let encoded = serde_json::to_vec(&profile).expect("profile serializes");
        let decoded: Profile = serde_json::from_slice(&encoded).expect("profile deserializes");
        assert_eq!(decoded.mod_config.values().next(), Some(&config));
    }

    #[test]
    fn profile_rejects_oversized_and_orphaned_mod_config() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile
            .upsert_mod(id.clone(), entry(false))
            .expect("upsert disabled mod");
        let oversized = serde_json::Value::String("x".repeat(MAX_MOD_CONFIG_BYTES + 1));
        assert!(profile.set_mod_config(&id, oversized).is_err());

        profile.mod_config.insert(
            package_id("missing-mod"),
            serde_json::json!({"enabled": true}),
        );
        assert!(profile.validate().is_err());
    }

    #[test]
    fn removing_profile_mod_removes_its_config_override() {
        let mut profile = Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily")
            .expect("valid profile");
        let id = package_id("example-mod");
        profile
            .upsert_mod(id.clone(), entry(false))
            .expect("upsert disabled mod");
        profile
            .set_mod_config(&id, serde_json::json!({"setting": true}))
            .expect("set profile-scoped config");

        profile.remove_mod(&id).expect("remove package and config");

        assert!(!profile.mod_config.contains_key(&id));
        profile.validate().expect("profile remains valid");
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
