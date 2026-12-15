use super::*;

pub(super) fn confirm_remove_installation(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    installation_id: String,
    remove_button: &Button,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) {
    let title = gettext("Remove this installation from the library?");
    let detail = gettext(
        "This removes only Waypoint’s saved library entry. It does not delete or modify the game files.",
    );
    let dialog = AlertDialog::builder().message(title).detail(detail).build();
    let buttons = [gettext("Cancel"), gettext("Remove from Library")];
    dialog.set_buttons(&buttons.iter().map(String::as_str).collect::<Vec<_>>());
    dialog.set_cancel_button(0);
    dialog.set_default_button(0);
    let parent = parent.clone();
    let manager = manager.clone();
    let remove_button = remove_button.clone();
    let rows = rows.clone();
    let status = status.clone();
    let refresh_button = refresh_button.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let confirmed = dialog.choose_future(Some(&parent)).await.ok() == Some(1);
        if !confirmed {
            return;
        }
        remove_button.set_sensitive(false);
        let status_for_result = status.clone();
        let manager_for_render = manager.clone();
        let rows_for_render = rows.clone();
        let button_for_render = refresh_button.clone();
        let remove_button_for_result = remove_button.clone();
        let expected_installation_id = installation_id.clone();
        submit_command(
            &manager,
            json!({
                "type": "remove-game-installation",
                "installation_id": installation_id,
                "confirmed": true
            }),
            &status,
            gettext("Removing the saved library entry…"),
            move |result| {
                remove_button_for_result.set_sensitive(true);
                match result {
                    Ok(response)
                        if response.get("installation_id").and_then(Value::as_str)
                            == Some(expected_installation_id.as_str())
                            && response.get("removed").and_then(Value::as_bool) == Some(true)
                            && response.get("game_files_modified").and_then(Value::as_bool)
                                == Some(false) =>
                    {
                        let message = gettext(
                            "The installation was removed from the library. Game files were not modified.",
                        );
                        status_for_result.set_text(&message);
                        refresh_installations(
                            &manager_for_render,
                            &rows_for_render,
                            &status_for_result,
                            &button_for_render,
                            Some(message),
                        );
                    }
                    Ok(_) => status_for_result.set_text(&gettext(
                        "The manager returned an unexpected removal result; refresh the library to verify its state.",
                    )),
                    Err(error) => status_for_result.set_text(&format_message(
                        gettext("Could not remove this library entry: {detail}"),
                        &error,
                    )),
                }
            },
        );
    });
}

pub(super) fn start_standard_handoff(
    manager: &ManagerClient,
    installation_id: String,
    provider_product_id: String,
    launch_button: &Button,
    status: &Label,
) {
    let button_for_uri = launch_button.clone();
    let manager_for_uri = manager.clone();
    let installation_for_uri = installation_id.clone();
    let provider_product_id_for_uri = provider_product_id.clone();
    let status_for_uri = status.clone();
    submit_command(
        manager,
        json!({
            "type": "get-standard-launch-uri",
            "installation_id": installation_id
        }),
        status,
        gettext("Preparing the standard game launcher handoff…"),
        move |result| {
            let response = match result {
                Ok(response) => response,
                Err(error) => {
                    button_for_uri.set_sensitive(true);
                    status_for_uri.set_text(&format_message(
                        gettext("Could not prepare the standard launch: {detail}"),
                        &error,
                    ));
                    return;
                }
            };
            let valid_handoff = response.get("handoff_only").and_then(Value::as_bool) == Some(true)
                && response
                    .get("game_process_tracked")
                    .and_then(Value::as_bool)
                    == Some(false)
                && response
                    .get("modded_launch_available")
                    .and_then(Value::as_bool)
                    == Some(false)
                && response.get("installation_id").and_then(Value::as_str)
                    == Some(installation_for_uri.as_str())
                && response.get("provider_product_id").and_then(Value::as_str)
                    == Some(provider_product_id_for_uri.as_str());
            let uri = response.get("uri").and_then(Value::as_str);
            if !valid_handoff
                || !uri.is_some_and(|uri| is_supported_steam_uri(uri, &provider_product_id_for_uri))
            {
                button_for_uri.set_sensitive(true);
                status_for_uri.set_text(&gettext(
                    "The manager returned an invalid standard launch route; no application was opened.",
                ));
                return;
            }
            status_for_uri.set_text(&gettext(
                "Opening the game through Steam. This handoff does not confirm that the game starts…",
            ));
            let uri = uri.unwrap_or_default().to_owned();
            let manager_for_record = manager_for_uri.clone();
            let installation_for_record = installation_for_uri.clone();
            let status_for_record = status_for_uri.clone();
            let button_for_record = button_for_uri.clone();
            gio::AppInfo::launch_default_for_uri_async(
                &uri,
                None::<&gio::AppLaunchContext>,
                None::<&gio::Cancellable>,
                move |result| {
                    let handed_off = result.is_ok();
                    let status_for_complete = status_for_record.clone();
                    let button_for_complete = button_for_record.clone();
                    submit_command(
                        &manager_for_record,
                        json!({
                            "type": "record-standard-launch-handoff",
                            "installation_id": installation_for_record,
                            "handed_off": handed_off
                        }),
                        &status_for_record,
                        gettext("Recording the launcher handoff result…"),
                        move |record_result| {
                            button_for_complete.set_sensitive(true);
                            let actual_result = match result {
                                Ok(()) => gettext(
                                    "The system accepted the Steam launch request. This does not confirm that the game started.",
                                ),
                                Err(error) => format_message(
                                    gettext(
                                        "The system could not open the Steam launch request: {detail}",
                                    ),
                                    &error.to_string(),
                                ),
                            };
                            match record_result {
                                Ok(response)
                                    if response.get("recorded").and_then(Value::as_bool)
                                        == Some(true) =>
                                {
                                    set_live_status(&status_for_complete, &actual_result);
                                }
                                Ok(_) => set_live_status(
                                    &status_for_complete,
                                    &crate::interpolate(
                                        gettext(
                                            "{result} Waypoint returned an invalid handoff recording result.",
                                        ),
                                        &[("result", &actual_result)],
                                    ),
                                ),
                                Err(error) => {
                                    let message = crate::interpolate(
                                        gettext(
                                            "{result} Waypoint could not record this handoff result: {detail}",
                                        ),
                                        &[("result", &actual_result), ("detail", &error)],
                                    );
                                    set_live_status(&status_for_complete, &message);
                                }
                            }
                        },
                    );
                },
            );
        },
    );
}

fn is_supported_steam_uri(uri: &str, expected_app_id: &str) -> bool {
    if expected_app_id.is_empty()
        || !expected_app_id
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return false;
    }
    uri == format!("steam://rungameid/{expected_app_id}")
}
