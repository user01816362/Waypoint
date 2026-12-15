use super::*;

pub(crate) fn dispatch_catalog_refresh(
    core: &CoreHandle,
    request_id: String,
    id: CatalogId,
) -> Vec<u8> {
    let _refresh_permit = match core.begin_catalog_refresh(&id) {
        Ok(permit) => permit,
        Err(message) => return encode_operation_error(request_id, message),
    };
    let source = {
        let state = core.lock_state();
        match state.catalogs.source_snapshot(&id) {
            Ok(source) => source,
            Err(message) => {
                drop(state);
                return encode_operation_error(request_id, message);
            }
        }
    };
    if !source.enabled {
        return encode_operation_error(request_id, "catalog source is disabled".to_owned());
    }
    let attempted_at_unix_seconds = now_unix_seconds();
    {
        let mut state = core.lock_state();
        state
            .catalogs
            .record_refresh_attempt(&id, attempted_at_unix_seconds, "running", None);
    }

    // CatalogFetcher uses a blocking HTTPS client; network access must stay
    // outside the shared state lock and callers should invoke this request from
    // a manager worker thread rather than a native UI event loop.
    let index = match CatalogFetcher::new().and_then(|fetcher| fetcher.fetch_index(&source)) {
        Ok(index) => index,
        Err(error) => {
            let error_code = match &error {
                waypoint_catalogs::CatalogFetchError::Network(_) => "network-failure",
                waypoint_catalogs::CatalogFetchError::Catalog(_) => "catalog-validation-failure",
                waypoint_catalogs::CatalogFetchError::Artifact(_) => "catalog-fetch-failure",
            };
            record_catalog_refresh_failure(core, &id, attempted_at_unix_seconds, error_code);
            return encode_operation_error(request_id, error.to_string());
        }
    };
    let fetched_at_unix_seconds = now_unix_seconds();
    let result = {
        let mut state = core.lock_state();
        state
            .catalogs
            .record_refresh_attempt(&id, attempted_at_unix_seconds, "succeeded", None);
        match state
            .catalogs
            .commit_refresh(&source, index, fetched_at_unix_seconds)
        {
            Ok(result) => {
                let _ = state.diagnostics.record(
                    LogLevel::Info,
                    LogComponent::Catalog,
                    "catalog_refreshed",
                    "Catalog index refreshed.",
                    Default::default(),
                );
                Ok(result)
            }
            Err(message) => {
                state.catalogs.record_refresh_attempt(
                    &id,
                    attempted_at_unix_seconds,
                    "failed",
                    Some("cache-commit-failure"),
                );
                let _ = state.diagnostics.record(
                    LogLevel::Error,
                    LogComponent::Catalog,
                    "catalog_refresh_failed",
                    "Catalog index refresh failed.",
                    Default::default(),
                );
                Err(message)
            }
        }
    };

    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => encode_operation_error(request_id, message),
    }
}

