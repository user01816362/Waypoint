use super::*;

type DownloadRowWidgets = (u64, Label, ProgressBar, Button);

pub(crate) fn attach_header_downloads(
    header: &adw::HeaderBar,
    manager: Option<ManagerClient>,
) -> DownloadNotifier {
    let notifier = DownloadNotifier::default();
    let popover = gtk::Popover::new();
    let body = GtkBox::new(Orientation::Vertical, 8);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.set_size_request(300, -1);

    let heading = Label::builder()
        .label(gettext("Downloads"))
        .xalign(0.0)
        .build();
    heading.add_css_class("heading");
    let rows = GtkBox::new(Orientation::Vertical, 8);
    let feedback = Label::builder().wrap(true).xalign(0.0).build();
    feedback.add_css_class("dimmed");
    feedback.add_css_class("caption");
    body.append(&heading);
    body.append(&rows);
    body.append(&feedback);
    popover.set_child(Some(&body));

    let button = gtk::MenuButton::builder()
        .icon_name("folder-download-symbolic")
        .popover(&popover)
        .visible(false)
        .build();
    let label = gettext("Active downloads");
    button.set_tooltip_text(Some(&label));
    button.update_property(&[gtk::accessible::Property::Label(&label)]);
    header.pack_end(&button);

    let Some(manager) = manager else {
        return notifier;
    };

    let weak_button = button.downgrade();
    let weak_rows = rows.downgrade();
    let weak_popover = popover.downgrade();
    let request_in_flight = Rc::new(Cell::new(false));
    let timer_active = Rc::new(Cell::new(false));
    let grace_polls = Rc::new(Cell::new(0_u8));
    let download_rows: Rc<RefCell<Vec<DownloadRowWidgets>>> = Rc::new(RefCell::new(Vec::new()));

    let poll_once: Rc<dyn Fn(bool)> = {
        let manager = manager.clone();
        let weak_button = weak_button.clone();
        let weak_rows = weak_rows.clone();
        let weak_popover = weak_popover.clone();
        let feedback = feedback.clone();
        let request_in_flight = Rc::clone(&request_in_flight);
        let timer_active = Rc::clone(&timer_active);
        let grace_polls = Rc::clone(&grace_polls);
        let download_rows = Rc::clone(&download_rows);
        Rc::new(move |allow_timer_start: bool| {
            if request_in_flight.replace(true) {
                return;
            }
            let weak_button_for_result = weak_button.clone();
            let weak_rows_for_result = weak_rows.clone();
            let weak_popover_for_result = weak_popover.clone();
            let client_for_result = manager.clone();
            let feedback_for_result = feedback.clone();
            let request_in_flight_for_result = Rc::clone(&request_in_flight);
            let timer_active_for_result = Rc::clone(&timer_active);
            let grace_polls_for_result = Rc::clone(&grace_polls);
            let download_rows_for_result = Rc::clone(&download_rows);
            async_bridge::request_async(
                &manager,
                json!({"type": "list-downloads"}),
                move |result| {
                    request_in_flight_for_result.set(false);
                    let (Some(button), Some(rows)) = (
                        weak_button_for_result.upgrade(),
                        weak_rows_for_result.upgrade(),
                    ) else {
                        grace_polls_for_result.set(0);
                        timer_active_for_result.set(false);
                        return;
                    };
                    let items = match result {
                        Ok(value) => value
                            .get("downloads")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default(),
                        Err(_) => {
                            grace_polls_for_result.set(0);
                            timer_active_for_result.set(false);
                            return;
                        }
                    };
                    button.set_visible(!items.is_empty());
                    if items.is_empty() {
                        if !download_rows_for_result.borrow().is_empty() {
                            while let Some(child) = rows.first_child() {
                                rows.remove(&child);
                            }
                            download_rows_for_result.borrow_mut().clear();
                        }
                        let remaining = grace_polls_for_result.get();
                        if remaining > 0 {
                            grace_polls_for_result.set(remaining - 1);
                        } else {
                            timer_active_for_result.set(false);
                        }
                        return;
                    }
                    grace_polls_for_result.set(0);
                    sync_download_rows(
                        &rows,
                        &items,
                        &client_for_result,
                        &feedback_for_result,
                        &download_rows_for_result,
                    );
                    if allow_timer_start && !timer_active_for_result.replace(true) {
                        schedule_active_download_poll(
                            client_for_result,
                            weak_button_for_result,
                            weak_rows_for_result,
                            weak_popover_for_result,
                            feedback_for_result,
                            request_in_flight_for_result,
                            timer_active_for_result,
                            grace_polls_for_result,
                            download_rows_for_result,
                        );
                    }
                },
            );
        })
    };

    let poll_for_notifier = Rc::clone(&poll_once);
    let timer_for_notifier = Rc::clone(&timer_active);
    let grace_for_notifier = Rc::clone(&grace_polls);
    let manager_for_notifier = manager.clone();
    let weak_button_for_notifier = weak_button.clone();
    let weak_rows_for_notifier = weak_rows.clone();
    let weak_popover_for_notifier = weak_popover.clone();
    let feedback_for_notifier = feedback.clone();
    let in_flight_for_notifier = Rc::clone(&request_in_flight);
    let rows_state_for_notifier = Rc::clone(&download_rows);
    notifier.set(Rc::new(move || {
        grace_for_notifier.set(15);
        poll_for_notifier(true);
        if !timer_for_notifier.replace(true) {
            schedule_active_download_poll(
                manager_for_notifier.clone(),
                weak_button_for_notifier.clone(),
                weak_rows_for_notifier.clone(),
                weak_popover_for_notifier.clone(),
                feedback_for_notifier.clone(),
                Rc::clone(&in_flight_for_notifier),
                Rc::clone(&timer_for_notifier),
                Rc::clone(&grace_for_notifier),
                Rc::clone(&rows_state_for_notifier),
            );
        }
    }));

    let poll_for_show = Rc::clone(&poll_once);
    popover.connect_show(move |_| {
        poll_for_show(true);
    });

    poll_once(true);
    notifier
}

