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
        let update_candidates = self
            .catalogs
            .profile_mod_update_candidates(&profile, now_unix_seconds());
        let mut mods = Vec::with_capacity(profile.mods.len());
        for (package_id, entry) in &profile.mods {
            let source = serde_json::to_value(&entry.source).map_err(|error| error.to_string())?;
            let update_candidate = update_candidates.get(package_id);
            let defaults = if profile.mod_config.contains_key(package_id) {
                None
            } else {
                self.package_schema(package_id, &entry.version)
                    .ok()
                    .flatten()
                    .map(|schema| schema.defaults())
            };
            let config_json = profile
                .mod_config
                .get(package_id)
                .or(defaults.as_ref())
                .map(serde_json::to_string_pretty)
                .transpose()
                .map_err(|_| "package configuration cannot be encoded".to_owned())?
                .unwrap_or_else(|| "{}".to_owned());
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
                "has_config_override": profile.mod_config.contains_key(package_id),
                "config_json": config_json
            }));
        }
        Ok(json!({"profile_id": profile.id, "revision": revision, "mods": mods}))
    }

    pub(crate) fn set_profile_mod_config(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        config_json: String,
        expected_revision: u64,
    ) -> Result<Value, String> {
        if config_json.len() > MAX_MOD_CONFIG_BYTES {
            return Err(format!(
                "package configuration exceeds the {} byte limit",
                MAX_MOD_CONFIG_BYTES
            ));
        }
        let config: Value = serde_json::from_str(&config_json)
            .map_err(|error| format!("package configuration is not valid JSON: {error}"))?;
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or("package is not present in the selected profile")?;
        if let Some(schema) = self.package_schema(&package_id, &entry.version)? {
            schema.validate(&config)?;
        }
        if profile.mod_config.get(&package_id) == Some(&config) {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "has_config_override": true
            }));
        }
        profile
            .set_mod_config(&package_id, config)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "has_config_override": true
        }))
    }

    pub(crate) fn clear_profile_mod_config(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or("package is not present in the selected profile")?;
        let defaults = self
            .package_schema(&package_id, &entry.version)?
            .map(|schema| schema.defaults())
            .unwrap_or_else(|| json!({}));
        let revision = if profile.mod_config.remove(&package_id).is_some() {
            self.profiles
                .save(profile, expected_revision)
                .map_err(|error| error.to_string())?
        } else {
            expected_revision
        };
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "config_json": defaults.to_string(),
            "has_config_override": false
        }))
    }

    pub(crate) fn current_mod_profile(&self) -> Result<(Profile, u64), String> {
        let target = self.current_profile_target();
        if target == ProfileTarget::Unassigned && self.installations.selected_id().is_some() {
            return Err("selected installation is unavailable".to_owned());
        }
        self.profiles
            .active_profile_for(&target)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "open Mods for the selected game before importing".to_owned())
    }

    pub(crate) fn profile_for_update(
        &self,
        profile_id: &ProfileId,
        expected_revision: u64,
    ) -> Result<Profile, String> {
        let (profile, actual_revision) = self.current_mod_profile()?;
        if &profile.id != profile_id {
            return Err("the active profile changed; review the mod again".to_owned());
        }
        if actual_revision != expected_revision {
            return Err(format!(
                "profile changed since it was opened (expected revision {expected_revision}, current revision {actual_revision})"
            ));
        }
        Ok(profile)
    }

    pub(crate) fn set_profile_mod_enabled(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        enabled: bool,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let previously_enabled = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?
            .enabled;
        if previously_enabled == enabled {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "enabled": enabled,
                "load_order": profile.load_order
            }));
        }
        profile
            .set_enabled(&package_id, enabled)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile.clone(), expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "enabled": enabled,
            "load_order": profile.load_order
        }))
    }

    pub(crate) fn set_profile_mod_policy(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        version: Option<Version>,
        expected_revision: u64,
        pin: bool,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get_mut(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let existing = if pin {
            &mut entry.pinned_version
        } else {
            &mut entry.ignored_version
        };
        if *existing == version {
            return Ok(if pin {
                json!({
                    "profile_id": profile_id,
                    "revision": expected_revision,
                    "package_id": package_id,
                    "pinned_version": version
                })
            } else {
                json!({
                    "profile_id": profile_id,
                    "revision": expected_revision,
                    "package_id": package_id,
                    "ignored_version": version
                })
            });
        }
        *existing = version.clone();
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(if pin {
            json!({
                "profile_id": profile_id,
                "revision": revision,
                "package_id": package_id,
                "pinned_version": version
            })
        } else {
            json!({
                "profile_id": profile_id,
                "revision": revision,
                "package_id": package_id,
                "ignored_version": version
            })
        })
    }

    pub(crate) fn set_profile_load_order(
        &self,
        profile_id: ProfileId,
        order: Vec<PackageId>,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        if profile.load_order == order {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "load_order": order
            }));
        }
        profile
            .set_load_order(order)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile.clone(), expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "load_order": profile.load_order
        }))
    }

    pub(crate) fn remove_profile_mod(
        &mut self,
        profile_id: ProfileId,
        package_id: PackageId,
        expected_revision: u64,
        confirmed: bool,
    ) -> Result<Value, String> {
        if !confirmed {
            return Err("confirm package removal from this profile before continuing".to_owned());
        }
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let removed = profile
            .remove_mod(&package_id)
            .map_err(|error| error.to_string())?;
        let revision = self
            .profiles
            .save(profile, expected_revision)
            .map_err(|error| error.to_string())?;

        let store_cleanup_status = match removed.source {
            PackageSource::Catalog { .. } => "not-local",
            PackageSource::Local { .. } => "retained-profile-history",
        };
        if store_cleanup_status == "retained-profile-history" {
            let _ = self.diagnostics.record(
                LogLevel::Info,
                LogComponent::Package,
                "local_package_store_retained",
                "Profile entry was removed; the private package copy was retained for profile history and reuse.",
                Default::default(),
            );
        }
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "removed": true,
            "store_cleanup_status": store_cleanup_status,
            "recovery_operation": null
        }))
    }
}
