use super::*;

pub(super) fn render_mod_list(ws: &ModWorkspace) {
    clear_rows(&ws.rows);
    ws.rendered_rows.borrow_mut().clear();

    let mut items = ws.mods.borrow().clone();
    if items.is_empty() {
        if ws.active_profile.borrow().is_some() {
            let empty_card = GtkBox::new(Orientation::Vertical, 8);
            empty_card.add_css_class("card");
            empty_card.add_css_class("waypoint-card");
            let title = Label::builder()
                .label(gettext("No mods in this preset yet"))
                .xalign(0.0)
                .build();
            title.add_css_class("heading");
            let hint = Label::builder()
                .label(gettext(
                    "Drop a ZIP, DLL, dylib, or SO file here, click Import…, or browse a catalog.",
                ))
                .wrap(true)
                .xalign(0.0)
                .build();
            hint.add_css_class("dimmed");
            empty_card.append(&title);
            empty_card.append(&hint);
            ws.rows.append(&empty_card);
        }
        ws.search_empty.set_visible(false);
        return;
    }

    let sort_mode = ws.sort.selected();
    items.sort_by(|left, right| match sort_mode {
        1 => left
            .package_id
            .to_lowercase()
            .cmp(&right.package_id.to_lowercase()),
        2 => right
            .enabled
            .cmp(&left.enabled)
            .then_with(|| left.package_id.cmp(&right.package_id)),
        3 => left
            .update_candidate
            .is_none()
            .cmp(&right.update_candidate.is_none())
            .then_with(|| left.package_id.cmp(&right.package_id)),
        4 => Reverse(left.conflict_count)
            .cmp(&Reverse(right.conflict_count))
            .then_with(|| left.package_id.cmp(&right.package_id)),
        _ => left
            .load_order_index
            .unwrap_or(usize::MAX)
            .cmp(&right.load_order_index.unwrap_or(usize::MAX))
            .then_with(|| left.package_id.cmp(&right.package_id)),
    });

    let load_order_len = ws.load_order.borrow().len();
    let health = ws.health.borrow().clone();
    let is_load_order_sort = sort_mode == 0;
    for item in &items {
        append_compact_mod_row(ws, item, load_order_len, &health, is_load_order_sort);
    }
    ws.apply_search_filter();
}

