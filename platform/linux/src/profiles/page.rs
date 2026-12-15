use super::*;

pub(crate) fn add_profiles_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    workspace: WorkspaceContext,
) {
    let content = page_content(
        gettext("Profiles"),
        gettext(
            "Profiles keep enabled mods, versions, order, and configuration isolated. Each profile can be assigned to an installation or left unassigned.",
        ),
    );
    let status = Label::builder().wrap(true).xalign(0.0).build();
    let list = GtkBox::new(Orientation::Vertical, 8);
    let search = Entry::builder()
        .placeholder_text(gettext("Search profiles"))
        .build();
    search.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Search profiles",
    ))]);
    let list_for_search = list.clone();
    search.connect_changed(move |_| apply_profiles_filter(&list_for_search));
    let create = Button::with_label(&gettext("Create profile"));
    create.add_css_class("suggested-action");
    create.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Create a new profile",
    ))]);
    let import = Button::with_label(&gettext("Import profile"));
    let refresh = Button::with_label(&gettext("Refresh"));
    let mut manager_for_initial_refresh = None;

    match manager {
        Ok(manager) => {
            manager_for_initial_refresh = Some(manager.clone());
            let manager_for_create = manager.clone();
            let list_for_create = list.clone();
            let status_for_create = status.clone();
            let workspace_for_create = workspace.clone();
            create.connect_clicked(move |button| {
                if !list_for_create.is_sensitive() {
                    status_for_create
                        .set_text(&gettext("A profile request is already in progress."));
                    return;
                }
                let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
                    return;
                };
                let manager = manager_for_create.clone();
                let list = list_for_create.clone();
                let status = status_for_create.clone();
                let window_for_submit = window.clone();
                let workspace_for_submit = workspace_for_create.clone();
                ask_profile_name(
                    &window,
                    &gettext("Create profile"),
                    "",
                    &gettext("Create"),
                    move |name| {
                        submit_profile_change(
                            &manager,
                            json!({"type": "create-profile", "name": name}),
                            &list,
                            &status,
                            &window_for_submit,
                            &workspace_for_submit,
                            gettext("Creating profile…"),
                            None,
                        )
                    },
                );
            });
            let manager_for_import = manager.clone();
            let list_for_import = list.clone();
            let status_for_import = status.clone();
            let window_for_import = window.clone();
            let workspace_for_import = workspace.clone();
            import.connect_clicked(move |_| {
                if !list_for_import.is_sensitive() {
                    status_for_import
                        .set_text(&gettext("A profile request is already in progress."));
                    return;
                }
                import_profile(
                    &window_for_import,
                    &manager_for_import,
                    &list_for_import,
                    &status_for_import,
                    &workspace_for_import,
                );
            });
            let manager_for_refresh = manager.clone();
            let list_for_refresh = list.clone();
            let status_for_refresh = status.clone();
            let window_for_refresh = window.clone();
            let workspace_for_refresh = workspace.clone();
            refresh.connect_clicked(move |_| {
                refresh_profiles(
                    &manager_for_refresh,
                    &list_for_refresh,
                    &status_for_refresh,
                    &window_for_refresh,
                    &workspace_for_refresh,
                    None,
                );
            });
            let manager_for_nav = manager.clone();
            let list_for_nav = list.clone();
            let status_for_nav = status.clone();
            let window_for_nav = window.clone();
            let workspace_for_nav = workspace.clone();
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("profiles")
                    && list_for_nav.is_sensitive()
                {
                    refresh_profiles(
                        &manager_for_nav,
                        &list_for_nav,
                        &status_for_nav,
                        &window_for_nav,
                        &workspace_for_nav,
                        None,
                    );
                }
            });
        }
        Err(error) => {
            status.set_text(&error);
            create.set_sensitive(false);
            import.set_sensitive(false);
            refresh.set_sensitive(false);
        }
    }

    let actions = responsive_row();
    actions.append(&create);
    actions.append(&import);
    actions.append(&refresh);
    content.append(&actions);
    content.append(&search);
    content.append(&status);
    let profile_list = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&list)
        .build();
    content.append(&profile_list);
    stack.add_titled_with_icon(
        &content,
        Some("profiles"),
        &gettext("Profiles"),
        "system-users-symbolic",
    );
    if let Some(manager) = manager_for_initial_refresh {
        refresh_profiles(&manager, &list, &status, window, &workspace, None);
    }
}

