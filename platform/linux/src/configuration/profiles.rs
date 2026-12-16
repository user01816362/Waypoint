use super::*;

enum ConfigLoadOutcome {
    Ready {
        profile_id: String,
        profile_name: String,
        profile_revision: u64,
        snapshot: Value,
    },
    NoActiveProfile,
    InvalidProfileList,
    InvalidProfileIdentity,
    InvalidProfileName,
    InvalidProfileRevision,
    ProfilesError(String),
    PackagesError(String),
}

pub(super) fn refresh_workspace(ws: &ConfigWorkspace) {
    ws.dirty.clear();
    ws.dirty.clear_save_handler();
    let expected_generation = ws.profile_generation.get().wrapping_add(1);
    ws.profile_generation.set(expected_generation);
    ws.next_editor_generation();
    clear_box(&ws.package_rows);
    ws.package_buttons.borrow_mut().clear();
    clear_box(&ws.editor_host);
    ws.set_status(&gettext("Loading preset configuration…"));

    let worker_manager = ws.manager.clone();
    let ws_for_result = ws.clone();
    spawn_blocking_ui(
        move || load_profile_configuration(&worker_manager),
        move |outcome| {
            if ws_for_result.profile_generation.get() != expected_generation {
                return;
            }
            let Some(outcome) = outcome else {
                ws_for_result.set_status(&gettext(
                    "The Waypoint manager stopped before returning a result.",
                ));
                return;
            };
            render_loaded_workspace(&ws_for_result, outcome);
        },
    );
}

fn load_profile_configuration(manager: &ManagerClient) -> ConfigLoadOutcome {
    let profiles = match manager.request(json!({"type": "list-profiles"})) {
        Ok(Value::Array(profiles)) => profiles,
        Ok(_) => return ConfigLoadOutcome::InvalidProfileList,
        Err(error) => return ConfigLoadOutcome::ProfilesError(error),
    };
    let Some(profile) = profiles.iter().find(|profile| {
        profile
            .get("is_current")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }) else {
        return ConfigLoadOutcome::NoActiveProfile;
    };
    let Some(profile_id) = profile.get("id").and_then(Value::as_str).map(str::to_owned) else {
        return ConfigLoadOutcome::InvalidProfileIdentity;
    };
    let Some(profile_name) = profile
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return ConfigLoadOutcome::InvalidProfileName;
    };
    let Some(profile_revision) = profile.get("revision").and_then(Value::as_u64) else {
        return ConfigLoadOutcome::InvalidProfileRevision;
    };

    let snapshot = match manager.request(json!({
        "type": "list-profile-mods",
        "profile_id": profile_id,
    })) {
        Ok(snapshot) => snapshot,
        Err(error) => return ConfigLoadOutcome::PackagesError(error),
    };
    ConfigLoadOutcome::Ready {
        profile_id,
        profile_name,
        profile_revision,
        snapshot,
    }
}

