use super::*;

pub(super) fn run_catalog_update_batch(
    ws: ModWorkspace,
    profile: ActiveProfile,
    reviewed: Vec<ReviewedCatalogUpdate>,
) {
    let candidates = reviewed
        .into_iter()
        .filter(|entry| !entry.included_in_update_plan)
        .map(|entry| entry.candidate)
        .collect::<Vec<_>>();
    let revision = profile.revision;
    run_catalog_update_at(ws, profile, candidates, 0, revision, 0);
}

fn run_catalog_update_at(
    ws: ModWorkspace,
    profile: ActiveProfile,
    candidates: Vec<CatalogUpdateCandidate>,
    index: usize,
    expected_revision: u64,
    completed: usize,
) {
    if index >= candidates.len() {
        let message = interpolate(
            gettext("Updated {count} catalog packages in preset revision {revision}."),
            &[
                ("count", &completed.to_string()),
                ("revision", &expected_revision.to_string()),
            ],
        );
        refresh_after_updates(ws, message);
        return;
    }

    let candidate = candidates[index].clone();
    stage_catalog_update_candidate(
        ws,
        profile,
        candidates,
        index,
        expected_revision,
        completed,
        candidate,
    );
}

fn stage_catalog_update_candidate(
    ws: ModWorkspace,
    profile: ActiveProfile,
    candidates: Vec<CatalogUpdateCandidate>,
    index: usize,
    expected_revision: u64,
    completed: usize,
    candidate: CatalogUpdateCandidate,
) {
    let progress = interpolate(
        gettext("Staging {package} {version} ({current} of {total})…"),
        &[
            ("package", &candidate.package_id),
            ("version", &candidate.candidate_version),
            ("current", &(index + 1).to_string()),
            ("total", &candidates.len().to_string()),
        ],
    );
    let command = json!({
        "type": "download-catalog-package",
        "catalog_id": candidate.catalog_id.clone(),
        "package_id": candidate.package_id.clone(),
        "version": candidate.candidate_version.clone(),
        "profile_id": profile.id.clone(),
        "expected_revision": expected_revision,
        "expected_plan_sha256": candidate.plan_sha256.clone(),
        "confirmed": true
    });
    ws.downloads.notify();
    let ws_for_result = ws.clone();
    let profile_for_result = profile.clone();
    run_request(
        ws.manager.clone(),
        command,
        Some(ws.refresh.clone()),
        ws.status.clone(),
        progress,
        move |result| match result {
            Ok(value)
                if valid_catalog_update_result(
                    &value,
                    &profile_for_result.id,
                    &candidate,
                    expected_revision,
                ) =>
            {
                let revision = value
                    .get("revision")
                    .and_then(Value::as_u64)
                    .unwrap_or(expected_revision);
                run_catalog_update_at(
                    ws_for_result,
                    profile_for_result,
                    candidates,
                    index + 1,
                    revision,
                    completed + 1,
                );
            }
            Ok(_) => {
                let detail = gettext("The manager returned an invalid catalog update result.");
                finish_catalog_update_failure(
                    ws_for_result,
                    candidates,
                    completed,
                    &candidate,
                    &detail,
                );
            }
            Err(error) => finish_catalog_update_failure(
                ws_for_result,
                candidates,
                completed,
                &candidate,
                &error,
            ),
        },
    );
}

fn valid_catalog_update_result(
    value: &Value,
    profile_id: &str,
    candidate: &CatalogUpdateCandidate,
    expected_revision: u64,
) -> bool {
    let Some(revision) = value.get("revision").and_then(Value::as_u64) else {
        return false;
    };
    let Some(package_count) = value.get("package_count").and_then(Value::as_u64) else {
        return false;
    };
    let Some(downloaded_count) = value.get("downloaded_count").and_then(Value::as_u64) else {
        return false;
    };
    let Some(reused_count) = value.get("reused_count").and_then(Value::as_u64) else {
        return false;
    };
    value.get("profile_id").and_then(Value::as_str) == Some(profile_id)
        && value.get("root_package_id").and_then(Value::as_str)
            == Some(candidate.package_id.as_str())
        && value.get("root_version").and_then(Value::as_str)
            == Some(candidate.candidate_version.as_str())
        && revision > expected_revision
        && package_count > 0
        && downloaded_count.saturating_add(reused_count) == package_count
        && value
            .get("cleanup_pending")
            .and_then(Value::as_bool)
            .is_some()
        && value.get("game_files_modified").and_then(Value::as_bool) == Some(false)
        && value
            .get("modded_launch_available")
            .and_then(Value::as_bool)
            .is_some()
}

fn finish_catalog_update_failure(
    ws: ModWorkspace,
    candidates: Vec<CatalogUpdateCandidate>,
    completed: usize,
    failed: &CatalogUpdateCandidate,
    detail: &str,
) {
    let message = if completed == 0 {
        interpolate(
            gettext("Update {package} {version} failed: {detail}."),
            &[
                ("package", &failed.package_id),
                ("version", &failed.candidate_version),
                ("detail", detail),
            ],
        )
    } else {
        interpolate(
            gettext(
                "Updated {completed} of {total} catalog packages before {package} {version} failed: {detail}.",
            ),
            &[
                ("completed", &completed.to_string()),
                ("total", &candidates.len().to_string()),
                ("package", &failed.package_id),
                ("version", &failed.candidate_version),
                ("detail", detail),
            ],
        )
    };
    refresh_after_updates(ws, message);
}

fn refresh_after_updates(ws: ModWorkspace, message: String) {
    ws.set_operation_busy(false);
    load_active_profile(&ws, Some(message));
}
