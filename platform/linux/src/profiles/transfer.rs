use super::*;

pub(crate) fn copy_profile_share_code(manager: &ManagerClient, profile_id: &str, status: &Label) {
    let feedback = status.clone();
    library::submit_command(
        manager,
        json!({"type": "export-profile-code", "profile_id": profile_id}),
        status,
        gettext("Generating share code…"),
        move |result| match result {
            Ok(value) => match value.get("code").and_then(Value::as_str) {
                Some(code) if !code.is_empty() => {
                    feedback.clipboard().set_text(code);
                    feedback.set_text(&gettext("Share code copied to clipboard."));
                }
                _ => feedback.set_text(&gettext("Manager returned an invalid share code.")),
            },
            Err(error) => feedback.set_text(&error),
        },
    );
}

pub(crate) fn import_profile_code(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
) {
    let dialog = gtk::Window::builder()
        .title(gettext("Import Share Code"))
        .transient_for(parent)
        .modal(true)
        .default_width(480)
        .build();
    let body = GtkBox::new(Orientation::Vertical, 12);
    body.set_margin_top(20);
    body.set_margin_bottom(20);
    body.set_margin_start(20);
    body.set_margin_end(20);

    let prompt = Label::builder()
        .label(gettext(
            "Paste an offline Waypoint preset share code to preview it.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    let entry = Entry::builder()
        .placeholder_text(gettext("Waypoint share code"))
        .hexpand(true)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Preset share code",
    ))]);
    let error_label = Label::builder().wrap(true).xalign(0.0).build();
    error_label.add_css_class("error");

    let actions = responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    let preview_btn = Button::with_label(&gettext("Preview"));
    preview_btn.add_css_class("suggested-action");
    preview_btn.set_sensitive(false);
    actions.append(&cancel);
    actions.append(&preview_btn);

    body.append(&prompt);
    body.append(&entry);
    body.append(&error_label);
    body.append(&actions);
    dialog.set_child(Some(&body));

    let preview_for_changed = preview_btn.clone();
    entry.connect_changed(move |entry| {
        preview_for_changed.set_sensitive(!entry.text().trim().is_empty());
    });
    let preview_for_activate = preview_btn.clone();
    entry.connect_activate(move |_| {
        if preview_for_activate.is_sensitive() {
            preview_for_activate.emit_clicked();
        }
    });

    let dialog_for_cancel = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(dialog) = dialog_for_cancel.upgrade() {
            dialog.close();
        }
    });

    let manager = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let workspace = workspace.clone();
    let parent = parent.clone();
    let entry_for_preview = entry.clone();
    let dialog_for_preview = dialog.downgrade();
    preview_btn.connect_clicked(move |button| {
        let code = entry_for_preview.text().trim().to_owned();
        if code.is_empty() {
            return;
        }
        button.set_sensitive(false);
        error_label.set_text("");

        let button_weak = button.downgrade();
        let error_label = error_label.clone();
        let dialog_weak = dialog_for_preview.clone();
        let parent = parent.clone();
        let manager_for_review = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let workspace = workspace.clone();
        async_bridge::request_async(
            &manager,
            json!({
                "type": "preview-profile-code",
                "code": code
            }),
            move |result| match result {
                Ok(preview) => {
                    if let Some(dialog) = dialog_weak.upgrade() {
                        dialog.close();
                    }
                    render_share_code_review(
                        &parent,
                        &manager_for_review,
                        &list,
                        &status,
                        &workspace,
                        code,
                        preview,
                    );
                }
                Err(error) => {
                    if let Some(button) = button_weak.upgrade() {
                        button.set_sensitive(true);
                    }
                    error_label.set_text(&error);
                }
            },
        );
    });

    dialog.present();
    entry.grab_focus();
}

