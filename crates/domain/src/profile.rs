//! Core profile model, package entries, and fundamental CRUD invariants.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    CatalogId, DomainError, MAX_MOD_CONFIG_BYTES, PROFILE_SCHEMA_VERSION, PackageId, ProfileId,
    ProfileTarget, Version, validate_mod_entry, validate_profile_name, validate_relative_path,
    validate_sha256,
};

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

    pub(crate) fn topological_order_with<'a>(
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

    pub(crate) fn validate_enabled_dependencies_with(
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
}
