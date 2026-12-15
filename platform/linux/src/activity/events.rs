use super::*;

pub(crate) fn refresh_recent_activity(
    manager: &ManagerClient,
    rows: &GtkBox,
    status: &Label,
    completion_status: Option<String>,
) {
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
            Ok(events) => {
                render_recent_activity(&rows, &status_for_render, events, completion_status)
            }
            Err(error) => status_for_render.set_text(&interpolate(
                gettext("Could not load activity: {detail}"),
                &[("detail", &error)],
            )),
        },
    );
}

fn render_recent_activity(
    rows: &GtkBox,
    status: &Label,
    events: Value,
    completion_status: Option<String>,
) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
    status.set_text(completion_status.as_deref().unwrap_or(""));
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
        row.add_css_class("waypoint-card");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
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
    match code {
        "profile_created" => gettext("Profile created"),
        "profile_selected" => gettext("Active profile changed"),
        "profile_cloned" => gettext("Profile duplicated"),
        "profile_renamed" => gettext("Profile renamed"),
        "profile_deleted" => gettext("Profile deleted"),
        "profile_restored" => gettext("Profile restored"),
        "profile_exported" => gettext("Profile exported"),
        "profile_imported" => gettext("Profile imported"),
        "settings_saved" => gettext("Settings saved"),
        "setup_resumed" => gettext("Setup opened or resumed"),
        "setup_advanced" => gettext("Setup step completed"),
        "setup_skipped" => gettext("Setup skipped for now"),
        "setup_reset" => gettext("Setup reset"),
        "setup_installation_selected" => gettext("Setup installation selection changed"),
        "setup_profile_selected" => gettext("Setup profile selected"),
        "setup_reviewed" => gettext("Setup changes reviewed"),
        "package_staging_discarded" => gettext("Incomplete package staging discarded"),
        "package_uninstall_restored" => gettext("Interrupted package removal restored"),
        "manager_request_failed" => gettext("Manager operation failed"),
        _ => gettext("Manager operation"),
    }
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
