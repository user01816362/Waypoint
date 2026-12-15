//! Mod load-order, cascade toggle, and atomic bulk mod operations.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{DomainError, ModEntry, PackageId, Profile};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModTogglePreview {
    pub package_id: PackageId,
    pub target_enabled: bool,
    pub already_in_state: bool,
    pub dependencies_to_enable: Vec<PackageId>,
    pub missing_dependencies: Vec<PackageId>,
    pub dependants_to_disable: Vec<PackageId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkToggleResult {
    pub enabled: bool,
    pub changed_packages: Vec<PackageId>,
    pub skipped_missing_dependencies: BTreeMap<PackageId, Vec<PackageId>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BulkModAction {
    Enable,
    Disable,
    Remove,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkModOutcome {
    pub action: BulkModAction,
    pub changed_packages: Vec<PackageId>,
    pub affected_dependencies: Vec<PackageId>,
    pub skipped: BTreeMap<PackageId, String>,
}

fn collect_enable_dependencies(
    mods: &BTreeMap<PackageId, ModEntry>,
    current: &PackageId,
    visited: &mut BTreeSet<PackageId>,
    missing: &mut BTreeSet<PackageId>,
    to_enable: &mut Vec<PackageId>,
) {
    let Some(entry) = mods.get(current) else {
        return;
    };
    let mut dependencies: Vec<&PackageId> = entry.dependencies.iter().collect();
    dependencies.sort();
    for dependency in dependencies {
        if !mods.contains_key(dependency) {
            missing.insert(dependency.clone());
            continue;
        }
        if !visited.insert(dependency.clone()) {
            continue;
        }
        collect_enable_dependencies(mods, dependency, visited, missing, to_enable);
        if mods
            .get(dependency)
            .is_some_and(|dep_entry| !dep_entry.enabled)
        {
            to_enable.push(dependency.clone());
        }
    }
}

fn collect_missing_and_check_cycle(
    mods: &BTreeMap<PackageId, ModEntry>,
    current: &PackageId,
    visiting: &mut BTreeSet<PackageId>,
    visited: &mut BTreeSet<PackageId>,
    missing: &mut BTreeSet<PackageId>,
) -> bool {
    if !visiting.insert(current.clone()) {
        return true;
    }
    let mut has_cycle = false;
    if let Some(entry) = mods.get(current) {
        let mut dependencies: Vec<&PackageId> = entry.dependencies.iter().collect();
        dependencies.sort();
        for dependency in dependencies {
            if !mods.contains_key(dependency) {
                missing.insert(dependency.clone());
                continue;
            }
            if visiting.contains(dependency) {
                has_cycle = true;
                continue;
            }
            if visited.contains(dependency) {
                continue;
            }
            if collect_missing_and_check_cycle(mods, dependency, visiting, visited, missing) {
                has_cycle = true;
            }
        }
    }
    visiting.remove(current);
    visited.insert(current.clone());
    has_cycle
}

fn kahn_topological_sort(
    mods: &BTreeMap<PackageId, ModEntry>,
    nodes: &BTreeSet<PackageId>,
) -> Vec<PackageId> {
    let mut in_degree = BTreeMap::<PackageId, usize>::new();
    let mut dependents = BTreeMap::<PackageId, Vec<PackageId>>::new();
    for id in nodes {
        in_degree.insert(id.clone(), 0);
        dependents.insert(id.clone(), Vec::new());
    }
    for id in nodes {
        if let Some(entry) = mods.get(id) {
            for dep in &entry.dependencies {
                if nodes.contains(dep) {
                    if let Some(list) = dependents.get_mut(dep) {
                        list.push(id.clone());
                    }
                    if let Some(degree) = in_degree.get_mut(id) {
                        *degree += 1;
                    }
                }
            }
        }
    }
    let mut ready = BTreeSet::new();
    for (id, &degree) in &in_degree {
        if degree == 0 {
            ready.insert(id.clone());
        }
    }
    let mut ordered = Vec::with_capacity(nodes.len());
    while let Some(id) = ready.pop_first() {
        ordered.push(id.clone());
        if let Some(list) = dependents.get(&id) {
            for dep_of_id in list {
                if let Some(degree) = in_degree.get_mut(dep_of_id) {
                    *degree -= 1;
                    if *degree == 0 {
                        ready.insert(dep_of_id.clone());
                    }
                }
            }
        }
    }
    ordered
}

fn kahn_reverse_topological_sort(
    mods: &BTreeMap<PackageId, ModEntry>,
    nodes: &BTreeSet<PackageId>,
    only_enabled_blockers: bool,
) -> Vec<PackageId> {
    let mut out_degree = BTreeMap::<PackageId, usize>::new();
    for id in nodes {
        out_degree.insert(id.clone(), 0);
    }
    for (other_id, other_entry) in mods {
        if only_enabled_blockers && !other_entry.enabled {
            continue;
        }
        for dep in &other_entry.dependencies {
            if dep == other_id {
                continue;
            }
            if let Some(degree) = out_degree.get_mut(dep) {
                *degree += 1;
            }
        }
    }
    let mut ready = BTreeSet::new();
    for (id, &degree) in &out_degree {
        if degree == 0 {
            ready.insert(id.clone());
        }
    }
    let mut ordered = Vec::with_capacity(nodes.len());
    while let Some(id) = ready.pop_first() {
        ordered.push(id.clone());
        if let Some(entry) = mods.get(&id) {
            for dep in &entry.dependencies {
                if dep == &id {
                    continue;
                }
                if let Some(degree) = out_degree.get_mut(dep) {
                    *degree -= 1;
                    if *degree == 0 {
                        ready.insert(dep.clone());
                    }
                }
            }
        }
    }
    ordered
}

impl Profile {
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

    pub fn preview_toggle(
        &self,
        package_id: &PackageId,
        enabled: bool,
    ) -> Result<ModTogglePreview, DomainError> {
        let entry = self
            .mods
            .get(package_id)
            .ok_or(DomainError::UnknownPackage)?;
        if entry.enabled == enabled {
            return Ok(ModTogglePreview {
                package_id: package_id.clone(),
                target_enabled: enabled,
                already_in_state: true,
                dependencies_to_enable: Vec::new(),
                missing_dependencies: Vec::new(),
                dependants_to_disable: Vec::new(),
            });
        }
        if enabled {
            let mut visited = BTreeSet::from([package_id.clone()]);
            let mut missing = BTreeSet::new();
            let mut dependencies_to_enable = Vec::new();
            collect_enable_dependencies(
                &self.mods,
                package_id,
                &mut visited,
                &mut missing,
                &mut dependencies_to_enable,
            );
            return Ok(ModTogglePreview {
                package_id: package_id.clone(),
                target_enabled: true,
                already_in_state: false,
                dependencies_to_enable,
                missing_dependencies: missing.into_iter().collect(),
                dependants_to_disable: Vec::new(),
            });
        }

        let mut affected = BTreeSet::new();
        let mut queue = VecDeque::from([package_id.clone()]);
        while let Some(current) = queue.pop_front() {
            for (candidate_id, candidate_entry) in &self.mods {
                if candidate_entry.enabled
                    && candidate_id != package_id
                    && candidate_entry.dependencies.contains(&current)
                    && affected.insert(candidate_id.clone())
                {
                    queue.push_back(candidate_id.clone());
                }
            }
        }
        let mut dependants_to_disable = Vec::with_capacity(affected.len());
        let mut placed = BTreeSet::new();
        for id in self.load_order.iter().rev() {
            if affected.contains(id) && placed.insert(id.clone()) {
                dependants_to_disable.push(id.clone());
            }
        }
        for id in affected.iter().rev() {
            if placed.insert(id.clone()) {
                dependants_to_disable.push(id.clone());
            }
        }
        Ok(ModTogglePreview {
            package_id: package_id.clone(),
            target_enabled: false,
            already_in_state: false,
            dependencies_to_enable: Vec::new(),
            missing_dependencies: Vec::new(),
            dependants_to_disable,
        })
    }

    pub fn set_enabled_with_cascade(
        &mut self,
        package_id: &PackageId,
        enabled: bool,
        cascade: bool,
    ) -> Result<Vec<PackageId>, DomainError> {
        if !cascade {
            let previously_enabled = self
                .mods
                .get(package_id)
                .ok_or(DomainError::UnknownPackage)?
                .enabled;
            self.set_enabled(package_id, enabled)?;
            return Ok(if previously_enabled == enabled {
                Vec::new()
            } else {
                vec![package_id.clone()]
            });
        }

        let preview = self.preview_toggle(package_id, enabled)?;
        if preview.already_in_state {
            return Ok(Vec::new());
        }

        let mut candidate = self.clone();
        let changed = if enabled {
            if let Some(missing) = preview.missing_dependencies.first() {
                return Err(DomainError::MissingDependency(missing.clone()));
            }
            let mut changed = preview.dependencies_to_enable;
            changed.push(package_id.clone());
            for id in &changed {
                candidate
                    .mods
                    .get_mut(id)
                    .ok_or(DomainError::UnknownPackage)?
                    .enabled = true;
                if !candidate.load_order.contains(id) {
                    candidate.load_order.push(id.clone());
                }
            }
            let order = candidate.topological_order_with(None, &candidate.load_order)?;
            candidate.load_order = order;
            changed
        } else {
            let mut changed = preview.dependants_to_disable;
            changed.push(package_id.clone());
            let disable_set: BTreeSet<&PackageId> = changed.iter().collect();
            for id in &changed {
                candidate
                    .mods
                    .get_mut(id)
                    .ok_or(DomainError::UnknownPackage)?
                    .enabled = false;
            }
            candidate.load_order.retain(|id| !disable_set.contains(id));
            changed
        };
        candidate.validate()?;
        *self = candidate;
        Ok(changed)
    }

    pub fn set_all_enabled(&mut self, enabled: bool) -> Result<BulkToggleResult, DomainError> {
        let mut candidate = self.clone();
        if !enabled {
            let mut changed_packages = Vec::new();
            let mut seen = BTreeSet::new();
            for id in &candidate.load_order {
                if candidate.mods.get(id).is_some_and(|entry| entry.enabled)
                    && seen.insert(id.clone())
                {
                    changed_packages.push(id.clone());
                }
            }
            for (id, entry) in &mut candidate.mods {
                if entry.enabled {
                    if seen.insert(id.clone()) {
                        changed_packages.push(id.clone());
                    }
                    entry.enabled = false;
                }
            }
            candidate.load_order.clear();
            candidate.validate()?;
            *self = candidate;
            return Ok(BulkToggleResult {
                enabled: false,
                changed_packages,
                skipped_missing_dependencies: BTreeMap::new(),
            });
        }

        let mut skipped_missing_dependencies = BTreeMap::new();
        let mut newly_enabled = BTreeSet::new();
        for (package_id, entry) in &self.mods {
            let mut visiting = BTreeSet::new();
            let mut visited = BTreeSet::new();
            let mut missing = BTreeSet::new();
            let has_cycle = collect_missing_and_check_cycle(
                &self.mods,
                package_id,
                &mut visiting,
                &mut visited,
                &mut missing,
            );
            if !missing.is_empty() {
                skipped_missing_dependencies
                    .insert(package_id.clone(), missing.into_iter().collect());
                continue;
            }
            if has_cycle || entry.enabled {
                continue;
            }
            newly_enabled.insert(package_id.clone());
        }

        for id in &newly_enabled {
            candidate
                .mods
                .get_mut(id)
                .ok_or(DomainError::UnknownPackage)?
                .enabled = true;
            if !candidate.load_order.contains(id) {
                candidate.load_order.push(id.clone());
            }
        }
        let order = candidate.topological_order_with(None, &candidate.load_order)?;
        candidate.load_order = order;
        candidate.validate()?;
        let changed_packages = candidate
            .load_order
            .iter()
            .filter(|id| newly_enabled.contains(*id))
            .cloned()
            .collect();
        *self = candidate;
        Ok(BulkToggleResult {
            enabled: true,
            changed_packages,
            skipped_missing_dependencies,
        })
    }

    pub fn move_in_load_order(
        &mut self,
        package_id: &PackageId,
        target_index: usize,
    ) -> Result<Vec<PackageId>, DomainError> {
        let entry = self
            .mods
            .get(package_id)
            .ok_or(DomainError::UnknownPackage)?;
        if !entry.enabled {
            return Err(DomainError::InvalidLoadOrder);
        }
        let current_index = self
            .load_order
            .iter()
            .position(|id| id == package_id)
            .ok_or(DomainError::InvalidLoadOrder)?;
        let clamped_index = target_index.min(self.load_order.len().saturating_sub(1));
        let mut candidate = self.load_order.clone();
        let moved = candidate.remove(current_index);
        candidate.insert(clamped_index, moved);
        self.validate_enabled_dependencies_with(None, &candidate)?;
        self.load_order = candidate;
        Ok(self.load_order.clone())
    }

    /// Atomically enable, disable, or remove a batch of packages while
    /// preserving dependency and load-order invariants.
    pub fn apply_bulk_mod_action(
        &mut self,
        action: BulkModAction,
        package_ids: &[PackageId],
        cascade: bool,
    ) -> Result<BulkModOutcome, DomainError> {
        let mut requested_set = BTreeSet::new();
        for id in package_ids {
            if !self.mods.contains_key(id) {
                return Err(DomainError::UnknownPackage);
            }
            requested_set.insert(id.clone());
        }
        if requested_set.is_empty() {
            return Ok(BulkModOutcome {
                action,
                changed_packages: Vec::new(),
                affected_dependencies: Vec::new(),
                skipped: BTreeMap::new(),
            });
        }

        let mut candidate = self.clone();
        let mut skipped = BTreeMap::new();
        let (changed_packages, affected_dependencies) = match action {
            BulkModAction::Enable => {
                candidate.bulk_enable_candidate(&requested_set, cascade, &mut skipped)?
            }
            BulkModAction::Disable => {
                candidate.bulk_disable_candidate(&requested_set, cascade, &mut skipped)?
            }
            BulkModAction::Remove => {
                candidate.bulk_remove_candidate(&requested_set, cascade, &mut skipped)?
            }
        };

        candidate.validate()?;
        *self = candidate;
        Ok(BulkModOutcome {
            action,
            changed_packages,
            affected_dependencies,
            skipped,
        })
    }

    fn bulk_enable_candidate(
        &mut self,
        requested_set: &BTreeSet<PackageId>,
        cascade: bool,
        skipped: &mut BTreeMap<PackageId, String>,
    ) -> Result<(Vec<PackageId>, Vec<PackageId>), DomainError> {
        let mut pending = BTreeSet::new();
        if cascade {
            for id in requested_set {
                if self.mods.get(id).is_some_and(|entry| entry.enabled) {
                    continue;
                }
                let mut visiting = BTreeSet::new();
                let mut visited = BTreeSet::new();
                let mut missing = BTreeSet::new();
                let has_cycle = collect_missing_and_check_cycle(
                    &self.mods,
                    id,
                    &mut visiting,
                    &mut visited,
                    &mut missing,
                );
                if !missing.is_empty() {
                    skipped.insert(id.clone(), "missing-dependency".to_owned());
                    continue;
                }
                if has_cycle {
                    skipped.insert(id.clone(), "dependency-cycle".to_owned());
                    continue;
                }
                let mut dep_visited = BTreeSet::from([id.clone()]);
                let mut dep_missing = BTreeSet::new();
                let mut deps_to_enable = Vec::new();
                collect_enable_dependencies(
                    &self.mods,
                    id,
                    &mut dep_visited,
                    &mut dep_missing,
                    &mut deps_to_enable,
                );
                for dep in deps_to_enable {
                    pending.insert(dep);
                }
                pending.insert(id.clone());
            }
        } else {
            for id in requested_set {
                if self.mods.get(id).is_some_and(|entry| !entry.enabled) {
                    pending.insert(id.clone());
                }
            }
            loop {
                let mut to_skip = Vec::new();
                for id in &pending {
                    let Some(entry) = self.mods.get(id) else {
                        continue;
                    };
                    if entry
                        .dependencies
                        .iter()
                        .any(|dep| !self.mods.contains_key(dep))
                    {
                        to_skip.push((id.clone(), "missing-dependency"));
                        continue;
                    }
                    let has_disabled_dep = entry.dependencies.iter().any(|dep| {
                        let dep_enabled = self.mods.get(dep).is_some_and(|e| e.enabled);
                        !dep_enabled && !pending.contains(dep)
                    });
                    if has_disabled_dep {
                        to_skip.push((id.clone(), "dependency-disabled"));
                    }
                }
                if to_skip.is_empty() {
                    break;
                }
                for (id, reason) in to_skip {
                    pending.remove(&id);
                    skipped.insert(id, reason.to_owned());
                }
            }
        }

        let ordered = kahn_topological_sort(&self.mods, &pending);
        if ordered.len() < pending.len() {
            let ordered_set: BTreeSet<&PackageId> = ordered.iter().collect();
            for id in &pending {
                if !ordered_set.contains(id) && requested_set.contains(id) {
                    skipped.insert(id.clone(), "dependency-cycle".to_owned());
                }
            }
        }

        for id in &ordered {
            self.mods
                .get_mut(id)
                .ok_or(DomainError::UnknownPackage)?
                .enabled = true;
            if !self.load_order.contains(id) {
                self.load_order.push(id.clone());
            }
        }
        if !ordered.is_empty() {
            self.load_order = self.topological_order_with(None, &self.load_order)?;
        }
        let affected_dependencies = ordered
            .iter()
            .filter(|id| !requested_set.contains(*id))
            .cloned()
            .collect();
        Ok((ordered, affected_dependencies))
    }

    fn bulk_disable_candidate(
        &mut self,
        requested_set: &BTreeSet<PackageId>,
        cascade: bool,
        skipped: &mut BTreeMap<PackageId, String>,
    ) -> Result<(Vec<PackageId>, Vec<PackageId>), DomainError> {
        let mut pending: BTreeSet<PackageId> = requested_set
            .iter()
            .filter(|id| self.mods.get(*id).is_some_and(|entry| entry.enabled))
            .cloned()
            .collect();

        if cascade {
            let mut queue: VecDeque<PackageId> = pending.iter().cloned().collect();
            while let Some(current) = queue.pop_front() {
                for (mod_id, entry) in &self.mods {
                    if entry.enabled
                        && entry.dependencies.contains(&current)
                        && pending.insert(mod_id.clone())
                    {
                        queue.push_back(mod_id.clone());
                    }
                }
            }
        }

        let ordered = kahn_reverse_topological_sort(&self.mods, &pending, true);
        let disabled_set: BTreeSet<&PackageId> = ordered.iter().collect();
        for id in &pending {
            if !disabled_set.contains(id) && requested_set.contains(id) {
                skipped.insert(id.clone(), "required-by-dependent".to_owned());
            }
        }

        for id in &ordered {
            self.mods
                .get_mut(id)
                .ok_or(DomainError::UnknownPackage)?
                .enabled = false;
        }
        self.load_order.retain(|id| !disabled_set.contains(id));

        let affected_dependencies = ordered
            .iter()
            .filter(|id| !requested_set.contains(*id))
            .cloned()
            .collect();
        Ok((ordered, affected_dependencies))
    }

    fn bulk_remove_candidate(
        &mut self,
        requested_set: &BTreeSet<PackageId>,
        cascade: bool,
        skipped: &mut BTreeMap<PackageId, String>,
    ) -> Result<(Vec<PackageId>, Vec<PackageId>), DomainError> {
        let mut pending = requested_set.clone();

        if cascade {
            let mut queue: VecDeque<PackageId> = pending.iter().cloned().collect();
            while let Some(current) = queue.pop_front() {
                for (mod_id, entry) in &self.mods {
                    if entry.dependencies.contains(&current) && pending.insert(mod_id.clone()) {
                        queue.push_back(mod_id.clone());
                    }
                }
            }
        }

        // Any unselected mod (and everything it depends on) must remain intact.
        let mut retained: BTreeSet<PackageId> = self
            .mods
            .keys()
            .filter(|id| !pending.contains(*id))
            .cloned()
            .collect();
        let mut queue: VecDeque<PackageId> = retained.iter().cloned().collect();
        while let Some(current) = queue.pop_front() {
            if let Some(entry) = self.mods.get(&current) {
                for dep in &entry.dependencies {
                    if pending.contains(dep) && retained.insert(dep.clone()) {
                        queue.push_back(dep.clone());
                    }
                }
            }
        }

        let mut removable = BTreeSet::new();
        for id in &pending {
            if retained.contains(id) {
                if requested_set.contains(id) {
                    skipped.insert(id.clone(), "required-by-dependent".to_owned());
                }
            } else {
                removable.insert(id.clone());
            }
        }

        let mut ordered = kahn_reverse_topological_sort(&self.mods, &removable, false);
        if ordered.len() < removable.len() {
            let placed: BTreeSet<PackageId> = ordered.iter().cloned().collect();
            for id in &removable {
                if !placed.contains(id) {
                    ordered.push(id.clone());
                }
            }
        }

        let removed_set: BTreeSet<&PackageId> = ordered.iter().collect();
        for id in &ordered {
            self.mods.remove(id);
            self.mod_config.remove(id);
        }
        self.load_order.retain(|id| !removed_set.contains(id));

        let affected_dependencies = ordered
            .iter()
            .filter(|id| !requested_set.contains(*id))
            .cloned()
            .collect();
        Ok((ordered, affected_dependencies))
    }
}