fn append_compact_mod_row(
    ws: &ModWorkspace,
    item: &ModItemData,
    load_order_len: usize,
    health: &HealthSnapshot,
    is_load_order_sort: bool,
) {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.add_css_class("card");
    row.add_css_class("waypoint-mod-row");
    row.set_hexpand(true);
    if ws.inspected_id.borrow().as_deref() == Some(item.package_id.as_str()) {
        row.add_css_class("waypoint-card-active");
    }

    // 0. Drag handle gated to Load Order sort with empty search and All filter
    let dnd = if is_load_order_sort {
        item.load_order_index.map(|target_index| {
            let drag_handle = gtk::Image::from_icon_name("list-drag-handle-symbolic");
            drag_handle.add_css_class("dimmed");
            drag_handle.set_valign(gtk::Align::Center);
            drag_handle.set_tooltip_text(Some(&gettext("Drag to reorder load order")));
            let handles = load_order::attach_load_order_dnd(
                ws,
                &row,
                &drag_handle,
                &item.package_id,
                target_index,
                ws.can_reorder_load_order(),
            );
            row.append(&drag_handle);
            handles
        })
    } else {
        None
    };

    // 1. Leading checkbox strictly for multi-select bulk actions
    let checkbox = CheckButton::new();
    checkbox.set_valign(gtk::Align::Center);
    checkbox.set_active(ws.selected_ids.borrow().contains(&item.package_id));
    let select_label = interpolate(
        gettext("Select {package_id}"),
        &[("package_id", &item.package_id)],
    );
    checkbox.update_property(&[gtk::accessible::Property::Label(&select_label)]);
    let ws_for_check = ws.clone();
    let pkg_for_check = item.package_id.clone();
    checkbox.connect_toggled(move |check| {
        let mut selected = ws_for_check.selected_ids.borrow_mut();
        if check.is_active() {
            selected.insert(pkg_for_check.clone());
        } else {
            selected.remove(&pkg_for_check);
        }
        drop(selected);
        ws_for_check.update_bulk_bar();
    });
    row.append(&checkbox);

    // 2. Clickable 2-line center
    let center_box = GtkBox::new(Orientation::Vertical, 2);
    center_box.set_hexpand(true);
    let title = Label::builder()
        .label(&item.package_id)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    title.add_css_class("heading");
    center_box.append(&title);

    let (subtitle_text, subtitle_css_name) = build_mod_subtitle(item, health);
    let subtitle = Label::builder()
        .label(&subtitle_text)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    subtitle.add_css_class("caption");
    subtitle.add_css_class(subtitle_css_name);
    center_box.append(&subtitle);

    let inspect_trigger = Button::builder()
        .has_frame(false)
        .hexpand(true)
        .child(&center_box)
        .build();
    let inspect_accessible = interpolate(
        gettext("Inspect {package_id}"),
        &[("package_id", &item.package_id)],
    );
    inspect_trigger.update_property(&[gtk::accessible::Property::Label(&inspect_accessible)]);
    let ws_for_inspect = ws.clone();
    let pkg_for_inspect = item.package_id.clone();
    inspect_trigger.connect_clicked(move |_| {
        ws_for_inspect.inspect_package(&pkg_for_inspect);
    });
    row.append(&inspect_trigger);

    // 3. Tabular Version + Tiny Icon Indicators + Update pill (when outdated)
    let meta_box = GtkBox::new(Orientation::Horizontal, 6);
    meta_box.set_valign(gtk::Align::Center);

    let version_label = Label::new(Some(&item.version));
    version_label.add_css_class("dimmed");
    version_label.add_css_class("caption");
    version_label.add_css_class("monospace");
    meta_box.append(&version_label);

    if !item.pinned_version.is_empty() {
        let icon = gtk::Image::from_icon_name("view-pin-symbolic");
        icon.set_pixel_size(14);
        icon.set_tooltip_text(Some(&interpolate(
            gettext("Pinned to {version}"),
            &[("version", &item.pinned_version)],
        )));
        meta_box.append(&icon);
    }
    if !item.ignored_version.is_empty() {
        let icon = gtk::Image::from_icon_name("notifications-disabled-symbolic");
        icon.set_pixel_size(14);
        icon.set_tooltip_text(Some(&interpolate(
            gettext("Ignoring updates for {version}"),
            &[("version", &item.ignored_version)],
        )));
        meta_box.append(&icon);
    }
    if item.conflict_count > 0 {
        let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
        icon.set_pixel_size(14);
        icon.add_css_class("warning");
        icon.set_tooltip_text(Some(&interpolate(
            ngettext(
                "{count} file conflict",
                "{count} file conflicts",
                crate::plural_count(item.conflict_count),
            ),
            &[("count", &item.conflict_count.to_string())],
        )));
        meta_box.append(&icon);
    }
    if let Some(candidate) = item.update_candidate.clone() {
        let update_button = Button::with_label(&gettext("Update"));
        update_button.add_css_class("suggested-action");
        update_button.add_css_class("pill");
        update_button.set_valign(gtk::Align::Center);
        let update_accessible = interpolate(
            gettext("Update {package_id} from {current} to {candidate}"),
            &[
                ("package_id", &item.package_id),
                ("current", &candidate.current_version),
                ("candidate", &candidate.candidate_version),
            ],
        );
        update_button.update_property(&[gtk::accessible::Property::Label(&update_accessible)]);
        update_button.set_tooltip_text(Some(&item.update_description));
        let ws_for_update = ws.clone();
        update_button.connect_clicked(move |_| {
            ws_for_update.review_updates(vec![candidate.clone()]);
        });
        meta_box.append(&update_button);
    }
    row.append(&meta_box);

    // 4. Trailing Controls: Switch at trailing edge + overflow MenuButton
    let enabled_state = Rc::new(Cell::new(item.enabled));
    let enabled_toggle = Switch::new();
    enabled_toggle.set_active(item.enabled);
    enabled_toggle.set_valign(gtk::Align::Center);
    enabled_toggle.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Enable {package_id}"),
        &[("package_id", &item.package_id)],
    ))]);

    let suppress_toggle = Rc::new(Cell::new(false));
    let ws_for_enabled = ws.clone();
    let id_for_enabled = item.package_id.clone();
    let suppress_for_signal = Rc::clone(&suppress_toggle);
    enabled_toggle.connect_state_set(move |_, requested| {
        if suppress_for_signal.get() {
            return gtk::glib::Propagation::Proceed;
        }
        ws_for_enabled.enqueue_toggle(id_for_enabled.clone(), requested);
        gtk::glib::Propagation::Stop
    });
    row.append(&enabled_toggle);

    let overflow_menu = build_mod_overflow_menu(ws, item, load_order_len);
    row.append(&overflow_menu);

    ws.rendered_rows.borrow_mut().push(RenderedRow {
        widget: row.clone(),
        package_id: item.package_id.clone(),
        terms: item.search_terms.clone(),
        enabled: enabled_state,
        switch: enabled_toggle,
        suppress: suppress_toggle,
        checkbox,
        subtitle_label: subtitle,
        subtitle_css: Rc::new(RefCell::new(subtitle_css_name)),
        dnd,
    });
    ws.rows.append(&row);
}

