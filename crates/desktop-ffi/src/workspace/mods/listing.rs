use super::*;

impl CoreState {
    pub(crate) fn list_profile_mods(&self, profile_id: &ProfileId) -> Result<Value, String> {
        let (profile, revision) = self
            .profiles
            .get(profile_id)
            .map_err(|error| error.to_string())?;
        let positions = profile
            .load_order
            .iter()
            .enumerate()
            .map(|(index, package_id)| (package_id.clone(), index))
            .collect::<BTreeMap<_, _>>();
        let enabled_load_order: Vec<(PackageId, Version)> = profile
            .load_order
            .iter()
            .filter_map(|id| {
                profile
                    .mods
                    .get(id)
                    .filter(|entry| entry.enabled)
                    .map(|entry| (id.clone(), entry.version.clone()))
            })
            .collect();
        let file_conflicts = self.packages.profile_file_conflicts(&enabled_load_order);
        let mut conflict_counts = BTreeMap::<PackageId, usize>::new();
        let mut conflicting_packages = BTreeMap::<PackageId, BTreeSet<PackageId>>::new();
        for conflict in &file_conflicts {
            for package_id in &conflict.packages {
                *conflict_counts.entry(package_id.clone()).or_default() += 1;
                let peers = conflicting_packages.entry(package_id.clone()).or_default();
                for other_id in &conflict.packages {
                    if other_id != package_id {
                        peers.insert(other_id.clone());
                    }
                }
            }
        }
        let update_candidates = self
            .catalogs
            .profile_mod_update_candidates(&profile, now_unix_seconds());
        let mut mods = Vec::with_capacity(profile.mods.len());
        for (package_id, entry) in &profile.mods {
            let source = serde_json::to_value(&entry.source).map_err(|error| error.to_string())?;
            let update_candidate = update_candidates.get(package_id);
            let user_config = user_mod_config(profile.mod_config.get(package_id));
            let has_config_override = user_config.is_some();
            let defaults = if has_config_override {
                None
            } else {
                self.package_schema(package_id, &entry.version)
                    .ok()
                    .flatten()
                    .map(|schema| schema.defaults())
            };
            let config_json = user_config
                .as_ref()
                .or(defaults.as_ref())
                .map(serde_json::to_string_pretty)
                .transpose()
                .map_err(|_| "package configuration cannot be encoded".to_owned())?
                .unwrap_or_else(|| "{}".to_owned());
            let peers: Vec<PackageId> = conflicting_packages
                .get(package_id)
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            mods.push(json!({
                "package_id": package_id,
                "version": entry.version,
                "enabled": entry.enabled,
                "source": source,
                "dependencies": entry.dependencies,
                "pinned_version": entry.pinned_version,
                "ignored_version": entry.ignored_version,
                "update_candidate": update_candidate,
                "load_order_index": positions.get(package_id),
                "has_config_override": has_config_override,
                "config_json": config_json,
                "conflict_count": conflict_counts.get(package_id).copied().unwrap_or(0),
                "conflicting_packages": peers
            }));
        }
        Ok(json!({
            "profile_id": profile.id,
            "revision": revision,
            "load_order": profile.load_order,
            "file_conflicts": file_conflicts,
            "mods": mods
        }))
    }
}
