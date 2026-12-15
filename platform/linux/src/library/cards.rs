use super::*;

pub(super) fn render_installations(
    manager: &ManagerClient,
    response: &Value,
    profiles: &[Value],
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) {
    let installations = match parse_installations(response) {
        Ok(installations) => installations,
        Err(()) => {
            clear_installation_rows(rows);
            let msg = gettext("The manager returned an invalid installation list.");
            set_live_status(status, &msg);
            return;
        }
    };
    clear_installation_rows(rows);
    let active_info = installations
        .iter()
        .find(|installation| installation.selected && installation.present)
        .map(|installation| crate::ActiveInstallationInfo {
            id: installation.id.clone(),
            game_id: installation.game_id.clone(),
            display_name: installation.display_name.clone(),
            provider_product_id: installation.provider_product_id.clone(),
            standard_launch_available: installation.standard_launch_available,
        });
    rows.workspace.set_active_installation(active_info);

    if installations.is_empty() {
        rows.grid.set_visible(false);
        rows.empty_state.set_visible(true);
        let empty = GtkBox::new(Orientation::Vertical, 12);
        empty.add_css_class("card");
        empty.add_css_class("waypoint-card");
        empty.set_margin_top(16);
        let icon = gtk::Image::from_icon_name("applications-games-symbolic");
        icon.set_pixel_size(48);
        icon.add_css_class("dimmed");
        icon.set_halign(gtk::Align::Center);
        let title = Label::builder()
            .label(gettext("No games in your library yet"))
            .xalign(0.5)
            .build();
        title.add_css_class("title-3");
        let detail = Label::builder()
            .label(gettext("Add a game folder or scan installed stores."))
            .wrap(true)
            .xalign(0.5)
            .build();
        detail.add_css_class("dimmed");
        empty.append(&icon);
        empty.append(&title);
        empty.append(&detail);
        rows.empty_state.append(&empty);
        set_live_status(status, &gettext("No saved game installations."));
        return;
    }

    let count = u32::try_from(installations.len()).unwrap_or(u32::MAX);
    let summary = ngettext("{count} game", "{count} games", count);
    set_live_status(
        status,
        &crate::interpolate(summary, &[("count", &installations.len().to_string())]),
    );

    for installation in installations {
        let preset_summary = matching_preset_summary(&installation, profiles);
        let card = build_game_card(
            manager,
            &installation,
            &preset_summary,
            rows,
            status,
            refresh_button,
        );
        let item = FlowBoxChild::new();
        item.set_focusable(false);
        item.set_child(Some(&card));
        rows.grid.append(&item);
        let key = format!("{}\n{}", installation.display_name, installation.path).to_lowercase();
        rows.cards.borrow_mut().push((item, key));
    }
    rows.filter();
}

fn matching_preset_summary(installation: &InstallationRow, profiles: &[Value]) -> String {
    let matches_target = |profile: &&Value| -> bool {
        let Some(target) = profile.get("target") else {
            return false;
        };
        match target.get("kind").and_then(Value::as_str) {
            Some("installation") => {
                target.get("installation_id").and_then(Value::as_str)
                    == Some(installation.id.as_str())
            }
            Some("game") => {
                installation.game_id.as_deref().is_some()
                    && target.get("game_id").and_then(Value::as_str)
                        == installation.game_id.as_deref()
            }
            _ => false,
        }
    };
    let profile = profiles
        .iter()
        .find(|profile| {
            matches_target(profile)
                && profile
                    .get("is_active")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
        })
        .or_else(|| profiles.iter().find(matches_target));
    let Some(profile) = profile else {
        return gettext("No preset");
    };
    let name = profile
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Default");
    let enabled = profile
        .get("enabled_package_count")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let installed = profile
        .get("installed_package_count")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    crate::interpolate(
        ngettext(
            "{name} · {enabled}/{installed} mod",
            "{name} · {enabled}/{installed} mods",
            crate::plural_count_u64(installed),
        ),
        &[
            ("name", name),
            ("enabled", &enabled.to_string()),
            ("installed", &installed.to_string()),
        ],
    )
}

