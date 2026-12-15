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
    let expected_generation = ws.profile_generation.get().wrapping_add(1);
    ws.profile_generation.set(expected_generation);
    clear_box(&ws.package_rows);
    ws.package_buttons.borrow_mut().clear();
    clear_box(&ws.editor_host);
    ws.set_status(&gettext("Loading profile configuration…"));

    let worker_manager = ws.manager.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let outcome = load_profile_configuration(&worker_manager);
        let _ = sender.send(outcome);
    });

    let ws_for_result = ws.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(outcome) => {
                if ws_for_result.profile_generation.get() != expected_generation {
                    return gtk::glib::ControlFlow::Break;
                }
                render_loaded_workspace(&ws_for_result, outcome);
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                if ws_for_result.profile_generation.get() == expected_generation {
                    ws_for_result.status.set_text(&gettext(
                        "Configuration loading stopped before returning a result.",
                    ));
                }
                gtk::glib::ControlFlow::Break
            }
        }
    });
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
                "Select an active profile before editing configuration.",
            ));
            return;
        }
        ConfigLoadOutcome::InvalidProfileList => {
            ws.set_status(&gettext("The manager returned an invalid profile list."));
            return;
        }
        ConfigLoadOutcome::InvalidProfileIdentity => {
            ws.set_status(&gettext("The active profile has an invalid identity."));
            return;
        }
        ConfigLoadOutcome::InvalidProfileName => {
            ws.set_status(&gettext("The active profile has an invalid name."));
            return;
        }
        ConfigLoadOutcome::InvalidProfileRevision => {
            ws.set_status(&gettext("The active profile has an invalid revision."));
            return;
        }
        ConfigLoadOutcome::ProfilesError(error) => {
            ws.status.set_text(&interpolate_error(
                &gettext("Could not load profiles"),
                &error,
            ));
            return;
        }
        ConfigLoadOutcome::PackagesError(error) => {
            ws.status.set_text(&interpolate_error(
                &gettext("Could not load profile packages"),
                &error,
            ));
            return;
        }
    };

    if snapshot.get("profile_id").and_then(Value::as_str) != Some(profile_id.as_str()) {
        ws.status.set_text(&gettext(
            "The manager returned packages for a different profile.",
        ));
        return;
    }
    let Some(revision) = snapshot.get("revision").and_then(Value::as_u64) else {
        ws.set_status(&gettext("The active profile has an invalid revision."));
        return;
    };
    if revision != profile_revision {
        ws.status.set_text(&gettext(
            "The profile changed while loading. Refresh before editing.",
        ));
        return;
    }
    let Some(mods) = snapshot.get("mods").and_then(Value::as_array) else {
        ws.status.set_text(&gettext(
            "The manager returned an invalid profile package list.",
        ));
        return;
    };

    ws.profile_label.set_text(&interpolate_profile(
        &gettext("Preset: {name}"),
        &profile_name,
    ));

    if mods.is_empty() {
        ws.set_status(&gettext("This profile has no packages to configure."));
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
        packages.push(ConfigPackageSummary {
            package_id: package_id.to_owned(),
            version: version.to_owned(),
            has_override,
            config_json: config_json.to_owned(),
        });
    }

    let shared_revision = Rc::new(Cell::new(revision));
    let mut initial_choice: Option<ConfigPackageSummary> = None;
    let preferred_id = ws
        .pending_package
        .borrow_mut()
        .take()
        .or_else(|| ws.selected_package.borrow().clone());

    for pkg in &packages {
        let button = build_package_row_button(
            ws,
            &profile_id,
            &profile_name,
            Rc::clone(&shared_revision),
            pkg,
        );
        ws.package_rows.append(&button);
        let mut buttons = ws.package_buttons.borrow_mut();
        buttons.push((pkg.package_id.clone(), button));
        drop(buttons);

        if preferred_id.as_deref() == Some(pkg.package_id.as_str()) {
            initial_choice = Some(pkg.clone());
        }
    }

    ws.status.set_text("");
    if let Some(selected) = initial_choice.or_else(|| packages.first().cloned()) {
        select_package_button(ws, &selected.package_id);
        load_package_editor(ws, profile_id, profile_name, shared_revision, selected);
    }
}

fn build_package_row_button(
    ws: &ConfigWorkspace,
    profile_id: &str,
    profile_name: &str,
    revision: Rc<Cell<u64>>,
    pkg: &ConfigPackageSummary,
) -> Button {
    let inner = GtkBox::new(Orientation::Vertical, 2);
    inner.set_margin_top(4);
    inner.set_margin_bottom(4);
    let title = Label::builder()
        .label(&pkg.package_id)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .build();
    title.add_css_class("heading");
    let sub_text = if pkg.has_override {
        format!("{} · {}", pkg.version, gettext("Modified"))
    } else {
        pkg.version.clone()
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
    button.set_tooltip_text(Some(&pkg.package_id));

    let ws_for_click = ws.clone();
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let pkg = pkg.clone();
    button.connect_clicked(move |_| {
        select_package_button(&ws_for_click, &pkg.package_id);
        load_package_editor(
            &ws_for_click,
            profile_id.clone(),
            profile_name.clone(),
            Rc::clone(&revision),
            pkg.clone(),
        );
    });
    button
}

fn select_package_button(ws: &ConfigWorkspace, package_id: &str) {
    *ws.selected_package.borrow_mut() = Some(package_id.to_owned());
    for (id, button) in ws.package_buttons.borrow().iter() {
        if id == package_id {
            button.add_css_class("waypoint-card-active");
        } else {
            button.remove_css_class("waypoint-card-active");
        }
    }
}
