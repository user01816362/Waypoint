use adw::ApplicationWindow;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use gettextrs::ngettext;
use gtk::{
    Box as GtkBox, Button, CheckButton, Entry, FileDialog, Label, Orientation, ScrolledWindow,
    TextView, prelude::*,
};
use serde_json::{Value, json};

use super::{ManagerClient, confirm_action, confirm_action_with_cancel, gettext, interpolate};

#[derive(Clone)]
struct ActiveProfile {
    id: String,
    name: String,
    revision: u64,
}

#[derive(Clone)]
struct CatalogUpdateCandidate {
    profile_id: String,
    profile_revision: u64,
    catalog_id: String,
    package_id: String,
    current_version: String,
    candidate_version: String,
    cache_freshness: String,
    plan_sha256: String,
    artifact: UpdateArtifact,
}

#[derive(Clone)]
struct UpdateArtifact {
    filename: String,
    size_bytes: u64,
    sha256: String,
}

#[derive(Clone)]
struct ReviewedPlanPackage {
    catalog_id: String,
    package_id: String,
    version: String,
    action: String,
    previous_version: Option<String>,
    enabled: bool,
    artifact: UpdateArtifact,
}

#[derive(Clone)]
struct ReviewedCatalogUpdate {
    candidate: CatalogUpdateCandidate,
    included_in_update_plan: bool,
    plan_packages: Vec<ReviewedPlanPackage>,
}

#[derive(Clone)]
struct UpdateControls {
    stack: gtk::glib::WeakRef<adw::ViewStack>,
    button: Button,
    summary: Label,
    eligible: Rc<RefCell<Vec<CatalogUpdateCandidate>>>,
    busy: Rc<Cell<bool>>,
    search: Entry,
    search_empty: Label,
    search_rows: Rc<RefCell<Vec<(GtkBox, String)>>>,
}

impl UpdateControls {
    fn reset(&self) {
        self.eligible.borrow_mut().clear();
        self.search_rows.borrow_mut().clear();
        self.search_empty.set_visible(false);
        self.button.set_sensitive(false);
        self.summary.set_text(&gettext("Checking profile updates…"));
    }

    fn set_candidates(&self, candidates: Vec<CatalogUpdateCandidate>) {
        let count = candidates.len();
        *self.eligible.borrow_mut() = candidates;
        self.button.set_sensitive(!self.busy.get() && count > 0);
        let summary = if count > 0 {
            interpolate(
                ngettext(
                    "{count} catalog update can be staged.",
                    "{count} catalog updates can be staged.",
                    u32::try_from(count).unwrap_or(u32::MAX),
                ),
                &[("count", &count.to_string())],
            )
        } else {
            gettext("No eligible catalog updates are available. Review each package’s status.")
        };
        self.summary.set_text(&summary);
    }

    fn apply_search_filter(&self) {
        apply_package_search(&self.search, &self.search_empty, &self.search_rows);
    }
}

fn apply_package_search(
    search: &Entry,
    search_empty: &Label,
    search_rows: &Rc<RefCell<Vec<(GtkBox, String)>>>,
) {
    let query = search.text().trim().to_lowercase();
    let rows = search_rows.borrow();
    let mut visible_count = 0_usize;
    for (row, searchable) in rows.iter() {
        let matches = query.is_empty() || searchable.contains(&query);
        row.set_visible(matches);
        if matches {
            visible_count += 1;
        }
    }
    search_empty.set_visible(!query.is_empty() && !rows.is_empty() && visible_count == 0);
}

#[derive(Clone)]
struct PackagePage {
    manager: ManagerClient,
    stack: adw::ViewStack,
    active_profile: Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: Label,
    rows: GtkBox,
    status: Label,
    import: Button,
    refresh: Button,
    updates: UpdateControls,
}