fn build_game_card(
    manager: &ManagerClient,
    installation: &InstallationRow,
    preset_summary: &str,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) -> GtkBox {
    let id = installation.id.clone();
    let display_name = installation.display_name.clone();
    let selected = installation.selected;
    let present = installation.present;
    let standard_launch_available = installation.standard_launch_available;

    let card = GtkBox::new(Orientation::Vertical, 10);
    card.add_css_class("card");
    card.add_css_class("waypoint-game-card");
    if selected {
        card.add_css_class("waypoint-card-active");
    }
    card.set_hexpand(true);

    // 1. Header: 40px icon + Bold Game Title + at most 1 status pill + info + overflow menu
    let header = GtkBox::new(Orientation::Horizontal, 10);
    header.set_hexpand(true);
    let game_icon = gtk::Image::from_icon_name("applications-games-symbolic");
    game_icon.set_pixel_size(40);
    game_icon.set_valign(gtk::Align::Center);
    header.append(&game_icon);

    let title_box = GtkBox::new(Orientation::Horizontal, 6);
    title_box.set_hexpand(true);
    title_box.set_valign(gtk::Align::Center);
    let title = Label::builder()
        .label(&display_name)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .build();
    title.add_css_class("heading");
    title.set_tooltip_text(Some(&display_name));
    title_box.append(&title);

    if !present {
        let missing_pill = Label::new(Some(&gettext("Missing")));
        missing_pill.add_css_class("waypoint-pill");
        missing_pill.add_css_class("warning");
        missing_pill.set_valign(gtk::Align::Center);
        title_box.append(&missing_pill);
    } else if selected {
        let active_pill = Label::new(Some(&gettext("Active")));
        active_pill.add_css_class("waypoint-badge");
        active_pill.set_valign(gtk::Align::Center);
        title_box.append(&active_pill);
    }
    header.append(&title_box);

    let header_actions = GtkBox::new(Orientation::Horizontal, 2);
    header_actions.set_valign(gtk::Align::Start);
    let info_button = build_runtime_info_button(manager, installation);
    let overflow_button =
        build_card_overflow_button(manager, installation, rows, status, refresh_button);
    header_actions.append(&info_button);
    header_actions.append(&overflow_button);
    header.append(&header_actions);
    card.append(&header);

    // 2. 1-line muted subtitle
    let subtitle = Label::builder()
        .label(installation_subtitle(installation))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    subtitle.add_css_class("dimmed");
    subtitle.add_css_class("caption");
    card.append(&subtitle);

    // 3. 1 compact preset pill/line
    let preset_pill = Label::builder()
        .label(preset_summary)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .halign(gtk::Align::Start)
        .build();
    preset_pill.add_css_class("waypoint-pill");
    card.append(&preset_pill);

    // 4. Footer: Play + Manage
    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_margin_top(4);
    if standard_launch_available && present {
        let play = Button::with_label(&gettext("Play"));
        play.add_css_class("suggested-action");
        play.set_tooltip_text(Some(&gettext("Launch through Steam (standard handoff).")));
        let manager_for_launch = manager.clone();
        let status_for_launch = status.clone();
        let rows_for_launch = Rc::downgrade(rows);
        let refresh_for_launch = refresh_button.clone();
        let installation_id = id.clone();
        let provider_product_id = installation.provider_product_id.clone().unwrap_or_default();
        play.connect_clicked(move |button| {
            button.set_sensitive(false);
            if selected {
                start_standard_handoff(
                    &manager_for_launch,
                    installation_id.clone(),
                    provider_product_id.clone(),
                    button,
                    &status_for_launch,
                );
                return;
            }
            let button_for_result = button.clone();
            let manager_for_handoff = manager_for_launch.clone();
            let status_for_handoff = status_for_launch.clone();
            let rows_for_refresh = rows_for_launch.clone();
            let refresh_for_result = refresh_for_launch.clone();
            let expected_id = installation_id.clone();
            let product_id = provider_product_id.clone();
            submit_command(
                &manager_for_launch,
                json!({
                    "type": "select-game-installation",
                    "installation_id": installation_id
                }),
                &status_for_launch,
                gettext("Selecting the active installation…"),
                move |result| match result {
                    Ok(response)
                        if response.get("installation_id").and_then(Value::as_str)
                            == Some(expected_id.as_str())
                            && response.get("selected").and_then(Value::as_bool) == Some(true) =>
                    {
                        if let Some(rows_for_render) = rows_for_refresh.upgrade() {
                            refresh_installations(
                                &manager_for_handoff,
                                &rows_for_render,
                                &status_for_handoff,
                                &refresh_for_result,
                                None,
                            );
                        }
                        start_standard_handoff(
                            &manager_for_handoff,
                            expected_id,
                            product_id,
                            &button_for_result,
                            &status_for_handoff,
                        );
                    }
                    Ok(_) => {
                        button_for_result.set_sensitive(true);
                        set_live_status(
                            &status_for_handoff,
                            &gettext(
                                "The manager returned an unexpected selection result; refresh the library.",
                            ),
                        );
                    }
                    Err(error) => {
                        button_for_result.set_sensitive(true);
                        status_for_handoff.set_text(&format_message(
                            gettext("Could not select this installation: {detail}"),
                            &error,
                        ));
                    }
                },
            );
        });
        footer.append(&play);
    }

    if present {
        let manage = Button::with_label(&gettext("Manage"));
        if !standard_launch_available {
            manage.add_css_class("suggested-action");
        }
        let manager_for_select = manager.clone();
        let status_for_select = status.clone();
        let rows_for_select = Rc::downgrade(rows);
        let button_for_select = refresh_button.clone();
        let installation_info = crate::ActiveInstallationInfo {
            id: id.clone(),
            game_id: installation.game_id.clone(),
            display_name: display_name.clone(),
            provider_product_id: installation.provider_product_id.clone(),
            standard_launch_available,
        };
        let installation_id = id;
        manage.connect_clicked(move |button| {
            if selected {
                if let Some(rows) = rows_for_select.upgrade() {
                    rows.open_mods();
                }
                return;
            }
            button.set_sensitive(false);
            let button_for_result = button.clone();
            let manager_for_render = manager_for_select.clone();
            let status_for_render = status_for_select.clone();
            let Some(rows_for_render) = rows_for_select.upgrade() else {
                return;
            };
            let refresh_for_render = button_for_select.clone();
            let installation_id_for_validation = installation_id.clone();
            let info_for_select = installation_info.clone();
            submit_command(
                &manager_for_select,
                json!({
                    "type": "select-game-installation",
                    "installation_id": installation_id
                }),
                &status_for_select,
                gettext("Selecting the active installation…"),
                move |result| {
                    button_for_result.set_sensitive(true);
                    match result {
                        Ok(response)
                            if response.get("installation_id").and_then(Value::as_str)
                                == Some(installation_id_for_validation.as_str())
                                && response.get("selected").and_then(Value::as_bool)
                                    == Some(true) =>
                        {
                            rows_for_render.workspace.set_profile(None);
                            rows_for_render
                                .workspace
                                .set_active_installation(Some(info_for_select));
                            refresh_installations(
                                &manager_for_render,
                                &rows_for_render,
                                &status_for_render,
                                &refresh_for_render,
                                None,
                            );
                            rows_for_render.open_mods();
                        }
                        Ok(_) => set_live_status(
                            &status_for_render,
                            &gettext(
                                "The manager returned an unexpected selection result; refresh the library.",
                            ),
                        ),
                        Err(error) => status_for_render.set_text(&format_message(
                            gettext("Could not select this installation: {detail}"),
                            &error,
                        )),
                    }
                },
            );
        });
        footer.append(&manage);
    } else {
        let remove = Button::with_label(&gettext("Remove"));
        remove.add_css_class("destructive-action");
        let manager_for_remove = manager.clone();
        let status_for_remove = status.clone();
        let rows_for_remove = Rc::downgrade(rows);
        let button_for_remove = refresh_button.clone();
        let installation_id = id;
        remove.connect_clicked(move |button| {
            let Some(rows_for_remove) = rows_for_remove.upgrade() else {
                return;
            };
            let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
                return;
            };
            confirm_remove_installation(
                &window,
                &manager_for_remove,
                installation_id.clone(),
                button,
                &rows_for_remove,
                &status_for_remove,
                &button_for_remove,
            );
        });
        footer.append(&remove);
    }
    card.append(&footer);

    card
}