pub(crate) fn dispatch_catalog_package_download(
    core: &CoreHandle,
    request_id: String,
    catalog_id: CatalogId,
    target: PackageTarget,
    expected_plan_sha256: String,
    confirmed: bool,
) -> Vec<u8> {
    let PackageTarget {
        profile_id,
        expected_revision,
        package_id,
        version,
    } = target;
    if !confirmed {
        return catalog_package_download_error(
            core,
            request_id,
            "review the package and confirm download before continuing".to_owned(),
        );
    }

    let plan_result = {
        let state = core.lock_state();
        state
            .profile_for_update(&profile_id, expected_revision)
            .and_then(|profile| {
                let plan = state.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                waypoint_domain::validate_sha256(&expected_plan_sha256)
                    .map_err(|_| "reviewed update plan checksum is invalid".to_owned())?;
                let current_sha256 = catalog_install_plan_sha256(&plan, &profile)?;
                if !waypoint_domain::sha256_eq(&current_sha256, &expected_plan_sha256) {
                    return Err(
                        "the reviewed update plan changed; refresh and review it again".to_owned(),
                    );
                }
                Ok(plan)
            })
    };
    let plan = match plan_result {
        Ok(plan) => plan,
        Err(message) => return catalog_package_download_error(core, request_id, message),
    };

    let fetcher = match CatalogFetcher::new() {
        Ok(fetcher) => fetcher,
        Err(error) => return catalog_package_download_error(core, request_id, error.to_string()),
    };
    let total = plan.iter().map(|item| item.artifact.size_bytes).sum();
    let transfer = match core.transfers.begin("packages", total) {
        Ok(transfer) => transfer,
        Err(message) => return catalog_package_download_error(core, request_id, message),
    };
    // Perform HTTPS downloads without holding `package_imports` so read-only
    // Recovery inspection never blocks behind slow network transfers. Each
    // staging operation is registered in `active_staging` before its directory
    // is created so Recovery ignores in-flight operations.
    let mut staged = Vec::new();
    let mut reused_packages = 0_usize;
    for item in &plan {
        // A local import or a different catalog can share this ID and version.
        // Verify the selected archive before comparing its extracted files at commit.
        let artifact = &item.artifact;
        let package_id = item.release.package_id.clone();
        let version = item.release.version.clone();
        let operation_id = core.packages.reserve_operation_id();
        let guard = core.register_active_staging(operation_id.clone());
        match core.packages.stage_catalog_download_with_id(
            &operation_id,
            package_id,
            version,
            artifact.size_bytes,
            &artifact.sha256,
            |output| {
                fetcher
                    .stream_artifact(artifact, &mut transfers::TrackedWriter(output, &transfer))
                    .map(|_| ())
            },
        ) {
            Ok(package) => staged.push((package, guard)),
            Err(error) => {
                drop(guard);
                let message = {
                    let _package_permit = core.begin_package_import();
                    discard_catalog_staging(core, &mut staged)
                        .map(|cleanup| format!("{error}; {cleanup}"))
                        .unwrap_or_else(|| error.to_string())
                };
                return catalog_package_download_error(core, request_id, message);
            }
        }
    }

    if !transfer.finish() {
        {
            let _package_permit = core.begin_package_import();
            let _ = discard_catalog_staging(core, &mut staged);
        }
        return catalog_package_download_error(core, request_id, "download cancelled".into());
    }

    // Re-acquire `package_imports` only for the commit and profile-save phase.
    let _package_permit = core.begin_package_import();

    // Catalog refreshes and profile edits can run while network I/O is in
    // progress. Bind the commit to the reviewed metadata and revision again.
    let plan_is_current = {
        let state = core.lock_state();
        match state.profile_for_update(&profile_id, expected_revision) {
            Ok(profile) => state
                .catalogs
                .install_artifact_plan(&catalog_id, &package_id, &version, &profile)
                .is_ok_and(|current| current == plan),
            _ => false,
        }
    };
    if !plan_is_current {
        let message = discard_catalog_staging(core, &mut staged)
            .map(|cleanup| format!(
                "catalog data or profile changed during download; review the package again; {cleanup}"
            ))
            .unwrap_or_else(|| {
                "catalog data or profile changed during download; review the package again".to_owned()
            });
        return catalog_package_download_error(core, request_id, message);
    }

    let mut committed_packages = 0_usize;
    let mut cleanup_pending = false;
    while let Some((package, guard)) = staged.pop() {
        match core.packages.commit_or_reuse(package) {
            Ok((commit, was_reused)) => {
                drop(guard);
                if was_reused {
                    reused_packages += 1;
                } else {
                    committed_packages = committed_packages.saturating_add(1);
                }
                cleanup_pending |= commit.cleanup_pending;
            }
            Err(error) => {
                drop(guard);
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }
    }

    let result = {
        let mut state = core.lock_state();
        let profile_result = (|| {
            let mut profile = state.profile_for_update(&profile_id, expected_revision)?;
            let current_plan = state.catalogs.install_artifact_plan(
                &catalog_id,
                &package_id,
                &version,
                &profile,
            )?;
            if current_plan != plan {
                return Err(
                    "catalog data changed during download; verified files remain in Waypoint storage and the package must be reviewed again"
                        .to_owned(),
                );
            }

            let changed = match apply_catalog_install_plan_to_profile(&mut profile, &plan) {
                Ok(changed) => changed,
                Err(error) => {
                    return Err(format!(
                        "verified packages were stored, but profile changes were rejected: {error}"
                    ));
                }
            };

            let revision = if changed {
                match state.profiles.save(profile, expected_revision) {
                    Ok(revision) => revision,
                    Err(error) => {
                        return Err(format!(
                            "verified packages were stored, but profile changes could not be saved: {error}"
                        ));
                    }
                }
            } else {
                expected_revision
            };
            Ok(json!({
                "profile_id": profile_id,
                "revision": revision,
                "root_package_id": package_id,
                "root_version": version,
                "package_count": plan.len(),
                "downloaded_count": committed_packages,
                "reused_count": reused_packages,
                "cleanup_pending": cleanup_pending,
                "game_files_modified": false,
                "modded_launch_available": false
            }))
        })();

        if profile_result.is_ok() {
            let _ = state.diagnostics.record(
                LogLevel::Info,
                LogComponent::Package,
                "catalog_packages_staged",
                "Catalog package artifacts were verified and added to a profile.",
                Default::default(),
            );
        }
        profile_result
    };

    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => catalog_package_download_error(core, request_id, message),
    }
}

fn discard_catalog_staging(
    core: &CoreHandle,
    staged: &mut Vec<(StagedPackage, ActiveStagingGuard<'_>)>,
) -> Option<String> {
    let mut failures = Vec::new();
    for (package, guard) in staged.drain(..) {
        if let Err(error) = core.packages.discard_staged(package) {
            failures.push(error.to_string());
        }
        drop(guard);
    }
    (!failures.is_empty()).then(|| {
        format!(
            "uncommitted package staging needs Recovery review: {}",
            failures.join("; ")
        )
    })
}

fn catalog_package_download_error(
    core: &CoreHandle,
    request_id: String,
    message: String,
) -> Vec<u8> {
    let mut state = core.lock_state();
    let _ = state.diagnostics.record(
        LogLevel::Error,
        LogComponent::Package,
        "catalog_package_download_failed",
        "Catalog package download or profile staging failed.",
        Default::default(),
    );
    drop(state);
    encode_operation_error(request_id, message)
}

fn record_catalog_refresh_failure(
    core: &CoreHandle,
    id: &CatalogId,
    attempted_at_unix_seconds: u64,
    error_code: &'static str,
) {
    let mut state = core.lock_state();
    state.catalogs.record_refresh_attempt(
        id,
        attempted_at_unix_seconds,
        "failed",
        Some(error_code),
    );
    let _ = state.diagnostics.record(
        LogLevel::Error,
        LogComponent::Catalog,
        "catalog_refresh_failed",
        "Catalog index refresh failed.",
        Default::default(),
    );
}
