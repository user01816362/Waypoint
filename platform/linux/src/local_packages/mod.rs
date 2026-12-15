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
use installed::refresh_profile_health;
use mod_row::render_inspector;
use mod_row::render_mod_list;
use plans::parse_reviewed_update;
use review::preview_update_review;
use updates::update_candidate_display;

use adw::ApplicationWindow;
use std::{
    cell::{Cell, RefCell},
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use gettextrs::ngettext;
use gtk::{
    Box as GtkBox, Button, CheckButton, DropDown, Entry, FileDialog, Label, Orientation,
    ScrolledWindow, Switch, TextView, prelude::*,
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
struct ModItemData {
    package_id: String,
    version: String,
    enabled: bool,
    source_description: String,
    source_short: String,
    local_sha256: Option<String>,
    dependencies: Vec<String>,
    pinned_version: String,
    ignored_version: String,
    load_order_index: Option<usize>,
    conflict_count: usize,
    conflicting_packages: Vec<String>,
    update_description: String,
    update_candidate: Option<CatalogUpdateCandidate>,
    search_terms: String,
}

#[derive(Clone)]
struct FileConflictData {
    relative_path: String,
    packages: Vec<String>,
    winning_package_id: String,
    identical_content: bool,
}

#[derive(Clone)]
struct HealthIssueData {
    severity: String,
    code: String,
    package_id: Option<String>,
    related_packages: Vec<String>,
    detail: String,
    fixable_action: Option<String>,
}

#[derive(Clone, Default)]
struct HealthSnapshot {
    status: String,
    error_count: usize,
    warning_count: usize,
    file_conflict_count: usize,
    missing_dependency_count: usize,
    disabled_dependency_count: usize,
    update_available_count: usize,
    issues: Vec<HealthIssueData>,
}

struct RenderedRow {
    widget: GtkBox,
    package_id: String,
    terms: String,
    enabled: Rc<Cell<bool>>,
    checkbox: CheckButton,
}

#[derive(Clone)]
struct ModWorkspace {
    manager: ManagerClient,
    stack: adw::ViewStack,
    window: ApplicationWindow,
    workspace: crate::WorkspaceContext,
    open_config: crate::OpenConfigAction,
    active_profile: Rc<RefCell<Option<ActiveProfile>>>,
    load_order: Rc<RefCell<Vec<String>>>,
    mods: Rc<RefCell<Vec<ModItemData>>>,
    file_conflicts: Rc<RefCell<Vec<FileConflictData>>>,
    health: Rc<RefCell<HealthSnapshot>>,
    selected_ids: Rc<RefCell<BTreeSet<String>>>,
    inspected_id: Rc<RefCell<Option<String>>>,
    eligible_updates: Rc<RefCell<Vec<CatalogUpdateCandidate>>>,
    rendered_rows: Rc<RefCell<Vec<RenderedRow>>>,
    busy: Rc<Cell<bool>>,
    load_generation: Rc<Cell<u64>>,
    hero_title: Label,
    hero_meta: Label,
    health_button: gtk::MenuButton,
    health_popover: gtk::Popover,
    health_content: GtkBox,
    search: Entry,
    filter: DropDown,
    sort: DropDown,
    import: Button,
    update_all: Button,
    enable_all: Button,
    disable_all: Button,
    refresh: Button,
    bulk_bar: GtkBox,
    bulk_label: Label,
    bulk_enable: Button,
    bulk_disable: Button,
    bulk_remove: Button,
    bulk_clear: Button,
    status: Label,
    rows: GtkBox,
    search_empty: Label,
    split_view: adw::OverlaySplitView,
    inspector_box: GtkBox,
}

impl ModWorkspace {
    fn reset_for_reload(&self) {
        self.eligible_updates.borrow_mut().clear();
        self.rendered_rows.borrow_mut().clear();
        self.mods.borrow_mut().clear();
        self.load_order.borrow_mut().clear();
        self.file_conflicts.borrow_mut().clear();
        *self.health.borrow_mut() = HealthSnapshot::default();
        self.selected_ids.borrow_mut().clear();
        self.update_bulk_bar();
        self.search_empty.set_visible(false);
        self.update_all.set_sensitive(false);
        self.update_all.set_label(&gettext("Update All"));
        self.enable_all.set_sensitive(false);
        self.disable_all.set_sensitive(false);
        self.health_button.set_visible(false);
    }

    fn refresh_hero(&self) {
        let game = self.workspace.game_name();
        let profile_name = self
            .active_profile
            .borrow()
            .as_ref()
            .map(|profile| profile.name.clone())
            .or_else(|| self.workspace.profile_name());
        let title = match (game.as_deref(), profile_name.as_deref()) {
            (Some(game), Some(profile)) => interpolate(
                gettext("{game} · {profile}"),
                &[("game", game), ("profile", profile)],
            ),
            (Some(game), None) => game.to_owned(),
            (None, Some(profile)) => profile.to_owned(),
            (None, None) => gettext("Mods"),
        };
        self.hero_title.set_text(&title);

        let mods = self.mods.borrow();
        if self.active_profile.borrow().is_none() {
            self.hero_meta.set_text(&gettext("No active preset"));
        } else if mods.is_empty() {
            self.hero_meta.set_text(&gettext("0 mods"));
        } else {
            let enabled = mods.iter().filter(|item| item.enabled).count();
            self.hero_meta.set_text(&interpolate(
                ngettext(
                    "{enabled}/{total} mod enabled",
                    "{enabled}/{total} mods enabled",
                    crate::plural_count(mods.len()),
                ),
                &[
                    ("enabled", &enabled.to_string()),
                    ("total", &mods.len().to_string()),
                ],
            ));
        }
    }

    fn set_candidates(&self, candidates: Vec<CatalogUpdateCandidate>) {
        let count = candidates.len();
        *self.eligible_updates.borrow_mut() = candidates;
        self.update_all.set_sensitive(!self.busy.get() && count > 0);
        if count > 0 {
            self.update_all.set_label(&interpolate(
                gettext("Update All ({count})"),
                &[("count", &count.to_string())],
            ));
        } else {
            self.update_all.set_label(&gettext("Update All"));
        }
    }

    fn apply_search_filter(&self) {
        let query = self.search.text().trim().to_lowercase();
        let mode = self.filter.selected();
        let rows = self.rendered_rows.borrow();
        let mut visible_count = 0_usize;
        for row in rows.iter() {
            let state_matches = match mode {
                1 => row.enabled.get(),
                2 => !row.enabled.get(),
                _ => true,
            };
            let text_matches = query.is_empty() || row.terms.contains(&query);
            let matches = state_matches && text_matches;
            row.widget.set_visible(matches);
            if matches {
                visible_count += 1;
            }
        }
        self.search_empty.set_visible(
            (!query.is_empty() || mode != 0) && !rows.is_empty() && visible_count == 0,
        );
    }

    fn update_bulk_bar(&self) {
        let count = self.selected_ids.borrow().len();
        self.bulk_bar.set_visible(count > 0);
        if count > 0 {
            self.bulk_label.set_text(&interpolate(
                gettext("{count} selected"),
                &[("count", &count.to_string())],
            ));
        }
        let sensitive = !self.busy.get() && count > 0;
        self.bulk_enable.set_sensitive(sensitive);
        self.bulk_disable.set_sensitive(sensitive);
        self.bulk_remove.set_sensitive(sensitive);
        self.bulk_clear.set_sensitive(sensitive);
    }

    fn clear_selection(&self) {
        self.selected_ids.borrow_mut().clear();
        for row in self.rendered_rows.borrow().iter() {
            if row.checkbox.is_active() {
                row.checkbox.set_active(false);
            }
        }
        self.update_bulk_bar();
    }

    fn inspect_package(&self, package_id: &str) {
        *self.inspected_id.borrow_mut() = Some(package_id.to_owned());
        self.highlight_inspected_row();
        render_inspector(self, Some(package_id));
        self.split_view.set_show_sidebar(true);
    }

    fn close_inspector(&self) {
        *self.inspected_id.borrow_mut() = None;
        self.highlight_inspected_row();
        self.split_view.set_show_sidebar(false);
    }

    fn highlight_inspected_row(&self) {
        let current = self.inspected_id.borrow();
        for row in self.rendered_rows.borrow().iter() {
            if current.as_deref() == Some(row.package_id.as_str()) {
                row.widget.add_css_class("waypoint-card-active");
            } else {
                row.widget.remove_css_class("waypoint-card-active");
            }
        }
    }

    fn still_targets_active_page(&self, profile: &ActiveProfile) -> bool {
        self.stack.visible_child_name().as_deref() == Some("mods")
            && self.active_profile.borrow().as_ref().is_some_and(|active| {
                active.id == profile.id && active.revision == profile.revision
            })
    }

    fn set_operation_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.rows.set_sensitive(!busy);
        let has_profile = self.active_profile.borrow().is_some();
        let has_mods = !self.mods.borrow().is_empty();
        self.import.set_sensitive(!busy && has_profile);
        self.refresh.set_sensitive(!busy);
        self.enable_all.set_sensitive(!busy && has_mods);
        self.disable_all.set_sensitive(!busy && has_mods);
        let has_updates = !self.eligible_updates.borrow().is_empty();
        self.update_all.set_sensitive(!busy && has_updates);
        self.update_bulk_bar();
    }

    fn set_toggle_busy(&self, busy: bool) {
        self.busy.set(busy);
        let has_profile = self.active_profile.borrow().is_some();
        let has_mods = !self.mods.borrow().is_empty();
        self.import.set_sensitive(!busy && has_profile);
        self.refresh.set_sensitive(!busy);
        self.enable_all.set_sensitive(!busy && has_mods);
        self.disable_all.set_sensitive(!busy && has_mods);
        let has_updates = !self.eligible_updates.borrow().is_empty();
        self.update_all.set_sensitive(!busy && has_updates);
        self.update_bulk_bar();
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
        if self.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            schedule_toggle_switch_revert(switch, suppress, enabled_state);
            return;
        }
        let generation = self.load_generation.get();
        self.set_toggle_busy(true);
        switch.set_sensitive(false);

        let ws = self.clone();
        let pkg_for_preview = package_id.clone();
        let command = json!({
            "type": "preview-mod-toggle",
            "profile_id": profile.id,
            "package_id": package_id,
            "enabled": requested,
        });
        run_request(
            self.manager.clone(),
            command,
            None,
            self.status.clone(),
            gettext("Checking dependencies…"),
            move |result| {
                if ws.load_generation.get() != generation {
                    ws.busy.set(false);
                    return;
                }
                let preview = match result {
                    Ok(preview) => preview,
                    Err(error) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        ws.set_toggle_busy(false);
                        ws.status.set_text(&interpolate(
                            gettext("Profile change failed: {detail}"),
                            &[("detail", &error)],
                        ));
                        return;
                    }
                };
                if preview.get("already_in_state").and_then(Value::as_bool) == Some(true) {
                    enabled_state.set(requested);
                    sync_switch_state(&switch, &suppress, requested);
                    switch.set_sensitive(true);
                    ws.set_toggle_busy(false);
                    ws.status.set_text("");
                    return;
                }
                let preview_revision = preview
                    .get("revision")
                    .and_then(Value::as_u64)
                    .unwrap_or(profile.revision);
                let missing = string_array(&preview, "missing_dependencies");
                if requested && !missing.is_empty() {
                    sync_switch_state(&switch, &suppress, enabled_state.get());
                    switch.set_sensitive(true);
                    ws.set_toggle_busy(false);
                    let deps = missing.join(", ");
                    ws.status.set_text(&interpolate(
                        gettext("Cannot enable {package}: missing dependencies ({deps})."),
                        &[("package", &pkg_for_preview), ("deps", &deps)],
                    ));
                    return;
                }
                let deps_to_enable = string_array(&preview, "dependencies_to_enable");
                let dependants_to_disable = string_array(&preview, "dependants_to_disable");
                let affected = if requested {
                    &deps_to_enable
                } else {
                    &dependants_to_disable
                };
                if affected.is_empty() {
                    ws.commit_toggle(
                        profile,
                        preview_revision,
                        pkg_for_preview,
                        requested,
                        false,
                        switch,
                        suppress,
                        enabled_state,
                        generation,
                    );
                    return;
                }

                let (title, detail, action_label) = if requested {
                    (
                        gettext("Enable required dependencies?"),
                        interpolate(
                            gettext("Enabling {package} will also enable: {affected}"),
                            &[
                                ("package", &pkg_for_preview),
                                ("affected", &affected.join(", ")),
                            ],
                        ),
                        gettext("Enable all"),
                    )
                } else {
                    (
                        gettext("Disable dependent mods?"),
                        interpolate(
                            gettext("Disabling {package} will also disable: {affected}"),
                            &[
                                ("package", &pkg_for_preview),
                                ("affected", &affected.join(", ")),
                            ],
                        ),
                        gettext("Disable all"),
                    )
                };

                let ws_for_confirm = ws.clone();
                let ws_for_cancel = ws.clone();
                let switch_for_cancel = switch.clone();
                let suppress_for_cancel = Rc::clone(&suppress);
                let enabled_for_cancel = Rc::clone(&enabled_state);
                let window_for_dialog = ws.window.clone();
                confirm_action_with_cancel(
                    &window_for_dialog,
                    &title,
                    &detail,
                    &action_label,
                    move || {
                        ws_for_confirm.commit_toggle(
                            profile,
                            preview_revision,
                            pkg_for_preview,
                            requested,
                            true,
                            switch,
                            suppress,
                            enabled_state,
                            generation,
                        );
                    },
                    move || {
                        sync_switch_state(
                            &switch_for_cancel,
                            &suppress_for_cancel,
                            enabled_for_cancel.get(),
                        );
                        switch_for_cancel.set_sensitive(true);
                        ws_for_cancel.set_toggle_busy(false);
                        ws_for_cancel.status.set_text("");
                    },
                );
            },
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal toggle commit passes switch handles and cascade flag"
    )]
    fn commit_toggle(
        &self,
        profile: ActiveProfile,
        expected_revision: u64,
        package_id: String,
        requested: bool,
        cascade: bool,
        switch: Switch,
        suppress: Rc<Cell<bool>>,
        enabled_state: Rc<Cell<bool>>,
        generation: u64,
    ) {
        let ws = self.clone();
        let expected_profile = profile.id.clone();
        let expected_package = package_id.clone();
        let command = json!({
            "type": "set-profile-mod-enabled",
            "profile_id": profile.id,
            "package_id": package_id,
            "enabled": requested,
            "expected_revision": expected_revision,
            "cascade": cascade,
        });
        run_request(
            self.manager.clone(),
            command,
            None,
            self.status.clone(),
            gettext("Updating mod state…"),
            move |result| {
                if ws.load_generation.get() != generation {
                    ws.busy.set(false);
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
                            .unwrap_or(expected_revision);
                        let affected_count = value
                            .get("affected_packages")
                            .and_then(Value::as_array)
                            .map_or(1, Vec::len);
                        let updated = ActiveProfile {
                            revision,
                            ..profile
                        };
                        *ws.active_profile.borrow_mut() = Some(updated.clone());
                        enabled_state.set(requested);
                        sync_switch_state(&switch, &suppress, requested);
                        switch.set_sensitive(true);
                        ws.set_toggle_busy(false);

                        let needs_reload = cascade
                            || affected_count > 1
                            || !ws.eligible_updates.borrow().is_empty()
                            || !ws.file_conflicts.borrow().is_empty();
                        let saved_message = if affected_count > 1 {
                            interpolate(
                                gettext("Updated {count} mods."),
                                &[("count", &affected_count.to_string())],
                            )
                        } else {
                            gettext("Mod state saved.")
                        };
                        if needs_reload {
                            load_active_profile(&ws, Some(saved_message));
                        } else {
                            for item in ws.mods.borrow_mut().iter_mut() {
                                if item.package_id == expected_package {
                                    item.enabled = requested;
                                }
                            }
                            ws.refresh_hero();
                            ws.status.set_text(&saved_message);
                            ws.apply_search_filter();
                            refresh_profile_health(&ws, updated.id, generation, true);
                        }
                    }
                    Ok(_) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        ws.set_toggle_busy(false);
                        load_active_profile(
                            &ws,
                            Some(gettext(
                                "Manager returned an invalid profile change result. Profile refreshed.",
                            )),
                        );
                    }
                    Err(error) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        ws.set_toggle_busy(false);
                        ws.status.set_text(&interpolate(
                            gettext("Profile change failed: {detail}"),
                            &[("detail", &error)],
                        ));
                    }
                }
            },
        );
    }

    fn set_all_enabled(&self, enabled: bool) {
        let Some(profile) = self.active_profile.borrow().clone() else {
            return;
        };
        if self.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        self.set_operation_busy(true);
        let ws = self.clone();
        let pending = if enabled {
            gettext("Enabling all mods…")
        } else {
            gettext("Disabling all mods…")
        };
        run_request(
            self.manager.clone(),
            json!({
                "type": "set-all-profile-mods-enabled",
                "profile_id": profile.id,
                "enabled": enabled,
                "expected_revision": profile.revision
            }),
            None,
            self.status.clone(),
            pending,
            move |result| {
                ws.set_operation_busy(false);
                let message = match result {
                    Ok(value) => {
                        let changed = value
                            .get("changed_packages")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        let skipped = value
                            .get("skipped_missing_dependencies")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        if skipped > 0 {
                            interpolate(
                                gettext(
                                    "Updated {changed} mods ({skipped} skipped: missing dependencies).",
                                ),
                                &[
                                    ("changed", &changed.to_string()),
                                    ("skipped", &skipped.to_string()),
                                ],
                            )
                        } else if enabled {
                            interpolate(
                                gettext("Enabled {count} mods."),
                                &[("count", &changed.to_string())],
                            )
                        } else {
                            interpolate(
                                gettext("Disabled {count} mods."),
                                &[("count", &changed.to_string())],
                            )
                        }
                    }
                    Err(error) => interpolate(
                        gettext("Profile change failed: {detail}"),
                        &[("detail", &error)],
                    ),
                };
                load_active_profile(&ws, Some(message));
            },
        );
    }

    fn reorder_mod(&self, package_id: &str, target_index: usize) {
        let Some(profile) = self.active_profile.borrow().clone() else {
            return;
        };
        if self.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        self.set_operation_busy(true);
        let ws = self.clone();
        run_request(
            self.manager.clone(),
            json!({
                "type": "reorder-profile-mod",
                "profile_id": profile.id,
                "package_id": package_id,
                "target_index": target_index,
                "expected_revision": profile.revision
            }),
            None,
            self.status.clone(),
            gettext("Updating load order…"),
            move |result| {
                ws.set_operation_busy(false);
                let message = match result {
                    Ok(_) => gettext("Load order updated."),
                    Err(error) => interpolate(
                        gettext("Could not update load order: {detail}"),
                        &[("detail", &error)],
                    ),
                };
                load_active_profile(&ws, Some(message));
            },
        );
    }

    fn run_bulk_toggle(&self, package_ids: Vec<String>, enabled: bool) {
        if package_ids.is_empty() {
            return;
        }
        let Some(profile) = self.active_profile.borrow().clone() else {
            return;
        };
        if self.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        self.set_operation_busy(true);
        self.run_bulk_toggle_step(profile.id, profile.revision, package_ids, 0, enabled, 0);
    }

    fn run_bulk_toggle_step(
        &self,
        profile_id: String,
        expected_revision: u64,
        package_ids: Vec<String>,
        index: usize,
        enabled: bool,
        completed: usize,
    ) {
        if index >= package_ids.len() {
            self.set_operation_busy(false);
            let message = if enabled {
                interpolate(
                    gettext("Enabled {count} selected mods."),
                    &[("count", &completed.to_string())],
                )
            } else {
                interpolate(
                    gettext("Disabled {count} selected mods."),
                    &[("count", &completed.to_string())],
                )
            };
            load_active_profile(self, Some(message));
            return;
        }
        let package_id = package_ids[index].clone();
        let ws = self.clone();
        run_request(
            self.manager.clone(),
            json!({
                "type": "set-profile-mod-enabled",
                "profile_id": profile_id,
                "package_id": package_id,
                "enabled": enabled,
                "expected_revision": expected_revision,
                "cascade": true
            }),
            None,
            self.status.clone(),
            gettext("Updating selected mods…"),
            move |result| match result {
                Ok(value) => {
                    let next_rev = value
                        .get("revision")
                        .and_then(Value::as_u64)
                        .unwrap_or(expected_revision);
                    ws.run_bulk_toggle_step(
                        profile_id,
                        next_rev,
                        package_ids,
                        index + 1,
                        enabled,
                        completed + 1,
                    );
                }
                Err(error) => {
                    ws.set_operation_busy(false);
                    load_active_profile(
                        &ws,
                        Some(interpolate(
                            gettext("Bulk update stopped: {detail}"),
                            &[("detail", &error)],
                        )),
                    );
                }
            },
        );
    }

    fn run_bulk_remove(&self, package_ids: Vec<String>) {
        if package_ids.is_empty() {
            return;
        }
        let Some(profile) = self.active_profile.borrow().clone() else {
            return;
        };
        let package_ids = order_bulk_remove(package_ids, &self.mods.borrow());
        let count = package_ids.len();
        let detail = interpolate(
            ngettext(
                "Remove {count} selected mod from this profile? Stored files remain available in profile history.",
                "Remove {count} selected mods from this profile? Stored files remain available in profile history.",
                crate::plural_count(count),
            ),
            &[("count", &count.to_string())],
        );
        let ws_for_confirm = self.clone();
        let window_for_dialog = self.window.clone();
        confirm_action(
            &window_for_dialog,
            &gettext("Remove selected mods?"),
            &detail,
            &gettext("Remove"),
            move || {
                if ws_for_confirm.busy.replace(true) {
                    return;
                }
                ws_for_confirm.set_operation_busy(true);
                ws_for_confirm.run_bulk_remove_step(
                    profile.id,
                    profile.revision,
                    package_ids,
                    0,
                    0,
                );
            },
        );
    }

    fn run_bulk_remove_step(
        &self,
        profile_id: String,
        expected_revision: u64,
        package_ids: Vec<String>,
        index: usize,
        completed: usize,
    ) {
        if index >= package_ids.len() {
            self.set_operation_busy(false);
            let message = interpolate(
                gettext("Removed {count} mods from profile."),
                &[("count", &completed.to_string())],
            );
            load_active_profile(self, Some(message));
            return;
        }
        let package_id = package_ids[index].clone();
        let ws = self.clone();
        run_request(
            self.manager.clone(),
            json!({
                "type": "remove-profile-mod",
                "profile_id": profile_id,
                "package_id": package_id,
                "expected_revision": expected_revision,
                "confirmed": true
            }),
            None,
            self.status.clone(),
            gettext("Removing selected mods…"),
            move |result| match result {
                Ok(value) => {
                    let next_rev = value
                        .get("revision")
                        .and_then(Value::as_u64)
                        .unwrap_or(expected_revision);
                    ws.run_bulk_remove_step(
                        profile_id,
                        next_rev,
                        package_ids,
                        index + 1,
                        completed + 1,
                    );
                }
                Err(error) => {
                    ws.set_operation_busy(false);
                    load_active_profile(
                        &ws,
                        Some(interpolate(
                            gettext("Bulk removal stopped: {detail}"),
                            &[("detail", &error)],
                        )),
                    );
                }
            },
        );
    }

    fn mutate(&self, command: Value, pending: String, success: String) {
        if self.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        let ws = self.clone();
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
                                "Package removed from this profile. Stored files are retained for profile history.",
                            ),
                            Some("not-local") => gettext("Package removed from this profile."),
                            _ => success,
                        }
                    }
                    Ok(_) => gettext(
                        "Manager returned an invalid profile change result. Profile refreshed.",
                    ),
                    Err(error) => interpolate(
                        gettext("Profile change failed: {detail}."),
                        &[("detail", &error)],
                    ),
                };
                ws.set_operation_busy(false);
                load_active_profile(&ws, Some(message));
            },
        );
    }

    fn review_updates(&self, candidates: Vec<CatalogUpdateCandidate>) {
        if candidates.is_empty() {
            return;
        }
        if self.busy.replace(true) {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        let Some(profile) = self.active_profile.borrow().clone() else {
            self.busy.set(false);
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
                self,
                Some(gettext(
                    "The profile changed since these updates were checked. Review the refreshed list.",
                )),
            );
            return;
        }
        let parent = self.window.clone();
        self.set_operation_busy(true);
        preview_update_review(self.clone(), parent, profile, candidates);
    }
}