fn installation_subtitle(installation: &InstallationRow) -> String {
    let source = match installation.source.as_str() {
        "steam" => gettext("Steam"),
        "heroic-epic" => gettext("Heroic · Epic"),
        "heroic-gog" => gettext("Heroic · GOG"),
        "epic-launcher" => gettext("Epic Games"),
        "manual" => return gettext("Manual folder"),
        _ => gettext("Store"),
    };
    match installation.provider_build_id.as_deref() {
        Some(build) if installation.source == "steam" => crate::interpolate(
            gettext("{source} · Build {build}"),
            &[("source", &source), ("build", build)],
        ),
        Some(version) => crate::interpolate(
            gettext("{source} · {version}"),
            &[("source", &source), ("version", version)],
        ),
        None => source,
    }
}

fn build_card_overflow_button(
    manager: &ManagerClient,
    installation: &InstallationRow,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) -> gtk::MenuButton {
    let popover = gtk::Popover::new();
    let menu_box = GtkBox::new(Orientation::Vertical, 4);

    if installation.present && !installation.selected {
        let set_active = Button::with_label(&gettext("Set Active"));
        set_active.add_css_class("flat");
        let manager_for_active = manager.clone();
        let status_for_active = status.clone();
        let rows_for_active = Rc::downgrade(rows);
        let refresh_for_active = refresh_button.clone();
        let popover_for_active = popover.downgrade();
        let installation_id = installation.id.clone();
        let name_for_active = installation.display_name.clone();
        set_active.connect_clicked(move |button| {
            if let Some(popover) = popover_for_active.upgrade() {
                popover.popdown();
            }
            let Some(rows_for_render) = rows_for_active.upgrade() else {
                return;
            };
            button.set_sensitive(false);
            let button_for_result = button.clone();
            let manager_for_render = manager_for_active.clone();
            let status_for_render = status_for_active.clone();
            let refresh_for_render = refresh_for_active.clone();
            let expected_id = installation_id.clone();
            let active_name = name_for_active.clone();
            submit_command(
                &manager_for_active,
                json!({
                    "type": "select-game-installation",
                    "installation_id": installation_id
                }),
                &status_for_active,
                gettext("Selecting the active installation…"),
                move |result| {
                    button_for_result.set_sensitive(true);
                    match result {
                        Ok(response)
                            if response.get("installation_id").and_then(Value::as_str)
                                == Some(expected_id.as_str())
                                && response.get("selected").and_then(Value::as_bool)
                                    == Some(true) =>
                        {
                            let message = crate::interpolate(
                                gettext("{name} is now the active installation."),
                                &[("name", &active_name)],
                            );
                            refresh_installations(
                                &manager_for_render,
                                &rows_for_render,
                                &status_for_render,
                                &refresh_for_render,
                                Some(message),
                            );
                        }
                        Ok(_) => set_live_status(
                            &status_for_render,
                            &gettext(
                                "The manager returned an unexpected selection result; refresh the library.",
                            ),
                        ),
                        Err(error) => status_for_render.set_text(&format_message(
                            gettext("Could not select this installation: {detail}"),
                            &error,
                        )),
                    }
                },
            );
        });
        menu_box.append(&set_active);
    }

    if installation.present {
        let open_folder = Button::with_label(&gettext("Open Folder"));
        open_folder.add_css_class("flat");
        let path_for_open = std::path::PathBuf::from(&installation.path);
        let status_for_open = status.clone();
        let popover_for_open = popover.downgrade();
        open_folder.connect_clicked(move |button| {
            if let Some(popover) = popover_for_open.upgrade() {
                popover.popdown();
            }
            let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
                return;
            };
            let status_err = status_for_open.clone();
            crate::dialogs::open_local_folder(&window, &path_for_open, move |result| {
                if let Err(detail) = result {
                    status_err.set_text(&format_message(
                        gettext("Could not open game folder: {detail}"),
                        &detail,
                    ));
                }
            });
        });
        menu_box.append(&open_folder);

        let launch_options = Button::with_label(&gettext("Launch Options…"));
        launch_options.add_css_class("flat");
        let manager_for_opts = manager.clone();
        let id_for_opts = installation.id.clone();
        let name_for_opts = installation.display_name.clone();
        let popover_for_opts = popover.downgrade();
        launch_options.connect_clicked(move |button| {
            if let Some(popover) = popover_for_opts.upgrade() {
                popover.popdown();
            }
            let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
                return;
            };
            open_launch_options_dialog(
                &window,
                &manager_for_opts,
                id_for_opts.clone(),
                name_for_opts.clone(),
            );
        });
        menu_box.append(&launch_options);
    }

    let remove = Button::with_label(&gettext("Remove from Library"));
    remove.add_css_class("destructive-action");
    let manager_for_remove = manager.clone();
    let status_for_remove = status.clone();
    let rows_for_remove = Rc::downgrade(rows);
    let button_for_remove = refresh_button.clone();
    let popover_for_remove = popover.downgrade();
    let installation_id_for_remove = installation.id.clone();
    remove.connect_clicked(move |button| {
        if let Some(popover) = popover_for_remove.upgrade() {
            popover.popdown();
        }
        let Some(rows_for_remove) = rows_for_remove.upgrade() else {
            return;
        };
        let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
            status_for_remove.set_text(&gettext("Could not open the removal confirmation."));
            return;
        };
        confirm_remove_installation(
            &window,
            &manager_for_remove,
            installation_id_for_remove.clone(),
            button,
            &rows_for_remove,
            &status_for_remove,
            &button_for_remove,
        );
    });
    menu_box.append(&remove);
    popover.set_child(Some(&menu_box));

    let menu_button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .popover(&popover)
        .build();
    menu_button.add_css_class("flat");
    let accessible_name = crate::interpolate(
        gettext("Actions for {name}"),
        &[("name", &installation.display_name)],
    );
    menu_button.update_property(&[gtk::accessible::Property::Label(&accessible_name)]);
    menu_button.set_tooltip_text(Some(&accessible_name));
    menu_button
}