pub(crate) fn set_profiles_page_busy(list: &GtkBox, busy: bool) {
    list.set_sensitive(!busy);
}

pub(crate) fn refresh_profiles(
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
    workspace: &WorkspaceContext,
    completion_status: Option<String>,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A profile request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let manager = manager.clone();
    let manager_for_completion = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let window = window.clone();
    let workspace = workspace.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-profiles"}),
        &status.clone(),
        gettext("Loading profiles…"),
        move |result| {
            set_profiles_page_busy(&list, false);
            let manager = manager_for_completion;
            match result {
                Ok(profiles)
                    if profiles
                        .as_array()
                        .is_some_and(|profiles| profiles.is_empty()) =>
                {
                    while let Some(child) = list.first_child() {
                        list.remove(&child);
                    }
                    workspace.set_profile(None);
                    window.set_title(Some(&gettext("Waypoint")));
                    status.set_text(
                        &completion_status
                            .unwrap_or_else(|| gettext("No profiles yet. Create one to begin.")),
                    );
                }
                Ok(profiles) => {
                    let Some(profiles) = profiles.as_array() else {
                        status.set_text(&gettext("Manager returned an invalid profile list."));
                        return;
                    };
                    while let Some(child) = list.first_child() {
                        list.remove(&child);
                    }
                    let active_profile_name = profiles
                        .iter()
                        .find(|profile| {
                            profile
                                .get("is_current")
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        })
                        .and_then(|profile| profile.get("name").and_then(Value::as_str))
                        .map(str::to_owned);
                    workspace.set_profile(active_profile_name);
                    window.set_title(Some(&gettext("Waypoint")));
                    let summary = completion_status.unwrap_or_else(|| {
                        interpolate(
                            ngettext(
                                "{count} profile",
                                "{count} profiles",
                                plural_count(profiles.len()),
                            ),
                            &[("count", &profiles.len().to_string())],
                        )
                    });
                    status.set_text(&summary);
                    for profile in profiles {
                        let id = profile
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let name = profile
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .unwrap_or_else(|| gettext("Unnamed profile"));
                        let revision = profile
                            .get("revision")
                            .and_then(Value::as_u64)
                            .unwrap_or_default();
                        let installed_count = profile
                            .get("installed_package_count")
                            .and_then(Value::as_u64)
                            .unwrap_or_default();
                        let enabled_count = profile
                            .get("enabled_package_count")
                            .and_then(Value::as_u64)
                            .unwrap_or_default();
                        let is_active = profile
                            .get("is_active")
                            .and_then(Value::as_bool)
                            .unwrap_or_default();
                        let target = ProfileTargetUi::from_json(profile.get("target"));
                        let target_display_name =
                            profile.get("target_display_name").and_then(Value::as_str);
                        let target_label = target.label(target_display_name);
                        let active = if is_active {
                            gettext("active")
                        } else {
                            String::new()
                        };
                        let row = responsive_row();
                        let label = Label::builder()
                            .label(interpolate(
                                ngettext(
                                    "{name} {active} · {target} · {enabled} enabled of {installed} mod · revision {revision}",
                                    "{name} {active} · {target} · {enabled} enabled of {installed} mods · revision {revision}",
                                    plural_count_u64(installed_count),
                                ),
                                &[
                                    ("name", &name),
                                    ("active", &active),
                                    ("target", &target_label),
                                    ("enabled", &enabled_count.to_string()),
                                    ("installed", &installed_count.to_string()),
                                    ("revision", &revision.to_string()),
                                ],
                            ))
                            .xalign(0.0)
                            .hexpand(true)
                            .build();
                        label.set_wrap(true);
                        if is_active {
                            row.append(&label);
                        } else {
                            let select = Button::builder().has_frame(false).hexpand(true).build();
                            select.set_child(Some(&label));
                            let select_accessible_name =
                                interpolate(gettext("Use profile: {name}"), &[("name", &name)]);
                            select.update_property(&[gtk::accessible::Property::Label(
                                &select_accessible_name,
                            )]);
                            let manager_for_select = manager.clone();
                            let list_for_select = list.clone();
                            let status_for_select = status.clone();
                            let window_for_select = window.clone();
                            let workspace_for_select = workspace.clone();
                            let profile_id_for_select = id.clone();
                            select.connect_clicked(move |_| {
                                submit_profile_change(
                                    &manager_for_select,
                                    json!({"type": "select-profile", "profile_id": profile_id_for_select}),
                                    &list_for_select,
                                    &status_for_select,
                                    &window_for_select,
                                    &workspace_for_select,
                                    gettext("Selecting profile…"),
                                    None,
                                );
                            });
                            row.append(&select);
                        }

                        let popover = gtk::Popover::new();
                        let actions = GtkBox::new(Orientation::Vertical, 4);
                        let duplicate = Button::with_label(&gettext("Duplicate"));
                        let assign_scope =
                            Button::with_label(&gettext("Move to selected installation…"));
                        let unassign_scope = Button::with_label(&gettext("Move to Unassigned…"));
                        let rename = Button::with_label(&gettext("Rename"));
                        let export = Button::with_label(&gettext("Export"));
                        let history = Button::with_label(&gettext("History"));
                        let sync = Button::with_label(&gettext("Sync with folder…"));
                        let delete = Button::with_label(&gettext("Delete"));
                        let duplicate_accessible_name =
                            interpolate(gettext("Duplicate profile: {name}"), &[("name", &name)]);
                        duplicate.update_property(&[gtk::accessible::Property::Label(
                            &duplicate_accessible_name,
                        )]);
                        let assign_scope_accessible_name = interpolate(
                            gettext("Move profile to the selected installation: {name}"),
                            &[("name", &name)],
                        );
                        assign_scope.update_property(&[gtk::accessible::Property::Label(
                            &assign_scope_accessible_name,
                        )]);
                        let unassign_scope_accessible_name = interpolate(
                            gettext("Move profile to Unassigned: {name}"),
                            &[("name", &name)],
                        );
                        unassign_scope.update_property(&[gtk::accessible::Property::Label(
                            &unassign_scope_accessible_name,
                        )]);
                        let rename_accessible_name =
                            interpolate(gettext("Rename profile: {name}"), &[("name", &name)]);
                        rename.update_property(&[gtk::accessible::Property::Label(
                            &rename_accessible_name,
                        )]);
                        let export_accessible_name =
                            interpolate(gettext("Export profile: {name}"), &[("name", &name)]);
                        export.update_property(&[gtk::accessible::Property::Label(
                            &export_accessible_name,
                        )]);
                        let history_accessible_name = interpolate(
                            gettext("View profile history: {name}"),
                            &[("name", &name)],
                        );
                        history.update_property(&[gtk::accessible::Property::Label(
                            &history_accessible_name,
                        )]);
                        let sync_accessible_name = interpolate(
                            gettext("Sync profile with folder: {name}"),
                            &[("name", &name)],
                        );
                        sync.update_property(&[gtk::accessible::Property::Label(
                            &sync_accessible_name,
                        )]);
                        let delete_accessible_name =
                            interpolate(gettext("Delete profile: {name}"), &[("name", &name)]);
                        delete.update_property(&[gtk::accessible::Property::Label(
                            &delete_accessible_name,
                        )]);

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let manager_for_duplicate = manager.clone();
                        let list_for_duplicate = list.clone();
                        let status_for_duplicate = status.clone();
                        let window_for_duplicate = window.clone();
                        let workspace_for_duplicate = workspace.clone();
                        let popover_for_duplicate = popover.downgrade();
                        duplicate.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_duplicate.upgrade() {
                                popover.popdown();
                            }
                            let manager = manager_for_duplicate.clone();
                            let list = list_for_duplicate.clone();
                            let status = status_for_duplicate.clone();
                            let window = window_for_duplicate.clone();
                            let workspace = workspace_for_duplicate.clone();
                            let source_id = profile_id.clone();
                            ask_profile_name(
                                &window_for_duplicate,
                                &gettext("Duplicate profile"),
                                &interpolate(gettext("{name} Copy"), &[("name", &profile_name)]),
                                &gettext("Duplicate"),
                                move |new_name| {
                                    submit_profile_change(
                                        &manager,
                                        json!({"type": "clone-profile", "source_id": source_id, "name": new_name}),
                                        &list,
                                        &status,
                                        &window,
                                        &workspace,
                                        gettext("Duplicating profile…"),
                                        None,
                                    );
                                },
                            );
                        });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let current_target = target.clone();
                        let current_target_display_name = target_display_name.map(str::to_owned);
                        let manager_for_assign = manager.clone();
                        let list_for_assign = list.clone();
                        let status_for_assign = status.clone();
                        let window_for_assign = window.clone();
                        let workspace_for_assign = workspace.clone();
                        let popover_for_assign = popover.downgrade();
                        assign_scope.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_assign.upgrade() {
                                popover.popdown();
                            }
                            change_profile_scope(
                                &window_for_assign,
                                &manager_for_assign,
                                &profile_id,
                                &profile_name,
                                revision,
                                &current_target,
                                current_target_display_name.as_deref(),
                                &list_for_assign,
                                &status_for_assign,
                                &workspace_for_assign,
                            );
                        });

                        if !matches!(&target, ProfileTargetUi::Unassigned) {
                            let profile_id = id.clone();
                            let profile_name = name.clone();
                            let current_target = target.clone();
                            let current_target_display_name =
                                target_display_name.map(str::to_owned);
                            let manager_for_unassign = manager.clone();
                            let list_for_unassign = list.clone();
                            let status_for_unassign = status.clone();
                            let window_for_unassign = window.clone();
                            let workspace_for_unassign = workspace.clone();
                            let popover_for_unassign = popover.downgrade();
                            unassign_scope.connect_clicked(move |_| {
                                if let Some(popover) = popover_for_unassign.upgrade() {
                                    popover.popdown();
                                }
                                confirm_profile_scope_change(
                                    &window_for_unassign,
                                    &manager_for_unassign,
                                    &profile_id,
                                    &profile_name,
                                    revision,
                                    &current_target,
                                    current_target_display_name.as_deref(),
                                    ProfileTargetUi::Unassigned,
                                    None,
                                    &list_for_unassign,
                                    &status_for_unassign,
                                    &workspace_for_unassign,
                                );
                            });
                        }

                        let profile_id = id.clone();
                        let manager_for_rename = manager.clone();
                        let list_for_rename = list.clone();
                        let status_for_rename = status.clone();
                        let window_for_rename = window.clone();
                        let workspace_for_rename = workspace.clone();
                        let popover_for_rename = popover.downgrade();
                        let old_name = name.clone();
                        rename.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_rename.upgrade() {
                                popover.popdown();
                            }
                            let manager = manager_for_rename.clone();
                            let list = list_for_rename.clone();
                            let status = status_for_rename.clone();
                            let window = window_for_rename.clone();
                            let workspace = workspace_for_rename.clone();
                            let id = profile_id.clone();
                            ask_profile_name(
                                &window_for_rename,
                                &gettext("Rename profile"),
                                &old_name,
                                &gettext("Save"),
                                move |new_name| {
                                    submit_profile_change(
                                        &manager,
                                        json!({"type": "rename-profile", "profile_id": id, "name": new_name, "expected_revision": revision}),
                                        &list,
                                        &status,
                                        &window,
                                        &workspace,
                                        gettext("Saving profile name…"),
                                        None,
                                    );
                                },
                            );
                        });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let export_zip = Button::with_label(&gettext("Export portable ZIP…"));
                        let bundle_manager = manager.clone();
                        let bundle_parent = window.clone();
                        let bundle_status = status.clone();
                        let bundle_profile = profile_id.clone();
                        let bundle_popover = popover.downgrade();
                        export_zip.connect_clicked(move |_| {
                            if let Some(popover) = bundle_popover.upgrade() {
                                popover.popdown();
                            }
                            choose_bundle_packages(
                                &bundle_parent,
                                &bundle_manager,
                                &bundle_profile,
                                revision,
                                &bundle_status,
                            );
                        });
                        let manager_for_export = manager.clone();
                        let status_for_export = status.clone();
                        let window_for_export = window.clone();
                        let popover_for_export = popover.downgrade();
                        export.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_export.upgrade() {
                                popover.popdown();
                            }
                            export_profile(
                                &window_for_export,
                                &manager_for_export,
                                &profile_id,
                                &profile_name,
                                &status_for_export,
                            );
                        });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let manager_for_history = manager.clone();
                        let status_for_history = status.clone();
                        let window_for_history = window.clone();
                        let workspace_for_history = workspace.clone();
                        let list_for_history = list.clone();
                        let popover_for_history = popover.downgrade();
                        history.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_history.upgrade() {
                                popover.popdown();
                            }
                            show_profile_history(
                                &window_for_history,
                                &manager_for_history,
                                &list_for_history,
                                &profile_id,
                                &profile_name,
                                revision,
                                &status_for_history,
                                &workspace_for_history,
                            );
                        });

                        let profile_id = id.clone();
                        let manager_for_sync = manager.clone();
                        let list_for_sync = list.clone();
                        let status_for_sync = status.clone();
                        let window_for_sync = window.clone();
                        let workspace_for_sync = workspace.clone();
                        let popover_for_sync = popover.downgrade();
                        let sync_for_callback = sync.clone();
                        sync.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_sync.upgrade() {
                                popover.popdown();
                            }
                            choose_profile_sync_folder(
                                &window_for_sync,
                                &manager_for_sync,
                                &profile_id,
                                &sync_for_callback,
                                &list_for_sync,
                                &status_for_sync,
                                &workspace_for_sync,
                            );
                        });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let manager_for_delete = manager.clone();
                        let list_for_delete = list.clone();
                        let status_for_delete = status.clone();
                        let window_for_delete = window.clone();
                        let workspace_for_delete = workspace.clone();
                        let popover_for_delete = popover.downgrade();
                        delete.connect_clicked(move |_| {
                            if let Some(popover) = popover_for_delete.upgrade() {
                                popover.popdown();
                            }
                            let manager = manager_for_delete.clone();
                            let list = list_for_delete.clone();
                            let status = status_for_delete.clone();
                            let window = window_for_delete.clone();
                            let workspace = workspace_for_delete.clone();
                            let id = profile_id.clone();
                            let confirmation_title =
                                interpolate(gettext("Delete {name}?"), &[("name", &profile_name)]);
                            confirm_action(
                                &window_for_delete,
                                &confirmation_title,
                                &gettext(
                                    "This removes the profile from Waypoint. Export it first if you may need it later.",
                                ),
                                &gettext("Delete profile"),
                                move || {
                                    submit_profile_change(
                                        &manager,
                                        json!({"type": "delete-profile", "profile_id": id, "expected_revision": revision, "confirmed": true}),
                                        &list,
                                        &status,
                                        &window,
                                        &workspace,
                                        gettext("Deleting profile…"),
                                        None,
                                    );
                                },
                            );
                        });

                        actions.append(&duplicate);
                        actions.append(&assign_scope);
                        if !matches!(&target, ProfileTargetUi::Unassigned) {
                            actions.append(&unassign_scope);
                        }
                        actions.append(&rename);
                        actions.append(&export);
                        actions.append(&export_zip);
                        actions.append(&history);
                        actions.append(&sync);
                        actions.append(&delete);
                        popover.set_child(Some(&actions));
                        let action_menu = gtk::MenuButton::new();
                        action_menu.set_child(Some(&Label::new(Some("⋯"))));
                        let action_menu_accessible_name =
                            interpolate(gettext("Actions for {name}"), &[("name", &name)]);
                        action_menu.update_property(&[gtk::accessible::Property::Label(
                            &action_menu_accessible_name,
                        )]);
                        action_menu.set_tooltip_text(Some(&action_menu_accessible_name));
                        action_menu.set_popover(Some(&popover));
                        row.append(&action_menu);
                        row.set_tooltip_text(Some(&name));
                        row.add_css_class("card");
                        row.add_css_class("waypoint-card");
                        if is_active {
                            row.add_css_class("waypoint-card-active");
                        }
                        row.set_margin_top(3);
                        row.set_margin_bottom(3);
                        list.append(&row);
                    }
                    let no_results = Label::builder()
                        .label(gettext(
                            "No profiles match this search. Clear the search to see all profiles.",
                        ))
                        .xalign(0.0)
                        .wrap(true)
                        .build();
                    no_results.set_visible(false);
                    list.append(&no_results);
                    apply_profiles_filter(&list);
                }
                Err(error) => status.set_text(&error),
            }
        },
    );
}

