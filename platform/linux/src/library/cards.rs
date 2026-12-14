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
    if installations.is_empty() {
        let empty = GtkBox::new(Orientation::Vertical, 12);
        empty.add_css_class("card");
        empty.set_margin_top(16);
        empty.set_margin_bottom(16);
        let icon = gtk::Image::from_icon_name("applications-games-symbolic");
        icon.set_pixel_size(48);
        icon.add_css_class("dim-label");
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
        let status_line = if !present {
            gettext("Folder is currently unavailable")
        } else if selected {
            gettext("Active installation")
        } else {
            gettext("Available installation")
        };

        let card = GtkBox::new(Orientation::Vertical, 10);
        card.add_css_class("card");
        card.set_hexpand(true);
        let top = GtkBox::new(Orientation::Horizontal, 10);
        top.set_hexpand(true);
        let game_icon = gtk::Image::from_icon_name("applications-games-symbolic");
        game_icon.set_pixel_size(32);
        game_icon.set_valign(gtk::Align::Start);
        let identity = GtkBox::new(Orientation::Vertical, 4);
        identity.set_hexpand(true);
        let title = Label::builder()
            .label(&installation.display_name)
            .xalign(0.0)
            .build();
        title.add_css_class("title-3");
        let metadata = Label::builder()
            .label(if app_id.is_empty() {
                identity_status
            } else {
                format!("{identity_status} · {app_id}")
            })
            .wrap(true)
            .xalign(0.0)
            .selectable(true)
            .build();
        metadata.add_css_class("dim-label");
        identity.append(&title);
        let summary = Label::builder()
            .label(format!("{source} · {game_build}"))
            .wrap(true)
            .xalign(0.0)
            .build();
        summary.add_css_class("dim-label");
        identity.append(&summary);
        let details = gtk::Expander::new(Some(&gettext("Installation details")));
        let evidence_label = Label::builder()
            .label(format_message(
                gettext("Identity evidence: {detail}"),
                &evidence,
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        evidence_label.add_css_class("dim-label");
        let badge = Label::new(Some(&status_line));
        if !selected && present {
            badge.add_css_class("dim-label");
        }
        badge.set_valign(gtk::Align::Start);
        top.append(&game_icon);
        top.append(&identity);
        top.append(&badge);

        let location = Label::builder()
            .label(&installation.path)
            .wrap(true)
            .selectable(true)
            .xalign(0.0)
            .build();
        location.add_css_class("dim-label");
        let actions = crate::responsive_row();

        if present {
            let select = Button::with_label(&gettext("Manage Mods"));
            let manager_for_select = manager.clone();
            let status_for_select = status.clone();
            let rows_for_select = Rc::downgrade(rows);
            let button_for_select = refresh_button.clone();
            let installation_id = id.clone();
            select.connect_clicked(move |button| {
                if selected {
                    if let Some(stack) = rows_for_select.upgrade().and_then(|rows| rows.stack.upgrade()) {
                        stack.set_visible_child_name("mods");
                    }
                    return;
                }
                button.set_sensitive(false);
                let button_for_result = button.clone();
                let manager_for_render = manager_for_select.clone();
                let status_for_render = status_for_select.clone();
                let Some(rows_for_render) = rows_for_select.upgrade() else { return; };
                let refresh_for_render = button_for_select.clone();
                let installation_id_for_validation = installation_id.clone();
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
                                    && response.get("selected").and_then(Value::as_bool) == Some(true) =>
                            {
                                refresh_installations(&manager_for_render, &rows_for_render, &status_for_render, &refresh_for_render, None);
                                if let Some(stack) = rows_for_render.stack.upgrade() {
                                    stack.set_visible_child_name("mods");
                                }
                            }
                            Ok(_) => set_live_status(&status_for_render, &gettext("The manager returned an unexpected selection result; refresh the library.")),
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

        if standard_launch_available && present && selected {
            let launch = Button::with_label(&gettext("Play via Steam"));
            launch.set_tooltip_text(Some(&gettext(
                "Ask the system to open this game through Steam. Waypoint cannot confirm that the game starts.",
            )));
            let manager_for_launch = manager.clone();
            let status_for_launch = status.clone();
            let installation_id = id.clone();
            let provider_product_id = installation.provider_product_id.clone().unwrap_or_default();
            launch.connect_clicked(move |button| {
                button.set_sensitive(false);
                start_standard_handoff(
                    &manager_for_launch,
                    installation_id.clone(),
                    provider_product_id.clone(),
                    button,
                    &status_for_launch,
                );
            });
            actions.append(&launch);
        } else if standard_launch_available && present {
            let active_required = Label::new(Some(&gettext(
                "Set this installation as active before opening it through Steam.",
            )));
            active_required.set_wrap(true);
            active_required.add_css_class("dim-label");
            actions.append(&active_required);
        } else if installation.standard_launch_unavailable_reason.as_deref()
            == Some("multiple-steam-installations")
        {
            let ambiguity = Label::new(Some(&gettext(
                "Multiple Steam installations are registered. Waypoint cannot choose which one to open.",
            )));
            ambiguity.set_wrap(true);
            ambiguity.add_css_class("dim-label");
            actions.append(&ambiguity);
        } else if !present {
            let unavailable = Label::new(Some(&gettext(
                "This folder is unavailable. Restore the game installation or remove this saved entry.",
            )));
            unavailable.set_wrap(true);
            unavailable.add_css_class("dim-label");
            actions.append(&unavailable);
        } else if installation.standard_launch_unavailable_reason.as_deref()
            == Some("launcher-route-unavailable")
        {
            let unavailable = Label::new(Some(&gettext(
                "This folder can be tracked in the library, but Waypoint has no verified standard launch route for it.",
            )));
            unavailable.set_wrap(true);
            unavailable.add_css_class("dim-label");
            actions.append(&unavailable);
        }

        let remove = Button::with_label(&gettext("Remove from Library"));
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
                status_for_remove.set_text(&gettext("Could not open the removal confirmation."));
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
        actions.append(&remove);

        card.append(&top);
        card.append(&actions);
        let info = GtkBox::new(Orientation::Vertical, 4);
        info.append(&metadata);
        info.append(&evidence_label);
        info.append(&location);
        details.set_child(Some(&info));
        card.append(&details);
        rows.container.append(&card);
        let key = format!("{}\n{}", installation.display_name, installation.path).to_lowercase();
        rows.cards.borrow_mut().push((card, key));
    }
    rows.filter();
}