pub(crate) fn choose_bundle_packages(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    id: &str,
    revision: u64,
    status: &Label,
) {
    let parent = parent.clone();
    let client = manager.clone();
    let profile_id = id.to_owned();
    let feedback = status.clone();
    library::submit_command(
        manager,
        json!({"type": "export-profile", "profile_id": id}),
        status,
        gettext("Preparing preset export…"),
        move |result| {
            let document = match result {
                Ok(value) => value["archive_json"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok()),
                Err(error) => {
                    feedback.set_text(&error);
                    return;
                }
            };
            let Some(mods) = document
                .as_ref()
                .and_then(|v| v["profile"]["mods"].as_object())
            else {
                feedback.set_text(&gettext("Manager returned an invalid preset archive."));
                return;
            };
            let window = gtk::Window::builder()
                .transient_for(&parent)
                .modal(true)
                .title(gettext("Export portable ZIP…"))
                .default_width(420)
                .default_height(360)
                .build();
            let body = GtkBox::new(Orientation::Vertical, 12);
            body.set_margin_top(20);
            body.set_margin_bottom(20);
            body.set_margin_start(20);
            body.set_margin_end(20);
            body.append(
                &Label::builder()
                    .wrap(true)
                    .xalign(0.0)
                    .label(gettext(
                        "Select local packages to include. Save to a new ZIP file.",
                    ))
                    .build(),
            );
            let rows = GtkBox::new(Orientation::Vertical, 6);
            let mut choices = Vec::new();
            for (id, item) in mods {
                if item["source"]["kind"].as_str() == Some("local") {
                    let check = gtk::CheckButton::with_label(id);
                    rows.append(&check);
                    choices.push((id.clone(), check));
                }
            }
            body.append(&ScrolledWindow::builder().vexpand(true).child(&rows).build());
            let actions = responsive_row();
            let cancel = Button::with_label(&gettext("Cancel"));
            let weak_for_cancel = window.downgrade();
            cancel.connect_clicked(move |_| {
                if let Some(window) = weak_for_cancel.upgrade() {
                    window.close();
                }
            });
            let save = Button::with_label(&gettext("Export"));
            save.add_css_class("suggested-action");
            actions.append(&cancel);
            actions.append(&save);
            body.append(&actions);
            window.set_child(Some(&body));
            window.present();
            let weak_window = window.downgrade();
            save.connect_clicked(move |_| {
                let Some(window) = weak_window.upgrade() else {
                    return;
                };
                let selected: Vec<_> = choices
                    .iter()
                    .filter(|(_, c)| c.is_active())
                    .map(|(id, _)| id.clone())
                    .collect();
                let dialog = FileDialog::builder().initial_name("Waypoint.zip").build();
                let client = client.clone();
                let feedback = feedback.clone();
                let id = profile_id.clone();
                let close = window.clone();
                dialog.save(
                    Some(&window),
                    None::<&gtk::gio::Cancellable>,
                    move |result| {
                        let Some(path) = result.ok().and_then(|file| file.path()) else {
                            return;
                        };
                        close.close();
                        let finished = feedback.clone();
                        library::submit_command(
                            &client,
                            json!({
                                "type": "export-profile-bundle",
                                "profile_id": id,
                                "expected_revision": revision,
                                "selected": selected,
                                "archive_path": path
                            }),
                            &feedback,
                            gettext("Saving preset archive…"),
                            move |result| match result {
                                Ok(_) => finished.set_text(&gettext("Portable preset saved.")),
                                Err(error) => finished.set_text(&error),
                            },
                        );
                    },
                );
            });
        },
    );
}

