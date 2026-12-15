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
    let rows = rows.clone();
    let status_for_render = status.clone();
    library::submit_command(
        manager,
        json!({"type": "list-recent-activity", "limit": 100}),
        status,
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
        let empty = Label::builder()
            .label(gettext("No activity recorded yet."))
            .wrap(true)
            .xalign(0.0)
            .build();
        empty.add_css_class("dimmed");
        rows.append(&empty);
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

        let row = GtkBox::new(Orientation::Vertical, 2);
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        let headline = Label::builder()
            .label(format!("{timestamp} · {}", activity_title(code)))
            .wrap(true)
            .xalign(0.0)
            .build();
        let meta = Label::builder()
            .label(format!("{component} · {level}"))
            .wrap(true)
            .xalign(0.0)
            .build();
        meta.add_css_class("dimmed");
        meta.add_css_class("caption");
        row.append(&headline);
        row.append(&meta);
        rows.append(&row);
    }
}

fn format_activity_timestamp(timestamp_unix_millis: u64) -> String {
    i64::try_from(timestamp_unix_millis / 1_000)
        .ok()
        .and_then(|timestamp| gtk::glib::DateTime::from_unix_local(timestamp).ok())
        .and_then(|date| date.format("%x %X").ok())
        .map(|formatted| formatted.to_string())
        .unwrap_or_else(|| gettext("Unknown time"))
}