fn update_review_detail(profile: &ActiveProfile, reviewed: &[ReviewedCatalogUpdate]) -> String {
    let updates = reviewed
        .iter()
        .map(|entry| {
            let candidate = &entry.candidate;
            let title = if entry.included_in_update_plan {
                interpolate(
                    gettext("Included as a dependency in an earlier update plan: {package} {version} (listed version {current})."),
                    &[
                        ("package", &candidate.package_id),
                        ("version", &candidate.candidate_version),
                        ("current", &candidate.current_version),
                    ],
                )
            } else {
                let step_previous_version = entry
                    .plan_packages
                    .iter()
                    .find(|package| package.package_id == candidate.package_id)
                    .and_then(|package| package.previous_version.as_deref())
                    .unwrap_or(candidate.current_version.as_str());
                interpolate(
                    gettext("Update {catalog}/{package}: {previous} → {candidate} · {cache} · plan SHA-256 {plan_sha256}"),
                    &[
                        ("catalog", &candidate.catalog_id),
                        ("package", &candidate.package_id),
                        ("previous", step_previous_version),
                        ("candidate", &candidate.candidate_version),
                        ("cache", &format_cache_freshness(&candidate.cache_freshness)),
                        ("plan_sha256", &candidate.plan_sha256),
                    ],
                )
            };
            let plan_packages = entry
                .plan_packages
                .iter()
                .map(|package| {
                    let previous = package.previous_version.as_deref().map_or_else(
                        || gettext("new package"),
                        |version| interpolate(
                            gettext("previously {version}"),
                            &[("version", version)],
                        ),
                    );
                    interpolate(
                        gettext("  {catalog}/{package} {version} · {action} · {previous} · currently {enabled} · {filename} · {size} bytes · SHA-256 {sha256}"),
                        &[
                            ("catalog", &package.catalog_id),
                            ("package", &package.package_id),
                            ("version", &package.version),
                            ("action", &localized_plan_action(&package.action)),
                            ("previous", &previous),
                            ("enabled", &localized_enabled_state(package.enabled)),
                            ("filename", &package.artifact.filename),
                            ("size", &package.artifact.size_bytes.to_string()),
                            ("sha256", &package.artifact.sha256),
                        ],
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            if plan_packages.is_empty() {
                title
            } else {
                format!("{title}\n{plan_packages}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    interpolate(
        gettext(
            "Profile: {profile}\nExact reviewed update plans and every resolved package artifact:\n{updates}\n\nWaypoint verifies artifacts and stores them in its private package store and profile. Existing enabled mods may cause dependencies in the resolved install plan to be enabled; unrelated new entries stay disabled. No game files are changed, and these packages are not installed into a game.",
        ),
        &[("profile", &profile.name), ("updates", &updates)],
    )
}

fn localized_plan_action(action: &str) -> String {
    match action {
        "add" => gettext("Add"),
        "update" => gettext("Update"),
        "keep" => gettext("Keep"),
        _ => gettext("Unknown action"),
    }
}

fn localized_enabled_state(enabled: bool) -> String {
    if enabled {
        gettext("Enabled")
    } else {
        gettext("Disabled")
    }
}

fn format_cache_freshness(value: &str) -> String {
    match value {
        "fresh" => gettext("Fresh cache"),
        "stale" => gettext("Stale cache"),
        "clock-skew" => gettext("System clock differs from cache timestamp"),
        "missing" => gettext("No cached metadata"),
        _ => gettext("Unknown cache state"),
    }
}

fn localized_update_reason(candidate: &Value) -> Result<Option<String>, &'static str> {
    let Some(reason_code) = candidate.get("reason_code") else {
        return Ok(None);
    };
    if reason_code.is_null() {
        return Ok(None);
    }
    let Some(reason_code) = reason_code.as_str() else {
        return Err("reason code is not a string");
    };
    let reason = match reason_code {
        "source-not-configured" => gettext("This catalog source is no longer configured."),
        "source-disabled" => gettext("Enable this catalog source before updating its packages."),
        "catalog-refresh-required" => gettext("Refresh this catalog to check for package updates."),
        "invalid-installed-version" => {
            gettext("The installed package version is not valid semantic versioning.")
        }
        "invalid-pinned-version" => {
            gettext("The pinned package version is not valid semantic versioning.")
        }
        "pinned-version-unavailable" => {
            gettext("The pinned package version is not available in the catalog cache.")
        }
        "platform-target-unavailable" => {
            gettext("This build has no compatible catalog artifact target.")
        }
        "artifact-unavailable" => {
            gettext("This release has no artifact for the current operating system and CPU.")
        }
        "dependency-plan-blocked" => {
            gettext("The package dependency plan cannot be resolved safely.")
        }
        _ => return Err("reason code is unknown"),
    };
    Ok(Some(reason))
}

fn run_catalog_update_batch(
    page: PackagePage,
    profile: ActiveProfile,
    reviewed: Vec<ReviewedCatalogUpdate>,
) {
    let candidates = reviewed
        .into_iter()
        .filter(|entry| !entry.included_in_update_plan)
        .map(|entry| entry.candidate)
        .collect::<Vec<_>>();
    let revision = profile.revision;
    run_catalog_update_at(page, profile, candidates, 0, revision, 0);
}

fn run_catalog_update_at(
    page: PackagePage,
    profile: ActiveProfile,
    candidates: Vec<CatalogUpdateCandidate>,
    index: usize,
    expected_revision: u64,
    completed: usize,
) {
    if index >= candidates.len() {
        let message = interpolate(
            gettext(
                "Updated {count} catalog packages in profile revision {revision}. Verified artifacts remain in Waypoint’s private package store/profile. No game files were changed.",
            ),
            &[
                ("count", &completed.to_string()),
                ("revision", &expected_revision.to_string()),
            ],
        );
        refresh_after_updates(page, message);
        return;
    }

    let candidate = candidates[index].clone();
    stage_catalog_update_candidate(
        page,
        profile,
        candidates,
        index,
        expected_revision,
        completed,
        candidate,
    );
}

fn stage_catalog_update_candidate(
    page: PackagePage,
    profile: ActiveProfile,
    candidates: Vec<CatalogUpdateCandidate>,
    index: usize,
    expected_revision: u64,
    completed: usize,
    candidate: CatalogUpdateCandidate,
) {
    let progress = interpolate(
        gettext(
            "Staging {package} {version} ({current} of {total}) in Waypoint’s private package store…",
        ),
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
    let page_for_result = page.clone();
    let profile_for_result = profile.clone();
    run_request(
        page.manager.clone(),
        command,
        Some(page.refresh.clone()),
        page.status.clone(),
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
                    page_for_result,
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
                    page_for_result,
                    candidates,
                    completed,
                    &candidate,
                    &detail,
                );
            }
            Err(error) => finish_catalog_update_failure(
                page_for_result,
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
            == Some(false)
}

fn finish_catalog_update_failure(
    page: PackagePage,
    candidates: Vec<CatalogUpdateCandidate>,
    completed: usize,
    failed: &CatalogUpdateCandidate,
    detail: &str,
) {
    let message = if completed == 0 {
        interpolate(
            gettext(
                "Update {package} {version} did not complete successfully: {detail}. No earlier updates in this batch were confirmed; the refreshed profile shows the current state. Verified artifacts may remain in Waypoint’s private package store. No game files were changed.",
            ),
            &[
                ("package", &failed.package_id),
                ("version", &failed.candidate_version),
                ("detail", detail),
            ],
        )
    } else {
        interpolate(
            gettext(
                "Updated {completed} of {total} catalog packages before {package} {version} failed: {detail}. Successful profile updates remain saved. Verified artifacts stay in Waypoint’s private package store/profile; no game files were changed.",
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
    refresh_after_updates(page, message);
}

fn refresh_after_updates(page: PackagePage, message: String) {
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

impl PackagePage {
    fn still_targets_active_page(&self, profile: &ActiveProfile) -> bool {
        self.stack.visible_child_name().as_deref() == Some("mods")
            && self.active_profile.borrow().as_ref().is_some_and(|active| {
                active.id == profile.id && active.revision == profile.revision
            })
    }

    fn set_operation_busy(&self, busy: bool) {
        self.updates.busy.set(busy);
        self.rows.set_sensitive(!busy);
        self.import
            .set_sensitive(!busy && self.active_profile.borrow().is_some());
        self.refresh.set_sensitive(!busy);
        self.updates
            .button
            .set_sensitive(!busy && !self.updates.eligible.borrow().is_empty());
    }

    fn mutate(&self, command: Value, pending: String, success: String) {
        if self.updates.busy.replace(true) {
            return;
        }
        let page = self.clone();
        self.set_operation_busy(true);
        let command_type = command
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let expected_profile = command
            .get("profile_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let expected_package = command
            .get("package_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        run_request(
            self.manager.clone(),
            command,
            Some(self.refresh.clone()),
            self.status.clone(),
            pending,
            move |result| {
                let message = match result {
                    Ok(value)
                        if value.get("profile_id").and_then(Value::as_str)
                            == Some(expected_profile.as_str())
                            && value.get("revision").and_then(Value::as_u64).is_some()
                            && value.get("package_id").and_then(Value::as_str)
                                == Some(expected_package.as_str())
                            && (command_type != "remove-profile-mod"
                                || value.get("removed").and_then(Value::as_bool) == Some(true)) =>
                    {
                        match value.get("store_cleanup_status").and_then(Value::as_str) {
                            Some("retained-profile-history") => gettext(
                                "Package removed from this profile. Its stored files are retained so profile history can restore them.",
                            ),
                            Some("not-local") => gettext(
                                "Package removed from this profile. No Waypoint-owned local package files were removed.",
                            ),
                            _ => success,
                        }
                    }
                    Ok(_) => gettext(
                        "Manager returned an invalid profile change result. The profile will be refreshed.",
                    ),
                    Err(error) => interpolate(
                        gettext(
                            "Profile change failed: {detail}. The package list will be refreshed.",
                        ),
                        &[("detail", &error)],
                    ),
                };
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
            },
        );
    }

    fn review_updates(&self, candidates: Vec<CatalogUpdateCandidate>) {
        if candidates.is_empty() || self.updates.busy.replace(true) {
            return;
        }
        let Some(profile) = self.active_profile.borrow().clone() else {
            self.updates.busy.set(false);
            self.status.set_text(&gettext(
                "Select an active profile before updating catalog packages.",
            ));
            return;
        };
        if candidates.iter().any(|candidate| {
            candidate.profile_id != profile.id || candidate.profile_revision != profile.revision
        }) {
            self.set_operation_busy(false);
            load_active_profile(
                &self.manager,
                &self.active_profile,
                &self.profile_label,
                &self.rows,
                &self.status,
                &self.import,
                &self.refresh,
                &self.updates,
                Some(gettext(
                    "The profile changed since these updates were checked. Review the refreshed list.",
                )),
            );
            return;
        }
        let Some(parent) = self.rows.root().and_downcast::<ApplicationWindow>() else {
            self.updates.busy.set(false);
            self.status
                .set_text(&gettext("The update confirmation window is unavailable."));
            return;
        };
        self.set_operation_busy(true);
        preview_update_review(self.clone(), parent, profile, candidates);
    }
}

fn parse_reviewed_plan_package(value: &Value) -> Result<ReviewedPlanPackage, String> {
    let package_id = value
        .get("package_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let catalog_id = value
        .get("catalog_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let action = value
        .get("action")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "add" | "update" | "keep"))
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let previous_version = match value.get("previous_version") {
        Some(Value::Null) => None,
        Some(Value::String(version)) if !version.is_empty() => Some(version.clone()),
        _ => {
            return Err(gettext(
                "The manager returned an invalid resolved package row.",
            ));
        }
    };
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?;
    let artifact_value = value
        .get("artifact")
        .ok_or_else(|| gettext("The manager returned an invalid resolved package artifact."))?;
    let artifact = UpdateArtifact {
        filename: artifact_value
            .get("filename")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| gettext("The manager returned an invalid resolved package artifact."))?
            .to_owned(),
        size_bytes: artifact_value
            .get("size_bytes")
            .and_then(Value::as_u64)
            .filter(|value| *value > 0)
            .ok_or_else(|| gettext("The manager returned an invalid resolved package artifact."))?,
        sha256: artifact_value
            .get("sha256")
            .and_then(Value::as_str)
            .filter(|value| is_sha256(value))
            .ok_or_else(|| gettext("The manager returned an invalid resolved package artifact."))?
            .to_owned(),
    };
    Ok(ReviewedPlanPackage {
        catalog_id,
        package_id,
        version,
        action,
        previous_version,
        enabled,
        artifact,
    })
}

fn parse_reviewed_update(
    candidate: &CatalogUpdateCandidate,
    value: &Value,
) -> Result<ReviewedCatalogUpdate, String> {
    let identity_matches = value.get("catalog_id").and_then(Value::as_str)
        == Some(candidate.catalog_id.as_str())
        && value.get("package_id").and_then(Value::as_str) == Some(candidate.package_id.as_str())
        && value.get("current_version").and_then(Value::as_str)
            == Some(candidate.current_version.as_str())
        && value.get("candidate_version").and_then(Value::as_str)
            == Some(candidate.candidate_version.as_str());
    if !identity_matches {
        return Err(gettext(
            "The update preview does not match the selected package and version.",
        ));
    }

    let plan_values = value
        .get("plan_packages")
        .and_then(Value::as_array)
        .ok_or_else(|| gettext("The manager returned an invalid resolved update plan."))?;
    match value.get("status").and_then(Value::as_str) {
        Some("included-in-update-plan") => {
            if value.get("reason_code").and_then(Value::as_str) != Some("dependency-included")
                || !plan_values.is_empty()
            {
                return Err(gettext(
                    "The manager returned an invalid included update row.",
                ));
            }
            Ok(ReviewedCatalogUpdate {
                candidate: candidate.clone(),
                included_in_update_plan: true,
                plan_packages: Vec::new(),
            })
        }
        Some("available") => {
            let Some(plan_sha256) = value
                .get("plan_sha256")
                .and_then(Value::as_str)
                .filter(|value| is_sha256(value))
            else {
                return Err(gettext(
                    "The manager returned an invalid resolved update-plan checksum.",
                ));
            };
            if plan_values.is_empty() {
                return Err(gettext(
                    "The resolved update plan changed. Refresh and review the package again.",
                ));
            }
            let mut plan_packages = Vec::with_capacity(plan_values.len());
            let mut seen_packages = BTreeSet::new();
            for package in plan_values {
                let package = parse_reviewed_plan_package(package)?;
                if !seen_packages.insert(package.package_id.clone()) {
                    return Err(gettext(
                        "The resolved update plan contains a duplicate package.",
                    ));
                }
                if (package.action == "add" && package.previous_version.is_some())
                    || (matches!(package.action.as_str(), "update" | "keep")
                        && package.previous_version.is_none())
                {
                    return Err(gettext(
                        "The manager returned an inconsistent resolved package action.",
                    ));
                }
                plan_packages.push(package);
            }
            let root_package = plan_packages
                .iter()
                .find(|package| package.package_id == candidate.package_id);
            if !root_package.is_some_and(|package| {
                package.catalog_id == candidate.catalog_id
                    && package.version == candidate.candidate_version
                    && package.action == "update"
                    && package
                        .previous_version
                        .as_deref()
                        .is_some_and(|version| !version.is_empty())
                    && package.artifact.filename == candidate.artifact.filename
                    && package.artifact.size_bytes == candidate.artifact.size_bytes
                    && package.artifact.sha256 == candidate.artifact.sha256
            }) {
                return Err(gettext(
                    "The resolved update plan does not contain the reviewed package update.",
                ));
            }
            let mut reviewed_candidate = candidate.clone();
            reviewed_candidate.plan_sha256 = plan_sha256.to_owned();
            Ok(ReviewedCatalogUpdate {
                candidate: reviewed_candidate,
                included_in_update_plan: false,
                plan_packages,
            })
        }
        _ => Err(gettext(
            "The manager returned an invalid update preview status.",
        )),
    }
}

fn preview_update_review(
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

pub(super) fn add_local_packages_section(
    content: &GtkBox,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    stack: &adw::ViewStack,
) {
    let group = GtkBox::new(Orientation::Vertical, 10);
    group.add_css_class("card");

    let heading = Label::builder()
        .label(gettext("Packages in the active profile"))
        .xalign(0.0)
        .build();
    heading.add_css_class("heading");
    group.append(&heading);

    let explanation = Label::builder()
        .label(gettext(
            "Drop a ZIP, DLL, dylib or SO file here to review it for the active profile. Imported mods start disabled.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    group.append(&explanation);

    let profile_label = Label::builder()
        .label(gettext("Loading active profile…"))
        .xalign(0.0)
        .build();
    group.append(&profile_label);

    let actions = super::responsive_row();
    let import = Button::with_label(&gettext("Choose mod file…"));
    import.add_css_class("suggested-action");
    import.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Review a local mod for import",
    ))]);
    import.set_sensitive(false);
    let refresh = Button::with_label(&gettext("Refresh packages"));
    let update_all = Button::with_label(&gettext("Update All"));
    update_all.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Review and update all eligible catalog packages in this profile",
    ))]);
    update_all.set_sensitive(false);
    actions.append(&import);
    actions.append(&update_all);
    actions.append(&refresh);
    group.append(&actions);

    let updates_summary = Label::builder().wrap(true).xalign(0.0).build();
    updates_summary.set_text(&gettext("Checking profile updates…"));
    group.append(&updates_summary);

    let search = Entry::builder()
        .placeholder_text(gettext(
            "Search installed packages by ID, version, or source",
        ))
        .hexpand(true)
        .build();
    search.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Search installed packages by ID, version, or source",
    ))]);
    group.append(&search);

    let status = Label::builder().wrap(true).xalign(0.0).build();
    group.append(&status);

    let order_note = Label::builder()
        .label(gettext(
            "Stored load order is shown for reference. Editing is unavailable until a supported loader can enforce it.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    group.append(&order_note);

    let rows = GtkBox::new(Orientation::Vertical, 8);
    group.append(&rows);
    let search_empty = Label::builder()
        .label(gettext("No installed packages match this search."))
        .wrap(true)
        .xalign(0.0)
        .build();
    search_empty.add_css_class("dim-label");
    search_empty.set_visible(false);
    group.append(&search_empty);
    content.append(&group);

    let active_profile: Rc<RefCell<Option<ActiveProfile>>> = Rc::new(RefCell::new(None));
    let updates = UpdateControls {
        stack: stack.downgrade(),
        button: update_all.clone(),
        summary: updates_summary,
        eligible: Rc::new(RefCell::new(Vec::new())),
        busy: Rc::new(Cell::new(false)),
        search,
        search_empty,
        search_rows: Rc::new(RefCell::new(Vec::new())),
    };
    let search_empty_for_change = updates.search_empty.clone();
    let search_rows_for_change = Rc::clone(&updates.search_rows);
    updates.search.connect_changed(move |entry| {
        apply_package_search(entry, &search_empty_for_change, &search_rows_for_change);
    });
    match manager {
        Ok(manager) => {
            load_active_profile(
                &manager,
                &active_profile,
                &profile_label,
                &rows,
                &status,
                &import,
                &refresh,
                &updates,
                None,
            );

            let manager_for_navigation = manager.clone();
            let active_for_navigation = active_profile.clone();
            let profile_for_navigation = profile_label.clone();
            let rows_for_navigation = rows.clone();
            let status_for_navigation = status.clone();
            let import_for_navigation = import.clone();
            let refresh_for_navigation = refresh.clone();
            let updates_for_navigation = updates.clone();
            let reload_profile = Rc::new(move || {
                load_active_profile(
                    &manager_for_navigation,
                    &active_for_navigation,
                    &profile_for_navigation,
                    &rows_for_navigation,
                    &status_for_navigation,
                    &import_for_navigation,
                    &refresh_for_navigation,
                    &updates_for_navigation,
                    None,
                );
            });
            let pending_navigation_refresh = Rc::new(Cell::new(false));
            let reload_for_navigation = Rc::clone(&reload_profile);
            let pending_for_navigation = Rc::clone(&pending_navigation_refresh);
            let refresh_for_navigation = refresh.clone();
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() != Some("mods") {
                    return;
                }
                if refresh_for_navigation.is_sensitive() {
                    reload_for_navigation();
                    return;
                }
                if pending_for_navigation.replace(true) {
                    return;
                }

                // A profile selection can happen while the asynchronous Mods
                // request is still in flight. Wait for the current request
                // chain (profile list plus package list) to finish, then read
                // the active profile again instead of showing its stale result.
                let stack = stack.downgrade();
                let refresh = refresh_for_navigation.downgrade();
                let pending = Rc::clone(&pending_for_navigation);
                let reload = Rc::downgrade(&reload_for_navigation);
                gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
                    let Some(stack) = stack.upgrade() else {
                        pending.set(false);
                        return gtk::glib::ControlFlow::Break;
                    };
                    if stack.visible_child_name().as_deref() != Some("mods") {
                        pending.set(false);
                        return gtk::glib::ControlFlow::Break;
                    }
                    let Some(refresh) = refresh.upgrade() else {
                        pending.set(false);
                        return gtk::glib::ControlFlow::Break;
                    };
                    if !refresh.is_sensitive() {
                        return gtk::glib::ControlFlow::Continue;
                    }
                    pending.set(false);
                    if let Some(reload) = reload.upgrade() {
                        reload();
                    }
                    gtk::glib::ControlFlow::Break
                });
            });

            let manager_for_refresh = manager.clone();
            let active_for_refresh = active_profile.clone();
            let profile_for_refresh = profile_label.clone();
            let rows_for_refresh = rows.clone();
            let status_for_refresh = status.clone();
            let import_for_refresh = import.clone();
            let refresh_for_refresh = refresh.clone();
            let updates_for_refresh = updates.clone();
            refresh.connect_clicked(move |_| {
                load_active_profile(
                    &manager_for_refresh,
                    &active_for_refresh,
                    &profile_for_refresh,
                    &rows_for_refresh,
                    &status_for_refresh,
                    &import_for_refresh,
                    &refresh_for_refresh,
                    &updates_for_refresh,
                    None,
                );
            });

            let page_for_update_all = PackagePage {
                manager: manager.clone(),
                stack: stack.clone(),
                active_profile: active_profile.clone(),
                profile_label: profile_label.clone(),
                rows: rows.clone(),
                status: status.clone(),
                import: import.clone(),
                refresh: refresh.clone(),
                updates: updates.clone(),
            };
            update_all.connect_clicked(move |_| {
                let candidates = page_for_update_all.updates.eligible.borrow().clone();
                page_for_update_all.review_updates(candidates);
            });

            let manager_for_import = manager.clone();
            let parent_for_import = parent.clone();
            let active_for_import = active_profile.clone();
            let profile_for_import = profile_label.clone();
            let rows_for_import = rows.clone();
            let status_for_import = status.clone();
            let import_for_import = import.clone();
            let refresh_for_import = refresh.clone();
            let updates_for_import = updates.clone();
            let review_file = Rc::new(move |file: Option<gtk::gio::File>| {
                if !import_for_import.is_sensitive() {
                    return;
                }
                let Some(profile) = active_for_import.borrow().clone() else {
                    profile_for_import.set_text(&gettext(
                        "Create and select a profile before importing a local package.",
                    ));
                    return;
                };
                choose_local_package(
                    file,
                    &parent_for_import,
                    &manager_for_import,
                    profile,
                    &active_for_import,
                    &profile_for_import,
                    &rows_for_import,
                    &status_for_import,
                    &import_for_import,
                    &refresh_for_import,
                    &updates_for_import,
                );
            });
            let picker = Rc::clone(&review_file);
            import.connect_clicked(move |_| picker(None));
            let drop =
                gtk::DropTarget::new(gtk::gio::File::static_type(), gtk::gdk::DragAction::COPY);
            drop.connect_drop(move |_, value, _, _| {
                let Ok(file) = value.get::<gtk::gio::File>() else {
                    return false;
                };
                review_file(Some(file));
                true
            });
            group.add_controller(drop);
        }
        Err(error) => {
            *active_profile.borrow_mut() = None;
            profile_label.set_text(&interpolate(
                gettext("Profile data is unavailable: {detail}"),
                &[("detail", &error)],
            ));
            status.set_text(&gettext("Local package management is unavailable."));
            refresh.set_sensitive(false);
            updates
                .summary
                .set_text(&gettext("Update information is unavailable."));
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn load_active_profile(
    manager: &ManagerClient,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import: &Button,
    refresh: &Button,
    updates: &UpdateControls,
    status_after_refresh: Option<String>,
) {
    clear_rows(rows);
    *active_profile.borrow_mut() = None;
    import.set_sensitive(false);
    refresh.set_sensitive(false);
    updates.reset();
    profile_label.set_text(&gettext("Loading active profile…"));
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let status = status.clone();
    let import = import.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let manager = manager.clone();
    let status_after_refresh = status_after_refresh.clone();
    run_request(
        manager.clone(),
        json!({"type":"list-profiles"}),
        Some(refresh.clone()),
        status.clone(),
        gettext("Loading profiles…"),
        move |response| {
            let profiles = match response {
                Ok(ref value) => match value.as_array() {
                    Some(profiles) => profiles,
                    None => {
                        profile_label
                            .set_text(&gettext("Manager returned an invalid profile list."));
                        status.set_text(&gettext("Refresh packages to try again."));
                        updates
                            .summary
                            .set_text(&gettext("Update information is unavailable."));
                        return;
                    }
                },
                Err(error) => {
                    profile_label.set_text(&interpolate(
                        gettext("Could not read profiles: {detail}"),
                        &[("detail", &error)],
                    ));
                    updates
                        .summary
                        .set_text(&gettext("Update information is unavailable."));
                    return;
                }
            };
            let active = profiles.iter().find_map(|profile| {
                if !profile
                    .get("is_active")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    return None;
                }
                Some(ActiveProfile {
                    id: profile.get("id")?.as_str()?.to_owned(),
                    name: profile.get("name")?.as_str()?.to_owned(),
                    revision: profile.get("revision")?.as_u64()?,
                })
            });
            let Some(profile) = active else {
                profile_label.set_text(&gettext(
                    "No active profile. Create and select a profile to manage local packages.",
                ));
                status.set_text(&gettext("No profile packages to show."));
                updates.summary.set_text(&gettext(
                    "Create and select a profile to check for catalog updates.",
                ));
                return;
            };
            profile_label.set_text(&interpolate(
                gettext("Active profile: {name}"),
                &[("name", &profile.name)],
            ));
            *active_profile.borrow_mut() = Some(profile.clone());
            import.set_sensitive(true);
            load_profile_mods(
                manager.clone(),
                profile,
                &active_profile,
                &profile_label,
                &rows,
                &status,
                &import,
                &refresh,
                &updates,
                status_after_refresh,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn load_profile_mods(
    manager: ManagerClient,
    profile: ActiveProfile,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import: &Button,
    refresh: &Button,
    updates: &UpdateControls,
    status_after_refresh: Option<String>,
) {
    clear_rows(rows);
    import.set_sensitive(false);
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let status = status.clone();
    let import = import.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let status_after_refresh = status_after_refresh.clone();
    run_request(
        manager.clone(),
        json!({"type":"list-profile-mods","profile_id":profile.id.clone()}),
        Some(refresh.clone()),
        status.clone(),
        gettext("Loading profile packages…"),
        move |response| {
            let value = match response {
                Ok(value) => value,
                Err(error) => {
                    status.set_text(&interpolate(
                        gettext("Could not read profile packages: {detail}"),
                        &[("detail", &error)],
                    ));
                    updates
                        .summary
                        .set_text(&gettext("Update information is unavailable."));
                    return;
                }
            };
            let Some(mods) = value.get("mods").and_then(Value::as_array) else {
                status.set_text(&gettext(
                    "Manager returned an invalid profile package list.",
                ));
                updates
                    .summary
                    .set_text(&gettext("Update information is unavailable."));
                return;
            };
            let Some(revision) = value.get("revision").and_then(Value::as_u64) else {
                status.set_text(&gettext("Manager returned an invalid profile revision."));
                updates
                    .summary
                    .set_text(&gettext("Update information is unavailable."));
                return;
            };
            if value.get("profile_id").and_then(Value::as_str) != Some(profile.id.as_str())
                || mods.iter().any(|item| !profile_mod_is_valid(item))
            {
                status.set_text(&gettext(
                    "Manager returned an invalid profile package list.",
                ));
                updates
                    .summary
                    .set_text(&gettext("Update information is unavailable."));
                return;
            }
            let current = ActiveProfile {
                revision,
                ..profile
            };
            *active_profile.borrow_mut() = Some(current.clone());
            profile_label.set_text(&interpolate(
                gettext("Active profile: {name} · revision {revision}"),
                &[("name", &current.name), ("revision", &revision.to_string())],
            ));
            if mods.is_empty() {
                let empty = Label::builder()
                    .label(gettext("No packages are in this profile yet."))
                    .xalign(0.0)
                    .build();
                empty.add_css_class("dim-label");
                rows.append(&empty);
                updates.set_candidates(Vec::new());
            } else {
                let Some(stack) = updates.stack.upgrade() else {
                    return;
                };
                let page = PackagePage {
                    manager: manager.clone(),
                    stack,
                    active_profile: active_profile.clone(),
                    profile_label: profile_label.clone(),
                    rows: rows.clone(),
                    status: status.clone(),
                    import: import.clone(),
                    refresh: refresh.clone(),
                    updates: updates.clone(),
                };
                let mut candidates = Vec::new();
                for item in mods {
                    if let Some(candidate) = append_profile_mod_row(&rows, &current, item, &page) {
                        candidates.push(candidate);
                    }
                }
                updates.set_candidates(candidates);
                updates.apply_search_filter();
            }
            status.set_text(&status_after_refresh.unwrap_or_else(|| {
                gettext("Profile packages loaded. Changes here affect profile data only.")
            }));
            import.set_sensitive(true);
        },
    );
}

fn profile_mod_is_valid(item: &Value) -> bool {
    let optional_text = |key: &str| {
        item.get(key)
            .is_some_and(|value| value.is_null() || value.as_str().is_some())
    };
    let optional_index = item
        .get("load_order_index")
        .is_some_and(|value| value.is_null() || value.as_u64().is_some());
    item.get("package_id").and_then(Value::as_str).is_some()
        && item.get("version").and_then(Value::as_str).is_some()
        && item.get("enabled").and_then(Value::as_bool).is_some()
        && item.get("source").is_some_and(|source| {
            match source.get("kind").and_then(Value::as_str) {
                Some("local") => {
                    source
                        .get("sha256")
                        .and_then(Value::as_str)
                        .is_some_and(is_sha256)
                        && source
                            .get("original_filename")
                            .and_then(Value::as_str)
                            .is_some()
                }
                Some("catalog") => source.get("catalog_id").and_then(Value::as_str).is_some(),
                _ => false,
            }
        })
        && item
            .get("dependencies")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().all(|dependency| dependency.as_str().is_some()))
        && optional_text("pinned_version")
        && optional_text("ignored_version")
        && optional_index
}

fn update_candidate_display(
    item: &Value,
    profile: &ActiveProfile,
) -> (String, Option<CatalogUpdateCandidate>) {
    let package_id = item
        .get("package_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let current_version = item
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let source = item.get("source");
    if source
        .and_then(|source| source.get("kind"))
        .and_then(Value::as_str)
        == Some("local")
    {
        return (
            gettext("Catalog update checks do not apply to local packages."),
            None,
        );
    }
    let Some(candidate) = item
        .get("update_candidate")
        .filter(|value| !value.is_null())
    else {
        return (gettext("Catalog update information is unavailable."), None);
    };
    let status = candidate
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let catalog_id = candidate
        .get("catalog_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let candidate_package_id = candidate
        .get("package_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let candidate_current_version = candidate
        .get("current_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if catalog_id.is_empty()
        || candidate_package_id != package_id
        || candidate_current_version != current_version
        || source
            .and_then(|source| source.get("catalog_id"))
            .and_then(Value::as_str)
            != Some(catalog_id)
    {
        return (gettext("Catalog update information is invalid."), None);
    }

    let Some(freshness_code) = candidate
        .get("cache_freshness")
        .and_then(Value::as_str)
        .filter(|freshness| matches!(*freshness, "fresh" | "stale" | "clock-skew" | "missing"))
    else {
        return (gettext("Catalog update information is invalid."), None);
    };
    let freshness = match freshness_code {
        "fresh" => gettext("Fresh cache"),
        "stale" => gettext("Stale cache"),
        "clock-skew" => gettext("System clock differs from cache timestamp"),
        "missing" => gettext("No cached metadata"),
        _ => gettext("Unknown cache state"),
    };
    let reason = match localized_update_reason(candidate) {
        Ok(reason) => reason,
        Err(_) => return (gettext("Catalog update information is invalid."), None),
    };
    let (details, plan) = match status {
        "available" => {
            let Some(candidate_version) = candidate
                .get("candidate_version")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            else {
                return (gettext("Catalog update information is invalid."), None);
            };
            let Some(dependency_count) = candidate.get("dependency_count").and_then(Value::as_u64)
            else {
                return (gettext("Catalog update information is invalid."), None);
            };
            let Some(plan_sha256) = candidate
                .get("plan_sha256")
                .and_then(Value::as_str)
                .filter(|value| is_sha256(value))
            else {
                return (gettext("Catalog update information is invalid."), None);
            };
            let artifact = candidate.get("artifact").and_then(|artifact| {
                let filename = artifact.get("filename")?.as_str()?.to_owned();
                let size_bytes = artifact.get("size_bytes")?.as_u64()?;
                let sha256 = artifact.get("sha256")?.as_str()?.to_owned();
                (!filename.is_empty() && size_bytes > 0 && is_sha256(&sha256)).then_some(
                    UpdateArtifact {
                        filename,
                        size_bytes,
                        sha256,
                    },
                )
            });
            let description = interpolate(
                gettext(
                    "Update available: {current} → {candidate} · {dependencies} dependencies · {freshness}",
                ),
                &[
                    ("current", current_version),
                    ("candidate", candidate_version),
                    ("dependencies", &dependency_count.to_string()),
                    ("freshness", &freshness),
                ],
            );
            let description = if let Some(artifact) = &artifact {
                format!(
                    "{description}\n{}",
                    interpolate(
                        gettext("Artifact: {filename} · {size} bytes · SHA-256 {sha256}"),
                        &[
                            ("filename", &artifact.filename),
                            ("size", &artifact.size_bytes.to_string()),
                            ("sha256", &artifact.sha256),
                        ],
                    )
                )
            } else {
                format!(
                    "{description}\n{}",
                    gettext("No usable artifact metadata is available for this Linux build.")
                )
            };
            let plan = artifact.map(|artifact| CatalogUpdateCandidate {
                profile_id: profile.id.clone(),
                profile_revision: profile.revision,
                catalog_id: catalog_id.to_owned(),
                package_id: package_id.to_owned(),
                current_version: current_version.to_owned(),
                candidate_version: candidate_version.to_owned(),
                cache_freshness: freshness_code.to_owned(),
                plan_sha256: plan_sha256.to_owned(),
                artifact,
            });
            (description, plan)
        }
        "up-to-date" => (
            interpolate(
                gettext("Up to date · {freshness}"),
                &[("freshness", &freshness)],
            ),
            None,
        ),
        "ignored" => {
            let candidate_version = candidate
                .get("candidate_version")
                .and_then(Value::as_str)
                .unwrap_or("");
            (
                interpolate(
                    gettext("Update ignored: {version} · {freshness}"),
                    &[("version", candidate_version), ("freshness", &freshness)],
                ),
                None,
            )
        }
        "pinned" => (
            interpolate(
                gettext("Updates are pinned · {freshness}"),
                &[("freshness", &freshness)],
            ),
            None,
        ),
        "blocked" => (
            match reason.as_deref() {
                Some(reason) => interpolate(
                    gettext("Update blocked · {freshness}: {reason}"),
                    &[("freshness", &freshness), ("reason", reason)],
                ),
                None => interpolate(
                    gettext("Update blocked · {freshness}"),
                    &[("freshness", &freshness)],
                ),
            },
            None,
        ),
        "metadata-unavailable" => (
            match reason.as_deref() {
                Some(reason) => interpolate(
                    gettext("Update metadata unavailable · {freshness}: {reason}"),
                    &[("freshness", &freshness), ("reason", reason)],
                ),
                None => interpolate(
                    gettext("Update metadata unavailable · {freshness}"),
                    &[("freshness", &freshness)],
                ),
            },
            None,
        ),
        _ => (gettext("Catalog update information is invalid."), None),
    };
    let details = if let Some(reason) = reason {
        format!(
            "{details}\n{}",
            interpolate(gettext("Reason: {reason}"), &[("reason", &reason)])
        )
    } else {
        details
    };
    (details, plan)
}

fn append_profile_mod_row(
    rows: &GtkBox,
    profile: &ActiveProfile,
    item: &Value,
    page: &PackagePage,
) -> Option<CatalogUpdateCandidate> {
    let package_id = item
        .get("package_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let version = item
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let enabled = item
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let source = item.get("source").cloned().unwrap_or(Value::Null);
    let source_description = match source.get("kind").and_then(Value::as_str) {
        Some("local") => {
            let filename = source
                .get("original_filename")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            interpolate(
                gettext("Local package · {filename}"),
                &[("filename", filename)],
            )
        }
        Some("catalog") => {
            let catalog = source
                .get("catalog_id")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            interpolate(
                gettext("Catalog package · {catalog}"),
                &[("catalog", catalog)],
            )
        }
        _ => gettext("Unknown package source"),
    };
    let dependencies = item
        .get("dependencies")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| gettext("None"));
    let pin = item
        .get("pinned_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let ignored = item
        .get("ignored_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let order = item
        .get("load_order_index")
        .and_then(Value::as_u64)
        .map(|value| {
            interpolate(
                gettext("Stored order position: {position}"),
                &[("position", &(value + 1).to_string())],
            )
        })
        .unwrap_or_else(|| gettext("Not in stored load order"));

    let card = GtkBox::new(Orientation::Vertical, 8);
    card.add_css_class("card");
    let title = Label::builder()
        .label(interpolate(
            gettext("{package_id} · version {version}"),
            &[("package_id", &package_id), ("version", &version)],
        ))
        .xalign(0.0)
        .selectable(true)
        .build();
    title.add_css_class("heading");
    card.append(&title);
    let metadata = Label::builder()
        .label(interpolate(
            gettext("{source} · Dependencies: {dependencies} · {order}"),
            &[
                ("source", &source_description),
                ("dependencies", &dependencies),
                ("order", &order),
            ],
        ))
        .wrap(true)
        .xalign(0.0)
        .selectable(true)
        .build();
    card.append(&metadata);

    let (update_description, update_candidate) = update_candidate_display(item, profile);
    let update_status = Label::builder()
        .label(update_description.clone())
        .wrap(true)
        .xalign(0.0)
        .selectable(true)
        .build();
    card.append(&update_status);
    let update_row = super::responsive_row();
    let update_button = Button::with_label(&gettext("Update"));
    let update_accessible_name = update_candidate.as_ref().map_or_else(
        || {
            interpolate(
                gettext("Update status for {package_id}"),
                &[("package_id", &package_id)],
            )
        },
        |candidate| {
            interpolate(
                gettext("Update {package_id} from {current} to {candidate}"),
                &[
                    ("package_id", &package_id),
                    ("current", &candidate.current_version),
                    ("candidate", &candidate.candidate_version),
                ],
            )
        },
    );
    update_button.update_property(&[gtk::accessible::Property::Label(&update_accessible_name)]);
    update_button.set_sensitive(update_candidate.is_some());
    if update_candidate.is_none() {
        update_button.set_tooltip_text(Some(&update_description));
    }
    let update_page = page.clone();
    let update_candidate_for_action = update_candidate.clone();
    update_button.connect_clicked(move |_| {
        if let Some(candidate) = update_candidate_for_action.clone() {
            update_page.review_updates(vec![candidate]);
        }
    });
    update_row.append(&update_button);
    card.append(&update_row);

    let enabled_toggle = CheckButton::with_label(&gettext("Enabled in profile"));
    enabled_toggle.set_active(enabled);
    enabled_toggle.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Enable {package_id} in this profile"),
        &[("package_id", &package_id)],
    ))]);
    card.append(&enabled_toggle);
    let pin_row = super::responsive_row();
    let pin_entry = Entry::builder()
        .placeholder_text(gettext("Pinned version"))
        .hexpand(true)
        .build();
    pin_entry.set_text(pin);
    pin_entry.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Pinned package version",
    ))]);
    let save_pin = Button::with_label(&gettext("Save pin"));
    save_pin.set_sensitive(!pin.trim().is_empty());
    let clear_pin = Button::with_label(&gettext("Clear pin"));
    clear_pin.set_sensitive(!pin.is_empty());
    pin_row.append(&pin_entry);
    pin_row.append(&save_pin);
    pin_row.append(&clear_pin);
    card.append(&pin_row);

    let ignore_row = super::responsive_row();
    let ignore_entry = Entry::builder()
        .placeholder_text(gettext("Ignored version"))
        .hexpand(true)
        .build();
    ignore_entry.set_text(ignored);
    ignore_entry.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Ignored package version",
    ))]);
    let save_ignore = Button::with_label(&gettext("Save ignore"));
    save_ignore.set_sensitive(!ignored.trim().is_empty());
    let clear_ignore = Button::with_label(&gettext("Clear ignore"));
    clear_ignore.set_sensitive(!ignored.is_empty());
    ignore_row.append(&ignore_entry);
    ignore_row.append(&save_ignore);
    ignore_row.append(&clear_ignore);
    card.append(&ignore_row);

    let remove = Button::with_label(&gettext("Remove from profile"));
    remove.add_css_class("destructive-action");
    remove.set_halign(gtk::Align::Start);
    card.append(&remove);
    let search_terms = format!(
        "{} {} {}",
        package_id,
        version,
        serde_json::to_string(&source).unwrap_or_default()
    )
    .to_lowercase();
    page.updates
        .search_rows
        .borrow_mut()
        .push((card.clone(), search_terms));
    rows.append(&card);

    let page_for_enabled = page.clone();
    let profile_for_enabled = profile.clone();
    let id_for_enabled = package_id.clone();
    enabled_toggle.connect_toggled(move |toggle| {
        page_for_enabled.mutate(
            json!({"type":"set-profile-mod-enabled","profile_id":profile_for_enabled.id,"package_id":id_for_enabled,"enabled":toggle.is_active(),"expected_revision":profile_for_enabled.revision}),
            gettext("Updating profile package…"),
            gettext("Profile package state saved."),
        );
    });
    bind_version_policy(
        &pin_entry,
        &save_pin,
        &clear_pin,
        page,
        profile,
        &package_id,
        "set-profile-mod-pin",
        gettext("Saving version pin…"),
        gettext("Version pin saved."),
        gettext("Clearing version pin…"),
        gettext("Version pin cleared."),
    );
    bind_version_policy(
        &ignore_entry,
        &save_ignore,
        &clear_ignore,
        page,
        profile,
        &package_id,
        "set-profile-mod-ignore",
        gettext("Saving ignored version…"),
        gettext("Ignored version saved."),
        gettext("Clearing ignored version…"),
        gettext("Ignored version cleared."),
    );

    let parent_for_remove = page.rows.root().and_downcast::<ApplicationWindow>();
    let page_for_remove = page.clone();
    let profile_for_remove = profile.clone();
    let id_for_remove = package_id.clone();
    remove.connect_clicked(move |_| {
        let Some(parent) = parent_for_remove.as_ref() else { return; };
        let details = interpolate(
            gettext("Remove {package_id} from this profile? This removes the profile entry. Waypoint retains local package data so profile history can restore it."),
            &[("package_id", &id_for_remove)],
        );
        let command = json!({"type":"remove-profile-mod","profile_id":profile_for_remove.id,"package_id":id_for_remove,"expected_revision":profile_for_remove.revision,"confirmed":true});
        let page_for_remove = page_for_remove.clone();
        confirm_action(parent, &gettext("Remove package from profile?"), &details, &gettext("Remove package"), move || {
            page_for_remove.mutate(
                command,
                gettext("Removing profile package…"),
                gettext("Package removed from profile."),
            );
        });
    });
    update_candidate
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn bind_version_policy(
    entry: &Entry,
    save: &Button,
    clear: &Button,
    page: &PackagePage,
    profile: &ActiveProfile,
    package_id: &str,
    command_type: &'static str,
    save_pending: String,
    save_success: String,
    clear_pending: String,
    clear_success: String,
) {
    let save_for_change = save.clone();
    entry.connect_changed(move |entry| {
        save_for_change.set_sensitive(!entry.text().trim().is_empty());
    });
    let page_for_save = page.clone();
    let profile_for_save = profile.clone();
    let id_for_save = package_id.to_owned();
    let entry_for_save = entry.clone();
    save.connect_clicked(move |_| {
        let version = entry_for_save.text().trim().to_owned();
        if version.is_empty() {
            return;
        }
        page_for_save.mutate(
            json!({"type":command_type,"profile_id":profile_for_save.id,"package_id":id_for_save,"version":version,"expected_revision":profile_for_save.revision}),
            save_pending.clone(),
            save_success.clone(),
        );
    });
    let page_for_clear = page.clone();
    let profile_for_clear = profile.clone();
    let id_for_clear = package_id.to_owned();
    clear.connect_clicked(move |_| {
        page_for_clear.mutate(
            json!({"type":command_type,"profile_id":profile_for_clear.id,"package_id":id_for_clear,"version":null,"expected_revision":profile_for_clear.revision}),
            clear_pending.clone(),
            clear_success.clone(),
        );
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn choose_local_package(
    dropped: Option<gtk::gio::File>,
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile: ActiveProfile,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import: &Button,
    refresh: &Button,
    updates: &UpdateControls,
) {
    let dialog = FileDialog::builder()
        .title(gettext("Choose a local mod"))
        .build();
    let manager = manager.clone();
    let profile = profile.clone();
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let status = status.clone();
    let import_button = import.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let dialog_parent = parent.clone();
    let parent = parent.clone();
    let review = move |result: Result<gtk::gio::File, gtk::glib::Error>| {
        let path = match result {
            Ok(file) => match file.path() {
                Some(path) => path,
                None => {
                    status.set_text(&gettext("The selected package is not a local file."));
                    return;
                }
            },
            Err(error) => {
                status.set_text(&interpolate(
                    gettext("Package selection canceled or failed: {detail}"),
                    &[("detail", &error.to_string())],
                ));
                return;
            }
        };
        let Some(path) = path.to_str().map(str::to_owned) else {
            status.set_text(&gettext(
                "The selected package path cannot be represented safely for Waypoint.",
            ));
            return;
        };
        run_request(
            manager.clone(),
            json!({"type":"review-local-package","archive_path":path}),
            Some(import_button.clone()),
            status.clone(),
            gettext("Inspecting package archive without installing it…"),
            move |response| match response {
                Ok(review) => {
                    if !local_package_review_is_valid(&review) {
                        status.set_text(&gettext("Manager returned an invalid package review."));
                        return;
                    }
                    show_package_review(
                        &parent,
                        &manager,
                        &profile,
                        review,
                        &active_profile,
                        &profile_label,
                        &rows,
                        &status,
                        &import_button,
                        &refresh,
                        &updates,
                    );
                }
                Err(error) => status.set_text(&interpolate(
                    gettext("Could not inspect package archive: {detail}"),
                    &[("detail", &error)],
                )),
            },
        );
    };
    if let Some(file) = dropped {
        review(Ok(file));
    } else {
        dialog.open(Some(&dialog_parent), None::<&gtk::gio::Cancellable>, review);
    }
}

fn local_package_review_is_valid(review: &Value) -> bool {
    let Some(entries) = review.get("entries").and_then(Value::as_array) else {
        return false;
    };
    review.get("review_id").and_then(Value::as_str).is_some()
        && review.get("file_name").and_then(Value::as_str).is_some()
        && review
            .get("archive_sha256")
            .and_then(Value::as_str)
            .is_some_and(is_sha256)
        && review
            .get("archive_bytes")
            .and_then(Value::as_u64)
            .is_some()
        && review
            .get("uncompressed_bytes")
            .and_then(Value::as_u64)
            .is_some()
        && entries.iter().all(|entry| {
            entry.get("relative_path").and_then(Value::as_str).is_some()
                && entry
                    .get("uncompressed_bytes")
                    .and_then(Value::as_u64)
                    .is_some()
                && entry.get("is_directory").and_then(Value::as_bool).is_some()
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn show_package_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile: &ActiveProfile,
    review: Value,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import_button: &Button,
    refresh: &Button,
    updates: &UpdateControls,
) {
    let window = gtk::Window::builder()
        .title(gettext("Review local package"))
        .transient_for(parent)
        .modal(true)
        .default_width(640)
        .default_height(620)
        .build();
    let layout = GtkBox::new(Orientation::Vertical, 12);
    layout.set_margin_top(20);
    layout.set_margin_bottom(20);
    layout.set_margin_start(20);
    layout.set_margin_end(20);

    let filename = review
        .get("file_name")
        .and_then(Value::as_str)
        .unwrap_or("package.zip");
    let archive_bytes = review
        .get("archive_bytes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let expanded_bytes = review
        .get("uncompressed_bytes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let digest = review
        .get("archive_sha256")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let entries = review
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let summary = Label::builder()
        .label(interpolate(
            gettext("File: {filename}\nArchive size: {archive_bytes} bytes\nExpanded size: {expanded_bytes} bytes\nSHA-256: {sha256}\nEntries: {entry_count}"),
            &[("filename", filename), ("archive_bytes", &archive_bytes.to_string()), ("expanded_bytes", &expanded_bytes.to_string()), ("sha256", digest), ("entry_count", &entries.len().to_string())],
        ))
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    layout.append(&summary);
    let mut entry_text = String::new();
    for entry in entries.iter().take(200) {
        let relative = entry
            .get("relative_path")
            .and_then(Value::as_str)
            .unwrap_or("invalid path");
        let is_directory = entry
            .get("is_directory")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let bytes = entry
            .get("uncompressed_bytes")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        entry_text.push_str(if is_directory { "▸ " } else { "  " });
        entry_text.push_str(relative);
        if !is_directory {
            entry_text.push_str(&format!(" · {bytes} bytes"));
        }
        entry_text.push('\n');
    }
    let entries_view = TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::None)
        .monospace(true)
        .build();
    entries_view.buffer().set_text(&entry_text);
    entries_view.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Inspected package archive entries",
    ))]);
    let entries_scroll = ScrolledWindow::builder()
        .min_content_height(180)
        .vexpand(true)
        .child(&entries_view)
        .build();
    layout.append(&entries_scroll);
    if entries.len() > 200 {
        let entry_note = Label::builder()
            .label(gettext(
                "Showing the first 200 entries. The full archive was validated.",
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        layout.append(&entry_note);
    }

    let id = Entry::builder()
        .placeholder_text(gettext(
            "Package ID (lowercase letters, digits, and hyphens)",
        ))
        .build();
    id.update_property(&[gtk::accessible::Property::Label(&gettext("Package ID"))]);
    let version = Entry::builder()
        .placeholder_text(gettext("Package version"))
        .build();
    version.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Package version",
    ))]);
    if let Some(fields) = review.get("suggestions") {
        id.set_text(fields["package_id"].as_str().unwrap_or_default());
        version.set_text(fields["version"].as_str().unwrap_or_default());
        if let Some(text) = fields["details"].as_str().filter(|text| !text.is_empty()) {
            let details = Label::builder()
                .label(text)
                .wrap(true)
                .selectable(true)
                .xalign(0.0)
                .build();
            layout.append(&details);
        }
    }
    layout.append(&id);
    layout.append(&version);
    let disabled_note = Label::builder()
        .label(gettext("The package will be stored with this profile as disabled. It will not be copied into a game folder."))
        .wrap(true)
        .xalign(0.0)
        .build();
    layout.append(&disabled_note);

    let buttons = super::responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    let add = Button::with_label(&gettext("Import disabled package"));
    add.add_css_class("suggested-action");
    add.set_sensitive(false);
    buttons.append(&cancel);
    buttons.append(&add);
    layout.append(&buttons);
    window.set_child(Some(&layout));

    let cancel_manager = manager.clone();
    let cancel_review_id = review
        .get("review_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    window.connect_close_request(move |_| {
        discard_local_package_review(&cancel_manager, &cancel_review_id);
        gtk::glib::Propagation::Proceed
    });

    let add_for_changed = add.clone();
    let version_for_id = version.clone();
    id.connect_changed(move |entry| {
        add_for_changed.set_sensitive(
            !entry.text().trim().is_empty() && !version_for_id.text().trim().is_empty(),
        );
    });
    let add_for_version = add.clone();
    let id_for_version = id.clone();
    version.connect_changed(move |entry| {
        add_for_version.set_sensitive(
            !entry.text().trim().is_empty() && !id_for_version.text().trim().is_empty(),
        );
    });
    let window_for_cancel = window.clone();
    cancel.connect_clicked(move |_| window_for_cancel.close());

    let manager = manager.clone();
    let profile = profile.clone();
    let review_id = review
        .get("review_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let expected_sha256 = digest.to_owned();
    let id_value = id.clone();
    let version_value = version.clone();
    let window_for_add = window.clone();
    let status = status.clone();
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let import_button = import_button.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let parent_for_confirmation = parent.clone();
    add.connect_clicked(move |button| {
        let package_id = id_value.text().trim().to_owned();
        let package_version = version_value.text().trim().to_owned();
        if package_id.is_empty() || package_version.is_empty() { return; }
        button.set_sensitive(false);
        let details = interpolate(
            gettext("Import {package_id} version {version} into profile {profile}? It will remain disabled."),
            &[("package_id", &package_id), ("version", &package_version), ("profile", &profile.name)],
        );
        let manager_for_confirm = manager.clone();
        let manager_for_reload = manager.clone();
        let profile_for_confirm = profile.clone();
        let review_for_confirm = review_id.clone();
        let package_for_confirm = package_id.clone();
        let version_for_confirm = package_version.clone();
        let expected_for_confirm = expected_sha256.clone();
        let window_for_confirm = window_for_add.clone();
        let status_for_confirm = status.clone();
        let active_for_confirm = active_profile.clone();
        let label_for_confirm = profile_label.clone();
        let rows_for_confirm = rows.clone();
        let import_for_confirm = import_button.clone();
        let refresh_for_confirm = refresh.clone();
        let updates_for_confirm = updates.clone();
        let add_for_confirm = button.clone();
        let add_for_cancel = button.clone();
        confirm_action_with_cancel(&parent_for_confirmation, &gettext("Confirm local package import"), &details, &gettext("Import package"), move || {
            let command = json!({"type":"import-local-package","review_id":review_for_confirm,"profile_id":profile_for_confirm.id,"expected_revision":profile_for_confirm.revision,"package_id":package_for_confirm,"version":version_for_confirm,"confirmed":true});
            run_request(
                manager_for_confirm,
                command,
                Some(add_for_confirm),
                status_for_confirm.clone(),
                gettext("Storing local package and updating the profile…"),
                move |response| match response {
                    Ok(result)
                        if result.get("profile_id").and_then(Value::as_str) == Some(profile_for_confirm.id.as_str())
                            && result.get("package_id").and_then(Value::as_str) == Some(package_for_confirm.as_str())
                            && result.get("version").and_then(Value::as_str) == Some(version_for_confirm.as_str())
                            && result.get("revision").and_then(Value::as_u64).is_some()
                            && result.get("enabled").and_then(Value::as_bool) == Some(false)
                            && result.get("reused_existing").and_then(Value::as_bool).is_some()
                            && result.get("cleanup_pending").and_then(Value::as_bool).is_some()
                            && result.get("source_sha256").and_then(Value::as_str).is_some_and(|actual| actual.eq_ignore_ascii_case(&expected_for_confirm)) =>
                    {
                        window_for_confirm.close();
                        let message = if result.get("cleanup_pending").and_then(Value::as_bool) == Some(true) {
                            gettext("Package stored in the profile as disabled. Temporary cleanup is pending; no game files were changed.")
                        } else {
                            gettext("Package stored in the profile as disabled. No game files were changed.")
                        };
                        load_active_profile(&manager_for_reload, &active_for_confirm, &label_for_confirm, &rows_for_confirm, &status_for_confirm, &import_for_confirm, &refresh_for_confirm, &updates_for_confirm, Some(message));
                    }
                    Ok(_) => {
                        window_for_confirm.close();
                        status_for_confirm.set_text(&gettext("Manager returned an invalid package import result. Refresh the profile before continuing."));
                        load_active_profile(&manager_for_reload, &active_for_confirm, &label_for_confirm, &rows_for_confirm, &status_for_confirm, &import_for_confirm, &refresh_for_confirm, &updates_for_confirm, Some(gettext("Manager returned an invalid package import result. Refresh the profile before continuing.")));
                    }
                    Err(error) => {
                        window_for_confirm.close();
                        status_for_confirm.set_text(&interpolate(gettext("Package import failed: {detail}. The profile will be refreshed."), &[("detail", &error)]));
                        let message = interpolate(gettext("Package import failed: {detail}. The profile was refreshed."), &[("detail", &error)]);
                        load_active_profile(&manager_for_reload, &active_for_confirm, &label_for_confirm, &rows_for_confirm, &status_for_confirm, &import_for_confirm, &refresh_for_confirm, &updates_for_confirm, Some(message));
                    }
                },
            );
        }, move || add_for_cancel.set_sensitive(true));
    });

    window.present();
    id.grab_focus();
}

fn run_request(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    completed: impl FnOnce(Result<Value, String>) + 'static,
) {
    status.set_text(&pending_message);
    if let Some(button) = &pending_button {
        button.set_sensitive(false);
    }
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });
    let completed = Rc::new(RefCell::new(Some(completed)));
    let completed_callback = completed.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if let Some(callback) = completed_callback.borrow_mut().take() {
                    callback(result);
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if let Some(callback) = completed_callback.borrow_mut().take() {
                    callback(Err(gettext(
                        "Package request stopped before returning a result.",
                    )));
                }
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

fn discard_local_package_review(manager: &ManagerClient, review_id: &str) {
    let manager = manager.clone();
    let review_id = review_id.to_owned();
    thread::spawn(move || {
        let _ = manager.request(json!({
            "type": "cancel-local-package-review",
            "review_id": review_id
        }));
    });
}

fn clear_rows(rows: &GtkBox) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
