use super::*;

impl CoreState {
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
}