fn activity_title(code: &str) -> String {
    match code {
        "app_update_checked" => gettext("Checked for Waypoint app updates"),
        "app_update_operation_failed" => gettext("App update operation failed"),
        "app_update_staged" => gettext("Waypoint app update staged and verified"),
        "catalog_cache_unavailable" => gettext("Catalog cache unavailable"),
        "catalog_disabled" => gettext("Catalog source disabled"),
        "catalog_enabled" => gettext("Catalog source enabled"),
        "catalog_package_download_failed" => gettext("Catalog package download failed"),
        "catalog_packages_staged" => gettext("Catalog packages downloaded and staged"),
        "catalog_refresh_failed" => gettext("Catalog refresh failed"),
        "catalog_refreshed" => gettext("Catalog refreshed"),
        "catalog_source_added" => gettext("Custom catalog source added"),
        "catalog_source_removed" => gettext("Custom catalog source removed"),
        "diagnostic_log_lines_skipped" => gettext("Skipped malformed diagnostic log lines"),
        "download_cancelled" => gettext("Download cancelled"),
        "epic_launcher_manifest_directory_unreadable" => {
            gettext("Epic Games manifest directory could not be read")
        }
        "epic_launcher_manifest_entry_limit" => gettext("Epic Games manifest entry limit reached"),
        "epic_launcher_manifest_entry_unreadable" => {
            gettext("Epic Games manifest file could not be read")
        }
        "epic_launcher_manifest_invalid" => gettext("Epic Games manifest data is invalid"),
        "epic_launcher_manifest_record_skipped" => {
            gettext("Skipped an invalid Epic Games manifest record")
        }
        "epic_launcher_registry_update_failed" => {
            gettext("Could not update library from Epic Games")
        }
        "game_discovery_completed" => gettext("Game installation scan completed"),
        "game_installation_added" => gettext("Game folder added to library"),
        "game_installation_removed" => gettext("Game removed from library"),
        "game_installation_selected" => gettext("Active game changed"),
        "game_registry_unavailable" => gettext("Game library registry is unavailable"),
        "heroic_epic_metadata_invalid" => gettext("Heroic Epic metadata is invalid"),
        "heroic_epic_metadata_unreadable" => gettext("Heroic Epic metadata could not be read"),
        "heroic_gog_metadata_invalid" => gettext("Heroic GOG metadata is invalid"),
        "heroic_gog_metadata_unreadable" => gettext("Heroic GOG metadata could not be read"),
        "heroic_registry_update_failed" => gettext("Could not update library from Heroic"),
        "installation_deployment_committed" => gettext("Preset deployed to game folder"),
        "installation_deployment_failed" => gettext("Game-folder deployment failed"),
        "installation_deployment_recovered" => {
            gettext("Interrupted game-folder deployment recovered")
        }
        "installation_launch_options_saved" => gettext("Launch options saved"),
        "installation_vanilla_restored" => gettext("Game folder restored to vanilla"),
        "local_package_import_failed" => gettext("Local package import failed"),
        "local_package_imported" => gettext("Local package imported"),
        "local_package_profile_save_failed" => {
            gettext("Could not save imported package to preset")
        }
        "local_package_store_retained" => {
            gettext("Removed mod copy retained for preset history")
        }
        "manager_request_failed" => gettext("Manager operation failed"),
        "manager_state_lock_recovered" => gettext("Manager state lock recovered"),
        "official_catalog_source_migrated" => gettext("Included Waypoint catalog source updated"),
        "package_recovery_failed" => gettext("Package recovery operation failed"),
        "package_staging_discarded" => gettext("Incomplete package staging discarded"),
        "package_uninstall_restored" => gettext("Interrupted package removal restored"),
        "profile_bundle_exported" => gettext("Portable preset bundle exported"),
        "profile_bundle_imported" => gettext("Portable preset bundle imported"),
        "profile_cloned" => gettext("Preset duplicated"),
        "profile_code_exported" => gettext("Preset share code exported"),
        "profile_code_imported" => gettext("Preset share code imported"),
        "profile_config_file_reset" => gettext("Mod configuration file reset to default"),
        "profile_config_file_saved" => gettext("Mod configuration file saved"),
        "profile_created" => gettext("Preset created"),
        "profile_deleted" => gettext("Preset deleted"),
        "profile_exported" => gettext("Preset exported"),
        "profile_folder_sync_checked" => gettext("Preset folder sync checked"),
        "profile_folder_sync_resolved" => gettext("Preset folder sync conflict resolved"),
        "profile_imported" => gettext("Preset imported"),
        "profile_load_order_changed" => gettext("Preset load order changed"),
        "profile_mod_configuration_reset" => gettext("Mod JSON override cleared"),
        "profile_mod_configuration_saved" => gettext("Mod JSON override saved"),
        "profile_mod_disabled" => gettext("Mod disabled in preset"),
        "profile_mod_enabled" => gettext("Mod enabled in preset"),
        "profile_mod_ignore_changed" => gettext("Mod ignored version updated"),
        "profile_mod_pin_changed" => gettext("Mod version pin updated"),
        "profile_mod_removed" => gettext("Mod removed from preset"),
        "profile_mods_all_disabled" => gettext("All mods disabled in preset"),
        "profile_mods_all_enabled" => gettext("All eligible mods enabled in preset"),
        "profile_mods_bulk_disabled" => gettext("Selected mods disabled in preset"),
        "profile_mods_bulk_enabled" => gettext("Selected mods enabled in preset"),
        "profile_mods_bulk_removed" => gettext("Selected mods removed from preset"),
        "profile_renamed" => gettext("Preset renamed"),
        "profile_restored" => gettext("Preset revision restored"),
        "profile_selected" => gettext("Active preset changed"),
        "profile_target_changed" => gettext("Preset game scope changed"),
        "settings_saved" => gettext("Settings saved"),
        "setup_advanced" => gettext("Setup step completed"),
        "setup_installation_selected" => gettext("Setup game selection changed"),
        "setup_profile_selected" => gettext("Setup preset selected"),
        "setup_reset" => gettext("Setup reset"),
        "setup_resumed" => gettext("Setup opened or resumed"),
        "setup_reviewed" => gettext("Setup changes reviewed"),
        "setup_skipped" => gettext("Setup skipped for now"),
        "staged_update_recovered" => gettext("Staged app update verified offline"),
        "standard_launch_handed_off" => gettext("Standard Steam launch handed off"),
        "standard_launch_handoff_failed" => gettext("Standard Steam launch handoff failed"),
        "steam_app_manifest_unreadable" => gettext("Steam app manifest could not be read"),
        "steam_library_list_unreadable" => gettext("Steam library list could not be read"),
        "steam_library_unreadable" => gettext("Steam library folder could not be read"),
        "steam_scan_failed" => gettext("Steam library scan failed"),
        "unused_packages_pruned" => gettext("Unused stored packages pruned"),
        _ => gettext("Manager operation"),
    }
}

fn activity_component_label(component: &str) -> String {
    match component {
        "catalog" => gettext("Catalog"),
        "package" => gettext("Package"),
        "profile" => gettext("Preset"),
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
