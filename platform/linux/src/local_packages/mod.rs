mod batch;
mod bulk_actions;
mod import;
mod import_panel;
mod installed;
mod load_order;
mod mod_row;
mod plans;
mod review;
mod toggles;
mod updates;

use std::{
    cell::{Cell, RefCell},
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::Rc,
};

use adw::{ApplicationWindow, prelude::*};
use batch::run_catalog_update_batch;
use gettextrs::ngettext;
use gtk::{
    Box as GtkBox, Button, CheckButton, DropDown, Entry, FileDialog, Label, Orientation,
    ScrolledWindow, Switch, TextView,
};
use import::choose_local_package;
pub(super) use import_panel::add_local_packages_section;
use installed::load_active_profile;
use installed::refresh_profile_health;
use mod_row::build_mod_subtitle;
use mod_row::render_inspector;
use mod_row::render_mod_list;
use plans::parse_reviewed_update;
use review::preview_update_review;
use serde_json::{Value, json};
use updates::update_candidate_display;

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
    sha256: Option<String>,
    checksum_status: String,
}

impl UpdateArtifact {
    fn checksum_display(&self) -> String {
        match self.sha256.as_deref() {
            Some(digest) if !digest.is_empty() => digest.to_owned(),
            _ if self.checksum_status == "computed-on-download" => gettext("Computed on download"),
            _ => gettext("Unknown"),
        }
    }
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

#[derive(Clone, Default)]
struct DeploymentSnapshot {
    has_deployment: bool,
    phase: Option<String>,
    deployed_file_count: usize,
    backup_count: usize,
}

struct LoadOrderDndHandles {
    drag_handle: gtk::Image,
    drag_source: gtk::DragSource,
    drop_target: gtk::DropTarget,
}

struct RenderedRow {
    widget: GtkBox,
    package_id: String,
    terms: String,
    enabled: Rc<Cell<bool>>,
    switch: Switch,
    suppress: Rc<Cell<bool>>,
    checkbox: CheckButton,
    subtitle_label: Label,
    subtitle_css: Rc<RefCell<&'static str>>,
    dnd: Option<LoadOrderDndHandles>,
}

#[derive(Clone)]
struct ModWorkspace {
    manager: ManagerClient,
    stack: adw::ViewStack,
    window: ApplicationWindow,
    workspace: crate::WorkspaceContext,
    open_config: crate::OpenConfigAction,
    downloads: crate::DownloadNotifier,
    active_profile: Rc<RefCell<Option<ActiveProfile>>>,
    load_order: Rc<RefCell<Vec<String>>>,
    mods: Rc<RefCell<Vec<ModItemData>>>,
    file_conflicts: Rc<RefCell<Vec<FileConflictData>>>,
    health: Rc<RefCell<HealthSnapshot>>,
    deployment: Rc<RefCell<DeploymentSnapshot>>,
    selected_ids: Rc<RefCell<BTreeSet<String>>>,
    inspected_id: Rc<RefCell<Option<String>>>,
    eligible_updates: Rc<RefCell<Vec<CatalogUpdateCandidate>>>,
    rendered_rows: Rc<RefCell<Vec<RenderedRow>>>,
    toggle_queue: Rc<RefCell<VecDeque<(String, bool)>>>,
    toggle_in_flight: Rc<Cell<bool>>,
    pending_cascade_reload: Rc<Cell<bool>>,
    busy: Rc<Cell<bool>>,
    pending_reload: Rc<Cell<bool>>,
    load_generation: Rc<Cell<u64>>,
    hero_meta: Label,
    health_button: gtk::MenuButton,
    health_popover: gtk::Popover,
    health_content: GtkBox,
    deploy_button: gtk::MenuButton,
    deploy_popover: gtk::Popover,
    deploy_content: GtkBox,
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
        self.toggle_queue.borrow_mut().clear();
        self.toggle_in_flight.set(false);
        self.pending_cascade_reload.set(false);
        self.update_bulk_bar();
        self.search_empty.set_visible(false);
        self.update_all.set_sensitive(false);
        self.update_all.set_label(&gettext("Update All"));
        self.enable_all.set_sensitive(false);
        self.disable_all.set_sensitive(false);
        self.health_button.set_visible(false);
    }

