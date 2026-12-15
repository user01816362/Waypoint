use super::*;

pub(super) fn append_profile_mod_row(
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
    let unknown = gettext("Unknown");
    let source = item.get("source").cloned().unwrap_or(Value::Null);
    let (source_badge, source_description, local_sha256) =
        match source.get("kind").and_then(Value::as_str) {
            Some("local") => {
                let filename = source
                    .get("original_filename")
                    .and_then(Value::as_str)
                    .unwrap_or(&unknown);
                let sha256 = source
                    .get("sha256")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                (
                    gettext("Local"),
                    interpolate(
                        gettext("Local package · {filename}"),
                        &[("filename", filename)],
                    ),
                    sha256,
                )
            }
            Some("catalog") => {
                let catalog = source
                    .get("catalog_id")
                    .and_then(Value::as_str)
                    .unwrap_or(&unknown);
                (
                    catalog.to_owned(),
                    interpolate(
                        gettext("Catalog package · {catalog}"),
                        &[("catalog", catalog)],
                    ),
                    None,
                )
            }
            _ => (unknown.clone(), gettext("Unknown package source"), None),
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
        .unwrap_or_default()
        .to_owned();
    let ignored = item
        .get("ignored_version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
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
    let (update_description, update_candidate) = update_candidate_display(item, profile);

    let card = GtkBox::new(Orientation::Vertical, 6);
    card.add_css_class("card");
    card.add_css_class("waypoint-card");

    let top = GtkBox::new(Orientation::Horizontal, 10);
    top.set_hexpand(true);

    let enabled_toggle = Switch::new();
    enabled_toggle.set_active(enabled);
    enabled_toggle.set_valign(gtk::Align::Center);
    enabled_toggle.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Enable {package_id} in this profile"),
        &[("package_id", &package_id)],
    ))]);
    top.append(&enabled_toggle);

    let summary = adw::WrapBox::builder()
        .orientation(Orientation::Horizontal)
        .child_spacing(6)
        .line_spacing(4)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    let title = Label::builder()
        .label(&package_id)
        .wrap(true)
        .xalign(0.0)
        .build();
    title.add_css_class("heading");
    summary.append(&title);

    let version_pill = Label::new(Some(&version));
    version_pill.add_css_class("waypoint-pill");
    version_pill.set_valign(gtk::Align::Center);
    summary.append(&version_pill);

    let source_pill = Label::new(Some(&source_badge));
    source_pill.add_css_class("waypoint-pill");
    source_pill.add_css_class("dimmed");
    source_pill.set_valign(gtk::Align::Center);
    summary.append(&source_pill);

    if !pin.is_empty() {
        let pin_pill = Label::new(Some(&interpolate(
            gettext("Pinned {version}"),
            &[("version", &pin)],
        )));
        pin_pill.add_css_class("waypoint-pill");
        pin_pill.set_valign(gtk::Align::Center);
        summary.append(&pin_pill);
    }
    if !ignored.is_empty() {
        let ignore_pill = Label::new(Some(&interpolate(
            gettext("Ignored {version}"),
            &[("version", &ignored)],
        )));
        ignore_pill.add_css_class("waypoint-pill");
        ignore_pill.set_valign(gtk::Align::Center);
        summary.append(&ignore_pill);
    }
    top.append(&summary);

    if let Some(candidate) = update_candidate.clone() {
        let update_button = Button::with_label(&gettext("Update"));
        update_button.add_css_class("suggested-action");
        update_button.set_valign(gtk::Align::Center);
        let update_accessible_name = interpolate(
            gettext("Update {package_id} from {current} to {candidate}"),
            &[
                ("package_id", &package_id),
                ("current", &candidate.current_version),
                ("candidate", &candidate.candidate_version),
            ],
        );
        update_button.update_property(&[gtk::accessible::Property::Label(&update_accessible_name)]);
        update_button.set_tooltip_text(Some(&update_description));
        let update_page = page.clone();
        update_button.connect_clicked(move |_| {
            update_page.review_updates(vec![candidate.clone()]);
        });
        top.append(&update_button);
    }

    let popover = gtk::Popover::new();
    let menu_box = GtkBox::new(Orientation::Vertical, 4);

    let details_button = Button::with_label(&gettext("Package details"));
    details_button.add_css_class("flat");
    let popover_for_details = popover.downgrade();
    let details_package_id = package_id.clone();
    let details_version = version.clone();
    let details_source = source_description.clone();
    let details_sha256 = local_sha256.clone();
    let details_dependencies = dependencies.clone();
    let details_order = order.clone();
    let details_pin = pin.clone();
    let details_ignored = ignored.clone();
    let details_update = update_description.clone();
    details_button.connect_clicked(move |button| {
        if let Some(popover) = popover_for_details.upgrade() {
            popover.popdown();
        }
        let Some(parent) = button.root().and_downcast::<ApplicationWindow>() else {
            return;
        };
        show_mod_details(
            &parent,
            &details_package_id,
            &details_version,
            &details_source,
            details_sha256.as_deref(),
            &details_dependencies,
            &details_order,
            &details_pin,
            &details_ignored,
            &details_update,
        );
    });
    menu_box.append(&details_button);

    let pin_button = Button::with_label(&gettext("Pin version…"));
    pin_button.add_css_class("flat");
    let popover_for_pin = popover.downgrade();
    let page_for_pin = page.clone();
    let id_for_pin = package_id.clone();
    let initial_pin = if pin.is_empty() {
        version.clone()
    } else {
        pin.clone()
    };
    pin_button.connect_clicked(move |button| {
        if let Some(popover) = popover_for_pin.upgrade() {
            popover.popdown();
        }
        let Some(parent) = button.root().and_downcast::<ApplicationWindow>() else {
            return;
        };
        let page = page_for_pin.clone();
        let id = id_for_pin.clone();
        ask_version_policy(
            &parent,
            &gettext("Pin package version"),
            &gettext("Pinned version"),
            &initial_pin,
            &gettext("Save pin"),
            move |version| {
                let Some(profile) = page.active_profile.borrow().clone() else {
                    return;
                };
                page.mutate(
                    json!({
                        "type": "set-profile-mod-pin",
                        "profile_id": profile.id,
                        "package_id": id,
                        "version": version,
                        "expected_revision": profile.revision
                    }),
                    gettext("Saving version pin…"),
                    gettext("Version pin saved."),
                );
            },
        );
    });
    menu_box.append(&pin_button);

    if !pin.is_empty() {
        let clear_pin = Button::with_label(&gettext("Clear pin"));
        clear_pin.add_css_class("flat");
        let popover_for_clear_pin = popover.downgrade();
        let page_for_clear_pin = page.clone();
        let id_for_clear_pin = package_id.clone();
        clear_pin.connect_clicked(move |_| {
            if let Some(popover) = popover_for_clear_pin.upgrade() {
                popover.popdown();
            }
            let Some(profile) = page_for_clear_pin.active_profile.borrow().clone() else {
                return;
            };
            page_for_clear_pin.mutate(
                json!({
                    "type": "set-profile-mod-pin",
                    "profile_id": profile.id,
                    "package_id": id_for_clear_pin,
                    "version": null,
                    "expected_revision": profile.revision
                }),
                gettext("Clearing version pin…"),
                gettext("Version pin cleared."),
            );
        });
        menu_box.append(&clear_pin);
    }

    let ignore_button = Button::with_label(&gettext("Ignore version…"));
    ignore_button.add_css_class("flat");
    let popover_for_ignore = popover.downgrade();
    let page_for_ignore = page.clone();
    let id_for_ignore = package_id.clone();
    let initial_ignore = if !ignored.is_empty() {
        ignored.clone()
    } else if let Some(candidate) = &update_candidate {
        candidate.candidate_version.clone()
    } else {
        version.clone()
    };
    ignore_button.connect_clicked(move |button| {
        if let Some(popover) = popover_for_ignore.upgrade() {
            popover.popdown();
        }
        let Some(parent) = button.root().and_downcast::<ApplicationWindow>() else {
            return;
        };
        let page = page_for_ignore.clone();
        let id = id_for_ignore.clone();
        ask_version_policy(
            &parent,
            &gettext("Ignore package version"),
            &gettext("Ignored version"),
            &initial_ignore,
            &gettext("Save ignore"),
            move |version| {
                let Some(profile) = page.active_profile.borrow().clone() else {
                    return;
                };
                page.mutate(
                    json!({
                        "type": "set-profile-mod-ignore",
                        "profile_id": profile.id,
                        "package_id": id,
                        "version": version,
                        "expected_revision": profile.revision
                    }),
                    gettext("Saving ignored version…"),
                    gettext("Ignored version saved."),
                );
            },
        );
    });
    menu_box.append(&ignore_button);

    if !ignored.is_empty() {
        let clear_ignore = Button::with_label(&gettext("Clear ignore"));
        clear_ignore.add_css_class("flat");
        let popover_for_clear_ignore = popover.downgrade();
        let page_for_clear_ignore = page.clone();
        let id_for_clear_ignore = package_id.clone();
        clear_ignore.connect_clicked(move |_| {
            if let Some(popover) = popover_for_clear_ignore.upgrade() {
                popover.popdown();
            }
            let Some(profile) = page_for_clear_ignore.active_profile.borrow().clone() else {
                return;
            };
            page_for_clear_ignore.mutate(
                json!({
                    "type": "set-profile-mod-ignore",
                    "profile_id": profile.id,
                    "package_id": id_for_clear_ignore,
                    "version": null,
                    "expected_revision": profile.revision
                }),
                gettext("Clearing ignored version…"),
                gettext("Ignored version cleared."),
            );
        });
        menu_box.append(&clear_ignore);
    }

    let remove = Button::with_label(&gettext("Remove from profile"));
    remove.add_css_class("destructive-action");
    let popover_for_remove = popover.downgrade();
    let page_for_remove = page.clone();
    let id_for_remove = package_id.clone();
    remove.connect_clicked(move |button| {
        if let Some(popover) = popover_for_remove.upgrade() {
            popover.popdown();
        }
        let Some(parent) = button.root().and_downcast::<ApplicationWindow>() else {
            return;
        };
        let Some(profile) = page_for_remove.active_profile.borrow().clone() else {
            return;
        };
        let details = interpolate(
            gettext("Remove {package_id} from this profile? This removes the profile entry. Waypoint retains local package data so profile history can restore it."),
            &[("package_id", &id_for_remove)],
        );
        let command = json!({
            "type": "remove-profile-mod",
            "profile_id": profile.id,
            "package_id": id_for_remove,
            "expected_revision": profile.revision,
            "confirmed": true
        });
        let page_for_remove = page_for_remove.clone();
        confirm_action(
            &parent,
            &gettext("Remove package from profile?"),
            &details,
            &gettext("Remove package"),
            move || {
                page_for_remove.mutate(
                    command,
                    gettext("Removing profile package…"),
                    gettext("Package removed from profile."),
                );
            },
        );
    });
    menu_box.append(&remove);
    popover.set_child(Some(&menu_box));

    let action_menu = gtk::MenuButton::new();
    action_menu.set_child(Some(&Label::new(Some("⋯"))));
    action_menu.set_valign(gtk::Align::Center);
    let menu_accessible_name = interpolate(gettext("Actions for {name}"), &[("name", &package_id)]);
    action_menu.update_property(&[gtk::accessible::Property::Label(&menu_accessible_name)]);
    action_menu.set_tooltip_text(Some(&menu_accessible_name));
    action_menu.set_popover(Some(&popover));
    top.append(&action_menu);

    card.append(&top);

    if let Some(candidate) = &update_candidate {
        let update_hint = Label::builder()
            .label(interpolate(
                gettext("Update available: {current} → {candidate}"),
                &[
                    ("current", &candidate.current_version),
                    ("candidate", &candidate.candidate_version),
                ],
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        update_hint.add_css_class("dimmed");
        card.append(&update_hint);
    }

    let enabled_state = Rc::new(Cell::new(enabled));
    let search_terms = format!(
        "{} {} {}",
        package_id,
        version,
        serde_json::to_string(&source).unwrap_or_default()
    )
    .to_lowercase();
    page.updates.search_rows.borrow_mut().push(SearchableRow {
        card: card.clone(),
        terms: search_terms,
        enabled: Rc::clone(&enabled_state),
    });
    rows.append(&card);

    let suppress_toggle = Rc::new(Cell::new(false));
    let page_for_enabled = page.clone();
    let id_for_enabled = package_id;
    enabled_toggle.connect_state_set(move |switch, requested| {
        if suppress_toggle.get() {
            return gtk::glib::Propagation::Proceed;
        }
        page_for_enabled.toggle_enabled(
            id_for_enabled.clone(),
            requested,
            switch.clone(),
            Rc::clone(&suppress_toggle),
            Rc::clone(&enabled_state),
        );
        gtk::glib::Propagation::Stop
    });

    update_candidate
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK modal dialog builder receives individual display fields"
)]
fn show_mod_details(
    parent: &ApplicationWindow,
    package_id: &str,
    version: &str,
    source_description: &str,
    local_sha256: Option<&str>,
    dependencies: &str,
    order: &str,
    pin: &str,
    ignored: &str,
    update_description: &str,
) {
    let window = gtk::Window::builder()
        .title(gettext("Package details"))
        .transient_for(parent)
        .modal(true)
        .default_width(540)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);

    let heading = Label::builder()
        .label(interpolate(
            gettext("{package_id} · version {version}"),
            &[("package_id", package_id), ("version", version)],
        ))
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    heading.add_css_class("title-3");
    content.append(&heading);

    let metadata = Label::builder()
        .label(interpolate(
            gettext("{source} · Dependencies: {dependencies} · {order}"),
            &[
                ("source", source_description),
                ("dependencies", dependencies),
                ("order", order),
            ],
        ))
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    content.append(&metadata);

    if let Some(sha256) = local_sha256 {
        let digest_label = Label::builder()
            .label(interpolate(
                gettext("SHA-256: {sha256}"),
                &[("sha256", sha256)],
            ))
            .wrap(true)
            .selectable(true)
            .xalign(0.0)
            .build();
        digest_label.add_css_class("dimmed");
        content.append(&digest_label);
    }

    if !pin.is_empty() {
        let pin_label = Label::builder()
            .label(interpolate(
                gettext("Pinned {version}"),
                &[("version", pin)],
            ))
            .wrap(true)
            .selectable(true)
            .xalign(0.0)
            .build();
        content.append(&pin_label);
    }
    if !ignored.is_empty() {
        let ignored_label = Label::builder()
            .label(interpolate(
                gettext("Ignored {version}"),
                &[("version", ignored)],
            ))
            .wrap(true)
            .selectable(true)
            .xalign(0.0)
            .build();
        content.append(&ignored_label);
    }

    let update_label = Label::builder()
        .label(update_description)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    update_label.add_css_class("dimmed");
    content.append(&update_label);

    let close = Button::with_label(&gettext("Close"));
    close.set_halign(gtk::Align::End);
    let weak_window = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = weak_window.upgrade() {
            window.close();
        }
    });
    content.append(&close);

    window.set_child(Some(&content));
    window.present();
}

