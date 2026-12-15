use super::*;

impl CoreState {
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