pub(super) fn build_mod_subtitle(
    item: &ModItemData,
    health: &HealthSnapshot,
) -> (String, &'static str) {
    if item.conflict_count > 0 {
        let peers = item.conflicting_packages.join(", ");
        let text = if peers.is_empty() {
            interpolate(
                ngettext(
                    "{count} file conflict",
                    "{count} file conflicts",
                    crate::plural_count(item.conflict_count),
                ),
                &[("count", &item.conflict_count.to_string())],
            )
        } else {
            interpolate(
                ngettext(
                    "{count} file conflict with {peers}",
                    "{count} file conflicts with {peers}",
                    crate::plural_count(item.conflict_count),
                ),
                &[
                    ("count", &item.conflict_count.to_string()),
                    ("peers", &peers),
                ],
            )
        };
        return (text, "error");
    }

    for issue in &health.issues {
        if issue.package_id.as_deref() != Some(item.package_id.as_str()) {
            continue;
        }
        if issue.code == "missing-dependency" {
            return (
                interpolate(
                    gettext("Missing dependencies: {deps}"),
                    &[("deps", &issue.related_packages.join(", "))],
                ),
                "error",
            );
        }
        if issue.code == "disabled-dependency" {
            return (
                interpolate(
                    gettext("Disabled dependencies: {deps}"),
                    &[("deps", &issue.related_packages.join(", "))],
                ),
                "warning",
            );
        }
    }

    let text = match item.load_order_index {
        Some(idx) => format!("#{} · {}", idx + 1, item.source_short),
        None => item.source_short.clone(),
    };
    (text, "dimmed")
}