fn find_profiles_search_query(list: &GtkBox) -> String {
    let mut ancestor = list.parent();
    while let Some(widget) = ancestor {
        if let Ok(content) = widget.clone().downcast::<GtkBox>() {
            let mut child = content.first_child();
            while let Some(item) = child {
                child = item.next_sibling();
                if let Ok(entry) = item.downcast::<Entry>() {
                    return entry.text().to_string();
                }
            }
        }
        ancestor = widget.parent();
    }
    String::new()
}

fn apply_profiles_filter(list: &GtkBox) {
    let query = find_profiles_search_query(list).trim().to_lowercase();

    let mut visible_count = 0_usize;
    let mut child = list.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        if let Ok(row) = widget.clone().downcast::<adw::WrapBox>() {
            let name = widget.tooltip_text().unwrap_or_default().to_string();
            let matches = query.is_empty() || name.to_lowercase().contains(&query);
            row.set_visible(matches);
            if matches {
                visible_count += 1;
            }
        } else if let Ok(message) = widget.downcast::<Label>() {
            message.set_visible(!query.is_empty() && visible_count == 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_profiles_filter_hides_non_matching_wrap_box_rows() {
        adw::init().expect("GTK display");
        let content = GtkBox::new(Orientation::Vertical, 8);
        let search = Entry::new();
        let list = GtkBox::new(Orientation::Vertical, 8);
        let scrolled = ScrolledWindow::builder().child(&list).build();
        content.append(&search);
        content.append(&scrolled);

        let alpha = responsive_row();
        alpha.set_tooltip_text(Some("Alpha Profile"));
        let beta = responsive_row();
        beta.set_tooltip_text(Some("Beta Profile"));
        let empty = Label::new(Some("none"));
        empty.set_visible(false);
        list.append(&alpha);
        list.append(&beta);
        list.append(&empty);

        search.set_text("alpha");
        apply_profiles_filter(&list);
        assert!(alpha.is_visible());
        assert!(!beta.is_visible());
        assert!(!empty.is_visible());

        search.set_text("gamma");
        apply_profiles_filter(&list);
        assert!(!alpha.is_visible());
        assert!(!beta.is_visible());
        assert!(empty.is_visible());

        search.set_text("");
        apply_profiles_filter(&list);
        assert!(alpha.is_visible());
        assert!(beta.is_visible());
        assert!(!empty.is_visible());
    }
}