#[expect(
    clippy::too_many_arguments,
    reason = "download polling loop shares UI weak handles and in-flight state"
)]
fn schedule_active_download_poll(
    manager: ManagerClient,
    weak_button: gtk::glib::WeakRef<gtk::MenuButton>,
    weak_rows: gtk::glib::WeakRef<GtkBox>,
    weak_popover: gtk::glib::WeakRef<gtk::Popover>,
    feedback: Label,
    request_in_flight: Rc<Cell<bool>>,
    timer_active: Rc<Cell<bool>>,
    grace_polls: Rc<Cell<u8>>,
    download_rows: Rc<RefCell<Vec<DownloadRowWidgets>>>,
) {
    gtk::glib::timeout_add_local(Duration::from_millis(800), move || {
        if !timer_active.get() {
            return gtk::glib::ControlFlow::Break;
        }
        let (Some(_), Some(_)) = (weak_button.upgrade(), weak_rows.upgrade()) else {
            grace_polls.set(0);
            timer_active.set(false);
            return gtk::glib::ControlFlow::Break;
        };
        if request_in_flight.replace(true) {
            return gtk::glib::ControlFlow::Continue;
        }
        let weak_button_for_result = weak_button.clone();
        let weak_rows_for_result = weak_rows.clone();
        let weak_popover_for_result = weak_popover.clone();
        let client_for_result = manager.clone();
        let feedback_for_result = feedback.clone();
        let request_in_flight_for_result = Rc::clone(&request_in_flight);
        let timer_active_for_result = Rc::clone(&timer_active);
        let grace_polls_for_result = Rc::clone(&grace_polls);
        let download_rows_for_result = Rc::clone(&download_rows);
        async_bridge::request_async(
            &manager,
            json!({"type": "list-downloads"}),
            move |result| {
                request_in_flight_for_result.set(false);
                let (Some(button), Some(rows)) = (
                    weak_button_for_result.upgrade(),
                    weak_rows_for_result.upgrade(),
                ) else {
                    grace_polls_for_result.set(0);
                    timer_active_for_result.set(false);
                    return;
                };
                let items = match result {
                    Ok(value) => value
                        .get("downloads")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default(),
                    Err(_) => {
                        grace_polls_for_result.set(0);
                        timer_active_for_result.set(false);
                        return;
                    }
                };
                button.set_visible(!items.is_empty());
                if items.is_empty() {
                    if !download_rows_for_result.borrow().is_empty() {
                        while let Some(child) = rows.first_child() {
                            rows.remove(&child);
                        }
                        download_rows_for_result.borrow_mut().clear();
                    }
                    if let Some(popover) = weak_popover_for_result.upgrade() {
                        popover.popdown();
                    }
                    let remaining = grace_polls_for_result.get();
                    if remaining > 0 {
                        grace_polls_for_result.set(remaining - 1);
                    } else {
                        timer_active_for_result.set(false);
                    }
                    return;
                }
                grace_polls_for_result.set(0);
                sync_download_rows(
                    &rows,
                    &items,
                    &client_for_result,
                    &feedback_for_result,
                    &download_rows_for_result,
                );
            },
        );
        gtk::glib::ControlFlow::Continue
    });
}