fn build_mod_overflow_menu(
    ws: &ModWorkspace,
    item: &ModItemData,
    load_order_len: usize,
) -> gtk::MenuButton {
    let popover = gtk::Popover::new();
    let menu_box = GtkBox::new(Orientation::Vertical, 4);

    let inspect_btn = Button::with_label(&gettext("Inspect"));
    inspect_btn.add_css_class("flat");
    let popover_for_inspect = popover.downgrade();
    let ws_for_inspect = ws.clone();
    let pkg_for_inspect = item.package_id.clone();
    inspect_btn.connect_clicked(move |_| {
        if let Some(popover) = popover_for_inspect.upgrade() {
            popover.popdown();
        }
        ws_for_inspect.inspect_package(&pkg_for_inspect);
    });
    menu_box.append(&inspect_btn);

    if let Some(index) = item.load_order_index {
        let move_up = Button::with_label(&gettext("Move Up"));
        move_up.add_css_class("flat");
        move_up.set_sensitive(index > 0);
        let popover_for_up = popover.downgrade();
        let ws_for_up = ws.clone();
        let pkg_for_up = item.package_id.clone();
        move_up.connect_clicked(move |_| {
            if let Some(popover) = popover_for_up.upgrade() {
                popover.popdown();
            }
            if index > 0 {
                ws_for_up.reorder_mod(&pkg_for_up, index - 1);
            }
        });
        menu_box.append(&move_up);

        let move_down = Button::with_label(&gettext("Move Down"));
        move_down.add_css_class("flat");
        move_down.set_sensitive(index + 1 < load_order_len);
        let popover_for_down = popover.downgrade();
        let ws_for_down = ws.clone();
        let pkg_for_down = item.package_id.clone();
        move_down.connect_clicked(move |_| {
            if let Some(popover) = popover_for_down.upgrade() {
                popover.popdown();
            }
            if index + 1 < load_order_len {
                ws_for_down.reorder_mod(&pkg_for_down, index + 1);
            }
        });
        menu_box.append(&move_down);
    }

    append_policy_buttons(ws, item, &menu_box, Some(popover.downgrade()));

    let config_btn = Button::with_label(&gettext("Edit Config"));
    config_btn.add_css_class("flat");
    let popover_for_cfg = popover.downgrade();
    let ws_for_cfg = ws.clone();
    let pkg_for_cfg = item.package_id.clone();
    config_btn.connect_clicked(move |_| {
        if let Some(popover) = popover_for_cfg.upgrade() {
            popover.popdown();
        }
        ws_for_cfg.open_config.trigger(pkg_for_cfg.clone());
        ws_for_cfg.stack.set_visible_child_name("configuration");
    });
    menu_box.append(&config_btn);

    let remove = Button::with_label(&gettext("Remove"));
    remove.add_css_class("destructive-action");
    let popover_for_remove = popover.downgrade();
    let ws_for_remove = ws.clone();
    let pkg_for_remove = item.package_id.clone();
    remove.connect_clicked(move |_| {
        if let Some(popover) = popover_for_remove.upgrade() {
            popover.popdown();
        }
        confirm_single_mod_remove(&ws_for_remove, &pkg_for_remove);
    });
    menu_box.append(&remove);
    popover.set_child(Some(&menu_box));

    let action_menu = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .popover(&popover)
        .valign(gtk::Align::Center)
        .build();
    action_menu.add_css_class("flat");
    let menu_accessible_name =
        interpolate(gettext("Actions for {name}"), &[("name", &item.package_id)]);
    action_menu.update_property(&[gtk::accessible::Property::Label(&menu_accessible_name)]);
    action_menu.set_tooltip_text(Some(&menu_accessible_name));
    action_menu
}