fn build_runtime_info_button(
    manager: &ManagerClient,
    installation: &InstallationRow,
) -> gtk::MenuButton {
    let popover = gtk::Popover::new();
    let body = GtkBox::new(Orientation::Vertical, 8);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(14);
    body.set_margin_end(14);
    body.set_size_request(340, -1);

    let title = Label::builder()
        .label(&installation.display_name)
        .wrap(true)
        .xalign(0.0)
        .build();
    title.add_css_class("heading");
    body.append(&title);

    let runtime_box = GtkBox::new(Orientation::Vertical, 6);
    body.append(&runtime_box);

    let compatibility_note = if installation.modded_launch_available {
        gettext("Runtime-verified modded launch available.")
    } else {
        match installation.standard_launch_unavailable_reason.as_deref() {
            Some("multiple-steam-installations") => gettext(
                "Unsupported for modded launch · Multiple Steam installs prevent automatic Steam handoff.",
            ),
            Some("launcher-route-unavailable") => {
                gettext("Unsupported for modded launch · No verified standard launch route.")
            }
            Some("installation-missing") => gettext("Installation folder is missing on disk."),
            _ => gettext("Unsupported for modded launch · Standard Steam handoff available."),
        }
    };
    let identity_status = match installation.identity_status.as_str() {
        "provider-reported" => gettext("Store reported (identity not verified)"),
        "game-validated" => gettext("Game identity validated"),
        _ => gettext("Manual folder (identity unknown)"),
    };
    let identity_evidence = installation
        .identity_evidence
        .iter()
        .map(|entry| match entry.as_str() {
            "provider-product-id" => gettext("Store product ID"),
            "provider-display-name" => gettext("Store display name"),
            "user-selected-folder" => gettext("User-selected folder"),
            "game-adapter-match" => gettext("Game identity adapter match"),
            other => other.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let path_text = installation.path.clone();

    append_info_row(&body, &gettext("Identity"), &identity_status);
    if !identity_evidence.is_empty() {
        append_info_row(&body, &gettext("Identity evidence"), &identity_evidence);
    }
    append_info_row(&body, &gettext("Compatibility"), &compatibility_note);
    append_info_row(&body, &gettext("Path"), &path_text);

    popover.set_child(Some(&body));

    let in_flight = Rc::new(Cell::new(false));
    let manager = manager.clone();
    let installation_id = installation.id.clone();
    let present = installation.present;
    let runtime_box_for_show = runtime_box.clone();
    popover.connect_show(move |_| {
        if !present {
            clear_box(&runtime_box_for_show);
            let missing = Label::builder()
                .label(gettext(
                    "Runtime inspection unavailable: folder is missing.",
                ))
                .wrap(true)
                .xalign(0.0)
                .build();
            missing.add_css_class("dimmed");
            runtime_box_for_show.append(&missing);
            return;
        }
        if in_flight.replace(true) {
            return;
        }
        clear_box(&runtime_box_for_show);
        let loading = Label::builder()
            .label(gettext("Inspecting game runtime…"))
            .wrap(true)
            .xalign(0.0)
            .build();
        loading.add_css_class("dimmed");
        runtime_box_for_show.append(&loading);

        let weak_box = runtime_box_for_show.downgrade();
        let in_flight_for_result = Rc::clone(&in_flight);
        crate::async_bridge::request_async(
            &manager,
            json!({
                "type": "inspect-game-runtime",
                "installation_id": installation_id
            }),
            move |result| {
                in_flight_for_result.set(false);
                let Some(target_box) = weak_box.upgrade() else {
                    return;
                };
                clear_box(&target_box);
                match result {
                    Ok(value) => render_runtime_inspection(&target_box, &value),
                    Err(error) => {
                        let err_label = Label::builder()
                            .label(format_message(
                                gettext("Runtime inspection failed: {detail}"),
                                &error,
                            ))
                            .wrap(true)
                            .xalign(0.0)
                            .build();
                        err_label.add_css_class("error");
                        target_box.append(&err_label);
                    }
                }
            },
        );
    });

    let button = gtk::MenuButton::builder()
        .icon_name("info-symbolic")
        .popover(&popover)
        .build();
    button.add_css_class("flat");
    let accessible_name = crate::interpolate(
        gettext("Runtime info for {name}"),
        &[("name", &installation.display_name)],
    );
    button.update_property(&[gtk::accessible::Property::Label(&accessible_name)]);
    button.set_tooltip_text(Some(&accessible_name));
    button
}

fn render_runtime_inspection(container: &GtkBox, value: &Value) {
    let Some(inspection) = value.get("inspection") else {
        let label = Label::builder()
            .label(gettext("No runtime details returned."))
            .wrap(true)
            .xalign(0.0)
            .build();
        label.add_css_class("dimmed");
        container.append(&label);
        return;
    };

    let engine = match inspection.get("engine").and_then(Value::as_str) {
        Some("unity-il2cpp") => gettext("Unity (IL2CPP)"),
        Some("unity-mono") => gettext("Unity (Mono)"),
        Some("godot") => gettext("Godot"),
        Some("unreal") => gettext("Unreal Engine"),
        Some(other) if other != "unknown" => other.to_owned(),
        _ => gettext("Unknown"),
    };
    let runtime = match inspection.get("runtime").and_then(Value::as_str) {
        Some(value) if !value.is_empty() && value != "unknown" => value.to_owned(),
        _ => gettext("Unknown"),
    };
    let exec_env = match inspection
        .get("execution_environment")
        .and_then(Value::as_str)
    {
        Some("native") => gettext("Native"),
        Some("steam-proton") => gettext("Steam Proton"),
        Some("macos-rosetta") => gettext("Rosetta"),
        Some(other) if other != "unknown" => other.to_owned(),
        _ => gettext("Unknown"),
    };
    let arches = inspection
        .get("architectures")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let exec_format = inspection
        .get("executable_format")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let arch_summary = match (arches.is_empty(), exec_format.is_empty()) {
        (false, false) => format!("{arches} ({exec_format})"),
        (false, true) => arches,
        (true, false) => exec_format.to_owned(),
        (true, true) => gettext("Unknown"),
    };
    let loaders = inspection
        .get("detected_loaders")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| gettext("None detected"));
    let evidence = inspection
        .get("evidence")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();

    append_info_row(container, &gettext("Engine"), &engine);
    append_info_row(container, &gettext("Runtime"), &runtime);
    append_info_row(container, &gettext("Architecture"), &arch_summary);
    append_info_row(container, &gettext("Execution environment"), &exec_env);
    append_info_row(container, &gettext("Detected loaders"), &loaders);
    if let Some(primary) = inspection
        .get("primary_executable")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
    {
        append_info_row(container, &gettext("Primary executable"), primary);
    }
    if !evidence.is_empty() {
        append_info_row(container, &gettext("Detected evidence"), &evidence);
    }
}

fn append_info_row(container: &GtkBox, heading: &str, value: &str) {
    let row = GtkBox::new(Orientation::Vertical, 2);
    let key_label = Label::builder().label(heading).xalign(0.0).build();
    key_label.add_css_class("caption");
    key_label.add_css_class("dimmed");
    let value_label = Label::builder()
        .label(value)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    row.append(&key_label);
    row.append(&value_label);
    container.append(&row);
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