fn sync_download_rows(
    rows: &GtkBox,
    items: &[Value],
    client: &ManagerClient,
    feedback: &Label,
    download_rows: &Rc<RefCell<Vec<DownloadRowWidgets>>>,
) {
    let ids = items
        .iter()
        .map(|item| item["id"].as_u64().unwrap_or_default())
        .collect::<Vec<_>>();
    let needs_rebuild = {
        let existing = download_rows.borrow();
        existing.len() != ids.len()
            || existing
                .iter()
                .zip(&ids)
                .any(|((existing_id, _, _, _), id)| existing_id != id)
    };
    if needs_rebuild {
        while let Some(child) = rows.first_child() {
            rows.remove(&child);
        }
        let mut entries = download_rows.borrow_mut();
        entries.clear();
        for &id in &ids {
            let row = GtkBox::new(Orientation::Vertical, 4);
            let top = GtkBox::new(Orientation::Horizontal, 8);
            let text = Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .build();
            let cancel = Button::with_label(&gettext("Cancel"));
            cancel.add_css_class("flat");
            cancel.set_valign(gtk::Align::Center);
            let cancel_client = client.clone();
            let cancel_feedback = feedback.clone();
            cancel.connect_clicked(move |button| {
                button.set_sensitive(false);
                let button_done = button.clone();
                let feedback_done = cancel_feedback.clone();
                async_bridge::request_async(
                    &cancel_client,
                    json!({"type": "cancel-download", "id": id}),
                    move |result| {
                        if let Err(error) = result {
                            button_done.set_sensitive(true);
                            feedback_done.set_text(&error);
                        }
                    },
                );
            });
            top.append(&text);
            top.append(&cancel);
            let progress = ProgressBar::new();
            row.append(&top);
            row.append(&progress);
            rows.append(&row);
            entries.push((id, text, progress, cancel));
        }
    }
    for ((_, label, progress, cancel), item) in download_rows.borrow().iter().zip(items) {
        let title = if item["kind"] == "manager" {
            gettext("Waypoint")
        } else {
            gettext("Mods")
        };
        let done = item["completed_bytes"].as_u64().unwrap_or_default();
        let total = item["total_bytes"].as_u64().unwrap_or_default();
        let done_text = async_bridge::format_bytes(done);
        let total_text = async_bridge::format_bytes(total);
        label.set_text(&interpolate(
            gettext("{title} · {done} of {total}"),
            &[
                ("title", &title),
                ("done", &done_text),
                ("total", &total_text),
            ],
        ));
        if total > 0 {
            progress.set_fraction((done as f64 / total as f64).clamp(0.0, 1.0));
        } else {
            progress.pulse();
        }
        if item["cancel_requested"].as_bool() == Some(true) {
            cancel.set_sensitive(false);
        }
    }
}