fn order_bulk_remove(package_ids: Vec<String>, mods: &[ModItemData]) -> Vec<String> {
    let selected: BTreeSet<String> = package_ids.into_iter().collect();
    let mut deps_in_selected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut in_degree = BTreeMap::new();
    for id in &selected {
        in_degree.insert(id.clone(), 0_usize);
    }

    for item in mods {
        if !selected.contains(&item.package_id) {
            continue;
        }
        let mut unique_deps = BTreeSet::new();
        for dep in &item.dependencies {
            if *dep == item.package_id
                || !selected.contains(dep)
                || !unique_deps.insert(dep.clone())
            {
                continue;
            }
            if let Some(count) = in_degree.get_mut(dep) {
                *count += 1;
            }
        }
        let deps: Vec<String> = unique_deps.into_iter().collect();
        deps_in_selected.insert(item.package_id.clone(), deps);
    }

    let mut ready: BTreeSet<String> = in_degree
        .iter()
        .filter_map(|(id, &degree)| (degree == 0).then_some(id.clone()))
        .collect();
    let mut ordered = Vec::with_capacity(selected.len());
    let mut placed = BTreeSet::new();
    while let Some(id) = ready.pop_first() {
        if !placed.insert(id.clone()) {
            continue;
        }
        if let Some(deps) = deps_in_selected.get(&id) {
            for dep in deps {
                if let Some(degree) = in_degree.get_mut(dep) {
                    *degree = degree.saturating_sub(1);
                    if *degree == 0 {
                        ready.insert(dep.clone());
                    }
                }
            }
        }
        ordered.push(id);
    }
    for id in selected {
        if !placed.contains(&id) {
            ordered.push(id);
        }
    }
    ordered
}

fn string_array(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn update_review_detail(profile: &ActiveProfile, reviewed: &[ReviewedCatalogUpdate]) -> String {
    let updates = reviewed
        .iter()
        .map(|entry| {
            let candidate = &entry.candidate;
            let title = if entry.included_in_update_plan {
                interpolate(
                    gettext(
                        "Included as a dependency in an earlier update plan: {package} {version} (listed version {current}).",
                    ),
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
                    gettext(
                        "Update {catalog}/{package}: {previous} → {candidate} · {cache} · plan SHA-256 {plan_sha256}",
                    ),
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
                        |version| {
                            interpolate(gettext("previously {version}"), &[("version", version)])
                        },
                    );
                    interpolate(
                        gettext(
                            "  {catalog}/{package} {version} · {action} · {previous} · currently {enabled} · {filename} · {size} bytes · SHA-256 {sha256}",
                        ),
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
            "Profile: {profile}\nExact reviewed update plans and every resolved package artifact:\n{updates}\n\nWaypoint verifies artifacts and stores them in its private package store and profile. No game files are changed.",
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
