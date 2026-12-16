use super::*;

struct RowToggleHandles {
    switch: Switch,
    suppress: Rc<Cell<bool>>,
    enabled: Rc<Cell<bool>>,
}

impl ModWorkspace {
    pub(super) fn enqueue_toggle(&self, package_id: String, requested: bool) {
        let row_handles = self.row_toggle_handles(&package_id);
        if self.active_profile.borrow().is_none() || self.busy.get() {
            if let Some(handles) = row_handles {
                schedule_toggle_switch_revert(handles.switch, handles.suppress, handles.enabled);
            }
            if self.busy.get() {
                self.status
                    .set_text(&gettext("Wait for the current package change to finish."));
            }
            return;
        }

        // Update any existing queued entry for this package, or enqueue at back.
        {
            let mut queue = self.toggle_queue.borrow_mut();
            if let Some(existing) = queue.iter_mut().find(|(id, _)| id == &package_id) {
                existing.1 = requested;
            } else {
                queue.push_back((package_id.clone(), requested));
            }
        }
        if let Some(handles) = row_handles {
            sync_switch_state(&handles.switch, &handles.suppress, requested);
            handles.switch.set_sensitive(false);
        }

        if !self.toggle_in_flight.get() {
            self.drain_next_toggle();
        }
    }

    fn row_toggle_handles(&self, package_id: &str) -> Option<RowToggleHandles> {
        self.rendered_rows
            .borrow()
            .iter()
            .find(|row| row.package_id == package_id)
            .map(|row| RowToggleHandles {
                switch: row.switch.clone(),
                suppress: Rc::clone(&row.suppress),
                enabled: Rc::clone(&row.enabled),
            })
    }

    pub(super) fn drain_next_toggle(&self) {
        let next = self.toggle_queue.borrow_mut().pop_front();
        let Some((package_id, requested)) = next else {
            if self.pending_cascade_reload.replace(false) {
                self.pending_reload.set(false);
                self.set_toggle_busy(false);
                let existing = self.status.text().to_string();
                let preserved = (!existing.is_empty()).then_some(existing);
                load_active_profile(self, preserved);
            } else {
                self.set_toggle_busy(false);
            }
            return;
        };
        let Some(profile) = self.active_profile.borrow().clone() else {
            self.toggle_queue.borrow_mut().clear();
            self.pending_cascade_reload.set(false);
            self.set_toggle_busy(false);
            return;
        };
        let Some(handles) = self.row_toggle_handles(&package_id) else {
            self.drain_next_toggle();
            return;
        };
        let switch = handles.switch;
        let suppress = handles.suppress;
        let enabled_state = handles.enabled;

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
                    ws.toggle_queue.borrow_mut().clear();
                    ws.pending_cascade_reload.set(false);
                    ws.set_toggle_busy(false);
                    return;
                }
                let preview = match result {
                    Ok(preview) => preview,
                    Err(error) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        ws.status.set_text(&interpolate(
                            gettext("Preset change failed: {detail}"),
                            &[("detail", &error)],
                        ));
                        ws.drain_next_toggle();
                        return;
                    }
                };
                if preview.get("already_in_state").and_then(Value::as_bool) == Some(true) {
                    enabled_state.set(requested);
                    sync_switch_state(&switch, &suppress, requested);
                    switch.set_sensitive(true);
                    ws.status.set_text("");
                    ws.drain_next_toggle();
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
                    let deps = missing.join(", ");
                    ws.status.set_text(&interpolate(
                        gettext("Cannot enable {package}: missing dependencies ({deps})."),
                        &[("package", &pkg_for_preview), ("deps", &deps)],
                    ));
                    ws.drain_next_toggle();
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
                        ws_for_cancel.status.set_text("");
                        ws_for_cancel.drain_next_toggle();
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
                    ws.toggle_queue.borrow_mut().clear();
                    ws.pending_cascade_reload.set(false);
                    ws.set_toggle_busy(false);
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
                        let affected_packages = string_array(&value, "affected_packages");
                        let affected_count = if value
                            .get("affected_packages")
                            .and_then(Value::as_array)
                            .is_some()
                        {
                            affected_packages.len()
                        } else {
                            1
                        };
                        let updated = ActiveProfile {
                            revision,
                            ..profile
                        };
                        *ws.active_profile.borrow_mut() = Some(updated.clone());
                        enabled_state.set(requested);
                        sync_switch_state(&switch, &suppress, requested);
                        switch.set_sensitive(true);

                        if cascade || affected_count > 1 {
                            ws.pending_cascade_reload.set(true);
                        }
                        let load_order_updated =
                            value.get("load_order").and_then(Value::as_array).is_some();
                        if load_order_updated {
                            let next_order = string_array(&value, "load_order");
                            *ws.load_order.borrow_mut() = next_order.clone();
                            for item in ws.mods.borrow_mut().iter_mut() {
                                item.load_order_index = next_order
                                    .iter()
                                    .position(|entry| entry == &item.package_id);
                            }
                        }

                        let has_more_queued = !ws.toggle_queue.borrow().is_empty();
                        let needs_reload = !has_more_queued
                            && (ws.pending_cascade_reload.get()
                                || !ws.eligible_updates.borrow().is_empty()
                                || !ws.file_conflicts.borrow().is_empty());
                        let saved_message = if affected_count > 1 {
                            interpolate(
                                gettext("Updated {count} mods."),
                                &[("count", &affected_count.to_string())],
                            )
                        } else {
                            gettext("Mod state saved.")
                        };

                        if needs_reload {
                            ws.pending_reload.set(false);
                            ws.pending_cascade_reload.set(false);
                            ws.set_toggle_busy(false);
                            load_active_profile(&ws, Some(saved_message));
                        } else {
                            for item in ws.mods.borrow_mut().iter_mut() {
                                if item.package_id == expected_package
                                    || affected_packages.contains(&item.package_id)
                                {
                                    item.enabled = requested;
                                }
                            }
                            ws.refresh_hero();
                            ws.status.set_text(&saved_message);
                            if has_more_queued {
                                ws.apply_search_filter();
                                ws.drain_next_toggle();
                            } else {
                                if load_order_updated {
                                    render_mod_list(&ws);
                                    let inspected = ws.inspected_id.borrow().clone();
                                    if let Some(id) = inspected.as_deref() {
                                        render_inspector(&ws, Some(id));
                                    }
                                } else {
                                    ws.apply_search_filter();
                                }
                                ws.set_toggle_busy(false);
                                refresh_profile_health(&ws, updated.id, generation, true);
                            }
                        }
                    }
                    Ok(_) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        ws.toggle_queue.borrow_mut().clear();
                        ws.pending_cascade_reload.set(false);
                        ws.set_toggle_busy(false);
                        load_active_profile(
                            &ws,
                            Some(gettext(
                                "Manager returned an invalid preset change result. Preset refreshed.",
                            )),
                        );
                    }
                    Err(error) => {
                        sync_switch_state(&switch, &suppress, enabled_state.get());
                        switch.set_sensitive(true);
                        ws.status.set_text(&interpolate(
                            gettext("Preset change failed: {detail}"),
                            &[("detail", &error)],
                        ));
                        ws.drain_next_toggle();
                    }
                }
            },
        );
    }

    pub(super) fn set_all_enabled(&self, enabled: bool) {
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
                            .and_then(Value::as_object)
                            .map_or(0, serde_json::Map::len);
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
                        gettext("Preset change failed: {detail}"),
                        &[("detail", &error)],
                    ),
                };
                load_active_profile(&ws, Some(message));
            },
        );
    }
}
