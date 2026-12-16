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
    gtk::glib::spawn_future_local(async move {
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

pub(crate) fn launch_active_installation(
    manager: &ManagerClient,
    workspace: &crate::WorkspaceContext,
    launch_button: &Button,
    window: &ApplicationWindow,
) {
    let Some(info) = workspace.active_installation() else {
        return;
    };
    let Some(product_id) = info.provider_product_id else {
        return;
    };
    launch_button.set_sensitive(false);
    let button_for_uri = launch_button.clone();
    let window_for_err = window.clone();
    let manager_for_uri = manager.clone();
    let installation_for_uri = info.id.clone();
    let provider_product_id_for_uri = product_id.clone();
    crate::async_bridge::request_async(
        manager,
        json!({
            "type": "get-standard-launch-uri",
            "installation_id": info.id
        }),
        move |result| match result {
            Ok(response) => {
                let valid_handoff = response.get("handoff_only").and_then(Value::as_bool)
                    == Some(true)
                    && response
                        .get("game_process_tracked")
                        .and_then(Value::as_bool)
                        == Some(false)
                    && response
                        .get("modded_launch_available")
                        .and_then(Value::as_bool)
                        .is_some()
                    && response.get("installation_id").and_then(Value::as_str)
                        == Some(installation_for_uri.as_str())
                    && response.get("provider_product_id").and_then(Value::as_str)
                        == Some(provider_product_id_for_uri.as_str());
                let uri = response.get("uri").and_then(Value::as_str);
                if !valid_handoff
                    || !uri.is_some_and(|uri| {
                        is_supported_steam_uri(uri, &provider_product_id_for_uri)
                    })
                {
                    button_for_uri.set_sensitive(true);
                    show_launch_notice(
                        &window_for_err,
                        &gettext("Launch unavailable"),
                        &gettext(
                            "The manager returned an invalid standard launch route; no application was opened.",
                        ),
                    );
                    return;
                }
                let uri = uri.unwrap_or_default().to_owned();
                let manager_for_record = manager_for_uri.clone();
                let installation_for_record = installation_for_uri.clone();
                let button_for_record = button_for_uri.clone();
                let window_for_record = window_for_err.clone();
                gio::AppInfo::launch_default_for_uri_async(
                    &uri,
                    None::<&gio::AppLaunchContext>,
                    None::<&gio::Cancellable>,
                    move |handoff_result| {
                        let handed_off = handoff_result.is_ok();
                        let err_msg = handoff_result.err().map(|error| error.to_string());
                        crate::async_bridge::request_async(
                            &manager_for_record,
                            json!({
                                "type": "record-standard-launch-handoff",
                                "installation_id": installation_for_record,
                                "handed_off": handed_off
                            }),
                            move |_| {
                                button_for_record.set_sensitive(true);
                                if let Some(detail) = err_msg {
                                    show_launch_notice(
                                        &window_for_record,
                                        &gettext("Could not open Steam"),
                                        &format_message(
                                            gettext(
                                                "The system could not open the Steam launch request: {detail}",
                                            ),
                                            &detail,
                                        ),
                                    );
                                }
                            },
                        );
                    },
                );
            }
            Err(error) => {
                button_for_uri.set_sensitive(true);
                show_launch_notice(&window_for_err, &gettext("Could not launch game"), &error);
            }
        },
    );
}

fn show_launch_notice(window: &ApplicationWindow, heading: &str, body: &str) {
    let dialog = adw::AlertDialog::builder()
        .heading(heading)
        .body(body)
        .close_response("ok")
        .default_response("ok")
        .build();
    let ok = gettext("OK");
    dialog.add_responses(&[("ok", &ok)]);
    dialog.present(Some(window));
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
                    .is_some()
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

pub(super) fn open_launch_options_dialog(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    installation_id: String,
    display_name: String,
) {
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let save_button = Button::with_label(&gettext("Save"));
    save_button.add_css_class("suggested-action");
    save_button.set_sensitive(false);
    header.pack_end(&save_button);
    toolbar.add_top_bar(&header);

    let body = GtkBox::new(Orientation::Vertical, 14);
    body.set_margin_top(16);
    body.set_margin_bottom(20);
    body.set_margin_start(18);
    body.set_margin_end(18);

    let status_label = Label::builder()
        .label(gettext("Loading launch plan…"))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    body.append(&status_label);

    let options_group = adw::PreferencesGroup::builder()
        .title(gettext("Launch options"))
        .description(gettext(
            "Configure custom arguments and Proton DLL overrides for Steam.",
        ))
        .build();
    let custom_args_row = adw::EntryRow::builder()
        .title(gettext("Custom launch arguments"))
        .build();
    let custom_args_tip = gettext("Example: MANGOHUD=1 %command% --skip-intro");
    custom_args_row.set_tooltip_text(Some(&custom_args_tip));
    let proton_override_row = adw::EntryRow::builder()
        .title(gettext("Proton WINEDLLOVERRIDES"))
        .build();
    options_group.add(&custom_args_row);
    options_group.add(&proton_override_row);
    body.append(&options_group);

    let env_label = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    body.append(&env_label);

    let preview_group = adw::PreferencesGroup::builder()
        .title(gettext("Steam Launch Options Preview"))
        .build();
    let preview_box = GtkBox::new(Orientation::Vertical, 8);
    preview_box.add_css_class("card");
    preview_box.add_css_class("waypoint-card");
    let preview_label = Label::builder()
        .label("%command%")
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .css_classes(["monospace"])
        .build();
    let copy_row = GtkBox::new(Orientation::Horizontal, 8);
    let copy_inner = GtkBox::new(Orientation::Horizontal, 6);
    copy_inner.append(&gtk::Image::from_icon_name("edit-copy-symbolic"));
    copy_inner.append(&Label::new(Some(&gettext("Copy Steam Launch Options"))));
    let copy_button = Button::builder().child(&copy_inner).build();
    let copy_feedback = Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["dimmed", "caption"])
        .build();
    copy_row.append(&copy_button);
    copy_row.append(&copy_feedback);
    preview_box.append(&preview_label);
    preview_box.append(&copy_row);
    preview_group.add(&preview_box);
    body.append(&preview_group);

    let notes_label = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    body.append(&notes_label);

    let scroller = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&body)
        .build();
    toolbar.set_content(Some(&scroller));

    let title = crate::interpolate(
        gettext("Launch Options · {name}"),
        &[("name", &display_name)],
    );
    let dialog = adw::Dialog::builder()
        .title(title)
        .content_width(560)
        .content_height(520)
        .child(&toolbar)
        .build();

    let preview_for_copy = preview_label.clone();
    let feedback_for_copy = copy_feedback.clone();
    copy_button.connect_clicked(move |button| {
        let text = preview_for_copy.text();
        if !text.is_empty() {
            button.clipboard().set_text(&text);
            feedback_for_copy.set_text(&gettext("Copied to clipboard."));
        }
    });

    let preview_state = Rc::new(RefCell::new(LaunchPlanPreviewState::default()));
    let syncing_fields = Rc::new(Cell::new(false));
    let update_live_preview: Rc<dyn Fn()> = {
        let custom_args_row = custom_args_row.clone();
        let proton_override_row = proton_override_row.clone();
        let preview_label = preview_label.clone();
        let copy_feedback = copy_feedback.clone();
        let preview_state = Rc::clone(&preview_state);
        let syncing_fields = Rc::clone(&syncing_fields);
        Rc::new(move || {
            if syncing_fields.get() {
                return;
            }
            copy_feedback.set_text("");
            let preview = build_live_steam_launch_options_preview(
                &custom_args_row.text(),
                &proton_override_row.text(),
                &preview_state.borrow(),
            );
            preview_label.set_text(&preview);
        })
    };
    let on_args_changed = Rc::clone(&update_live_preview);
    custom_args_row.connect_changed(move |_| on_args_changed());
    let on_override_changed = Rc::clone(&update_live_preview);
    proton_override_row.connect_changed(move |_| on_override_changed());

    let apply_plan: Rc<dyn Fn(&Value)> = {
        let custom_args_row = custom_args_row.clone();
        let proton_override_row = proton_override_row.clone();
        let env_label = env_label.clone();
        let preview_label = preview_label.clone();
        let copy_feedback = copy_feedback.clone();
        let notes_label = notes_label.clone();
        let save_button = save_button.clone();
        let preview_state = Rc::clone(&preview_state);
        let syncing_fields = Rc::clone(&syncing_fields);
        Rc::new(move |plan: &Value| {
            let custom_args = plan
                .pointer("/launch_options/custom_args")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let proton_override = plan
                .pointer("/launch_options/proton_dll_override")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let proton_detected = plan
                .get("proton_detected")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let suggested = plan
                .get("suggested_dll_override")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let preview = plan
                .get("steam_launch_options_preview")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or("%command%");

            *preview_state.borrow_mut() = LaunchPlanPreviewState {
                saved_custom_args: custom_args.to_owned(),
                saved_proton_override: proton_override.trim().to_owned(),
                server_preview: Some(preview.to_owned()),
                proton_detected,
                suggested_dll_override: (!suggested.is_empty()).then(|| suggested.to_owned()),
            };

            syncing_fields.set(true);
            custom_args_row.set_text(custom_args);
            proton_override_row.set_text(proton_override);
            syncing_fields.set(false);
            copy_feedback.set_text("");

            let exec_env = plan
                .get("execution_environment")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let effective = plan
                .get("effective_dll_override")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !suggested.is_empty() {
                proton_override_row.set_tooltip_text(Some(&crate::interpolate(
                    gettext("Suggested override: {value}"),
                    &[("value", suggested)],
                )));
            }
            let env_summary = if proton_detected {
                if effective.is_empty() {
                    crate::interpolate(
                        gettext("Environment: {env} · Proton/Wine detected"),
                        &[("env", exec_env)],
                    )
                } else {
                    crate::interpolate(
                        gettext(
                            "Environment: {env} · Proton/Wine detected · Active WINEDLLOVERRIDES: {override}",
                        ),
                        &[("env", exec_env), ("override", effective)],
                    )
                }
            } else {
                crate::interpolate(gettext("Environment: {env}"), &[("env", exec_env)])
            };
            env_label.set_text(&env_summary);

            preview_label.set_text(preview);

            let notes = plan
                .get("notes")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            notes_label.set_text(&notes);
            notes_label.set_visible(!notes.is_empty());
            save_button.set_sensitive(true);
        })
    };

    let apply_for_load = Rc::clone(&apply_plan);
    let status_for_load = status_label.clone();
    crate::async_bridge::request_async(
        manager,
        json!({
            "type": "get-launch-plan",
            "installation_id": installation_id
        }),
        move |result| match result {
            Ok(plan) => {
                apply_for_load(&plan);
                status_for_load.set_text(&gettext(
                    "Paste the Steam Launch Options preview into Steam Properties → General.",
                ));
            }
            Err(error) => {
                status_for_load.set_text(&format_message(
                    gettext("Could not load launch plan: {detail}"),
                    &error,
                ));
            }
        },
    );

    let manager_for_save = manager.clone();
    let args_for_save = custom_args_row;
    let override_for_save = proton_override_row;
    let status_for_save = status_label;
    let apply_for_save = apply_plan;
    save_button.connect_clicked(move |button| {
        button.set_sensitive(false);
        status_for_save.set_text(&gettext("Saving launch options…"));
        let custom_args = args_for_save.text().to_string();
        let override_text = override_for_save.text().trim().to_owned();
        let proton_dll_override = if override_text.is_empty() {
            Value::Null
        } else {
            Value::String(override_text)
        };
        let button_done = button.clone();
        let status_done = status_for_save.clone();
        let apply_done = Rc::clone(&apply_for_save);
        crate::async_bridge::request_async(
            &manager_for_save,
            json!({
                "type": "set-installation-launch-options",
                "installation_id": installation_id,
                "custom_args": custom_args,
                "proton_dll_override": proton_dll_override
            }),
            move |result| {
                button_done.set_sensitive(true);
                match result {
                    Ok(value) => {
                        if let Some(plan) = value.get("launch_plan") {
                            apply_done(plan);
                        }
                        status_done.set_text(&gettext("Launch options saved."));
                    }
                    Err(error) => {
                        status_done.set_text(&format_message(
                            gettext("Could not save launch options: {detail}"),
                            &error,
                        ));
                    }
                }
            },
        );
    });

    dialog.present(Some(parent));
}

#[derive(Default)]
struct LaunchPlanPreviewState {
    saved_custom_args: String,
    saved_proton_override: String,
    server_preview: Option<String>,
    proton_detected: bool,
    suggested_dll_override: Option<String>,
}

fn build_live_steam_launch_options_preview(
    custom_args: &str,
    proton_override: &str,
    state: &LaunchPlanPreviewState,
) -> String {
    let trimmed_override = proton_override.trim();
    let unchanged =
        custom_args == state.saved_custom_args && trimmed_override == state.saved_proton_override;
    if unchanged {
        let server = state.server_preview.as_deref().unwrap_or_default();
        if !server.is_empty() {
            return server.to_owned();
        }
    }

    let trimmed_args = custom_args.trim();
    let suggested = state.suggested_dll_override.as_deref().unwrap_or_default();
    let effective_override = if !trimmed_override.is_empty() {
        Some(trimmed_override)
    } else if state.proton_detected && !suggested.is_empty() {
        Some(suggested)
    } else {
        None
    };

    let mut parts = Vec::new();
    if let Some(dll) = effective_override {
        let base = strip_dll_suffix(dll).to_ascii_lowercase();
        if !base.is_empty() && !trimmed_args.contains("WINEDLLOVERRIDES=") {
            let quoted = escape_double_quoted(&base);
            parts.push(format!("WINEDLLOVERRIDES=\"{quoted}=n,b\""));
        }
    }

    if !trimmed_args.is_empty() {
        if trimmed_args
            .split_whitespace()
            .any(|token| token == "%command%")
        {
            parts.push(trimmed_args.to_owned());
        } else {
            let mut rest = trimmed_args;
            while !rest.is_empty() {
                let token_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let token = &rest[..token_end];
                if !is_valid_env_assignment_token(token) {
                    break;
                }
                parts.push(token.to_owned());
                rest = rest[token_end..].trim_start();
            }
            parts.push("%command%".to_owned());
            if !rest.is_empty() {
                parts.push(rest.to_owned());
            }
        }
    } else if !parts.is_empty() {
        parts.push("%command%".to_owned());
    }

    if parts.is_empty() {
        "%command%".to_owned()
    } else {
        parts.join(" ")
    }
}

fn is_valid_env_assignment_token(token: &str) -> bool {
    if token.contains('"') || token.contains('\'') {
        return false;
    }
    let Some((key, _)) = token.split_once('=') else {
        return false;
    };
    let Some(&first) = key.as_bytes().first() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_')
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn strip_dll_suffix(name: &str) -> &str {
    let Some(split_at) = name.len().checked_sub(4).filter(|&index| index > 0) else {
        return name;
    };
    if name
        .get(split_at..)
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".dll"))
    {
        &name[..split_at]
    } else {
        name
    }
}

fn escape_double_quoted(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '"' | '\\' | '$' | '`') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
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
