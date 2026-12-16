use std::path::Component;

use waypoint_discovery::IdentityStatus;
use waypoint_packages::{
    ALLOWED_INSTALLATION_CONFIG_DIRS, ParsedConfigFile, list_directory_config_files,
    write_installation_config_file,
};

use super::*;

const MAX_INSTALLATION_CONFIG_FILES: usize = 128;

pub(crate) struct SaveConfigFileRequest {
    pub(crate) profile_id: ProfileId,
    pub(crate) package_id: PackageId,
    pub(crate) relative_path: String,
    pub(crate) edits: BTreeMap<String, String>,
    pub(crate) raw_text: Option<String>,
    pub(crate) expected_revision: u64,
    pub(crate) sync_to_installation: bool,
}

fn is_under_allowed_installation_config_dir(relative_path: &str) -> bool {
    ALLOWED_INSTALLATION_CONFIG_DIRS.iter().any(|dir| {
        relative_path
            .get(..dir.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(dir))
            && relative_path.as_bytes().get(dir.len()) == Some(&b'/')
    })
}

fn safe_existing_subdir(root: &Path, relative_dir: &str) -> Option<PathBuf> {
    let root_meta = fs::symlink_metadata(root).ok()?;
    if !waypoint_domain::fs_atomic::is_non_symlink_directory(&root_meta) {
        return None;
    }
    let mut current = root.to_path_buf();
    for component in Path::new(relative_dir).components() {
        let Component::Normal(name) = component else {
            return None;
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current).ok()?;
        if !waypoint_domain::fs_atomic::is_non_symlink_directory(&metadata) {
            return None;
        }
    }
    Some(current)
}

fn config_file_json(
    parsed: &ParsedConfigFile,
    config_source: &'static str,
    has_override: bool,
    synced_with_installation: Option<bool>,
) -> Value {
    json!({
        "relative_path": parsed.relative_path,
        "format": parsed.format,
        "raw_text": parsed.raw_text,
        "has_override": has_override,
        "config_source": config_source,
        "synced_with_installation": synced_with_installation,
        "entries": parsed.entries
    })
}

