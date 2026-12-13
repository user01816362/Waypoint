use super::*;

pub(super) fn refresh_rows(
    manager: &ManagerClient,
    rows: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
    status.set_text("");

    let profiles = match manager.request(json!({"type": "list-profiles"})) {
        Ok(Value::Array(profiles)) => profiles,
        Ok(_) => {
            status.set_text(&gettext("The manager returned an invalid profile list."));
            return;
        }
        Err(error) => {
            status.set_text(&interpolate_error(
                &gettext("Could not load profiles"),
                &error,
            ));
            return;
        }
    };
    let Some(profile) = profiles.iter().find(|profile| {
        profile
            .get("is_current")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }) else {
        status.set_text(&gettext(
            "Select an active profile before editing configuration.",
        ));
        return;
    };
    let Some(profile_id) = profile.get("id").and_then(Value::as_str) else {
        status.set_text(&gettext("The active profile has an invalid identity."));
        return;
    };
    let Some(profile_name) = profile.get("name").and_then(Value::as_str) else {
        status.set_text(&gettext("The active profile has an invalid name."));
        return;
    };
    let Some(profile_revision) = profile.get("revision").and_then(Value::as_u64) else {
        status.set_text(&gettext("The active profile has an invalid revision."));
        return;
    };

    let snapshot = match manager.request(json!({
        "type": "list-profile-mods",
        "profile_id": profile_id,
    })) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            status.set_text(&interpolate_error(
                &gettext("Could not load profile packages"),
                &error,
            ));
            return;
        }
    };
    if snapshot.get("profile_id").and_then(Value::as_str) != Some(profile_id) {
        status.set_text(&gettext(
            "The manager returned packages for a different profile.",
        ));
        return;
    }
    let Some(revision) = snapshot.get("revision").and_then(Value::as_u64) else {
        status.set_text(&gettext("The active profile has an invalid revision."));
        return;
    };
    if revision != profile_revision {
        status.set_text(&gettext(
            "The profile changed while loading. Refresh before editing.",
        ));
        return;
    }
    let Some(mods) = snapshot.get("mods").and_then(Value::as_array) else {
        status.set_text(&gettext(
            "The manager returned an invalid profile package list.",
        ));
        return;
    };
    if mods.is_empty() {
        status.set_text(&gettext("This profile has no packages to configure."));
        return;
    }

    let refresh = make_refresh_action(
        manager.clone(),
        rows,
        status,
        parent,
        Rc::clone(&navigation_enabled),
    );
    for item in mods {
        let Some(package_id) = item.get("package_id").and_then(Value::as_str) else {
            status.set_text(&gettext(
                "The manager returned a package without an identity.",
            ));
            return;
        };
        let Some(version) = item.get("version").and_then(Value::as_str) else {
            status.set_text(&gettext(
                "The manager returned a package without a version.",
            ));
            return;
        };
        let Some(has_override) = item.get("has_config_override").and_then(Value::as_bool) else {
            status.set_text(&gettext(
                "The manager returned an invalid configuration state.",
            ));
            return;
        };
        let Some(config_json) = item.get("config_json").and_then(Value::as_str) else {
            status.set_text(&gettext(
                "The manager returned invalid package configuration.",
            ));
            return;
        };

        let row = crate::responsive_row();
        row.set_child_spacing(14);
        row.add_css_class("card");
        let details = GtkBox::new(Orientation::Vertical, 4);
        details.set_hexpand(true);
        let package_label = Label::builder().label(package_id).xalign(0.0).build();
        package_label.add_css_class("heading");
        let version_label = Label::builder()
            .label(format!("{} {version}", gettext("Version")))
            .xalign(0.0)
            .build();
        version_label.add_css_class("dim-label");
        let state_label = Label::new(Some(&if has_override {
            gettext("Profile override saved")
        } else {
            gettext("No profile override")
        }));
        state_label.set_xalign(0.0);
        details.append(&package_label);
        details.append(&version_label);
        details.append(&state_label);

        let edit = Button::with_label(&gettext("Edit JSON"));
        edit.set_valign(gtk::Align::Center);
        row.append(&details);
        row.append(&edit);
        rows.append(&row);

        edit.connect_clicked({
            let manager = manager.clone();
            let parent = parent.clone();
            let package_id = package_id.to_owned();
            let package_name = package_id.to_owned();
            let profile_id = profile_id.to_owned();
            let profile_name = profile_name.to_owned();
            let config_json = config_json.to_owned();
            let state_label = state_label.clone();
            let refresh = Rc::clone(&refresh);
            let navigation_enabled = Rc::clone(&navigation_enabled);
            move |_| {
                open_editor(
                    &parent,
                    manager.clone(),
                    profile_id.clone(),
                    profile_name.clone(),
                    revision,
                    package_id.clone(),
                    package_name.clone(),
                    config_json.clone(),
                    has_override,
                    state_label.clone(),
                    Rc::clone(&refresh),
                    Rc::clone(&navigation_enabled),
                );
            }
        });
    }
    status.set_text(&interpolate_profile(
        &gettext("Editing configuration in profile: {name}"),
        profile_name,
    ));
}
