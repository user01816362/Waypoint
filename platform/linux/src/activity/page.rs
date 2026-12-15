use super::*;

pub(crate) fn add_activity_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Activity & diagnostics"),
        gettext(
            "The support preview is a snapshot. Preview again after an operation you want included.",
        ),
    );
    let preview_button = Button::with_label(&gettext("Preview support bundle"));
    let save_button = Button::with_label(&gettext("Save preview"));
    let text = TextView::new();
    text.set_editable(false);
    text.set_monospace(true);
    text.set_wrap_mode(gtk::WrapMode::WordChar);
    text.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Redacted support bundle preview",
    ))]);
    let scrolled = ScrolledWindow::builder()
        .min_content_height(200)
        .max_content_height(320)
        .child(&text)
        .build();
    let status = Label::builder().wrap(true).xalign(0.0).build();
    let activity_status = Label::builder().wrap(true).xalign(0.0).build();
    let bundle = Rc::new(RefCell::new(None::<String>));
    let manager_for_activity = manager.clone();
    save_button.set_sensitive(false);
    match manager {
        Ok(manager) => {
            let text_for_preview = text.clone();
            let status_for_preview = status.clone();
            let bundle_for_preview = Rc::clone(&bundle);
            let save_for_preview = save_button.clone();
            let manager_for_preview = manager.clone();
            preview_button.connect_clicked(move |_| {
                text_for_preview.buffer().set_text("");
                *bundle_for_preview.borrow_mut() = None;
                save_for_preview.set_sensitive(false);
                let status_for_completion = status_for_preview.clone();
                let text_for_preview = text_for_preview.clone();
                let bundle_for_preview = bundle_for_preview.clone();
                let save_for_preview = save_for_preview.clone();

                library::submit_command(
                    &manager_for_preview,
                    json!({"type": "preview-diagnostics"}),
                    &status_for_preview,
                    gettext("Preparing redacted support preview…"),
                    move |result| match result {
                        Ok(value) => match serde_json::to_string_pretty(&value) {
                            Ok(bundle) => {
                                text_for_preview.buffer().set_text(&bundle);
                                *bundle_for_preview.borrow_mut() = Some(bundle);
                                save_for_preview.set_sensitive(true);
                                status_for_completion.set_text(&gettext(
                                    "Preview is redacted. Review it before saving.",
                                ));
                            }
                            Err(error) => status_for_completion.set_text(&interpolate(
                                gettext("Could not format the support preview: {detail}"),
                                &[("detail", &error.to_string())],
                            )),
                        },
                        Err(error) => status_for_completion.set_text(&error),
                    },
                );
            });
            let parent = window.clone();
            let status_for_save = status.clone();
            save_button.connect_clicked(move |_| {
                let Some(contents) = bundle.borrow().clone() else {
                    status_for_save
                        .set_text(&gettext("Create a support preview before saving it."));
                    return;
                };
                let dialog = FileDialog::builder()
                    .title(gettext("Save support bundle"))
                    .build();
                dialog.set_initial_name(Some("Waypoint-support-bundle.json"));
                let status = status_for_save.clone();
                dialog.save(
                    Some(&parent),
                    None::<&gtk::gio::Cancellable>,
                    move |result| match result {
                        Ok(file) => match file.path() {
                            Some(path) => {
                                status.set_text(&gettext("Saving support bundle…"));
                                let (sender, receiver) = mpsc::channel();
                                thread::spawn(move || {
                                    let result =
                                        write_user_file_atomically(&path, contents.as_bytes())
                                            .map_err(|error| error.to_string());
                                    let _ = sender.send(result);
                                });
                                gtk::glib::timeout_add_local(
                                    Duration::from_millis(80),
                                    move || match receiver.try_recv() {
                                        Ok(Ok(())) => {
                                            status.set_text(&gettext("Support bundle saved."));
                                            gtk::glib::ControlFlow::Break
                                        }
                                        Ok(Err(detail)) => {
                                            status.set_text(&interpolate(
                                                gettext("Could not save support bundle: {detail}"),
                                                &[("detail", &detail)],
                                            ));
                                            gtk::glib::ControlFlow::Break
                                        }
                                        Err(TryRecvError::Empty) => {
                                            gtk::glib::ControlFlow::Continue
                                        }
                                        Err(TryRecvError::Disconnected) => {
                                            status.set_text(&gettext(
                                                "Support bundle writing stopped before completion.",
                                            ));
                                            gtk::glib::ControlFlow::Break
                                        }
                                    },
                                );
                            }
                            None => status.set_text(&gettext(
                                "The selected save location is not a local file.",
                            )),
                        },
                        Err(error) => status.set_text(&interpolate(
                            gettext("Saving support bundle was canceled or failed: {detail}"),
                            &[("detail", &error.to_string())],
                        )),
                    },
                );
            });
        }
        Err(error) => {
            status.set_text(&error);
            preview_button.set_sensitive(false);
            save_button.set_sensitive(false);
        }
    }
    let actions = responsive_row();
    actions.append(&preview_button);
    actions.append(&save_button);

    let activity_heading = Label::builder()
        .label(gettext("Recent activity"))
        .xalign(0.0)
        .build();
    activity_heading.add_css_class("title-3");
    let clear_activity = Button::with_label(&gettext("Clear recent activity"));
    let refresh_activity = Button::with_label(&gettext("Refresh activity"));
    refresh_activity.set_tooltip_text(Some(&gettext("Load the latest manager activity.")));
    let activity_rows = GtkBox::new(Orientation::Vertical, 6);
    let activity_scrolled = ScrolledWindow::builder()
        .min_content_height(180)
        .max_content_height(320)
        .child(&activity_rows)
        .build();

    let recovery_heading = Label::builder()
        .label(gettext("Package-store recovery"))
        .xalign(0.0)
        .build();
    recovery_heading.add_css_class("title-3");
    let recovery_description = Label::builder()
        .label(gettext("Review incomplete operations in Waypoint's private package store. No game files are changed here."))
        .wrap(true)
        .xalign(0.0)
        .build();
    recovery_description.add_css_class("dimmed");
    let recovery_rows = GtkBox::new(Orientation::Vertical, 6);
    let recovery_scrolled = ScrolledWindow::builder()
        .min_content_height(120)
        .max_content_height(260)
        .child(&recovery_rows)
        .build();
    let recovery_status = Label::builder().wrap(true).xalign(0.0).build();
    let refresh_recovery = Button::with_label(&gettext("Refresh recovery items"));
    match manager_for_activity {
        Ok(manager) => {
            let downloads = GtkBox::new(Orientation::Vertical, 6);
            content.append(&downloads);
            let weak_rows = downloads.downgrade();
            let client = manager.clone();
            let feedback = activity_status.clone();
            let poll_in_flight = Rc::new(Cell::new(false));
            let download_rows: Rc<RefCell<Vec<(u64, Label, Button)>>> =
                Rc::new(RefCell::new(Vec::new()));
            gtk::glib::timeout_add_local(Duration::from_millis(750), move || {
                let Some(rows) = weak_rows.upgrade() else {
                    return gtk::glib::ControlFlow::Break;
                };
                if !rows.is_mapped() || poll_in_flight.get() {
                    return gtk::glib::ControlFlow::Continue;
                }
                poll_in_flight.set(true);
                let worker_client = client.clone();
                let (sender, receiver) = mpsc::channel();
                thread::spawn(move || {
                    let _ = sender.send(worker_client.request(json!({"type": "list-downloads"})));
                });
                let weak_rows_for_result = weak_rows.clone();
                let client_for_result = client.clone();
                let feedback_for_result = feedback.clone();
                let poll_in_flight_for_result = Rc::clone(&poll_in_flight);
                let download_rows_for_result = Rc::clone(&download_rows);
                gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
                    match receiver.try_recv() {
                        Ok(Ok(result)) => {
                            poll_in_flight_for_result.set(false);
                            let Some(rows) = weak_rows_for_result.upgrade() else {
                                return gtk::glib::ControlFlow::Break;
                            };
                            let Some(items) = result["downloads"].as_array() else {
                                return gtk::glib::ControlFlow::Break;
                            };
                            let ids = items
                                .iter()
                                .map(|item| item["id"].as_u64().unwrap_or_default())
                                .collect::<Vec<_>>();
                            let needs_rebuild = {
                                let existing = download_rows_for_result.borrow();
                                existing.len() != ids.len()
                                    || existing
                                        .iter()
                                        .zip(&ids)
                                        .any(|((existing_id, _, _), id)| existing_id != id)
                            };
                            if needs_rebuild {
                                while let Some(child) = rows.first_child() {
                                    rows.remove(&child);
                                }
                                let mut entries = download_rows_for_result.borrow_mut();
                                entries.clear();
                                for &id in &ids {
                                    let row = GtkBox::new(Orientation::Horizontal, 8);
                                    row.add_css_class("card");
                                    row.add_css_class("waypoint-card");
                                    let text = Label::builder()
                                        .xalign(0.0)
                                        .hexpand(true)
                                        .wrap(true)
                                        .build();
                                    row.append(&text);
                                    let cancel = Button::with_label(&gettext("Cancel download"));
                                    let cancel_client = client_for_result.clone();
                                    let cancel_feedback = feedback_for_result.clone();
                                    cancel.connect_clicked(move |button| {
                                        button.set_sensitive(false);
                                        let worker_client = cancel_client.clone();
                                        let (tx, rx) = mpsc::channel();
                                        thread::spawn(move || {
                                            let _ = tx.send(worker_client.request(
                                                json!({"type": "cancel-download", "id": id}),
                                            ));
                                        });
                                        let button = button.clone();
                                        let feedback = cancel_feedback.clone();
                                        gtk::glib::timeout_add_local(
                                            Duration::from_millis(80),
                                            move || match rx.try_recv() {
                                                Ok(Ok(_)) => gtk::glib::ControlFlow::Break,
                                                Ok(Err(error)) => {
                                                    button.set_sensitive(true);
                                                    feedback.set_text(&error);
                                                    gtk::glib::ControlFlow::Break
                                                }
                                                Err(TryRecvError::Empty) => {
                                                    gtk::glib::ControlFlow::Continue
                                                }
                                                Err(TryRecvError::Disconnected) => {
                                                    button.set_sensitive(true);
                                                    gtk::glib::ControlFlow::Break
                                                }
                                            },
                                        );
                                    });
                                    row.append(&cancel);
                                    rows.append(&row);
                                    entries.push((id, text, cancel));
                                }
                            }
                            for ((_, label, cancel), item) in
                                download_rows_for_result.borrow().iter().zip(items)
                            {
                                let title = if item["kind"] == "manager" {
                                    gettext("Waypoint")
                                } else {
                                    gettext("Mods")
                                };
                                label.set_text(&interpolate(
                                    gettext("{title} · {done} of {total} bytes"),
                                    &[
                                        ("title", &title),
                                        ("done", &item["completed_bytes"].to_string()),
                                        ("total", &item["total_bytes"].to_string()),
                                    ],
                                ));
                                if item["cancel_requested"].as_bool() == Some(true) {
                                    cancel.set_sensitive(false);
                                }
                            }
                            gtk::glib::ControlFlow::Break
                        }
                        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                            poll_in_flight_for_result.set(false);
                            gtk::glib::ControlFlow::Break
                        }
                        Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    }
                });
                gtk::glib::ControlFlow::Continue
            });
            let rows_for_refresh = activity_rows.clone();
            let status_for_refresh = activity_status.clone();
            let activity_client = manager.clone();
            refresh_activity.connect_clicked(move |_| {
                refresh_recent_activity(
                    &activity_client,
                    &rows_for_refresh,
                    &status_for_refresh,
                    None,
                );
            });
            refresh_recent_activity(&manager, &activity_rows, &activity_status, None);
            let client = manager.clone();
            let rows = activity_rows.clone();
            let message = activity_status.clone();
            clear_activity.connect_clicked(move |_| {
                let client_for_refresh = client.clone();
                let rows = rows.clone();
                let status = message.clone();
                library::submit_command(
                    &client,
                    json!({"type": "clear-recent-activity"}),
                    &message,
                    gettext("Clearing recent activity…"),
                    move |result| match result {
                        Ok(_) => refresh_recent_activity(
                            &client_for_refresh,
                            &rows,
                            &status,
                            Some(gettext("Recent activity cleared.")),
                        ),
                        Err(error) => status.set_text(&error),
                    },
                );
            });

            let manager_for_recovery = manager.clone();
            let recovery_rows_for_refresh = recovery_rows.clone();
            let recovery_status_for_refresh = recovery_status.clone();
            let window_for_recovery = window.clone();
            refresh_recovery.connect_clicked(move |_| {
                refresh_package_recovery(
                    &manager_for_recovery,
                    &recovery_rows_for_refresh,
                    &recovery_status_for_refresh,
                    &window_for_recovery,
                    None,
                );
            });
            refresh_package_recovery(&manager, &recovery_rows, &recovery_status, window, None);
        }
        Err(error) => {
            refresh_activity.set_sensitive(false);
            clear_activity.set_sensitive(false);
            activity_status.set_text(&error);
            refresh_recovery.set_sensitive(false);
            recovery_status.set_text(&error);
        }
    }

    content.append(&activity_heading);
    let activity_actions = responsive_row();
    activity_actions.append(&refresh_activity);
    activity_actions.append(&clear_activity);
    content.append(&activity_actions);
    content.append(&activity_scrolled);
    content.append(&activity_status);
    content.append(&recovery_heading);
    content.append(&recovery_description);
    content.append(&refresh_recovery);
    content.append(&recovery_scrolled);
    content.append(&recovery_status);
    content.append(&actions);
    content.append(&scrolled);
    content.append(&status);
    let page = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&content)
        .build();
    stack.add_titled_with_icon(
        &page,
        Some("activity"),
        &gettext("Activity"),
        "view-list-symbolic",
    );
}