impl CoreState {
    fn target_installation_for_profile(&self, profile: &Profile) -> Option<GameInstallation> {
        let installations = self.installations.list();
        match &profile.target {
            ProfileTarget::Unassigned => None,
            ProfileTarget::Installation { installation_id } => installations
                .into_iter()
                .find(|item| item.id == *installation_id && item.is_present()),
            ProfileTarget::Game { game_id } => {
                let selected_id = self.installations.selected_id();
                let matches_game = |item: &GameInstallation| {
                    item.is_present()
                        && item.game_id.as_deref() == Some(game_id.as_str())
                        && item.identity_status == IdentityStatus::GameValidated
                        && item.identity_adapter.is_some()
                };
                installations
                    .iter()
                    .find(|item| selected_id == Some(item.id.as_str()) && matches_game(item))
                    .cloned()
                    .or_else(|| installations.into_iter().find(matches_game))
            }
        }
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

    pub(crate) fn list_profile_config_files(
        &mut self,
        profile_id: ProfileId,
        package_id: PackageId,
        include_installation_configs: bool,
    ) -> Result<Value, String> {
        let _ = self.installations.reload();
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

        let target_installation = self.target_installation_for_profile(&profile);
        let config_folders = match &target_installation {
            Some(installation) => ALLOWED_INSTALLATION_CONFIG_DIRS
                .iter()
                .map(|dir| {
                    let exists = safe_existing_subdir(&installation.path, dir).is_some();
                    json!({
                        "relative_path": dir,
                        "path": installation.path.join(dir),
                        "exists": exists
                    })
                })
                .collect::<Vec<_>>(),
            None => Vec::new(),
        };

        let installation_files = if include_installation_configs {
            target_installation
                .as_ref()
                .and_then(|installation| {
                    list_directory_config_files(
                        &installation.path,
                        ALLOWED_INSTALLATION_CONFIG_DIRS,
                        MAX_INSTALLATION_CONFIG_FILES,
                    )
                    .ok()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let installation_by_path: BTreeMap<String, &ParsedConfigFile> = installation_files
            .iter()
            .map(|file| (file.relative_path.to_lowercase(), file))
            .collect();

        let mut seen_paths = BTreeSet::new();
        let mut files = Vec::with_capacity(base_files.len() + installation_files.len());
        for base in base_files {
            let folded = base.relative_path.to_lowercase();
            seen_paths.insert(folded.clone());
            let (effective, has_override) = match overrides
                .and_then(|map| map.get(&base.relative_path))
                .and_then(Value::as_str)
            {
                Some(override_text) => {
                    let parsed =
                        waypoint_packages::parse_cfg_ini(&base.relative_path, override_text)
                            .map_err(|error| {
                                format!("package configuration file is invalid: {error}")
                            })?;
                    (parsed, true)
                }
                None => (base, false),
            };
            let synced_with_installation = installation_by_path
                .get(&folded)
                .map(|inst_file| inst_file.raw_text == effective.raw_text);
            files.push(config_file_json(
                &effective,
                "package",
                has_override,
                synced_with_installation,
            ));
        }

        if include_installation_configs {
            for inst_file in &installation_files {
                let folded = inst_file.relative_path.to_lowercase();
                if !seen_paths.insert(folded) {
                    continue;
                }
                let (effective, has_override) = match overrides
                    .and_then(|map| map.get(&inst_file.relative_path))
                    .and_then(Value::as_str)
                {
                    Some(override_text) => {
                        let parsed = waypoint_packages::parse_cfg_ini(
                            &inst_file.relative_path,
                            override_text,
                        )
                        .map_err(|error| {
                            format!("package configuration file is invalid: {error}")
                        })?;
                        (parsed, true)
                    }
                    None => (inst_file.clone(), false),
                };
                let synced_with_installation = Some(inst_file.raw_text == effective.raw_text);
                files.push(config_file_json(
                    &effective,
                    "installation",
                    has_override,
                    synced_with_installation,
                ));
            }
        }

        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "config_folders": config_folders,
            "files": files
        }))
    }

    pub(crate) fn save_profile_config_file(
        &mut self,
        request: SaveConfigFileRequest,
    ) -> Result<Value, String> {
        let SaveConfigFileRequest {
            profile_id,
            package_id,
            relative_path,
            edits,
            raw_text,
            expected_revision,
            sync_to_installation,
        } = request;

        let _ = self.installations.reload();
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let target_installation = self.target_installation_for_profile(&profile);

        let base_files = self
            .packages
            .list_package_config_files(&package_id, &entry.version)
            .map_err(|error| error.to_string())?;
        let installation_files = target_installation
            .as_ref()
            .and_then(|installation| {
                list_directory_config_files(
                    &installation.path,
                    ALLOWED_INSTALLATION_CONFIG_DIRS,
                    MAX_INSTALLATION_CONFIG_FILES,
                )
                .ok()
            })
            .unwrap_or_default();

        let (base, config_source) = match base_files
            .into_iter()
            .find(|file| file.relative_path == relative_path)
        {
            Some(file) => (file, "package"),
            None => {
                let file = installation_files
                    .iter()
                    .find(|file| file.relative_path == relative_path)
                    .cloned()
                    .ok_or_else(|| "package configuration file was not found".to_owned())?;
                (file, "installation")
            }
        };

        if sync_to_installation {
            if target_installation.is_none() {
                return Err("selected installation is unavailable".to_owned());
            }
            if !is_under_allowed_installation_config_dir(&relative_path)
                || waypoint_packages::is_protected_save_path(&relative_path)
            {
                return Err(
                    "package configuration file cannot be synced outside allowed config folders"
                        .to_owned(),
                );
            }
        }

        let existing_override = profile
            .mod_config
            .get(&package_id)
            .and_then(Value::as_object)
            .and_then(|object| object.get(CFG_FILES_CONFIG_KEY))
            .and_then(Value::as_object)
            .and_then(|map| map.get(&relative_path))
            .and_then(Value::as_str);

        let installation_text = installation_files
            .iter()
            .find(|file| file.relative_path.eq_ignore_ascii_case(&relative_path))
            .map(|file| file.raw_text.as_str());

        if !sync_to_installation
            && raw_text.is_none()
            && edits.is_empty()
            && existing_override.is_none()
        {
            let synced_with_installation = installation_text.map(|text| text == base.raw_text);
            return Ok(json!({
                "profile_id": profile_id,
                "revision": expected_revision,
                "package_id": package_id,
                "synced_to_installation": false,
                "file": config_file_json(
                    &base,
                    config_source,
                    false,
                    synced_with_installation,
                )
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

        let should_store_override =
            is_raw_edit || existing_override.is_some() || parsed.raw_text != base.raw_text;
        let mut profile_changed = false;
        if should_store_override {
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
                Some(_) => {
                    return Err("package configuration file storage is invalid".to_owned());
                }
                None => serde_json::Map::new(),
            };
            cfg_map.insert(
                relative_path.clone(),
                Value::String(parsed.raw_text.clone()),
            );
            root_map.insert(CFG_FILES_CONFIG_KEY.to_owned(), Value::Object(cfg_map));
            let updated_config = Value::Object(root_map);

            if profile.mod_config.get(&package_id) != Some(&updated_config) {
                profile
                    .set_mod_config(&package_id, updated_config)
                    .map_err(|error| format!("package configuration is invalid: {error}"))?;
                profile_changed = true;
            }
        }

        let synced_with_installation = if sync_to_installation {
            let installation = target_installation
                .as_ref()
                .ok_or_else(|| "selected installation is unavailable".to_owned())?;
            write_installation_config_file(&installation.path, &relative_path, &parsed.raw_text)
                .map_err(|error| {
                    format!("package configuration file could not be synced: {error}")
                })?;
            Some(true)
        } else {
            installation_text.map(|text| text == parsed.raw_text)
        };

        let revision = if profile_changed {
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
            "synced_to_installation": sync_to_installation,
            "file": config_file_json(
                &parsed,
                config_source,
                should_store_override,
                synced_with_installation,
            )
        }))
    }

    pub(crate) fn reset_profile_config_file(
        &mut self,
        profile_id: ProfileId,
        package_id: PackageId,
        relative_path: String,
        expected_revision: u64,
    ) -> Result<Value, String> {
        let _ = self.installations.reload();
        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let entry = profile
            .mods
            .get(&package_id)
            .ok_or_else(|| "package is not present in the selected profile".to_owned())?;
        let target_installation = self.target_installation_for_profile(&profile);
        let base_files = self
            .packages
            .list_package_config_files(&package_id, &entry.version)
            .map_err(|error| error.to_string())?;
        let installation_files = target_installation
            .as_ref()
            .and_then(|installation| {
                list_directory_config_files(
                    &installation.path,
                    ALLOWED_INSTALLATION_CONFIG_DIRS,
                    MAX_INSTALLATION_CONFIG_FILES,
                )
                .ok()
            })
            .unwrap_or_default();

        let base_match = base_files
            .into_iter()
            .find(|file| file.relative_path == relative_path)
            .map(|file| (file, "package"))
            .or_else(|| {
                installation_files
                    .iter()
                    .find(|file| file.relative_path == relative_path)
                    .cloned()
                    .map(|file| (file, "installation"))
            });
        let has_stored_override = profile
            .mod_config
            .get(&package_id)
            .and_then(Value::as_object)
            .and_then(|object| object.get(CFG_FILES_CONFIG_KEY))
            .and_then(Value::as_object)
            .is_some_and(|cfg_map| cfg_map.contains_key(&relative_path));
        if base_match.is_none() && !has_stored_override {
            return Err("package configuration file was not found".to_owned());
        }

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
        let file = base_match.map(|(base, config_source)| {
            let synced_with_installation = installation_files
                .iter()
                .find(|file| file.relative_path.eq_ignore_ascii_case(&relative_path))
                .map(|file| file.raw_text == base.raw_text);
            config_file_json(&base, config_source, false, synced_with_installation)
        });

        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "package_id": package_id,
            "file": file
        }))
    }

    pub(crate) fn open_config_folder(&mut self, installation_id: &str) -> Result<Value, String> {
        if !waypoint_domain::valid_installation_id(installation_id) {
            return Err("selected installation is unavailable".to_owned());
        }
        self.installations
            .reload()
            .map_err(|error| error.to_string())?;
        let installation = self
            .installations
            .list()
            .into_iter()
            .find(|item| item.id == installation_id)
            .ok_or_else(|| "selected installation is unavailable".to_owned())?;
        if !installation.is_present() {
            return Err("selected installation is unavailable".to_owned());
        }
        let root_meta = fs::symlink_metadata(&installation.path)
            .map_err(|_| "selected installation is unavailable".to_owned())?;
        if !waypoint_domain::fs_atomic::is_non_symlink_directory(&root_meta) {
            return Err("selected installation is unavailable".to_owned());
        }
        for candidate in ALLOWED_INSTALLATION_CONFIG_DIRS {
            if let Some(path) = safe_existing_subdir(&installation.path, candidate) {
                return Ok(json!({
                    "installation_id": installation.id,
                    "path": path,
                    "relative_path": candidate,
                    "exists": true
                }));
            }
        }
        Ok(json!({
            "installation_id": installation.id,
            "path": installation.path,
            "relative_path": "",
            "exists": true
        }))
    }
}