fn ask_version_policy(
    parent: &ApplicationWindow,
    title: &str,
    placeholder: &str,
    initial: &str,
    action: &str,
    submit: impl FnOnce(String) + 'static,
) {
    let entry = Entry::builder()
        .text(initial)
        .placeholder_text(placeholder)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(placeholder)]);
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    let buttons = crate::responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    let accept = Button::with_label(action);
    accept.add_css_class("suggested-action");
    accept.set_sensitive(!entry.text().trim().is_empty());
    buttons.append(&cancel);
    buttons.append(&accept);
    content.append(&entry);
    content.append(&buttons);
    dialog.set_child(Some(&content));

    let accept_for_changed = accept.clone();
    entry.connect_changed(move |entry| {
        accept_for_changed.set_sensitive(!entry.text().trim().is_empty());
    });
    let accept_for_activate = accept.clone();
    entry.connect_activate(move |_| accept_for_activate.emit_clicked());

    let submit = Rc::new(RefCell::new(Some(submit)));
    let submit_for_accept = Rc::clone(&submit);
    let entry_for_accept = entry.clone();
    let dialog_for_accept = dialog.clone();
    accept.connect_clicked(move |_| {
        let version = entry_for_accept.text().trim().to_owned();
        if version.is_empty() {
            return;
        }
        if let Some(submit) = submit_for_accept.borrow_mut().take() {
            submit(version);
        }
        dialog_for_accept.close();
    });
    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_for_cancel.close());
    dialog.present();
    entry.grab_focus();
}
