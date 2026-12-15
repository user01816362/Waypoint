use super::*;

pub(super) fn render_installations(
    manager: &ManagerClient,
    response: &Value,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) {
    let installations = match parse_installations(response) {
        Ok(installations) => installations,
        Err(()) => {
            clear_installation_rows(rows);
            set_live_status(
                status,
                &gettext("The manager returned an invalid installation list."),
            );
            return;
        }
    };
    clear_installation_rows(rows);
    let active_game_name = installations
        .iter()
        .find(|installation| installation.selected && installation.present)
        .map(|installation| installation.display_name.clone());
    rows.workspace.set_game(active_game_name);
    if installations.is_empty() {
        let empty = GtkBox::new(Orientation::Vertical, 12);
        empty.add_css_class("card");
        empty.add_css_class("waypoint-card");
        empty.set_margin_top(16);
        empty.set_margin_bottom(16);
        let icon = gtk::Image::from_icon_name("applications-games-symbolic");
        icon.set_pixel_size(48);
        icon.add_css_class("dimmed");
        icon.set_halign(gtk::Align::Center);
        let title = Label::builder()
            .label(gettext("No game installations yet"))
            .xalign(0.5)
            .build();
        title.add_css_class("title-3");
        let detail = Label::builder()
            .label(gettext(
                "Choose a game folder or scan installed games from your stores.",
            ))
            .wrap(true)
            .xalign(0.5)
            .build();
        empty.append(&icon);
        empty.append(&title);
        empty.append(&detail);
        rows.container.append(&empty);
        set_live_status(status, &gettext("No saved game installations."));
        return;
    }

    let count = u32::try_from(installations.len()).unwrap_or(u32::MAX);
    let summary = ngettext(
        "{count} saved game installation. Modded launch is unavailable.",
        "{count} saved game installations. Modded launch is unavailable.",
        count,
    );
    set_live_status(
        status,
        &crate::interpolate(summary, &[("count", &installations.len().to_string())]),
    );
    for installation in installations {
        let id = installation.id.clone();
        let display_name = installation.display_name.clone();
        let source = match installation.source.as_str() {
            "steam" => gettext("Steam"),
            "heroic-epic" => gettext("Heroic · Epic Games Store"),
            "heroic-gog" => gettext("Heroic · GOG"),
            "epic-launcher" => gettext("Epic Games Launcher"),
            "manual" => gettext("Local folder"),
            _ => gettext("Store or launcher installation"),
        };
        let selected = installation.selected;
        let present = installation.present;
        let standard_launch_available = installation.standard_launch_available;
        let game_build = installation
            .provider_build_id
            .as_deref()
            .map(|build| {
                format_message(
                    if installation.source == "steam" {
                        gettext("Build {detail}")
                    } else {
                        gettext("Version {detail}")
                    },
                    build,
                )
            })
            .unwrap_or_else(|| gettext("Build not detected"));
        let app_id = installation
            .provider_product_id
            .as_deref()
            .map(|product_id| format_message(gettext("Store product ID {detail}"), product_id))
            .unwrap_or_default();
        let identity_status = match installation.identity_status.as_str() {
            "provider-reported" => gettext("Store reported; game identity not verified"),
            "game-validated" => gettext("Game identity validated"),
            _ => gettext("Folder selected; game identity unknown"),
        };
        let evidence = installation
            .identity_evidence
            .iter()
            .map(|evidence| match evidence.as_str() {
                "provider-product-id" => gettext("Store product ID evidence"),
                "provider-display-name" => gettext("Store reported name evidence"),
                "user-selected-folder" => gettext("User-selected folder; identity not verified"),
                "game-adapter-match" => gettext("Matched a Waypoint game identity adapter"),
                other => other.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let summary_text = format!("{source} · {game_build}");
        let metadata_text = if app_id.is_empty() {
            identity_status
        } else {
            format!("{identity_status} · {app_id}")
        };
        let evidence_text = format_message(gettext("Identity evidence: {detail}"), &evidence);
        let path_text = installation.path.clone();

        let card = GtkBox::new(Orientation::Vertical, 12);
        card.add_css_class("card");
        card.add_css_class("waypoint-card");
        if selected {
            card.add_css_class("waypoint-card-active");
        }
        card.set_hexpand(true);

        let top = GtkBox::new(Orientation::Horizontal, 10);
        top.set_hexpand(true);
        let game_icon = gtk::Image::from_icon_name("applications-games-symbolic");
        game_icon.set_pixel_size(32);
        game_icon.set_valign(gtk::Align::Start);
        let identity = GtkBox::new(Orientation::Vertical, 4);
        identity.set_hexpand(true);
        let title = Label::builder()
            .label(&display_name)
            .wrap(true)
            .xalign(0.0)
            .build();
        title.add_css_class("title-3");
        identity.append(&title);
        let summary_label = Label::builder()
            .label(&summary_text)
            .wrap(true)
            .xalign(0.0)
            .build();
        summary_label.add_css_class("dimmed");
        identity.append(&summary_label);

        let header_controls = GtkBox::new(Orientation::Horizontal, 8);
        header_controls.set_valign(gtk::Align::Start);
        if !present {
            let unavailable_badge = Label::new(Some(&gettext("Unavailable")));
            unavailable_badge.add_css_class("waypoint-pill");
            unavailable_badge.add_css_class("dimmed");
            unavailable_badge.set_valign(gtk::Align::Center);
            header_controls.append(&unavailable_badge);
        } else if selected {
            let active_badge = Label::new(Some(&gettext("Active")));
            active_badge.add_css_class("waypoint-badge");
            active_badge.set_valign(gtk::Align::Center);
            header_controls.append(&active_badge);
        }

        let popover = gtk::Popover::new();
        let menu_box = GtkBox::new(Orientation::Vertical, 4);
        if present && !selected {
            let set_active = Button::with_label(&gettext("Set Active"));
            set_active.add_css_class("flat");
            let manager_for_active = manager.clone();
            let status_for_active = status.clone();
            let rows_for_active = Rc::downgrade(rows);
            let refresh_for_active = refresh_button.clone();
            let popover_for_active = popover.downgrade();
            let installation_id = id.clone();
            let name_for_active = display_name.clone();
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

        let details_button = Button::with_label(&gettext("Installation details"));
        details_button.add_css_class("flat");
        let popover_for_details = popover.downgrade();
        let name_for_details = display_name.clone();
        let summary_for_details = summary_text.clone();
        let metadata_for_details = metadata_text.clone();
        let evidence_for_details = evidence_text.clone();
        let path_for_details = path_text.clone();
        details_button.connect_clicked(move |button| {
            if let Some(popover) = popover_for_details.upgrade() {
                popover.popdown();
            }
            let Some(parent) = button.root().and_downcast::<ApplicationWindow>() else {
                return;
            };
            show_installation_details(
                &parent,
                &name_for_details,
                &summary_for_details,
                &metadata_for_details,
                &evidence_for_details,
                &path_for_details,
            );
        });
        menu_box.append(&details_button);

        let remove = Button::with_label(&gettext("Remove from Library"));
        remove.add_css_class("destructive-action");
        let manager_for_remove = manager.clone();
        let status_for_remove = status.clone();
        let rows_for_remove = Rc::downgrade(rows);
        let button_for_remove = refresh_button.clone();
        let popover_for_remove = popover.downgrade();
        let installation_id_for_remove = id.clone();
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

        let menu_button = gtk::MenuButton::new();
        menu_button.set_child(Some(&Label::new(Some("⋯"))));
        let menu_accessible_name = crate::interpolate(
            gettext("Actions for {name}"),
            &[("name", &display_name)],
        );
        menu_button.update_property(&[gtk::accessible::Property::Label(&menu_accessible_name)]);
        menu_button.set_tooltip_text(Some(&menu_accessible_name));
        menu_button.set_popover(Some(&popover));
        header_controls.append(&menu_button);

        top.append(&game_icon);
        top.append(&identity);
        top.append(&header_controls);

        let actions = crate::responsive_row();
        if standard_launch_available && present {
            let launch = Button::with_label(&gettext("Play via Steam"));
            launch.add_css_class("suggested-action");
            launch.set_tooltip_text(Some(&gettext(
                "Ask the system to open this game through Steam. Waypoint cannot confirm that the game starts.",
            )));
            let manager_for_launch = manager.clone();
            let status_for_launch = status.clone();
            let rows_for_launch = Rc::downgrade(rows);
            let refresh_for_launch = refresh_button.clone();
            let installation_id = id.clone();
            let provider_product_id = installation.provider_product_id.clone().unwrap_or_default();
            launch.connect_clicked(move |button| {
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
                                && response.get("selected").and_then(Value::as_bool)
                                    == Some(true) =>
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
            actions.append(&launch);
        }

        if present {
            let select = Button::with_label(&gettext("Manage Mods"));
            if !standard_launch_available {
                select.add_css_class("suggested-action");
            }
            let manager_for_select = manager.clone();
            let status_for_select = status.clone();
            let rows_for_select = Rc::downgrade(rows);
            let button_for_select = refresh_button.clone();
            let installation_id = id;
            let name_for_select = display_name.clone();
            select.connect_clicked(move |button| {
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
                let game_name = name_for_select.clone();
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
                                rows_for_render.workspace.set_game(Some(game_name));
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
            actions.append(&select);
        }

        card.append(&top);
        if actions.first_child().is_some() {
            card.append(&actions);
        }
        if installation.standard_launch_unavailable_reason.as_deref()
            == Some("multiple-steam-installations")
        {
            let ambiguity = Label::new(Some(&gettext(
                "Multiple Steam installations are registered. Waypoint cannot choose which one to open.",
            )));
            ambiguity.set_wrap(true);
            ambiguity.set_xalign(0.0);
            ambiguity.add_css_class("dimmed");
            card.append(&ambiguity);
        } else if !present {
            let unavailable = Label::new(Some(&gettext(
                "This folder is unavailable. Restore the game installation or remove this saved entry.",
            )));
            unavailable.set_wrap(true);
            unavailable.set_xalign(0.0);
            unavailable.add_css_class("dimmed");
            card.append(&unavailable);
        } else if installation.standard_launch_unavailable_reason.as_deref()
            == Some("launcher-route-unavailable")
        {
            let unavailable = Label::new(Some(&gettext(
                "This folder can be tracked in the library, but Waypoint has no verified standard launch route for it.",
            )));
            unavailable.set_wrap(true);
            unavailable.set_xalign(0.0);
            unavailable.add_css_class("dimmed");
            card.append(&unavailable);
        }

        rows.container.append(&card);
        let key = format!("{}\n{}", display_name, path_text).to_lowercase();
        rows.cards.borrow_mut().push((card, key));
    }
    rows.filter();
}

fn show_installation_details(
    parent: &ApplicationWindow,
    display_name: &str,
    summary: &str,
    metadata: &str,
    evidence: &str,
    path: &str,
) {
    let window = gtk::Window::builder()
        .title(gettext("Installation details"))
        .transient_for(parent)
        .modal(true)
        .default_width(520)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);

    let title = Label::builder()
        .label(display_name)
        .wrap(true)
        .xalign(0.0)
        .build();
    title.add_css_class("title-3");
    let summary_label = Label::builder()
        .label(summary)
        .wrap(true)
        .xalign(0.0)
        .build();
    summary_label.add_css_class("dimmed");
    let metadata_label = Label::builder()
        .label(metadata)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    let evidence_label = Label::builder()
        .label(evidence)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    evidence_label.add_css_class("dimmed");
    let location_label = Label::builder()
        .label(path)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    location_label.add_css_class("dimmed");

    let close = Button::with_label(&gettext("Close"));
    close.set_halign(gtk::Align::End);
    let weak_window = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = weak_window.upgrade() {
            window.close();
        }
    });

    content.append(&title);
    content.append(&summary_label);
    content.append(&metadata_label);
    content.append(&evidence_label);
    content.append(&location_label);
    content.append(&close);
    window.set_child(Some(&content));
    window.present();
}
