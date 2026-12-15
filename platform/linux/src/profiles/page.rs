use super::*;

pub(crate) fn add_profiles_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    workspace: WorkspaceContext,
) {
    let content = page_content(
        gettext("Profiles"),
        gettext("Manage isolated mod presets for your games."),
    );
    let status = Label::builder().wrap(true).xalign(0.0).build();
    status.add_css_class("dimmed");
    status.add_css_class("caption");
    let list = GtkBox::new(Orientation::Vertical, 8);
    let search = Entry::builder()
        .placeholder_text(gettext("Search profiles"))
        .build();
    search.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Search profiles",
    ))]);
    let list_for_search = list.clone();
    search.connect_changed(move |_| apply_profiles_filter(&list_for_search));
    let create = Button::with_label(&gettext("Create"));
    create.add_css_class("suggested-action");
    create.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Create a new profile",
    ))]);
    let import_code = Button::with_label(&gettext("Import Share Code…"));
    let import_file = Button::with_label(&gettext("Import File…"));
    let refresh = Button::from_icon_name("view-refresh-symbolic");
    refresh.add_css_class("flat");
    let refresh_label = gettext("Refresh profiles");
    refresh.set_tooltip_text(Some(&refresh_label));
    refresh.update_property(&[gtk::accessible::Property::Label(&refresh_label)]);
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

            let manager_for_code = manager.clone();
            let list_for_code = list.clone();
            let status_for_code = status.clone();
            let window_for_code = window.clone();
            let workspace_for_code = workspace.clone();
            import_code.connect_clicked(move |_| {
                if !list_for_code.is_sensitive() {
                    status_for_code.set_text(&gettext("A profile request is already in progress."));
                    return;
                }
                import_profile_code(
                    &window_for_code,
                    &manager_for_code,
                    &list_for_code,
                    &status_for_code,
                    &workspace_for_code,
                );
            });

            let manager_for_import = manager.clone();
            let list_for_import = list.clone();
            let status_for_import = status.clone();
            let window_for_import = window.clone();
            let workspace_for_import = workspace.clone();
            import_file.connect_clicked(move |_| {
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
            import_code.set_sensitive(false);
            import_file.set_sensitive(false);
            refresh.set_sensitive(false);
        }
    }

    let actions = responsive_row();
    actions.append(&create);
    actions.append(&import_code);
    actions.append(&import_file);
    actions.append(&refresh);
    content.append(&actions);
    content.append(&search);
    content.append(&status);
    let profile_list = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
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
                        append_profile_card(&manager, &list, &status, &window, &workspace, profile);
                    }
                    let no_results = Label::builder()
                        .label(gettext("No profiles match this search."))
                        .xalign(0.0)
                        .wrap(true)
                        .build();
                    no_results.add_css_class("dimmed");
                    no_results.set_visible(false);
                    list.append(&no_results);
                    apply_profiles_filter(&list);
                }
                Err(error) => status.set_text(&error),
            }
        },
    );
}