pub(crate) fn build_diagnostics_section(
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    recovery_banner: adw::Banner,
    workspace: WorkspaceContext,
) -> (adw::PreferencesGroup, Rc<dyn Fn()>) {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Diagnostics & recovery"))
        .build();

    let recovery_expander = adw::ExpanderRow::builder()
        .title(gettext("Package recovery"))
        .subtitle(gettext("Incomplete package-store operations"))
        .build();
    let refresh_recovery = Button::from_icon_name("view-refresh-symbolic");
    refresh_recovery.add_css_class("flat");
    refresh_recovery.set_valign(gtk::Align::Center);
    let refresh_recovery_label = gettext("Refresh recovery items");
    refresh_recovery.set_tooltip_text(Some(&refresh_recovery_label));
    refresh_recovery.update_property(&[gtk::accessible::Property::Label(&refresh_recovery_label)]);
    recovery_expander.add_suffix(&refresh_recovery);

    let recovery_box = GtkBox::new(Orientation::Vertical, 6);
    recovery_box.set_margin_top(8);
    recovery_box.set_margin_bottom(8);
    recovery_box.set_margin_start(12);
    recovery_box.set_margin_end(12);
    let recovery_rows = GtkBox::new(Orientation::Vertical, 6);
    let recovery_status = Label::builder().wrap(true).xalign(0.0).build();
    recovery_status.add_css_class("dimmed");
    recovery_status.add_css_class("caption");
    recovery_box.append(&recovery_rows);
    recovery_box.append(&recovery_status);
    recovery_expander.add_row(&recovery_box);
    group.add(&recovery_expander);

    let activity_expander = adw::ExpanderRow::builder()
        .title(gettext("Recent activity"))
        .subtitle(gettext("Manager events and errors"))
        .build();
    let refresh_activity = Button::from_icon_name("view-refresh-symbolic");
    refresh_activity.add_css_class("flat");
    refresh_activity.set_valign(gtk::Align::Center);
    let refresh_activity_label = gettext("Refresh activity");
    refresh_activity.set_tooltip_text(Some(&refresh_activity_label));
    refresh_activity.update_property(&[gtk::accessible::Property::Label(&refresh_activity_label)]);
    let clear_activity = Button::from_icon_name("edit-clear-all-symbolic");
    clear_activity.add_css_class("flat");
    clear_activity.set_valign(gtk::Align::Center);
    let clear_activity_label = gettext("Clear recent activity");
    clear_activity.set_tooltip_text(Some(&clear_activity_label));
    clear_activity.update_property(&[gtk::accessible::Property::Label(&clear_activity_label)]);
    activity_expander.add_suffix(&clear_activity);
    activity_expander.add_suffix(&refresh_activity);

    let activity_box = GtkBox::new(Orientation::Vertical, 6);
    activity_box.set_margin_top(8);
    activity_box.set_margin_bottom(8);
    activity_box.set_margin_start(12);
    activity_box.set_margin_end(12);
    let activity_rows = GtkBox::new(Orientation::Vertical, 4);
    let activity_scrolled = ScrolledWindow::builder()
        .min_content_height(150)
        .max_content_height(260)
        .child(&activity_rows)
        .build();
    let activity_status = Label::builder().wrap(true).xalign(0.0).build();
    activity_status.add_css_class("dimmed");
    activity_status.add_css_class("caption");
    activity_box.append(&activity_scrolled);
    activity_box.append(&activity_status);
    activity_expander.add_row(&activity_box);
    group.add(&activity_expander);

    let support_expander = adw::ExpanderRow::builder()
        .title(gettext("Support bundle"))
        .subtitle(gettext("Preview and export redacted diagnostics"))
        .build();
    let support_box = GtkBox::new(Orientation::Vertical, 8);
    support_box.set_margin_top(8);
    support_box.set_margin_bottom(8);
    support_box.set_margin_start(12);
    support_box.set_margin_end(12);
    let preview_button = Button::with_label(&gettext("Preview support bundle"));
    let save_button = Button::with_label(&gettext("Save preview"));
    save_button.set_sensitive(false);
    let support_actions = responsive_row();
    support_actions.append(&preview_button);
    support_actions.append(&save_button);

    let text = TextView::new();
    text.set_editable(false);
    text.set_monospace(true);
    text.set_wrap_mode(gtk::WrapMode::WordChar);
    text.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Redacted support bundle preview",
    ))]);
    let scrolled = ScrolledWindow::builder()
        .min_content_height(160)
        .max_content_height(260)
        .child(&text)
        .build();
    let support_status = Label::builder().wrap(true).xalign(0.0).build();
    support_status.add_css_class("dimmed");
    support_status.add_css_class("caption");
    support_box.append(&support_actions);
    support_box.append(&scrolled);
    support_box.append(&support_status);
    support_expander.add_row(&support_box);
    group.add(&support_expander);

    let bundle = Rc::new(RefCell::new(None::<String>));
    let open_diagnostics: Rc<dyn Fn()> = match manager {
        Ok(manager) => {
            wire_support_bundle(
                &manager,
                window,
                &preview_button,
                &save_button,
                &text,
                &support_status,
                &bundle,
            );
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

            let recovery_ctx = RecoveryContext {
                manager: manager.clone(),
                rows: recovery_rows,
                status: recovery_status,
                window: window.clone(),
                banner: recovery_banner,
                workspace,
            };
            let ctx_for_button = recovery_ctx.clone();
            refresh_recovery.connect_clicked(move |_| {
                refresh_package_recovery(&ctx_for_button, None);
            });
            refresh_package_recovery(&recovery_ctx, None);

            let expander_for_open = recovery_expander.clone();
            let ctx_for_open = recovery_ctx;
            Rc::new(move || {
                expander_for_open.set_expanded(true);
                refresh_package_recovery(&ctx_for_open, None);
            })
        }
        Err(error) => {
            support_status.set_text(&error);
            preview_button.set_sensitive(false);
            save_button.set_sensitive(false);
            refresh_activity.set_sensitive(false);
            clear_activity.set_sensitive(false);
            activity_status.set_text(&error);
            refresh_recovery.set_sensitive(false);
            recovery_status.set_text(&error);
            let expander_for_open = recovery_expander;
            Rc::new(move || {
                expander_for_open.set_expanded(true);
            })
        }
    };

    (group, open_diagnostics)
}

