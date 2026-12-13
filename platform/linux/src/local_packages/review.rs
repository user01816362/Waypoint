use super::*;

pub(super) fn preview_update_review(
    page: PackagePage,
    parent: ApplicationWindow,
    profile: ActiveProfile,
    candidates: Vec<CatalogUpdateCandidate>,
) {
    let page_for_response = page.clone();
    let parent_for_response = parent.clone();
    let profile_for_response = profile.clone();
    let candidates_for_response = candidates.clone();
    let updates = candidates
        .iter()
        .map(|candidate| {
            json!({
                "catalog_id": candidate.catalog_id,
                "package_id": candidate.package_id,
                "current_version": candidate.current_version,
                "candidate_version": candidate.candidate_version,
                "expected_plan_sha256": candidate.plan_sha256
            })
        })
        .collect::<Vec<_>>();
    run_request(
        page.manager.clone(),
        json!({
            "type": "preview-profile-mod-updates",
            "profile_id": profile.id.clone(),
            "expected_revision": profile.revision,
            "updates": updates
        }),
        Some(page.refresh.clone()),
        page.status.clone(),
        gettext("Resolving the exact package and dependency plan for review…"),
        move |response| {
            let preview = match response {
                Ok(preview) => preview,
                Err(error) => {
                    refresh_after_review_check(
                        page_for_response,
                        interpolate(
                            gettext(
                                "Could not verify the update review: {detail}. Refresh the profile before continuing.",
                            ),
                            &[("detail", &error)],
                        ),
                    );
                    return;
                }
            };
            if preview.get("profile_id").and_then(Value::as_str)
                != Some(profile_for_response.id.as_str())
                || preview.get("revision").and_then(Value::as_u64)
                    != Some(profile_for_response.revision)
            {
                refresh_after_review_check(
                    page_for_response,
                    gettext(
                        "The profile changed since updates were checked. Review the refreshed list.",
                    ),
                );
                return;
            }
            let Some(preview_rows) = preview.get("updates").and_then(Value::as_array) else {
                refresh_after_review_check(
                    page_for_response,
                    gettext(
                        "The manager returned an invalid update preview. Refresh the profile before continuing.",
                    ),
                );
                return;
            };
            if preview_rows.len() != candidates_for_response.len() {
                refresh_after_review_check(
                    page_for_response,
                    gettext(
                        "The manager returned an incomplete update preview. Refresh the profile before continuing.",
                    ),
                );
                return;
            }
            let mut reviewed = Vec::with_capacity(candidates_for_response.len());
            let mut rows_by_package = BTreeMap::<String, &Value>::new();
            for row in preview_rows {
                let Some(package_id) = row.get("package_id").and_then(Value::as_str) else {
                    refresh_after_review_check(
                        page_for_response,
                        gettext("The manager returned a preview row without a package ID."),
                    );
                    return;
                };
                if rows_by_package.insert(package_id.to_owned(), row).is_some() {
                    refresh_after_review_check(
                        page_for_response,
                        gettext("The manager returned duplicate update preview rows."),
                    );
                    return;
                }
            }
            if rows_by_package.len() != candidates_for_response.len() {
                refresh_after_review_check(
                    page_for_response,
                    gettext("The manager returned duplicate or missing update preview rows."),
                );
                return;
            }
            for expected in &candidates_for_response {
                let Some(row) = rows_by_package.get(&expected.package_id) else {
                    refresh_after_review_check(
                        page_for_response,
                        gettext("The manager returned duplicate or missing update preview rows."),
                    );
                    return;
                };
                match parse_reviewed_update(expected, row) {
                    Ok(entry) => reviewed.push(entry),
                    Err(error) => {
                        refresh_after_review_check(page_for_response, error);
                        return;
                    }
                }
            }
            let mut planned_versions = BTreeSet::<(String, String)>::new();
            for entry in &reviewed {
                if entry.included_in_update_plan {
                    if !planned_versions.contains(&(
                        entry.candidate.package_id.clone(),
                        entry.candidate.candidate_version.clone(),
                    )) {
                        refresh_after_review_check(
                            page_for_response,
                            gettext(
                                "An included update is missing from the earlier resolved plan.",
                            ),
                        );
                        return;
                    }
                } else {
                    planned_versions.extend(
                        entry
                            .plan_packages
                            .iter()
                            .map(|package| (package.package_id.clone(), package.version.clone())),
                    );
                }
            }
            if !page_for_response.still_targets_active_page(&profile_for_response) {
                refresh_after_review_check(
                    page_for_response,
                    gettext(
                        "The active profile or page changed while the update was being reviewed. Refresh the profile before continuing.",
                    ),
                );
                return;
            }
            present_update_confirmation(
                page_for_response,
                parent_for_response,
                profile_for_response,
                reviewed,
            );
        },
    );
}

fn refresh_after_review_check(page: PackagePage, message: String) {
    page.set_operation_busy(false);
    load_active_profile(
        &page.manager,
        &page.active_profile,
        &page.profile_label,
        &page.rows,
        &page.status,
        &page.import,
        &page.refresh,
        &page.updates,
        Some(message),
    );
}

fn present_update_confirmation(
    page: PackagePage,
    parent: ApplicationWindow,
    profile: ActiveProfile,
    reviewed: Vec<ReviewedCatalogUpdate>,
) {
    let detail = update_review_detail(&profile, &reviewed);
    if !page.still_targets_active_page(&profile) {
        refresh_after_review_check(
            page,
            gettext(
                "The active profile or page changed while the update was being reviewed. Refresh the profile before continuing.",
            ),
        );
        return;
    }
    let page_for_confirm = page.clone();
    let page_for_cancel = page.clone();
    let actionable_count = reviewed
        .iter()
        .filter(|entry| !entry.included_in_update_plan)
        .count();
    let (dialog_title, action_label) = if actionable_count == 1 {
        (
            gettext("Review catalog package update"),
            gettext("Update package"),
        )
    } else {
        (
            gettext("Review catalog package updates"),
            gettext("Update all listed packages"),
        )
    };
    confirm_action_with_cancel(
        &parent,
        &dialog_title,
        &detail,
        &action_label,
        move || {
            if !page_for_confirm.still_targets_active_page(&profile) {
                refresh_after_review_check(
                    page_for_confirm,
                    gettext(
                        "The active profile or page changed while the update confirmation was open. Review the active profile again.",
                    ),
                );
                return;
            }
            run_catalog_update_batch(page_for_confirm, profile, reviewed)
        },
        move || page_for_cancel.set_operation_busy(false),
    );
}
