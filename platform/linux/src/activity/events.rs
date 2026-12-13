use super::*;

pub(crate) fn refresh_recent_activity(manager: &ManagerClient, rows: &GtkBox, status: &Label) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
    let manager = manager.clone();
    let rows = rows.clone();
    let status = status.clone();
    let status_for_render = status.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-recent-activity", "limit": 100}),
        &status,
        gettext("Loading recent activity…"),
        move |result| match result {
            Ok(events) => render_recent_activity(&rows, &status_for_render, events),
            Err(error) => status_for_render.set_text(&interpolate(
                gettext("Could not load activity: {detail}"),
                &[("detail", &error)],
            )),
        },
    );
}

pub(crate) fn render_recent_activity(rows: &GtkBox, status: &Label, events: Value) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
    status.set_text("");
    let Some(events) = events.as_array() else {
        status.set_text(&gettext("The manager returned an invalid activity list."));
        return;
    };
    if events.is_empty() {
        rows.append(
            &Label::builder()
                .label(gettext("No activity has been recorded yet."))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        return;
    }
    for event in events {
        let timestamp = event
            .get("timestamp_unix_millis")
            .and_then(Value::as_u64)
            .map(format_activity_timestamp)
            .unwrap_or_else(|| gettext("Unknown time"));
        let code = event
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let component = event
            .get("component")
            .and_then(Value::as_str)
            .map(activity_component_label)
            .unwrap_or_else(|| gettext("Manager"));
        let level = event
            .get("level")
            .and_then(Value::as_str)
            .map(activity_level_label)
            .unwrap_or_else(|| gettext("Information"));

        let row = GtkBox::new(Orientation::Vertical, 4);
        row.add_css_class("card");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(6);
        row.set_margin_end(6);
        row.append(
            &Label::builder()
                .label(format!("{timestamp} · {}", activity_title(code)))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        row.append(
            &Label::builder()
                .label(format!("{component} · {level}"))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        rows.append(&row);
    }
}

pub(crate) fn format_activity_timestamp(timestamp_unix_millis: u64) -> String {
    i64::try_from(timestamp_unix_millis / 1_000)
        .ok()
        .and_then(|timestamp| gtk::glib::DateTime::from_unix_local(timestamp).ok())
        .and_then(|date| date.format("%x %X").ok())
        .map(|formatted| formatted.to_string())
        .unwrap_or_else(|| gettext("Unknown time"))
}

fn activity_title(code: &str) -> String {
    let key = match code {
        "profile_created" => "Profile created",
        "profile_selected" => "Active profile changed",
        "profile_cloned" => "Profile duplicated",
        "profile_renamed" => "Profile renamed",
        "profile_deleted" => "Profile deleted",
        "profile_restored" => "Profile restored",
        "profile_exported" => "Profile exported",
        "profile_imported" => "Profile imported",
        "settings_saved" => "Settings saved",
        "setup_resumed" => "Setup opened or resumed",
        "setup_advanced" => "Setup step completed",
        "setup_skipped" => "Setup skipped for now",
        "setup_reset" => "Setup reset",
        "setup_installation_selected" => "Setup installation selection changed",
        "setup_profile_selected" => "Setup profile selected",
        "setup_reviewed" => "Setup changes reviewed",
        "manager_request_failed" => "Manager operation failed",
        _ => "Manager operation",
    };
    gettext(key)
}

fn activity_component_label(component: &str) -> String {
    match component {
        "catalog" => gettext("Catalog"),
        "package" => gettext("Package"),
        "profile" => gettext("Profile"),
        "loader" => gettext("Loader"),
        "payload" => gettext("Game integration"),
        "update" => gettext("Update"),
        "recovery" => gettext("Recovery"),
        _ => gettext("Manager"),
    }
}

fn activity_level_label(level: &str) -> String {
    match level {
        "warning" => gettext("Warning"),
        "error" => gettext("Error"),
        _ => gettext("Information"),
    }
}