fn wire_support_bundle(
    manager: &ManagerClient,
    window: &ApplicationWindow,
    preview_button: &Button,
    save_button: &Button,
    text: &TextView,
    status: &Label,
    bundle: &Rc<RefCell<Option<String>>>,
) {
    let text_for_preview = text.clone();
    let status_for_preview = status.clone();
    let bundle_for_preview = Rc::clone(bundle);
    let save_for_preview = save_button.clone();
    let manager_for_preview = manager.clone();
    preview_button.connect_clicked(move |_| {
        text_for_preview.buffer().set_text("");
        *bundle_for_preview.borrow_mut() = None;
        save_for_preview.set_sensitive(false);
        let status_for_completion = status_for_preview.clone();
        let text_for_preview = text_for_preview.clone();
        let bundle_for_preview = Rc::clone(&bundle_for_preview);
        let save_for_preview = save_for_preview.clone();

        library::submit_command(
            &manager_for_preview,
            json!({"type": "preview-diagnostics"}),
            &status_for_preview,
            gettext("Preparing redacted support preview…"),
            move |result| match result {
                Ok(value) => match serde_json::to_string_pretty(&value) {
                    Ok(contents) => {
                        text_for_preview.buffer().set_text(&contents);
                        *bundle_for_preview.borrow_mut() = Some(contents);
                        save_for_preview.set_sensitive(true);
                        status_for_completion
                            .set_text(&gettext("Preview is redacted. Review it before saving."));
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
    let bundle_for_save = Rc::clone(bundle);
    save_button.connect_clicked(move |_| {
        let Some(contents) = bundle_for_save.borrow().clone() else {
            status_for_save.set_text(&gettext("Create a support preview before saving it."));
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
                        let status_done = status.clone();
                        async_bridge::spawn_blocking_ui(
                            move || {
                                write_user_file_atomically(&path, contents.as_bytes())
                                    .map_err(|error| error.to_string())
                            },
                            move |result| match result {
                                Some(Ok(())) => {
                                    status_done.set_text(&gettext("Support bundle saved."));
                                }
                                Some(Err(detail)) => {
                                    status_done.set_text(&interpolate(
                                        gettext("Could not save support bundle: {detail}"),
                                        &[("detail", &detail)],
                                    ));
                                }
                                None => {
                                    status_done.set_text(&gettext(
                                        "Support bundle writing stopped before completion.",
                                    ));
                                }
                            },
                        );
                    }
                    None => {
                        status.set_text(&gettext("The selected save location is not a local file."))
                    }
                },
                Err(error) => status.set_text(&interpolate(
                    gettext("Saving support bundle was canceled or failed: {detail}"),
                    &[("detail", &error.to_string())],
                )),
            },
        );
    });
}