fn render_loaded_workspace(ws: &ConfigWorkspace, outcome: ConfigLoadOutcome) {
    clear_box(&ws.package_rows);
    ws.package_buttons.borrow_mut().clear();
    clear_box(&ws.editor_host);

    let (profile_id, profile_name, profile_revision, snapshot) = match outcome {
        ConfigLoadOutcome::Ready {
            profile_id,
            profile_name,
            profile_revision,
            snapshot,
        } => (profile_id, profile_name, profile_revision, snapshot),
        ConfigLoadOutcome::NoActiveProfile => {
            ws.profile_label.set_text(&gettext("No active preset"));
            ws.status.set_text(&gettext(
                "Select an active preset before editing configuration.",
            ));
            return;
        }
        ConfigLoadOutcome::InvalidProfileList => {
            ws.set_status(&gettext("The manager returned an invalid preset list."));
            return;
        }
        ConfigLoadOutcome::InvalidProfileIdentity => {
            ws.set_status(&gettext("The active preset has an invalid identity."));
            return;
        }
        ConfigLoadOutcome::InvalidProfileName => {
            ws.set_status(&gettext("The active preset has an invalid name."));
            return;
        }
        ConfigLoadOutcome::InvalidProfileRevision => {
            ws.set_status(&gettext("The active preset has an invalid revision."));
            return;
        }
        ConfigLoadOutcome::ProfilesError(error) => {
            ws.status.set_text(&interpolate_error(
                &gettext("Could not load presets"),
                &error,
            ));
            return;
        }
        ConfigLoadOutcome::PackagesError(error) => {
            ws.status.set_text(&interpolate_error(
                &gettext("Could not load preset packages"),
                &error,
            ));
            return;
        }
    };

    if snapshot.get("profile_id").and_then(Value::as_str) != Some(profile_id.as_str()) {
        ws.status.set_text(&gettext(
            "The manager returned packages for a different preset.",
        ));
        return;
    }
    let Some(revision) = snapshot.get("revision").and_then(Value::as_u64) else {
        ws.set_status(&gettext("The active preset has an invalid revision."));
        return;
    };
    if revision != profile_revision {
        ws.status.set_text(&gettext(
            "The preset changed while loading. Refresh before editing.",
        ));
        return;
    }
    let Some(mods) = snapshot.get("mods").and_then(Value::as_array) else {
        ws.status.set_text(&gettext(
            "The manager returned an invalid preset package list.",
        ));
        return;
    };

    ws.profile_label.set_text(&interpolate_profile(
        &gettext("Preset: {name}"),
        &profile_name,
    ));

    if mods.is_empty() {
        ws.set_status(&gettext("This preset has no packages to configure."));
        return;
    }

    let mut packages = Vec::with_capacity(mods.len());
    for item in mods {
        let Some(package_id) = item.get("package_id").and_then(Value::as_str) else {
            ws.status.set_text(&gettext(
                "The manager returned a package without an identity.",
            ));
            return;
        };
        let Some(version) = item.get("version").and_then(Value::as_str) else {
            ws.set_status(&gettext(
                "The manager returned a package without a version.",
            ));
            return;
        };
        let Some(has_override) = item.get("has_config_override").and_then(Value::as_bool) else {
            ws.status.set_text(&gettext(
                "The manager returned an invalid configuration state.",
            ));
            return;
        };
        let Some(config_json) = item.get("config_json").and_then(Value::as_str) else {
            ws.status.set_text(&gettext(
                "The manager returned invalid package configuration.",
            ));
            return;
        };
        let summary = ConfigPackageSummary {
            package_id: package_id.to_owned(),
            version: version.to_owned(),
            has_override,
            config_json: config_json.to_owned(),
        };
        packages.push(Rc::new(RefCell::new(summary)));
    }

    let shared_revision = Rc::new(Cell::new(revision));
    let mut initial_choice: Option<SharedConfigPackage> = None;
    let preferred_id = ws
        .pending_package
        .borrow_mut()
        .take()
        .or_else(|| ws.selected_package.borrow().clone());

    for pkg in &packages {
        let row = build_package_row_button(
            ws,
            &profile_id,
            &profile_name,
            Rc::clone(&shared_revision),
            Rc::clone(pkg),
        );
        ws.package_rows.append(&row.button);
        let package_id = row.package_id.clone();
        ws.package_buttons.borrow_mut().push(row);

        if preferred_id.as_deref() == Some(package_id.as_str()) {
            initial_choice = Some(Rc::clone(pkg));
        }
    }

    ws.status.set_text("");
    if let Some(selected) = initial_choice.or_else(|| packages.first().cloned()) {
        let selected_id = selected.borrow().package_id.clone();
        select_package_button(ws, &selected_id);
        load_package_editor(ws, profile_id, profile_name, shared_revision, selected);
    }
}

fn build_package_row_button(
    ws: &ConfigWorkspace,
    profile_id: &str,
    profile_name: &str,
    revision: Rc<Cell<u64>>,
    pkg: SharedConfigPackage,
) -> PackageRowButton {
    let summary = pkg.borrow();
    let package_id = summary.package_id.clone();
    let version = summary.version.clone();
    let has_override = summary.has_override;
    drop(summary);

    let inner = GtkBox::new(Orientation::Vertical, 2);
    inner.set_margin_top(4);
    inner.set_margin_bottom(4);
    let title = Label::builder()
        .label(&package_id)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    title.add_css_class("heading");
    let sub_text = if has_override {
        format!("{version} · {}", gettext("Modified"))
    } else {
        version
    };
    let subtitle = Label::builder()
        .label(sub_text)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    subtitle.add_css_class("dimmed");
    subtitle.add_css_class("caption");
    inner.append(&title);
    inner.append(&subtitle);

    let button = Button::builder().has_frame(false).child(&inner).build();
    button.add_css_class("card");
    button.set_tooltip_text(Some(&package_id));

    let ws_for_click = ws.clone();
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let click_package_id = package_id.clone();
    button.connect_clicked(move |_| {
        if ws_for_click.selected_package.borrow().as_deref() == Some(click_package_id.as_str()) {
            if ws_for_click.split_view.is_collapsed() {
                ws_for_click.split_view.set_show_sidebar(false);
            }
            return;
        }
        let open_selected = {
            let ws_for_open = ws_for_click.clone();
            let profile_id = profile_id.clone();
            let profile_name = profile_name.clone();
            let revision = Rc::clone(&revision);
            let pkg = Rc::clone(&pkg);
            let open_package_id = click_package_id.clone();
            move || {
                if ws_for_open.split_view.is_collapsed() {
                    ws_for_open.split_view.set_show_sidebar(false);
                }
                select_package_button(&ws_for_open, &open_package_id);
                load_package_editor(&ws_for_open, profile_id, profile_name, revision, pkg);
            }
        };
        if ws_for_click.dirty.is_dirty() {
            confirm_unsaved_changes(
                &ws_for_click.parent,
                &ws_for_click.dirty,
                &gettext("Unsaved configuration changes"),
                &gettext("Save or discard your configuration edits before switching packages?"),
                open_selected,
            );
        } else {
            open_selected();
        }
    });
    PackageRowButton {
        package_id,
        button,
        subtitle,
    }
}

fn select_package_button(ws: &ConfigWorkspace, package_id: &str) {
    *ws.selected_package.borrow_mut() = Some(package_id.to_owned());
    for row in ws.package_buttons.borrow().iter() {
        if row.package_id == package_id {
            row.button.add_css_class("waypoint-card-active");
        } else {
            row.button.remove_css_class("waypoint-card-active");
        }
    }
}
