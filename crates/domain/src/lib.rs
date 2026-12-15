//! Shared product types and invariants for Waypoint's manager workflows.

pub mod fs_atomic;
pub use fs_atomic::sha256_eq;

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
#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ProfileTarget {
    #[default]
    Unassigned,
    Installation {
        installation_id: String,
    },
    Game {
        game_id: GameId,
    },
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
            || value == "."
            || value == ".."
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
        self.validate_enabled_dependencies_with(None, &self.load_order)?;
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
        let order = self.topological_order_with(Some((&package_id, &entry)), &order)?;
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

    fn topological_order_with<'a>(
        &'a self,
        replacement: Option<(&'a PackageId, &'a ModEntry)>,
        order: &'a [PackageId],
    ) -> Result<Vec<PackageId>, DomainError> {
        let mut entries = BTreeMap::<&PackageId, &ModEntry>::new();
        for (package_id, existing_entry) in &self.mods {
            let entry = match replacement {
                Some((replacement_id, replacement_entry)) if replacement_id == package_id => {
                    replacement_entry
                }
                _ => existing_entry,
            };
            if entry.enabled {
                entries.insert(package_id, entry);
            }
        }
        if let Some((replacement_id, replacement_entry)) = replacement {
            if replacement_entry.enabled {
                entries.insert(replacement_id, replacement_entry);
            } else {
                entries.remove(replacement_id);
            }
        }

        let positions = order
            .iter()
            .enumerate()
            .map(|(index, package_id)| (package_id, index))
            .collect::<BTreeMap<_, _>>();
        if positions.len() != order.len() || positions.len() != entries.len() {
            return Err(DomainError::InvalidLoadOrder);
        }

        let mut needs_reorder = false;
        for (&package_id, &entry) in &entries {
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
                let dependency_position = positions
                    .get(dependency)
                    .copied()
                    .ok_or(DomainError::InvalidLoadOrder)?;
                if dependency_position >= package_position {
                    needs_reorder = true;
                }
            }
        }

        if !needs_reorder {
            return Ok(order.to_vec());
        }

        let count = order.len();
        let mut in_degree = vec![0_usize; count];
        let mut dependents = vec![Vec::<usize>::new(); count];
        for (index, package_id) in order.iter().enumerate() {
            let entry = entries
                .get(package_id)
                .ok_or(DomainError::InvalidLoadOrder)?;
            for dependency in &entry.dependencies {
                let dependency_index = positions
                    .get(dependency)
                    .copied()
                    .ok_or(DomainError::InvalidLoadOrder)?;
                dependents[dependency_index].push(index);
                in_degree[index] += 1;
            }
        }

        let mut ready = BTreeSet::new();
        for (index, degree) in in_degree.iter().enumerate() {
            if *degree == 0 {
                ready.insert(index);
            }
        }
        let mut sorted = Vec::with_capacity(count);
        while let Some(index) = ready.pop_first() {
            sorted.push(order[index].clone());
            for &dependent in &dependents[index] {
                in_degree[dependent] -= 1;
                if in_degree[dependent] == 0 {
                    ready.insert(dependent);
                }
            }
        }
        if sorted.len() != count {
            return Err(DomainError::DependencyOrder);
        }
        Ok(sorted)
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
    if name.chars().any(char::is_control) || name.len() > 80 {
        return Err(DomainError::InvalidProfileName);
    }
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 80 {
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
mod tests;