    fn refresh_hero(&self) {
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

    fn can_reorder_load_order(&self) -> bool {
        self.sort.selected() == 0
            && self.search.text().trim().is_empty()
            && self.filter.selected() == 0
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
        let allow_dnd = self.sort.selected() == 0 && query.is_empty() && mode == 0;
        let dnd_actions = if allow_dnd {
            gtk::gdk::DragAction::MOVE
        } else {
            gtk::gdk::DragAction::empty()
        };
        let rows = self.rendered_rows.borrow();
        let mut visible_count = 0_usize;
        for row in rows.iter() {
            if let Some(dnd) = &row.dnd {
                dnd.drag_handle.set_visible(allow_dnd);
                dnd.drag_source.set_actions(dnd_actions);
                dnd.drop_target.set_actions(dnd_actions);
            }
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
        self.deploy_button.set_sensitive(!busy);
        self.update_bulk_bar();
        if !busy
            && self.pending_reload.replace(false)
            && self.stack.visible_child_name().as_deref() == Some("mods")
        {
            load_active_profile(self, None);
        }
    }

    fn set_toggle_busy(&self, busy: bool) {
        self.toggle_in_flight.set(busy);
        let has_profile = self.active_profile.borrow().is_some();
        let has_mods = !self.mods.borrow().is_empty();
        let blocked = busy || self.busy.get();
        self.import.set_sensitive(!blocked && has_profile);
        self.refresh.set_sensitive(!blocked);
        self.enable_all.set_sensitive(!blocked && has_mods);
        self.disable_all.set_sensitive(!blocked && has_mods);
        let has_updates = !self.eligible_updates.borrow().is_empty();
        self.update_all.set_sensitive(!blocked && has_updates);
        self.deploy_button.set_sensitive(!blocked);
        self.update_bulk_bar();
        if !blocked
            && self.pending_reload.replace(false)
            && self.stack.visible_child_name().as_deref() == Some("mods")
        {
            load_active_profile(self, None);
        }
    }

    fn is_any_busy(&self) -> bool {
        self.busy.get() || self.toggle_in_flight.get()
    }

    fn mutate(&self, command: Value, pending: String, success: String) {
        if self.is_any_busy() {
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
                                "Package removed from this preset. Stored files are retained for preset history.",
                            ),
                            Some("not-local") => gettext("Package removed from this preset."),
                            _ => success,
                        }
                    }
                    Ok(_) => gettext(
                        "Manager returned an invalid preset change result. Preset refreshed.",
                    ),
                    Err(error) => interpolate(
                        gettext("Preset change failed: {detail}."),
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
        if self.is_any_busy() {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        let Some(profile) = self.active_profile.borrow().clone() else {
            self.status.set_text(&gettext(
                "Select an active preset before updating catalog packages.",
            ));
            return;
        };
        if candidates.iter().any(|candidate| {
            candidate.profile_id != profile.id || candidate.profile_revision != profile.revision
        }) {
            load_active_profile(
                self,
                Some(gettext(
                    "The preset changed since these updates were checked. Review the refreshed list.",
                )),
            );
            return;
        }
        let parent = self.window.clone();
        self.set_operation_busy(true);
        preview_update_review(self.clone(), parent, profile, candidates);
    }

    fn refresh_deployment_status(&self) {
        let Some(installation_id) = self.workspace.active_installation_id() else {
            self.deploy_button.set_visible(false);
            return;
        };
        let ws = self.clone();
        crate::async_bridge::request_async(
            &self.manager,
            json!({
                "type": "get-deployment-status",
                "installation_id": installation_id
            }),
            move |result| match result {
                Ok(value) => {
                    let snapshot = DeploymentSnapshot {
                        has_deployment: value
                            .get("has_deployment")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        phase: value
                            .get("phase")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        deployed_file_count: value
                            .get("deployed_file_count")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize,
                        backup_count: value
                            .get("backup_count")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize,
                    };
                    *ws.deployment.borrow_mut() = snapshot;
                    ws.render_deploy_button_and_popover();
                }
                Err(_) => {
                    ws.deploy_button.set_visible(false);
                }
            },
        );
    }

    fn render_deploy_button_and_popover(&self) {
        let Some(installation_id) = self.workspace.active_installation_id() else {
            self.deploy_button.set_visible(false);
            return;
        };
        let snapshot = self.deployment.borrow().clone();
        let interrupted = matches!(
            snapshot.phase.as_deref(),
            Some("staging" | "backed-up" | "deploying")
        );

        let (icon_name, label_text, css_class) = if interrupted {
            (
                "dialog-warning-symbolic",
                gettext("Recovery Needed"),
                Some("warning"),
            )
        } else if snapshot.has_deployment {
            (
                "emblem-ok-symbolic",
                interpolate(
                    gettext("Deployed ({count})"),
                    &[("count", &snapshot.deployed_file_count.to_string())],
                ),
                Some("success"),
            )
        } else {
            ("document-send-symbolic", gettext("Deploy"), None)
        };

        let pill = GtkBox::new(Orientation::Horizontal, 6);
        let icon = gtk::Image::from_icon_name(icon_name);
        let label = Label::new(Some(&label_text));
        if let Some(css) = css_class {
            icon.add_css_class(css);
            label.add_css_class(css);
        }
        pill.append(&icon);
        pill.append(&label);
        self.deploy_button.set_child(Some(&pill));
        self.deploy_button.set_visible(true);

        clear_rows(&self.deploy_content);
        let heading = Label::builder()
            .label(gettext("Game-folder deployment"))
            .xalign(0.0)
            .css_classes(["heading"])
            .build();
        self.deploy_content.append(&heading);

        let summary_text = if interrupted {
            gettext(
                "An interrupted deployment exists for this game folder. Recover it before deploying again.",
            )
        } else if snapshot.has_deployment {
            interpolate(
                ngettext(
                    "{files} deployed file · {backups} vanilla backup stored",
                    "{files} deployed files · {backups} vanilla backups stored",
                    crate::plural_count(snapshot.deployed_file_count),
                ),
                &[
                    ("files", &snapshot.deployed_file_count.to_string()),
                    ("backups", &snapshot.backup_count.to_string()),
                ],
            )
        } else {
            gettext("No files from Waypoint are currently deployed to this game folder.")
        };
        let summary = Label::builder()
            .label(summary_text)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dimmed", "caption"])
            .build();
        self.deploy_content.append(&summary);

        if interrupted {
            let recover_btn = Button::with_label(&gettext("Recover Interrupted Deployment…"));
            recover_btn.add_css_class("suggested-action");
            let ws_for_recover = self.clone();
            let id_for_recover = installation_id;
            recover_btn.connect_clicked(move |_| {
                ws_for_recover.deploy_popover.popdown();
                ws_for_recover.confirm_recover_deployment(id_for_recover.clone());
            });
            self.deploy_content.append(&recover_btn);
            return;
        }

        let deploy_label = if snapshot.has_deployment {
            gettext("Re-deploy Active Preset…")
        } else {
            gettext("Deploy Preset to Game…")
        };
        let deploy_btn = Button::with_label(&deploy_label);
        deploy_btn.add_css_class("suggested-action");
        let has_profile = self.active_profile.borrow().is_some();
        deploy_btn.set_sensitive(has_profile && !self.is_any_busy());
        let ws_for_deploy = self.clone();
        let id_for_deploy = installation_id.clone();
        let replace_existing = snapshot.has_deployment;
        deploy_btn.connect_clicked(move |_| {
            ws_for_deploy.deploy_popover.popdown();
            ws_for_deploy.preview_and_deploy(id_for_deploy.clone(), replace_existing);
        });
        self.deploy_content.append(&deploy_btn);

        if snapshot.has_deployment {
            let verify_btn = Button::with_label(&gettext("Verify Deployed Files"));
            verify_btn.add_css_class("flat");
            let ws_for_verify = self.clone();
            let id_for_verify = installation_id.clone();
            verify_btn.connect_clicked(move |_| {
                ws_for_verify.deploy_popover.popdown();
                ws_for_verify.verify_deployment(id_for_verify.clone());
            });
            self.deploy_content.append(&verify_btn);

            let restore_btn = Button::with_label(&gettext("Restore Vanilla…"));
            restore_btn.add_css_class("destructive-action");
            let ws_for_restore = self.clone();
            let id_for_restore = installation_id;
            restore_btn.connect_clicked(move |_| {
                ws_for_restore.deploy_popover.popdown();
                ws_for_restore.confirm_restore_vanilla(id_for_restore.clone());
            });
            self.deploy_content.append(&restore_btn);
        }
    }

    fn preview_and_deploy(&self, installation_id: String, replace_existing: bool) {
        let Some(profile) = self.active_profile.borrow().clone() else {
            return;
        };
        if self.is_any_busy() {
            self.status
                .set_text(&gettext("Wait for the current package change to finish."));
            return;
        }
        self.set_operation_busy(true);
        let ws = self.clone();
        run_request(
            self.manager.clone(),
            json!({
                "type": "preview-profile-deployment",
                "profile_id": profile.id,
                "installation_id": installation_id,
                "expected_revision": profile.revision
            }),
            None,
            self.status.clone(),
            gettext("Preparing deployment preview…"),
            move |result| {
                ws.set_operation_busy(false);
                let preview = match result {
                    Ok(value) => value,
                    Err(error) => {
                        ws.status.set_text(&interpolate(
                            gettext("Deployment preview failed: {detail}"),
                            &[("detail", &error)],
                        ));
                        return;
                    }
                };
                let file_count = preview
                    .get("file_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if file_count == 0 {
                    let message = gettext("This preset has no enabled mod files to deploy.");
                    ws.status.set_text(&message);
                    return;
                }
                let total_bytes = preview
                    .get("total_bytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let backup_count = preview
                    .get("backup_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let config_count = preview
                    .get("config_override_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let conflict_count = preview
                    .get("conflict_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let size_text = crate::async_bridge::format_bytes(total_bytes);
                let detail = interpolate(
                    gettext(
                        "Preset: {preset}\nFiles to deploy: {files} ({size})\nExisting files backed up: {backups}\nConfig overrides applied: {configs}\nOverlapping mod files resolved by load order: {conflicts}\n\nWaypoint backs up any overwritten vanilla files and records a recovery journal so you can restore vanilla at any time.",
                    ),
                    &[
                        ("preset", &profile.name),
                        ("files", &file_count.to_string()),
                        ("size", &size_text),
                        ("backups", &backup_count.to_string()),
                        ("configs", &config_count.to_string()),
                        ("conflicts", &conflict_count.to_string()),
                    ],
                );
                let title = if replace_existing {
                    gettext("Replace deployed files in game folder?")
                } else {
                    gettext("Deploy preset to game folder?")
                };
                let action = if replace_existing {
                    gettext("Re-deploy")
                } else {
                    gettext("Deploy")
                };
                let ws_confirm = ws.clone();
                let window_dialog = ws.window.clone();
                confirm_action(&window_dialog, &title, &detail, &action, move || {
                    ws_confirm.set_operation_busy(true);
                    let ws_done = ws_confirm.clone();
                    run_request(
                        ws_confirm.manager.clone(),
                        json!({
                            "type": "deploy-profile-to-installation",
                            "profile_id": profile.id,
                            "installation_id": installation_id,
                            "expected_revision": profile.revision,
                            "replace_existing": replace_existing,
                            "confirmed": true
                        }),
                        None,
                        ws_confirm.status.clone(),
                        gettext("Deploying preset files to game folder…"),
                        move |deploy_result| {
                            ws_done.set_operation_busy(false);
                            match deploy_result {
                                Ok(deployed) => {
                                    let count = deployed
                                        .get("deployed_file_count")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(0);
                                    ws_done.status.set_text(&interpolate(
                                        ngettext(
                                            "Deployed {count} file to the game folder.",
                                            "Deployed {count} files to the game folder.",
                                            crate::plural_count_u64(count),
                                        ),
                                        &[("count", &count.to_string())],
                                    ));
                                    ws_done.refresh_deployment_status();
                                }
                                Err(error) => {
                                    ws_done.status.set_text(&interpolate(
                                        gettext("Deployment failed: {detail}"),
                                        &[("detail", &error)],
                                    ));
                                    ws_done.refresh_deployment_status();
                                }
                            }
                        },
                    );
                });
            },
        );
    }

    fn verify_deployment(&self, installation_id: String) {
        if self.is_any_busy() {
            return;
        }
        self.set_operation_busy(true);
        let ws = self.clone();
        run_request(
            self.manager.clone(),
            json!({
                "type": "verify-profile-deployment",
                "installation_id": installation_id
            }),
            None,
            self.status.clone(),
            gettext("Verifying deployed game files…"),
            move |result| {
                ws.set_operation_busy(false);
                match result {
                    Ok(value) => {
                        let intact = value
                            .get("intact")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let missing = value
                            .get("missing_files")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        let modified = value
                            .get("modified_files")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        let missing_backups = value
                            .get("missing_backups")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        if intact {
                            ws.status.set_text(&gettext(
                                "Deployment verification passed: all deployed files and backups are intact.",
                            ));
                        } else {
                            ws.status.set_text(&interpolate(
                                gettext(
                                    "Deployment check found differences: {missing} missing, {modified} modified, {backups} missing backups.",
                                ),
                                &[
                                    ("missing", &missing.to_string()),
                                    ("modified", &modified.to_string()),
                                    ("backups", &missing_backups.to_string()),
                                ],
                            ));
                        }
                        ws.refresh_deployment_status();
                    }
                    Err(error) => {
                        ws.status.set_text(&interpolate(
                            gettext("Deployment verification failed: {detail}"),
                            &[("detail", &error)],
                        ));
                    }
                }
            },
        );
    }

    fn confirm_restore_vanilla(&self, installation_id: String) {
        if self.is_any_busy() {
            return;
        }
        let ws_confirm = self.clone();
        let window_dialog = self.window.clone();
        confirm_action(
            &window_dialog,
            &gettext("Restore game folder to vanilla?"),
            &gettext(
                "This removes deployed mod files and restores all backed-up vanilla files. Any deployed files modified outside Waypoint are preserved.",
            ),
            &gettext("Restore Vanilla"),
            move || {
                ws_confirm.set_operation_busy(true);
                let ws_done = ws_confirm.clone();
                run_request(
                    ws_confirm.manager.clone(),
                    json!({
                        "type": "restore-installation-vanilla",
                        "installation_id": installation_id,
                        "confirmed": true
                    }),
                    None,
                    ws_confirm.status.clone(),
                    gettext("Restoring game folder to vanilla…"),
                    move |result| {
                        ws_done.set_operation_busy(false);
                        match result {
                            Ok(value) => {
                                let removed = value
                                    .get("removed_files")
                                    .and_then(Value::as_array)
                                    .map_or(0, Vec::len);
                                let restored = value
                                    .get("restored_backups")
                                    .and_then(Value::as_array)
                                    .map_or(0, Vec::len);
                                let preserved = value
                                    .get("preserved_modified_files")
                                    .and_then(Value::as_array)
                                    .map_or(0, Vec::len);
                                if preserved > 0 {
                                    ws_done.status.set_text(&interpolate(
                                        gettext(
                                            "Removed {removed} deployed files and restored {restored} backups ({preserved} externally modified files preserved).",
                                        ),
                                        &[
                                            ("removed", &removed.to_string()),
                                            ("restored", &restored.to_string()),
                                            ("preserved", &preserved.to_string()),
                                        ],
                                    ));
                                } else {
                                    ws_done.status.set_text(&interpolate(
                                        gettext(
                                            "Game folder restored to vanilla ({removed} deployed files removed, {restored} backups restored).",
                                        ),
                                        &[
                                            ("removed", &removed.to_string()),
                                            ("restored", &restored.to_string()),
                                        ],
                                    ));
                                }
                                ws_done.refresh_deployment_status();
                            }
                            Err(error) => {
                                ws_done.status.set_text(&interpolate(
                                    gettext("Vanilla restore failed: {detail}"),
                                    &[("detail", &error)],
                                ));
                                ws_done.refresh_deployment_status();
                            }
                        }
                    },
                );
            },
        );
    }

    fn confirm_recover_deployment(&self, installation_id: String) {
        if self.is_any_busy() {
            return;
        }
        let ws_confirm = self.clone();
        let window_dialog = self.window.clone();
        confirm_action(
            &window_dialog,
            &gettext("Recover interrupted deployment?"),
            &gettext(
                "Waypoint will roll back the incomplete deployment using its recovery journal and restore backed-up vanilla files.",
            ),
            &gettext("Recover"),
            move || {
                ws_confirm.set_operation_busy(true);
                let ws_done = ws_confirm.clone();
                run_request(
                    ws_confirm.manager.clone(),
                    json!({
                        "type": "recover-installation-deployment",
                        "installation_id": installation_id,
                        "confirmed": true
                    }),
                    None,
                    ws_confirm.status.clone(),
                    gettext("Recovering interrupted deployment…"),
                    move |result| {
                        ws_done.set_operation_busy(false);
                        match result {
                            Ok(_) => {
                                ws_done.status.set_text(&gettext(
                                    "Interrupted deployment recovered cleanly.",
                                ));
                                ws_done.refresh_deployment_status();
                            }
                            Err(error) => {
                                ws_done.status.set_text(&interpolate(
                                    gettext("Deployment recovery failed: {detail}"),
                                    &[("detail", &error)],
                                ));
                                ws_done.refresh_deployment_status();
                            }
                        }
                    },
                );
            },
        );
    }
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
                    let size_text = crate::async_bridge::format_bytes(package.artifact.size_bytes);
                    let checksum_text = package.artifact.checksum_display();
                    interpolate(
                        gettext(
                            "  {catalog}/{package} {version} · {action} · {previous} · currently {enabled} · {filename} · {size} · SHA-256 {sha256}",
                        ),
                        &[
                            ("catalog", &package.catalog_id),
                            ("package", &package.package_id),
                            ("version", &package.version),
                            ("action", &localized_plan_action(&package.action)),
                            ("previous", &previous),
                            ("enabled", &localized_enabled_state(package.enabled)),
                            ("filename", &package.artifact.filename),
                            ("size", &size_text),
                            ("sha256", &checksum_text),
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
            "Preset: {profile}\nExact reviewed update plans and every resolved package artifact:\n{updates}\n\nWaypoint verifies artifacts and stores them in its private package store and preset. No game files are changed.",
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
    crate::async_bridge::request_async(&manager, command, move |result| {
        if let Some(button) = &pending_button {
            button.set_sensitive(true);
        }
        completed(result);
    });
}

fn discard_local_package_review(manager: &ManagerClient, review_id: &str) {
    crate::async_bridge::request_async(
        manager,
        json!({
            "type": "cancel-local-package-review",
            "review_id": review_id
        }),
        |_| {},
    );
}

fn clear_rows(rows: &GtkBox) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
