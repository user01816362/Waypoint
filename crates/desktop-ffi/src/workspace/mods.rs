use super::*;

const CFG_FILES_CONFIG_KEY: &str = "__waypoint_cfg_files";

fn user_mod_config(stored: Option<&Value>) -> Option<Value> {
    match stored {
        None => None,
        Some(Value::Object(map)) => {
            let mut filtered = map.clone();
            let had_cfg_files = filtered.remove(CFG_FILES_CONFIG_KEY).is_some();
            if had_cfg_files && filtered.is_empty() {
                None
            } else {
                Some(Value::Object(filtered))
            }
        }
        Some(other) => Some(other.clone()),
    }
}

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
        let mut config: Value = serde_json::from_str(&config_json)
            .map_err(|error| format!("package configuration is not valid JSON: {error}"))?;
        if config
            .as_object()
            .is_some_and(|object| object.contains_key(CFG_FILES_CONFIG_KEY))
        {
            return Err("package configuration cannot set reserved internal keys".to_owned());
        }
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or("package is not present in the selected profile")?;
        if let Some(schema) = self.package_schema(&package_id, &entry.version)? {
            schema.validate(&config)?;
        }
        let existing_cfg_files = profile
            .mod_config
            .get(&package_id)
            .and_then(Value::as_object)
            .and_then(|object| object.get(CFG_FILES_CONFIG_KEY))
            .cloned();
        if let Some(cfg_files) = existing_cfg_files {
            let Some(object) = config.as_object_mut() else {
                return Err(
                    "package configuration must be a JSON object when config file overrides exist"
                        .to_owned(),
                );
            };
            object.insert(CFG_FILES_CONFIG_KEY.to_owned(), cfg_files);
        }
        let has_config_override = user_mod_config(Some(&config)).is_some();
        if profile.mod_config.get(&package_id) == Some(&config) {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "has_config_override": has_config_override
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
            "has_config_override": has_config_override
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
            .package_schema(&package_id, &entry.version)
            .ok()
            .flatten()
            .map(|schema| schema.defaults())
            .unwrap_or_else(|| json!({}));
        let mut changed = false;
        let mut remove_package_entry = false;
        match profile.mod_config.get_mut(&package_id) {
            Some(Value::Object(map)) => {
                let preserved_cfg = map.remove(CFG_FILES_CONFIG_KEY);
                let had_user_keys = !map.is_empty();
                map.clear();
                if let Some(cfg_files) = preserved_cfg {
                    let keep_cfg = cfg_files
                        .as_object()
                        .is_none_or(|cfg_map| !cfg_map.is_empty());
                    if keep_cfg {
                        map.insert(CFG_FILES_CONFIG_KEY.to_owned(), cfg_files);
                        changed = had_user_keys;
                    } else {
                        remove_package_entry = true;
                        changed = true;
                    }
                } else {
                    remove_package_entry = true;
                    changed = true;
                }
            }
            Some(_) => {
                remove_package_entry = true;
                changed = true;
            }
            None => {}
        }
        if remove_package_entry {
            profile.mod_config.remove(&package_id);
        }
        let revision = if changed {
            self.profiles
                .save(profile, expected_revision)
                .map_err(|error| error.to_string())?
        } else {
            expected_revision
        };
        let config_json =
            serde_json::to_string_pretty(&defaults).unwrap_or_else(|_| "{}".to_owned());
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "config_json": config_json,
            "has_config_override": false
        }))
    }

    pub(crate) fn current_mod_profile(&self) -> Result<(Profile, u64), String> {
        let target = self.resolved_current_profile_target()?;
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
        cascade: bool,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        if !profile.mods.contains_key(&package_id) {
            return Err("package is not present in the selected profile".to_owned());
        }
        let affected_packages = profile
            .set_enabled_with_cascade(&package_id, enabled, cascade)
            .map_err(|error| error.to_string())?;
        if affected_packages.is_empty() {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "enabled": enabled,
                "affected_packages": affected_packages,
                "load_order": profile.load_order
            }));
        }
        let revision = self
            .profiles
            .save(profile.clone(), expected_revision)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "enabled": enabled,
            "affected_packages": affected_packages,
            "load_order": profile.load_order
        }))
    }

    pub(crate) fn preview_mod_toggle(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        enabled: bool,
    ) -> Result<Value, String> {
        let (profile, revision) = self
            .profiles
            .get(&profile_id)
            .map_err(|error| error.to_string())?;
        let preview = profile
            .preview_toggle(&package_id, enabled)
            .map_err(|error| error.to_string())?;
        Ok(json!({
            "profile_id": profile.id,
            "revision": revision,
            "package_id": preview.package_id,
            "target_enabled": preview.target_enabled,
            "already_in_state": preview.already_in_state,
            "dependencies_to_enable": preview.dependencies_to_enable,
            "missing_dependencies": preview.missing_dependencies,
            "dependants_to_disable": preview.dependants_to_disable
        }))
    }

    pub(crate) fn set_all_profile_mods_enabled(
        &self,
        profile_id: ProfileId,
        enabled: bool,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let outcome = profile
            .set_all_enabled(enabled)
            .map_err(|error| error.to_string())?;
        let revision = if outcome.changed_packages.is_empty() {
            expected_revision
        } else {
            self.profiles
                .save(profile.clone(), expected_revision)
                .map_err(|error| error.to_string())?
        };
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "enabled": outcome.enabled,
            "changed_packages": outcome.changed_packages,
            "skipped_missing_dependencies": outcome.skipped_missing_dependencies,
            "load_order": profile.load_order
        }))
    }

    pub(crate) fn reorder_profile_mod(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        target_index: usize,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let previous = profile.load_order.clone();
        let load_order = profile
            .move_in_load_order(&package_id, target_index)
            .map_err(|error| error.to_string())?;
        let revision = if load_order == previous {
            expected_revision
        } else {
            self.profiles
                .save(profile, expected_revision)
                .map_err(|error| error.to_string())?
        };
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "load_order": load_order
        }))
    }

    pub(crate) fn analyze_profile_health(&self, profile_id: &ProfileId) -> Result<Value, String> {
        let (profile, revision) = self
            .profiles
            .get(profile_id)
            .map_err(|error| error.to_string())?;
        let mut issues = Vec::new();
        let mut error_count = 0_usize;
        let mut warning_count = 0_usize;
        let mut file_conflict_count = 0_usize;
        let mut missing_dependency_count = 0_usize;
        let mut disabled_dependency_count = 0_usize;
        let mut update_available_count = 0_usize;

        for (package_id, entry) in &profile.mods {
            let mut missing = Vec::new();
            let mut disabled = Vec::new();
            for dependency in &entry.dependencies {
                match profile.mods.get(dependency) {
                    None => missing.push(dependency.clone()),
                    Some(dep_entry) if !dep_entry.enabled => disabled.push(dependency.clone()),
                    Some(_) => {}
                }
            }
            missing.sort();
            disabled.sort();
            if !missing.is_empty() {
                missing_dependency_count += missing.len();
                error_count += 1;
                issues.push(json!({
                    "severity": "error",
                    "code": "missing-dependency",
                    "package_id": package_id,
                    "related_packages": missing,
                    "detail": "Required dependencies are missing from this profile.",
                    "fixable_action": null
                }));
            }
            if !disabled.is_empty() {
                disabled_dependency_count += disabled.len();
                warning_count += 1;
                issues.push(json!({
                    "severity": "warning",
                    "code": "disabled-dependency",
                    "package_id": package_id,
                    "related_packages": disabled,
                    "detail": "One or more required dependencies are currently disabled.",
                    "fixable_action": "enable-dependencies"
                }));
            }
        }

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
        for conflict in self.packages.profile_file_conflicts(&enabled_load_order) {
            if conflict.identical_content {
                continue;
            }
            file_conflict_count += 1;
            warning_count += 1;
            issues.push(json!({
                "severity": "warning",
                "code": "file-conflict",
                "package_id": conflict.winning_package_id,
                "related_packages": conflict.packages,
                "detail": format!(
                    "File '{}' is overwritten by {} (last in load order wins).",
                    conflict.relative_path, conflict.winning_package_id
                ),
                "fixable_action": null
            }));
        }

        for (package_id, entry) in &profile.mods {
            if let Err(error) = self
                .packages
                .verify_installed_package(package_id, &entry.version)
            {
                let (issue_code, detail) = match error {
                    waypoint_packages::PackageError::Io(io_error)
                        if io_error.kind() == std::io::ErrorKind::NotFound =>
                    {
                        (
                            "package-files-missing",
                            "Installed package files are missing from the local package store.",
                        )
                    }
                    _ => (
                        "package-integrity-failed",
                        "Installed package files failed ownership or integrity verification.",
                    ),
                };
                error_count += 1;
                issues.push(json!({
                    "severity": "error",
                    "code": issue_code,
                    "package_id": package_id,
                    "related_packages": [],
                    "detail": detail,
                    "fixable_action": null
                }));
            }
        }

        let update_candidates = self
            .catalogs
            .profile_mod_update_candidates(&profile, now_unix_seconds());
        for (package_id, candidate) in &update_candidates {
            if candidate.get("status").and_then(Value::as_str) == Some("available") {
                update_available_count += 1;
                let candidate_version = candidate
                    .get("candidate_version")
                    .and_then(Value::as_str)
                    .unwrap_or("newer");
                issues.push(json!({
                    "severity": "info",
                    "code": "update-available",
                    "package_id": package_id,
                    "related_packages": [],
                    "detail": format!("Version {candidate_version} is available in the catalog."),
                    "fixable_action": null
                }));
            }
        }

        if profile.target == ProfileTarget::Unassigned {
            issues.push(json!({
                "severity": "info",
                "code": "unassigned-profile-scope",
                "package_id": null,
                "related_packages": [],
                "detail": "Profile is not assigned to a specific game installation.",
                "fixable_action": null
            }));
        }

        let status = if error_count > 0 {
            "error"
        } else if warning_count > 0 {
            "warning"
        } else {
            "healthy"
        };

        Ok(json!({
            "profile_id": profile.id,
            "revision": revision,
            "status": status,
            "error_count": error_count,
            "warning_count": warning_count,
            "file_conflict_count": file_conflict_count,
            "missing_dependency_count": missing_dependency_count,
            "disabled_dependency_count": disabled_dependency_count,
            "update_available_count": update_available_count,
            "issues": issues
        }))
    }

    pub(crate) fn list_profile_config_files(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
    ) -> Result<Value, String> {
        let (profile, revision) = self
            .profiles
            .get(&profile_id)
            .map_err(|error| error.to_string())?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let base_files = self
            .packages
            .list_package_config_files(&package_id, &entry.version)
            .map_err(|error| error.to_string())?;
        let overrides = profile
            .mod_config
            .get(&package_id)
            .and_then(Value::as_object)
            .and_then(|object| object.get(CFG_FILES_CONFIG_KEY))
            .and_then(Value::as_object);

        let mut files = Vec::with_capacity(base_files.len());
        for base in base_files {
            if let Some(override_text) = overrides
                .and_then(|map| map.get(&base.relative_path))
                .and_then(Value::as_str)
            {
                let parsed = waypoint_packages::parse_cfg_ini(&base.relative_path, override_text)
                    .map_err(|error| {
                    format!("package configuration file is invalid: {error}")
                })?;
                files.push(json!({
                    "relative_path": parsed.relative_path,
                    "format": parsed.format,
                    "raw_text": parsed.raw_text,
                    "has_override": true,
                    "entries": parsed.entries
                }));
            } else {
                files.push(json!({
                    "relative_path": base.relative_path,
                    "format": base.format,
                    "raw_text": base.raw_text,
                    "has_override": false,
                    "entries": base.entries
                }));
            }
        }

        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "files": files
        }))
    }

    pub(crate) fn save_profile_config_file(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        relative_path: String,
        edits: BTreeMap<String, String>,
        raw_text: Option<String>,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let base_files = self
            .packages
            .list_package_config_files(&package_id, &entry.version)
            .map_err(|error| error.to_string())?;
        let base = base_files
            .into_iter()
            .find(|file| file.relative_path == relative_path)
            .ok_or_else(|| "package configuration file was not found".to_owned())?;

        let existing_override = profile
            .mod_config
            .get(&package_id)
            .and_then(Value::as_object)
            .and_then(|object| object.get(CFG_FILES_CONFIG_KEY))
            .and_then(Value::as_object)
            .and_then(|map| map.get(&relative_path))
            .and_then(Value::as_str);
        if raw_text.is_none() && edits.is_empty() && existing_override.is_none() {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "file": {
                    "relative_path": base.relative_path,
                    "format": base.format,
                    "raw_text": base.raw_text,
                    "has_override": false,
                    "entries": base.entries
                }
            }));
        }
        let current_text = existing_override.unwrap_or(&base.raw_text);
        let is_raw_edit = raw_text.is_some();

        let updated_text = match raw_text {
            Some(raw) => raw,
            None => waypoint_packages::apply_cfg_ini_edits(current_text, &edits)
                .map_err(|error| format!("package configuration value is invalid: {error}"))?,
        };
        let parsed = waypoint_packages::parse_cfg_ini(&relative_path, &updated_text)
            .map_err(|error| format!("package configuration file is invalid: {error}"))?;
        if !is_raw_edit && existing_override.is_none() && parsed.raw_text == base.raw_text {
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "file": {
                    "relative_path": parsed.relative_path,
                    "format": parsed.format,
                    "raw_text": parsed.raw_text,
                    "has_override": false,
                    "entries": parsed.entries
                }
            }));
        }

        let mut root_map = match profile.mod_config.get(&package_id) {
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return Err(
                    "package configuration must be a JSON object to store config file overrides"
                        .to_owned(),
                );
            }
            None => serde_json::Map::new(),
        };
        let mut cfg_map = match root_map.get(CFG_FILES_CONFIG_KEY) {
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err("package configuration file storage is invalid".to_owned()),
            None => serde_json::Map::new(),
        };
        cfg_map.insert(relative_path, Value::String(parsed.raw_text.clone()));
        root_map.insert(CFG_FILES_CONFIG_KEY.to_owned(), Value::Object(cfg_map));
        let updated_config = Value::Object(root_map);

        let revision = if profile.mod_config.get(&package_id) == Some(&updated_config) {
            expected_revision
        } else {
            profile
                .set_mod_config(&package_id, updated_config)
                .map_err(|error| format!("package configuration is invalid: {error}"))?;
            self.profiles
                .save(profile, expected_revision)
                .map_err(|error| error.to_string())?
        };

        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "file": {
                "relative_path": parsed.relative_path,
                "format": parsed.format,
                "raw_text": parsed.raw_text,
                "has_override": true,
                "entries": parsed.entries
            }
        }))
    }

    pub(crate) fn reset_profile_config_file(
        &self,
        profile_id: ProfileId,
        package_id: PackageId,
        relative_path: String,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let base_files = self
            .packages
            .list_package_config_files(&package_id, &entry.version)
            .map_err(|error| error.to_string())?;
        let base = base_files
            .into_iter()
            .find(|file| file.relative_path == relative_path)
            .ok_or_else(|| "package configuration file was not found".to_owned())?;

        let mut changed = false;
        let mut remove_package_entry = false;
        if let Some(Value::Object(root_map)) = profile.mod_config.get_mut(&package_id) {
            let mut remove_cfg_key = false;
            if let Some(Value::Object(cfg_map)) = root_map.get_mut(CFG_FILES_CONFIG_KEY) {
                if cfg_map.remove(&relative_path).is_some() {
                    changed = true;
                }
                remove_cfg_key = cfg_map.is_empty();
            }
            if remove_cfg_key {
                if root_map.remove(CFG_FILES_CONFIG_KEY).is_some() {
                    changed = true;
                }
                remove_package_entry = root_map.is_empty();
            }
        }
        if remove_package_entry {
            profile.mod_config.remove(&package_id);
        }

        let revision = if changed {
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
            "file": {
                "relative_path": base.relative_path,
                "format": base.format,
                "raw_text": base.raw_text,
                "has_override": false,
                "entries": base.entries
            }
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