fn append_policy_buttons(
    ws: &ModWorkspace,
    item: &ModItemData,
    container: &GtkBox,
    popover: Option<gtk::glib::WeakRef<gtk::Popover>>,
) {
    let pin_button = Button::with_label(&gettext("Pin…"));
    pin_button.add_css_class("flat");
    let ws_for_pin = ws.clone();
    let id_for_pin = item.package_id.clone();
    let initial_pin = if item.pinned_version.is_empty() {
        item.version.clone()
    } else {
        item.pinned_version.clone()
    };
    let popover_for_pin = popover.clone();
    pin_button.connect_clicked(move |_| {
        if let Some(popover) = popover_for_pin
            .as_ref()
            .and_then(gtk::glib::WeakRef::upgrade)
        {
            popover.popdown();
        }
        let ws_for_submit = ws_for_pin.clone();
        let id = id_for_pin.clone();
        let window_for_dialog = ws_for_pin.window.clone();
        ask_version_policy(
            &window_for_dialog,
            &gettext("Pin package version"),
            &gettext("Pinned version"),
            &initial_pin,
            &gettext("Save pin"),
            move |version| {
                let Some(profile) = ws_for_submit.active_profile.borrow().clone() else {
                    return;
                };
                ws_for_submit.mutate(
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
    container.append(&pin_button);

    if !item.pinned_version.is_empty() {
        let clear_pin = Button::with_label(&gettext("Clear pin"));
        clear_pin.add_css_class("flat");
        let ws_for_clear = ws.clone();
        let id_for_clear = item.package_id.clone();
        let popover_for_clear = popover.clone();
        clear_pin.connect_clicked(move |_| {
            if let Some(popover) = popover_for_clear
                .as_ref()
                .and_then(gtk::glib::WeakRef::upgrade)
            {
                popover.popdown();
            }
            let Some(profile) = ws_for_clear.active_profile.borrow().clone() else {
                return;
            };
            ws_for_clear.mutate(
                json!({
                    "type": "set-profile-mod-pin",
                    "profile_id": profile.id,
                    "package_id": id_for_clear,
                    "version": null,
                    "expected_revision": profile.revision
                }),
                gettext("Clearing version pin…"),
                gettext("Version pin cleared."),
            );
        });
        container.append(&clear_pin);
    }

    let ignore_button = Button::with_label(&gettext("Ignore…"));
    ignore_button.add_css_class("flat");
    let ws_for_ignore = ws.clone();
    let id_for_ignore = item.package_id.clone();
    let initial_ignore = if !item.ignored_version.is_empty() {
        item.ignored_version.clone()
    } else if let Some(candidate) = &item.update_candidate {
        candidate.candidate_version.clone()
    } else {
        item.version.clone()
    };
    let popover_for_ignore = popover.clone();
    ignore_button.connect_clicked(move |_| {
        if let Some(popover) = popover_for_ignore
            .as_ref()
            .and_then(gtk::glib::WeakRef::upgrade)
        {
            popover.popdown();
        }
        let ws_for_submit = ws_for_ignore.clone();
        let id = id_for_ignore.clone();
        let window_for_dialog = ws_for_ignore.window.clone();
        ask_version_policy(
            &window_for_dialog,
            &gettext("Ignore package version"),
            &gettext("Ignored version"),
            &initial_ignore,
            &gettext("Save ignore"),
            move |version| {
                let Some(profile) = ws_for_submit.active_profile.borrow().clone() else {
                    return;
                };
                ws_for_submit.mutate(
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
    container.append(&ignore_button);

    if !item.ignored_version.is_empty() {
        let clear_ignore = Button::with_label(&gettext("Clear ignore"));
        clear_ignore.add_css_class("flat");
        let ws_for_clear = ws.clone();
        let id_for_clear = item.package_id.clone();
        clear_ignore.connect_clicked(move |_| {
            if let Some(popover) = popover.as_ref().and_then(gtk::glib::WeakRef::upgrade) {
                popover.popdown();
            }
            let Some(profile) = ws_for_clear.active_profile.borrow().clone() else {
                return;
            };
            ws_for_clear.mutate(
                json!({
                    "type": "set-profile-mod-ignore",
                    "profile_id": profile.id,
                    "package_id": id_for_clear,
                    "version": null,
                    "expected_revision": profile.revision
                }),
                gettext("Clearing ignored version…"),
                gettext("Ignored version cleared."),
            );
        });
        container.append(&clear_ignore);
    }
}

fn confirm_single_mod_remove(ws: &ModWorkspace, package_id: &str) {
    let Some(profile) = ws.active_profile.borrow().clone() else {
        return;
    };
    let details = interpolate(
        gettext(
            "Remove {package_id} from this preset? Stored package data remains available in preset history.",
        ),
        &[("package_id", package_id)],
    );
    let command = json!({
        "type": "remove-profile-mod",
        "profile_id": profile.id,
        "package_id": package_id,
        "expected_revision": profile.revision,
        "confirmed": true
    });
    let ws_for_confirm = ws.clone();
    let window_for_dialog = ws.window.clone();
    confirm_action(
        &window_for_dialog,
        &gettext("Remove package from preset?"),
        &details,
        &gettext("Remove"),
        move || {
            ws_for_confirm.mutate(
                command,
                gettext("Removing preset package…"),
                gettext("Package removed from preset."),
            );
        },
    );
}

pub(super) fn render_inspector(ws: &ModWorkspace, package_id: Option<&str>) {
    clear_rows(&ws.inspector_box);
    let Some(package_id) = package_id else {
        ws.split_view.set_show_sidebar(false);
        return;
    };
    let item = ws
        .mods
        .borrow()
        .iter()
        .find(|entry| entry.package_id == package_id)
        .cloned();
    let Some(item) = item else {
        ws.split_view.set_show_sidebar(false);
        return;
    };

    // Header
    let header = GtkBox::new(Orientation::Horizontal, 8);
    let title = Label::builder()
        .label(&item.package_id)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .hexpand(true)
        .build();
    title.add_css_class("title-3");
    let close = Button::from_icon_name("window-close-symbolic");
    close.add_css_class("flat");
    close.set_valign(gtk::Align::Start);
    let close_label = gettext("Close inspector");
    close.set_tooltip_text(Some(&close_label));
    close.update_property(&[gtk::accessible::Property::Label(&close_label)]);
    let ws_for_close = ws.clone();
    close.connect_clicked(move |_| ws_for_close.close_inspector());
    header.append(&title);
    header.append(&close);
    ws.inspector_box.append(&header);

    let version_row = GtkBox::new(Orientation::Horizontal, 6);
    let version_pill = Label::new(Some(&item.version));
    version_pill.add_css_class("waypoint-pill");
    version_pill.add_css_class("monospace");
    version_row.append(&version_pill);
    let state_pill = Label::new(Some(&localized_enabled_state(item.enabled)));
    state_pill.add_css_class("waypoint-pill");
    state_pill.add_css_class("dimmed");
    version_row.append(&state_pill);
    ws.inspector_box.append(&version_row);

    // Load Order with ↑ / ↓ controls
    let load_order_len = ws.load_order.borrow().len();
    if let Some(index) = item.load_order_index {
        let order_section = GtkBox::new(Orientation::Horizontal, 8);
        let order_label = Label::builder()
            .label(interpolate(
                gettext("Load order: #{pos} of {total}"),
                &[
                    ("pos", &(index + 1).to_string()),
                    ("total", &load_order_len.to_string()),
                ],
            ))
            .xalign(0.0)
            .hexpand(true)
            .build();
        let up_btn = Button::from_icon_name("go-up-symbolic");
        up_btn.set_sensitive(index > 0);
        let up_label = gettext("Move up in load order");
        up_btn.set_tooltip_text(Some(&up_label));
        up_btn.update_property(&[gtk::accessible::Property::Label(&up_label)]);
        let ws_for_up = ws.clone();
        let pkg_for_up = item.package_id.clone();
        up_btn.connect_clicked(move |_| {
            if index > 0 {
                ws_for_up.reorder_mod(&pkg_for_up, index - 1);
            }
        });
        let down_btn = Button::from_icon_name("go-down-symbolic");
        down_btn.set_sensitive(index + 1 < load_order_len);
        let down_label = gettext("Move down in load order");
        down_btn.set_tooltip_text(Some(&down_label));
        down_btn.update_property(&[gtk::accessible::Property::Label(&down_label)]);
        let ws_for_down = ws.clone();
        let pkg_for_down = item.package_id.clone();
        down_btn.connect_clicked(move |_| {
            if index + 1 < load_order_len {
                ws_for_down.reorder_mod(&pkg_for_down, index + 1);
            }
        });
        order_section.append(&order_label);
        order_section.append(&up_btn);
        order_section.append(&down_btn);
        ws.inspector_box.append(&order_section);
    }

    // Provenance
    append_inspector_field(
        &ws.inspector_box,
        &gettext("Source"),
        &item.source_description,
    );
    if let Some(sha256) = &item.local_sha256 {
        let group = adw::PreferencesGroup::new();
        let expander = adw::ExpanderRow::builder()
            .title(gettext("Technical Details"))
            .expanded(false)
            .use_markup(false)
            .build();
        let sha_row = adw::ActionRow::builder()
            .title(gettext("SHA-256"))
            .subtitle(sha256)
            .subtitle_selectable(true)
            .use_markup(false)
            .build();
        sha_row.add_css_class("property");
        expander.add_row(&sha_row);
        group.add(&expander);
        ws.inspector_box.append(&group);
    }
    append_inspector_field(
        &ws.inspector_box,
        &gettext("Updates"),
        &item.update_description,
    );
    if let Some(candidate) = item.update_candidate.clone() {
        let update_btn = Button::with_label(&gettext("Update package"));
        update_btn.add_css_class("suggested-action");
        let ws_for_update = ws.clone();
        update_btn.connect_clicked(move |_| {
            ws_for_update.review_updates(vec![candidate.clone()]);
        });
        ws.inspector_box.append(&update_btn);
    }

    // Dependencies
    let mods_snapshot = ws.mods.borrow();
    let deps_text = if item.dependencies.is_empty() {
        gettext("None")
    } else {
        item.dependencies
            .iter()
            .map(
                |dep| match mods_snapshot.iter().find(|entry| entry.package_id == *dep) {
                    Some(found) if found.enabled => dep.clone(),
                    Some(_) => interpolate(gettext("{dep} (disabled)"), &[("dep", dep)]),
                    None => interpolate(gettext("{dep} (missing)"), &[("dep", dep)]),
                },
            )
            .collect::<Vec<_>>()
            .join("\n")
    };
    drop(mods_snapshot);
    append_inspector_field(&ws.inspector_box, &gettext("Dependencies"), &deps_text);

    // File Conflicts
    let conflicts: Vec<FileConflictData> = ws
        .file_conflicts
        .borrow()
        .iter()
        .filter(|conflict| conflict.packages.contains(&item.package_id))
        .cloned()
        .collect();
    if !conflicts.is_empty() {
        let conflicts_heading = Label::builder()
            .label(interpolate(
                gettext("File conflicts ({count})"),
                &[("count", &conflicts.len().to_string())],
            ))
            .xalign(0.0)
            .build();
        conflicts_heading.add_css_class("heading");
        conflicts_heading.add_css_class("warning");
        ws.inspector_box.append(&conflicts_heading);

        for conflict in conflicts.iter().take(20) {
            let conflict_box = GtkBox::new(Orientation::Vertical, 2);
            let path_label = Label::builder()
                .label(&conflict.relative_path)
                .wrap(true)
                .selectable(true)
                .xalign(0.0)
                .build();
            path_label.add_css_class("monospace");
            path_label.add_css_class("caption");
            let outcome = if conflict.identical_content {
                gettext("Identical content")
            } else if conflict.winning_package_id == item.package_id {
                gettext("Wins (last in load order)")
            } else {
                interpolate(
                    gettext("Overwritten by {winner}"),
                    &[("winner", &conflict.winning_package_id)],
                )
            };
            let outcome_label = Label::builder()
                .label(outcome)
                .wrap(true)
                .xalign(0.0)
                .build();
            outcome_label.add_css_class("caption");
            if !conflict.identical_content && conflict.winning_package_id != item.package_id {
                outcome_label.add_css_class("error");
            } else {
                outcome_label.add_css_class("dimmed");
            }
            conflict_box.append(&path_label);
            conflict_box.append(&outcome_label);
            ws.inspector_box.append(&conflict_box);
        }
    }

    // Version policy summary + buttons
    if !item.pinned_version.is_empty() {
        append_inspector_field(
            &ws.inspector_box,
            &gettext("Pinned version"),
            &item.pinned_version,
        );
    }
    if !item.ignored_version.is_empty() {
        append_inspector_field(
            &ws.inspector_box,
            &gettext("Ignored version"),
            &item.ignored_version,
        );
    }
    let policy_box = GtkBox::new(Orientation::Vertical, 4);
    append_policy_buttons(ws, &item, &policy_box, None);
    ws.inspector_box.append(&policy_box);

    // Actions footer: Edit Config + Remove
    let footer = crate::responsive_row();
    let edit_config = Button::with_label(&gettext("Edit Config"));
    edit_config.add_css_class("suggested-action");
    let ws_for_cfg = ws.clone();
    let pkg_for_cfg = item.package_id.clone();
    edit_config.connect_clicked(move |_| {
        ws_for_cfg.open_config.trigger(pkg_for_cfg.clone());
        ws_for_cfg.stack.set_visible_child_name("configuration");
    });
    let remove = Button::with_label(&gettext("Remove"));
    remove.add_css_class("destructive-action");
    let ws_for_remove = ws.clone();
    let pkg_for_remove = item.package_id.clone();
    remove.connect_clicked(move |_| {
        confirm_single_mod_remove(&ws_for_remove, &pkg_for_remove);
    });
    footer.append(&edit_config);
    footer.append(&remove);
    ws.inspector_box.append(&footer);
}

fn append_inspector_field(container: &GtkBox, heading: &str, value: &str) {
    let section = GtkBox::new(Orientation::Vertical, 2);
    let label = Label::builder().label(heading).xalign(0.0).build();
    label.add_css_class("caption");
    label.add_css_class("dimmed");
    let content = Label::builder()
        .label(value)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    section.append(&label);
    section.append(&content);
    container.append(&section);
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
