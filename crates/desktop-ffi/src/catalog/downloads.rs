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
    let source = match core.state.lock() {
        Ok(state) => match state.catalogs.source_snapshot(&id) {
            Ok(source) => source,
            Err(message) => return encode_operation_error(request_id, message),
        },
        Err(_) => {
            return encode_operation_error(
                request_id,
                "Waypoint manager state is unavailable".to_owned(),
            );
        }
    };
    if !source.enabled {
        return encode_operation_error(request_id, "catalog source is disabled".to_owned());
    }
    let attempted_at_unix_seconds = now_unix_seconds();
    match core.state.lock() {
        Ok(mut state) => {
            state
                .catalogs
                .record_refresh_attempt(&id, attempted_at_unix_seconds, "running", None)
        }
        Err(_) => {
            return encode_operation_error(
                request_id,
                "Waypoint manager state is unavailable".to_owned(),
            );
        }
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
    let result = match core.state.lock() {
        Ok(mut state) => {
            state.catalogs.record_refresh_attempt(
                &id,
                attempted_at_unix_seconds,
                "succeeded",
                None,
            );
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
        }
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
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
    let _package_permit = match core.begin_package_import() {
        Ok(permit) => permit,
        Err(message) => return catalog_package_download_error(core, request_id, message),
    };

    let plan_result = match core.state.lock() {
        Ok(state) => state
            .profiles
            .get(&profile_id)
            .map_err(|error| error.to_string())
            .and_then(|(profile, current_revision)| {
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed since package review (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                let plan = state.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                waypoint_domain::validate_sha256(&expected_plan_sha256)
                    .map_err(|_| "reviewed update plan checksum is invalid".to_owned())?;
                let current_sha256 = catalog_install_plan_sha256(&plan, &profile)?;
                if current_sha256 != expected_plan_sha256 {
                    return Err(
                        "the reviewed update plan changed; refresh and review it again".to_owned(),
                    );
                }
                Ok(plan)
            }),
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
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
    let mut staged = Vec::new();
    let mut reused_packages = 0_usize;
    for item in &plan {
        match core
            .packages
            .has_verified_version(&item.release.package_id, &item.release.version)
        {
            Ok(true) => {
                transfer.advance(item.artifact.size_bytes);
                reused_packages = reused_packages.saturating_add(1);
                continue;
            }
            Ok(false) => {}
            Err(error) => {
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }

        let artifact = &item.artifact;
        let package_id = item.release.package_id.clone();
        let version = item.release.version.clone();
        match core.packages.stage_catalog_download(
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
            Ok(package) => staged.push(package),
            Err(error) => {
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }
    }

    if !transfer.finish() {
        let _ = discard_catalog_staging(core, &mut staged);
        return catalog_package_download_error(core, request_id, "download cancelled".into());
    }

    // Catalog refreshes and profile edits can run while network I/O is in
    // progress. Bind the commit to the reviewed metadata and revision again.
    let plan_is_current = match core.state.lock() {
        Ok(state) => match state.profiles.get(&profile_id) {
            Ok((profile, current_revision)) if current_revision == expected_revision => state
                .catalogs
                .install_artifact_plan(&catalog_id, &package_id, &version, &profile)
                .is_ok_and(|current| current == plan),
            _ => false,
        },
        Err(_) => false,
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
    while let Some(package) = staged.pop() {
        match core.packages.commit_or_reuse(package) {
            Ok((commit, was_reused)) => {
                if !was_reused {
                    committed_packages = committed_packages.saturating_add(1);
                }
                cleanup_pending |= commit.cleanup_pending;
            }
            Err(error) => {
                let message = discard_catalog_staging(core, &mut staged)
                    .map(|cleanup| format!("{error}; {cleanup}"))
                    .unwrap_or_else(|| error.to_string());
                return catalog_package_download_error(core, request_id, message);
            }
        }
    }

    let result = match core.state.lock() {
        Ok(mut state) => {
            let profile_result = (|| {
                let (mut profile, current_revision) = state
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if current_revision != expected_revision {
                    return Err(format!(
                        "profile changed while catalog packages were downloaded; verified files remain in Waypoint storage (expected revision {expected_revision}, current revision {current_revision})"
                    ));
                }
                let current_plan = state.catalogs.install_artifact_plan(
                    &catalog_id,
                    &package_id,
                    &version,
                    &profile,
                )?;
                if current_plan != plan {
                    return Err("catalog data changed during download; verified files remain in Waypoint storage and the package must be reviewed again".to_owned());
                }

                let changed = apply_catalog_install_plan_to_profile(&mut profile, &plan)
                    .map_err(|error| format!(
                        "verified packages were stored, but profile changes were rejected: {error}"
                    ))?;

                let revision = if changed {
                    state
                        .profiles
                        .save(profile, expected_revision)
                        .map_err(|error| format!(
                            "verified packages were stored, but profile changes could not be saved: {error}"
                        ))?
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
        }
        Err(_) => Err(
            "verified packages were stored, but Waypoint manager state is unavailable".to_owned(),
        ),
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

fn discard_catalog_staging(core: &CoreHandle, staged: &mut Vec<StagedPackage>) -> Option<String> {
    let mut failures = Vec::new();
    for package in staged.drain(..) {
        if let Err(error) = core.packages.discard_staged(package) {
            failures.push(error.to_string());
        }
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
    if let Ok(mut state) = core.state.lock() {
        let _ = state.diagnostics.record(
            LogLevel::Error,
            LogComponent::Package,
            "catalog_package_download_failed",
            "Catalog package download or profile staging failed.",
            Default::default(),
        );
    }
    encode_operation_error(request_id, message)
}

fn record_catalog_refresh_failure(
    core: &CoreHandle,
    id: &CatalogId,
    attempted_at_unix_seconds: u64,
    error_code: &'static str,
) {
    if let Ok(mut state) = core.state.lock() {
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
}