pub(crate) fn export_profile(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    status: &Label,
) {
    let manager = manager.clone();
    let parent = parent.clone();
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let status = status.clone();
    let status_for_dialog = status.clone();
    library::submit_command(
        &manager,
        json!({"type": "export-profile", "profile_id": profile_id}),
        &status,
        gettext("Preparing preset export…"),
        move |result| {
            let archive = match result {
                Ok(value) => value
                    .get("archive_json")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                Err(error) => {
                    status_for_dialog.set_text(&error);
                    return;
                }
            };
            let Some(archive) = archive else {
                status_for_dialog
                    .set_text(&gettext("Manager returned an invalid preset archive."));
                return;
            };
            let dialog = FileDialog::builder()
                .title(gettext("Export preset"))
                .build();
            dialog.set_initial_name(Some(&format!(
                "Waypoint-{}.json",
                profile_name.replace(' ', "-")
            )));
            let status = status_for_dialog.clone();
            dialog.save(
                Some(&parent),
                None::<&gtk::gio::Cancellable>,
                move |result| match result {
                    Ok(file) => match file.path() {
                        Some(path) => {
                            status.set_text(&gettext("Saving preset archive…"));
                            let status_for_done = status.clone();
                            async_bridge::spawn_blocking_ui(
                                move || {
                                    write_user_file_atomically(&path, archive.as_bytes())
                                        .map_err(|error| error.to_string())
                                },
                                move |write_result| match write_result {
                                    Some(Ok(())) => {
                                        status_for_done.set_text(&gettext("Preset exported."));
                                    }
                                    Some(Err(detail)) => status_for_done.set_text(&interpolate(
                                        gettext("Could not save preset: {detail}"),
                                        &[("detail", &detail)],
                                    )),
                                    None => {
                                        status_for_done.set_text(&gettext(
                                            "Preset export stopped before completion.",
                                        ));
                                    }
                                },
                            );
                        }
                        None => status.set_text(&gettext(
                            "The selected export location is not a local file.",
                        )),
                    },
                    Err(error) => status.set_text(&interpolate(
                        gettext("Preset export canceled or failed: {detail}"),
                        &[("detail", &error.to_string())],
                    )),
                },
            );
        },
    );
}

pub(crate) fn import_profile(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A preset request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let dialog = FileDialog::builder()
        .title(gettext("Import preset"))
        .build();
    let manager = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let workspace = workspace.clone();
    let parent_for_dialog = parent.clone();
    let parent_for_callback = parent.clone();
    dialog.open(
        Some(&parent_for_dialog),
        None::<&gtk::gio::Cancellable>,
        move |result| {
            match result {
                Ok(file) => match file.path() {
                    Some(path) => {
                        let is_zip = path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
                        if is_zip {
                            let client = manager.clone();
                            let feedback = status.clone();
                            let workspace = workspace.clone();
                            library::submit_command(
                                &manager,
                                json!({"type": "preview-profile-bundle", "archive_path": path}),
                                &status,
                                gettext("Validating preset archive…"),
                                move |result| match result {
                                    Ok(preview) => {
                                        let command = json!({
                                            "type": "import-profile-bundle",
                                            "archive_path": path,
                                            "expected_sha256": preview["sha256"],
                                            "confirmed": true
                                        });
                                        render_import_review(
                                            &parent_for_callback,
                                            &client,
                                            &list,
                                            &feedback,
                                            &workspace,
                                            command,
                                            preview,
                                        );
                                    }
                                    Err(error) => {
                                        set_profiles_page_busy(&list, false);
                                        feedback.set_text(&error);
                                    }
                                },
                            );
                            return;
                        }
                        status.set_text(&gettext("Reading preset archive…"));
                        let manager = manager.clone();
                        let list = list.clone();
                        let status_for_read = status.clone();
                        let workspace = workspace.clone();
                        let parent = parent_for_callback.clone();
                        async_bridge::spawn_blocking_ui(
                            move || read_profile_archive(&path),
                            move |read_result| match read_result {
                                Some(Ok(archive)) => {
                                    show_import_review(
                                        &parent,
                                        &manager,
                                        &list,
                                        &status_for_read,
                                        &workspace,
                                        archive,
                                    );
                                }
                                Some(Err(error)) => {
                                    set_profiles_page_busy(&list, false);
                                    status_for_read.set_text(&error);
                                }
                                None => {
                                    set_profiles_page_busy(&list, false);
                                    status_for_read.set_text(&gettext(
                                        "Preset import stopped before completion.",
                                    ));
                                }
                            },
                        );
                    }
                    None => {
                        set_profiles_page_busy(&list, false);
                        status.set_text(&gettext("The selected preset file is not a local file."));
                    }
                },
                Err(error) => {
                    set_profiles_page_busy(&list, false);
                    status.set_text(&interpolate(
                        gettext("Preset import canceled or failed: {detail}"),
                        &[("detail", &error.to_string())],
                    ));
                }
            };
        },
    );
}