fn append_profile_card(
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
    workspace: &WorkspaceContext,
    profile: &Value,
) {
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
    let target_display_name = profile.get("target_display_name").and_then(Value::as_str);
    let target_label = target.label(target_display_name);

    let row = responsive_row();
    row.add_css_class("card");
    row.add_css_class("waypoint-game-card");
    if is_active {
        row.add_css_class("waypoint-card-active");
    }
    row.set_tooltip_text(Some(&name));

    let info_box = GtkBox::new(Orientation::Vertical, 4);
    info_box.set_hexpand(true);
    let header_line = GtkBox::new(Orientation::Horizontal, 8);
    let name_label = Label::builder()
        .label(&name)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    name_label.add_css_class("heading");
    header_line.append(&name_label);
    if is_active {
        let active_pill = Label::new(Some(&gettext("Active")));
        active_pill.add_css_class("waypoint-badge");
        active_pill.set_valign(gtk::Align::Center);
        header_line.append(&active_pill);
    }
    info_box.append(&header_line);

    let meta_text = interpolate(
        ngettext(
            "{target} · {enabled}/{installed} mod · rev {revision}",
            "{target} · {enabled}/{installed} mods · rev {revision}",
            plural_count_u64(installed_count),
        ),
        &[
            ("target", &target_label),
            ("enabled", &enabled_count.to_string()),
            ("installed", &installed_count.to_string()),
            ("revision", &revision.to_string()),
        ],
    );
    let meta_label = Label::builder()
        .label(meta_text)
        .xalign(0.0)
        .wrap(true)
        .build();
    meta_label.add_css_class("dimmed");
    meta_label.add_css_class("caption");
    info_box.append(&meta_label);
    row.append(&info_box);

    let controls = GtkBox::new(Orientation::Horizontal, 6);
    controls.set_valign(gtk::Align::Center);
    if !is_active {
        let use_btn = Button::with_label(&gettext("Use"));
        use_btn.add_css_class("suggested-action");
        let select_accessible = interpolate(gettext("Use profile: {name}"), &[("name", &name)]);
        use_btn.update_property(&[gtk::accessible::Property::Label(&select_accessible)]);
        let manager_for_select = manager.clone();
        let list_for_select = list.clone();
        let status_for_select = status.clone();
        let window_for_select = window.clone();
        let workspace_for_select = workspace.clone();
        let profile_id_for_select = id.clone();
        use_btn.connect_clicked(move |_| {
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
        controls.append(&use_btn);
    }

    let copy_code = Button::from_icon_name("edit-copy-symbolic");
    copy_code.add_css_class("flat");
    let copy_label = interpolate(gettext("Copy share code for {name}"), &[("name", &name)]);
    copy_code.set_tooltip_text(Some(&copy_label));
    copy_code.update_property(&[gtk::accessible::Property::Label(&copy_label)]);
    let manager_for_copy = manager.clone();
    let status_for_copy = status.clone();
    let id_for_copy = id.clone();
    copy_code.connect_clicked(move |_| {
        copy_profile_share_code(&manager_for_copy, &id_for_copy, &status_for_copy);
    });
    controls.append(&copy_code);

    let popover = gtk::Popover::new();
    let actions = GtkBox::new(Orientation::Vertical, 4);

    let share_code_item = Button::with_label(&gettext("Copy Share Code"));
    share_code_item.add_css_class("flat");
    let manager_for_share = manager.clone();
    let status_for_share = status.clone();
    let id_for_share = id.clone();
    let popover_for_share = popover.downgrade();
    share_code_item.connect_clicked(move |_| {
        if let Some(popover) = popover_for_share.upgrade() {
            popover.popdown();
        }
        copy_profile_share_code(&manager_for_share, &id_for_share, &status_for_share);
    });

    let duplicate = Button::with_label(&gettext("Duplicate"));
    duplicate.add_css_class("flat");
    let assign_scope = Button::with_label(&gettext("Move to selected installation…"));
    assign_scope.add_css_class("flat");
    let unassign_scope = Button::with_label(&gettext("Move to Unassigned…"));
    unassign_scope.add_css_class("flat");
    let rename = Button::with_label(&gettext("Rename"));
    rename.add_css_class("flat");
    let export = Button::with_label(&gettext("Export JSON…"));
    export.add_css_class("flat");
    let export_zip = Button::with_label(&gettext("Export portable ZIP…"));
    export_zip.add_css_class("flat");
    let history = Button::with_label(&gettext("History"));
    history.add_css_class("flat");
    let sync = Button::with_label(&gettext("Sync with folder…"));
    sync.add_css_class("flat");
    let delete = Button::with_label(&gettext("Delete"));
    delete.add_css_class("destructive-action");

    {
        let profile_id = id.clone();
        let profile_name = name.clone();
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let popover = popover.downgrade();
        duplicate.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            let manager = manager.clone();
            let list = list.clone();
            let status = status.clone();
            let window_for_submit = window.clone();
            let workspace = workspace.clone();
            let source_id = profile_id.clone();
            ask_profile_name(
                &window,
                &gettext("Duplicate profile"),
                &interpolate(gettext("{name} Copy"), &[("name", &profile_name)]),
                &gettext("Duplicate"),
                move |new_name| {
                    submit_profile_change(
                        &manager,
                        json!({"type": "clone-profile", "source_id": source_id, "name": new_name}),
                        &list,
                        &status,
                        &window_for_submit,
                        &workspace,
                        gettext("Duplicating profile…"),
                        None,
                    );
                },
            );
        });
    }

    {
        let profile_id = id.clone();
        let profile_name = name.clone();
        let current_target = target.clone();
        let current_target_display_name = target_display_name.map(str::to_owned);
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let popover = popover.downgrade();
        assign_scope.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            change_profile_scope(
                &window,
                &manager,
                &profile_id,
                &profile_name,
                revision,
                &current_target,
                current_target_display_name.as_deref(),
                &list,
                &status,
                &workspace,
            );
        });
    }

    if !matches!(&target, ProfileTargetUi::Unassigned) {
        let profile_id = id.clone();
        let profile_name = name.clone();
        let current_target = target.clone();
        let current_target_display_name = target_display_name.map(str::to_owned);
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let popover = popover.downgrade();
        unassign_scope.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            confirm_profile_scope_change(
                &window,
                &manager,
                &profile_id,
                &profile_name,
                revision,
                &current_target,
                current_target_display_name.as_deref(),
                ProfileTargetUi::Unassigned,
                None,
                &list,
                &status,
                &workspace,
            );
        });
    }

    {
        let profile_id = id.clone();
        let old_name = name.clone();
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let popover = popover.downgrade();
        rename.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            let manager = manager.clone();
            let list = list.clone();
            let status = status.clone();
            let window_for_submit = window.clone();
            let workspace = workspace.clone();
            let id = profile_id.clone();
            ask_profile_name(
                &window,
                &gettext("Rename profile"),
                &old_name,
                &gettext("Save"),
                move |new_name| {
                    submit_profile_change(
                        &manager,
                        json!({
                            "type": "rename-profile",
                            "profile_id": id,
                            "name": new_name,
                            "expected_revision": revision
                        }),
                        &list,
                        &status,
                        &window_for_submit,
                        &workspace,
                        gettext("Saving profile name…"),
                        None,
                    );
                },
            );
        });
    }

    {
        let profile_id = id.clone();
        let profile_name = name.clone();
        let manager = manager.clone();
        let status = status.clone();
        let window = window.clone();
        let popover = popover.downgrade();
        export.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            export_profile(&window, &manager, &profile_id, &profile_name, &status);
        });
    }

    {
        let profile_id = id.clone();
        let manager = manager.clone();
        let status = status.clone();
        let window = window.clone();
        let popover = popover.downgrade();
        export_zip.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            choose_bundle_packages(&window, &manager, &profile_id, revision, &status);
        });
    }

    {
        let profile_id = id.clone();
        let profile_name = name.clone();
        let manager = manager.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let list = list.clone();
        let popover = popover.downgrade();
        history.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            show_profile_history(
                &window,
                &manager,
                &list,
                &profile_id,
                &profile_name,
                revision,
                &status,
                &workspace,
            );
        });
    }

    {
        let profile_id = id.clone();
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let popover = popover.downgrade();
        let sync_for_callback = sync.clone();
        sync.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            choose_profile_sync_folder(
                &window,
                &manager,
                &profile_id,
                &sync_for_callback,
                &list,
                &status,
                &workspace,
            );
        });
    }

    {
        let profile_id = id;
        let profile_name = name.clone();
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let window = window.clone();
        let workspace = workspace.clone();
        let popover = popover.downgrade();
        delete.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            let manager = manager.clone();
            let list = list.clone();
            let status = status.clone();
            let window_for_confirm = window.clone();
            let workspace = workspace.clone();
            let id = profile_id.clone();
            let confirmation_title =
                interpolate(gettext("Delete {name}?"), &[("name", &profile_name)]);
            confirm_action(
                &window,
                &confirmation_title,
                &gettext("This removes the profile from Waypoint. Export it first if needed."),
                &gettext("Delete profile"),
                move || {
                    submit_profile_change(
                        &manager,
                        json!({
                            "type": "delete-profile",
                            "profile_id": id,
                            "expected_revision": revision,
                            "confirmed": true
                        }),
                        &list,
                        &status,
                        &window_for_confirm,
                        &workspace,
                        gettext("Deleting profile…"),
                        None,
                    );
                },
            );
        });
    }

    actions.append(&share_code_item);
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

    let action_menu = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .popover(&popover)
        .build();
    action_menu.add_css_class("flat");
    let action_menu_accessible_name =
        interpolate(gettext("Actions for {name}"), &[("name", &name)]);
    action_menu.update_property(&[gtk::accessible::Property::Label(
        &action_menu_accessible_name,
    )]);
    action_menu.set_tooltip_text(Some(&action_menu_accessible_name));
    controls.append(&action_menu);
    row.append(&controls);
    list.append(&row);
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
pub(crate) fn assert_profiles_filter_hides_non_matching_wrap_box_rows() {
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
