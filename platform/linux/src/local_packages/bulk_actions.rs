use super::*;

impl ModWorkspace {
    pub(super) fn update_bulk_bar(&self) {
        let count = self.selected_ids.borrow().len();
        self.bulk_bar.set_visible(count > 0);
        if count > 0 {
            self.bulk_label.set_text(&interpolate(
                gettext("{count} selected"),
                &[("count", &count.to_string())],
            ));
        }
        let sensitive = !self.is_any_busy() && count > 0;
        self.bulk_enable.set_sensitive(sensitive);
        self.bulk_disable.set_sensitive(sensitive);
        self.bulk_remove.set_sensitive(sensitive);
        self.bulk_clear.set_sensitive(sensitive);
    }

    pub(super) fn clear_selection(&self) {
        self.selected_ids.borrow_mut().clear();
        for row in self.rendered_rows.borrow().iter() {
            if row.checkbox.is_active() {
                row.checkbox.set_active(false);
            }
        }
        self.update_bulk_bar();
    }

    pub(super) fn run_bulk_toggle(&self, package_ids: Vec<String>, enabled: bool) {
        if package_ids.is_empty() {
            return;
        }
        let action = if enabled { "enable" } else { "disable" };
        let pending = if enabled {
            gettext("Enabling selected mods…")
        } else {
            gettext("Disabling selected mods…")
        };
        self.dispatch_bulk_action(action, package_ids, true, false, pending);
    }

    pub(super) fn run_bulk_remove(&self, package_ids: Vec<String>) {
        if package_ids.is_empty() {
            return;
        }
        if self.active_profile.borrow().is_none() {
            return;
        }
        let count = package_ids.len();
        let detail = interpolate(
            ngettext(
                "Remove {count} selected mod from this preset? Stored files remain available in preset history.",
                "Remove {count} selected mods from this preset? Stored files remain available in preset history.",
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
                ws_for_confirm.dispatch_bulk_action(
                    "remove",
                    package_ids,
                    false,
                    true,
                    gettext("Removing selected mods…"),
                );
            },
        );
    }

    fn dispatch_bulk_action(
        &self,
        action: &'static str,
        package_ids: Vec<String>,
        cascade: bool,
        confirmed: bool,
        pending: String,
    ) {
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
                "type": "bulk-profile-mods",
                "profile_id": profile.id,
                "action": action,
                "package_ids": package_ids,
                "expected_revision": profile.revision,
                "cascade": cascade,
                "confirmed": confirmed
            }),
            None,
            self.status.clone(),
            pending,
            move |result| {
                ws.set_operation_busy(false);
                let message = match result {
                    Ok(value) => format_bulk_outcome(action, &value),
                    Err(error) => interpolate(
                        gettext("Bulk operation failed: {detail}"),
                        &[("detail", &error)],
                    ),
                };
                load_active_profile(&ws, Some(message));
            },
        );
    }
}

fn format_bulk_outcome(action: &str, value: &Value) -> String {
    let changed = value
        .get("changed_packages")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let affected_deps = value
        .get("affected_dependencies")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let skipped_map = value.get("skipped").and_then(Value::as_object);
    let skipped = skipped_map.map_or(0, serde_json::Map::len);
    let skipped_required = skipped_map.map_or(0, |entries| {
        entries
            .values()
            .filter(|reason| reason.as_str() == Some("required-by-dependent"))
            .count()
    });
    match action {
        "enable" if affected_deps > 0 && skipped > 0 => interpolate(
            gettext("Enabled {changed} mods ({deps} dependencies included, {skipped} skipped)."),
            &[
                ("changed", &changed.to_string()),
                ("deps", &affected_deps.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        ),
        "enable" if affected_deps > 0 => interpolate(
            gettext("Enabled {changed} mods ({deps} dependencies included)."),
            &[
                ("changed", &changed.to_string()),
                ("deps", &affected_deps.to_string()),
            ],
        ),
        "enable" if skipped > 0 => interpolate(
            gettext("Enabled {changed} mods ({skipped} skipped)."),
            &[
                ("changed", &changed.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        ),
        "enable" => interpolate(
            ngettext(
                "Enabled {count} mod.",
                "Enabled {count} mods.",
                crate::plural_count(changed),
            ),
            &[("count", &changed.to_string())],
        ),
        "disable" if affected_deps > 0 && skipped > 0 => interpolate(
            gettext("Disabled {changed} mods ({deps} dependents included, {skipped} skipped)."),
            &[
                ("changed", &changed.to_string()),
                ("deps", &affected_deps.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        ),
        "disable" if affected_deps > 0 => interpolate(
            gettext("Disabled {changed} mods ({deps} dependents included)."),
            &[
                ("changed", &changed.to_string()),
                ("deps", &affected_deps.to_string()),
            ],
        ),
        "disable" if skipped > 0 => interpolate(
            gettext("Disabled {changed} mods ({skipped} skipped)."),
            &[
                ("changed", &changed.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        ),
        "disable" => interpolate(
            ngettext(
                "Disabled {count} mod.",
                "Disabled {count} mods.",
                crate::plural_count(changed),
            ),
            &[("count", &changed.to_string())],
        ),
        _ if skipped > 0 && skipped_required > 0 => interpolate(
            gettext("Removed {changed} mods ({skipped} skipped: required by dependent mods)."),
            &[
                ("changed", &changed.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        ),
        _ if skipped > 0 => interpolate(
            gettext("Removed {changed} mods ({skipped} skipped)."),
            &[
                ("changed", &changed.to_string()),
                ("skipped", &skipped.to_string()),
            ],
        ),
        _ => interpolate(
            ngettext(
                "Removed {count} mod from preset.",
                "Removed {count} mods from preset.",
                crate::plural_count(changed),
            ),
            &[("count", &changed.to_string())],
        ),
    }
}
