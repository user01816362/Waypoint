mod batch;
mod import;
mod import_panel;
mod installed;
mod mod_row;
mod plans;
mod review;
mod updates;

use batch::run_catalog_update_batch;
use import::choose_local_package;
pub(super) use import_panel::add_local_packages_section;
use installed::load_active_profile;
use mod_row::append_profile_mod_row;
use plans::parse_reviewed_update;
use review::preview_update_review;
use updates::update_candidate_display;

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
    Box as GtkBox, Button, DropDown, Entry, FileDialog, Label, Orientation, ScrolledWindow, Switch,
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

struct SearchableRow {
    card: GtkBox,
    terms: String,
    enabled: Rc<Cell<bool>>,
}

#[derive(Clone)]
struct UpdateControls {
    stack: gtk::glib::WeakRef<adw::ViewStack>,
    button: Button,
    summary: Label,
    eligible: Rc<RefCell<Vec<CatalogUpdateCandidate>>>,
    busy: Rc<Cell<bool>>,
    load_generation: Rc<Cell<u64>>,
    workspace: crate::WorkspaceContext,
    search: Entry,
    filter: DropDown,
    search_empty: Label,
    search_rows: Rc<RefCell<Vec<SearchableRow>>>,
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
        apply_package_search(
            &self.search,
            &self.filter,
            &self.search_empty,
            &self.search_rows,
        );
    }
}

fn apply_package_search(
    search: &Entry,
    filter: &DropDown,
    search_empty: &Label,
    search_rows: &Rc<RefCell<Vec<SearchableRow>>>,
) {
    let query = search.text().trim().to_lowercase();
    let mode = filter.selected();
    let rows = search_rows.borrow();
    let mut visible_count = 0_usize;
    for row in rows.iter() {
        let state_matches = match mode {
            1 => row.enabled.get(),
            2 => !row.enabled.get(),
            _ => true,
        };
        let text_matches = query.is_empty() || row.terms.contains(&query);
        let matches = state_matches && text_matches;
        row.card.set_visible(matches);
        if matches {
            visible_count += 1;
        }
    }
    search_empty.set_visible(
        (!query.is_empty() || mode != 0) && !rows.is_empty() && visible_count == 0,
    );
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

    fn set_toggle_busy(&self, busy: bool) {
        self.updates.busy.set(busy);
        self.import
            .set_sensitive(!busy && self.active_profile.borrow().is_some());
        self.refresh.set_sensitive(!busy);
        self.updates
            .button
            .set_sensitive(!busy && !self.updates.eligible.borrow().is_empty());
    }

    fn toggle_enabled(
        &self,
        package_id: String,
        requested: bool,
        switch: Switch,
        suppress: Rc<Cell<bool>>,
        enabled_state: Rc<Cell<bool>>,
    ) {
        let Some(profile) = self.active_profile.borrow().clone() else {
            schedule_toggle_switch_revert(switch, suppress, enabled_state);
            return;
        };
        if self.updates.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            schedule_toggle_switch_revert(switch, suppress, enabled_state);
            return;
        }
        let generation = self.updates.load_generation.get();
        self.set_toggle_busy(true);
        switch.set_sensitive(false);

        let page = self.clone();
        let expected_profile = profile.id.clone();
        let expected_package = package_id.clone();
        let command = json!({
            "type": "set-profile-mod-enabled",
            "profile_id": profile.id,
            "package_id": package_id,
            "enabled": requested,
            "expected_revision": profile.revision,
        });
        run_request(
            self.manager.clone(),
            command,
            None,
            self.status.clone(),
            gettext("Updating profile package…"),
            move |result| {
                if page.updates.load_generation.get() != generation {
                    page.updates.busy.set(false);
                    return;
                }
                match result {
                    Ok(value)
                        if value.get("profile_id").and_then(Value::as_str)
                            == Some(expected_profile.as_str())
                            && value.get("package_id").and_then(Value::as_str)
                                == Some(expected_package.as_str())
                            && value.get("enabled").and_then(Value::as_bool) == Some(requested)
                            && value.get("revision").and_then(Value::as_u64).is_some() =>
                    {
                        let revision = value
                            .get("revision")
                            .and_then(Value::as_u64)
                            .unwrap_or(profile.revision);
                        let updated = ActiveProfile {
                            revision,
                            ..profile
                        };
                        *page.active_profile.borrow_mut() = Some(updated.clone());
                        page.profile_label.set_text(&interpolate(
                            gettext("Active profile: {name} · revision {revision}"),
                            &[("name", &updated.name), ("revision", &revision.to_string())],
                        ));
                        enabled_state.set(requested);
                        sync_switch_state(&switch, &suppress, requested);
                        switch.set_sensitive(true);
                        page.set_toggle_busy(false);
                        let saved_message = gettext("Profile package state saved.");
                        let has_eligible_updates = !page.updates.eligible.borrow().is_empty();
                        if has_eligible_updates {
                            load_active_profile(
                                &page.manager,
                                &page.active_profile,
                                &page.profile_label,
                                &page.rows,
                                &page.status,
                                &page.import,
                                &page.refresh,
                                &page.updates,
                                Some(saved_message),
                            );
                        } else {
                            page.status.set_text(&saved_message);
                            page.updates.apply_search_filter();
                        }
                    }
                    Ok(_) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        page.set_toggle_busy(false);
                        load_active_profile(
                            &page.manager,
                            &page.active_profile,
                            &page.profile_label,
                            &page.rows,
                            &page.status,
                            &page.import,
                            &page.refresh,
                            &page.updates,
                            Some(gettext(
                                "Manager returned an invalid profile change result. The profile will be refreshed.",
                            )),
                        );
                    }
                    Err(error) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        page.set_toggle_busy(false);
                        page.status.set_text(&interpolate(
                            gettext("Profile change failed: {detail}"),
                            &[("detail", &error)],
                        ));
                    }
                }
            },
        );
    }

    fn mutate(&self, command: Value, pending: String, success: String) {
        if self.updates.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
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
        if candidates.is_empty() {
            return;
        }
        if self.updates.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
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

fn sync_switch_state(switch: &Switch, suppress: &Cell<bool>, value: bool) {
    suppress.set(true);
    switch.set_active(value);
    switch.set_state(value);
    suppress.set(false);
}

fn schedule_toggle_switch_revert(
    switch: Switch,
    suppress: Rc<Cell<bool>>,
    enabled_state: Rc<Cell<bool>>,
) {
    gtk::glib::idle_add_local_once(move || {
        sync_switch_state(&switch, &suppress, enabled_state.get());
    });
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
