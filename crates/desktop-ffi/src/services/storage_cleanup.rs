use waypoint_packages::PackageError;

use super::*;

const MAX_PRUNE_PACKAGES: usize = 4_096;

pub(crate) fn dispatch_storage_cleanup(
    core: &CoreHandle,
    request_id: String,
    command: Command,
) -> Vec<u8> {
    let _operation_guard = core.begin_package_import();
    let is_prune = matches!(command, Command::PruneUnusedPackages { .. });

    let result = match command {
        Command::ListUnusedPackages {
            include_history_retained,
        } => list_unused_packages(core, include_history_retained),
        Command::PruneUnusedPackages {
            packages,
            include_history_retained,
            confirmed,
        } => prune_unused_packages(core, packages, include_history_retained, confirmed),
        _ => Err("unsupported storage cleanup request".to_owned()),
    };

    match result {
        Ok(result) => {
            let removed_any = result
                .get("removed")
                .and_then(Value::as_array)
                .is_some_and(|items| !items.is_empty());
            if is_prune && removed_any {
                let mut state = core.lock_state();
                let _ = state.diagnostics.record(
                    LogLevel::Info,
                    LogComponent::Package,
                    "unused_packages_pruned",
                    "Unused package versions were removed from Waypoint storage.",
                    Default::default(),
                );
            }
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            let mut state = core.lock_state();
            let _ = state.diagnostics.record(
                LogLevel::Error,
                LogComponent::Manager,
                "manager_request_failed",
                "The manager operation failed.",
                Default::default(),
            );
            drop(state);
            encode_operation_error(request_id, message)
        }
    }
}

fn list_unused_packages(
    core: &CoreHandle,
    include_history_retained: bool,
) -> Result<Value, String> {
    let installed = core
        .packages
        .list_installed_versions()
        .map_err(|error| error.to_string())?;
    let (current_refs, history_only_refs) = {
        let state = core.lock_state();
        state
            .profiles
            .referenced_package_versions()
            .map_err(|error| error.to_string())?
    };

    let total_stored_count = installed.len();
    let mut total_stored_bytes = 0_u64;
    let mut total_reclaimable_bytes = 0_u64;
    let mut unused = Vec::new();

    for summary in installed {
        total_stored_bytes = total_stored_bytes.saturating_add(summary.total_bytes);
        let key = (summary.package_id.clone(), summary.version.clone());
        if current_refs.contains(&key) {
            continue;
        }
        let retained_for_history = history_only_refs.contains(&key);
        if retained_for_history && !include_history_retained {
            continue;
        }
        total_reclaimable_bytes = total_reclaimable_bytes.saturating_add(summary.total_bytes);
        unused.push(json!({
            "package_id": summary.package_id,
            "version": summary.version,
            "file_count": summary.file_count,
            "total_bytes": summary.total_bytes,
            "retained_for_history": retained_for_history
        }));
    }

    Ok(json!({
        "packages": unused,
        "total_reclaimable_bytes": total_reclaimable_bytes,
        "total_stored_bytes": total_stored_bytes,
        "total_stored_count": total_stored_count
    }))
}

fn prune_unused_packages(
    core: &CoreHandle,
    packages: Vec<UnusedPackageRef>,
    include_history_retained: bool,
    confirmed: bool,
) -> Result<Value, String> {
    if !confirmed {
        return Err(
            "confirm removing unused package versions from Waypoint storage before continuing"
                .to_owned(),
        );
    }
    if packages.len() > MAX_PRUNE_PACKAGES {
        return Err(format!(
            "package cleanup cannot process more than {MAX_PRUNE_PACKAGES} versions at once"
        ));
    }

    let installed_bytes: BTreeMap<(PackageId, Version), u64> = core
        .packages
        .list_installed_versions()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|summary| ((summary.package_id, summary.version), summary.total_bytes))
        .collect();

    // `package_imports` serializes every package-import and profile-reference
    // restoring command, so scanning profile references once here is consistent
    // for the whole batch and avoids redundant disk walks per package.
    let (current_refs, history_only_refs) = {
        let state = core.lock_state();
        state
            .profiles
            .referenced_package_versions()
            .map_err(|error| error.to_string())?
    };

    let mut targets = BTreeSet::new();
    for item in packages {
        targets.insert((item.package_id, item.version));
    }

    let mut removed = Vec::new();
    let mut skipped_referenced = Vec::new();
    let mut skipped_modified = Vec::new();
    let mut pending_recovery = Vec::new();
    let mut reclaimed_bytes = 0_u64;

    for (package_id, version) in targets {
        let key = (package_id.clone(), version.clone());
        if current_refs.contains(&key) {
            skipped_referenced.push(json!({
                "package_id": package_id,
                "version": version,
                "reason": "referenced-by-profile"
            }));
            continue;
        }
        if !include_history_retained && history_only_refs.contains(&key) {
            skipped_referenced.push(json!({
                "package_id": package_id,
                "version": version,
                "reason": "retained-for-history"
            }));
            continue;
        }

        let estimated_bytes = installed_bytes.get(&key).copied().unwrap_or_default();
        match core.packages.uninstall(&package_id, &version) {
            Ok(outcome) => {
                reclaimed_bytes = reclaimed_bytes.saturating_add(estimated_bytes);
                removed.push(json!({
                    "package_id": package_id,
                    "version": version,
                    "removed_files": outcome.removed_files,
                    "reclaimed_bytes": estimated_bytes
                }));
            }
            Err(PackageError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(PackageError::ModifiedOwnedFiles(files)) => {
                skipped_modified.push(json!({
                    "package_id": package_id,
                    "version": version,
                    "modified_files": files
                }));
            }
            Err(PackageError::PendingUninstall(operation_id)) => {
                pending_recovery.push(json!({
                    "package_id": package_id,
                    "version": version,
                    "operation_id": operation_id
                }));
            }
            Err(error) => {
                skipped_modified.push(json!({
                    "package_id": package_id,
                    "version": version,
                    "modified_files": [],
                    "reason": error.to_string()
                }));
            }
        }
    }

    Ok(json!({
        "removed": removed,
        "skipped_referenced": skipped_referenced,
        "skipped_modified": skipped_modified,
        "pending_recovery": pending_recovery,
        "reclaimed_bytes": reclaimed_bytes
    }))
}
