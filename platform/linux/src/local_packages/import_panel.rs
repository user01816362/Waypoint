use super::*;

pub(crate) fn add_local_packages_section(
    content: &GtkBox,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    stack: &adw::ViewStack,
) {
    let group = GtkBox::new(Orientation::Vertical, 10);
    group.add_css_class("card");

    let heading = Label::builder()
        .label(gettext("Installed mods"))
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

    let profile_label = Label::builder()
        .label(gettext("Loading active profile…"))
        .xalign(0.0)
        .build();
    group.append(&profile_label);

    let actions = crate::responsive_row();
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
    let drop_box = GtkBox::new(Orientation::Vertical, 8);
    drop_box.set_margin_top(12);
    drop_box.set_margin_bottom(12);
    drop_box.set_margin_start(16);
    drop_box.set_margin_end(16);
    drop_box.append(&explanation);
    drop_box.append(&import);
    let frame = gtk::Frame::new(None);
    frame.set_child(Some(&drop_box));
    group.append(&frame);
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
