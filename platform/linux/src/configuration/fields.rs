use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn reload_profile_configuration(
    manager: ManagerClient,
    profile_id: String,
    package_id: String,
    editor_buffer: gtk::TextBuffer,
    original: Rc<RefCell<String>>,
    expected_revision: Rc<Cell<u64>>,
    saving: Rc<Cell<bool>>,
    status: Label,
    state_label: gtk::glib::WeakRef<Label>,
    reset_button: gtk::glib::WeakRef<Button>,
    save_button: gtk::glib::WeakRef<Button>,
    reload_button: gtk::glib::WeakRef<Button>,
) {
    if saving.get() {
        return;
    }
    saving.set(true);
    if let Some(button) = reset_button.upgrade() {
        button.set_sensitive(false);
    }
    if let Some(button) = save_button.upgrade() {
        button.set_sensitive(false);
    }
    if let Some(button) = reload_button.upgrade() {
        button.set_sensitive(false);
    }
    status.set_text(&gettext("Reloading saved profile JSON…"));

    let command = json!({
        "type": "list-profile-mods",
        "profile_id": profile_id,
    });
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });
    gtk::glib::timeout_add_local(Duration::from_millis(80), {
        let status = status.clone();
        let saving = Rc::clone(&saving);
        let profile_id = profile_id.clone();
        let package_id = package_id.clone();
        let original = Rc::clone(&original);
        let expected_revision = Rc::clone(&expected_revision);
        let editor_buffer = editor_buffer.clone();
        let state_label = state_label.clone();
        let reset_button = reset_button.clone();
        let save_button = save_button.clone();
        let reload_button = reload_button.clone();
        move || match receiver.try_recv() {
            Ok(Ok(response)) => {
                let result = (|| {
                    if response.get("profile_id").and_then(Value::as_str)
                        != Some(profile_id.as_str())
                    {
                        return None;
                    }
                    let revision = response.get("revision").and_then(Value::as_u64)?;
                    let item = response.get("mods")?.as_array()?.iter().find(|item| {
                        item.get("package_id").and_then(Value::as_str) == Some(package_id.as_str())
                    })?;
                    let has_override = item.get("has_config_override")?.as_bool()?;
                    let config_json = item.get("config_json")?.as_str()?;
                    if config_json.len() > MAX_CONFIGURATION_BYTES
                        || serde_json::from_str::<Value>(config_json).is_err()
                    {
                        return None;
                    }
                    Some((revision, has_override, config_json.to_owned()))
                })();
                saving.set(false);
                if let Some((revision, has_override, config_json)) = result {
                    editor_buffer.set_text(&config_json);
                    *original.borrow_mut() = config_json;
                    expected_revision.set(revision);
                    if let Some(label) = state_label.upgrade() {
                        label.set_text(&if has_override {
                            gettext("Profile override saved")
                        } else {
                            gettext("No profile override")
                        });
                    }
                    if let Some(button) = reset_button.upgrade() {
                        button.set_visible(has_override);
                        button.set_sensitive(true);
                    }
                    status.set_text(&gettext(
                        "Saved JSON reloaded from the current profile revision.",
                    ));
                } else {
                    status.set_text(&gettext("The current profile JSON could not be loaded. Your draft is still available."));
                    if let Some(button) = reset_button.upgrade() {
                        button.set_sensitive(true);
                    }
                }
                if let Some(button) = save_button.upgrade() {
                    button.set_sensitive(true);
                }
                if let Some(button) = reload_button.upgrade() {
                    button.set_sensitive(true);
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                saving.set(false);
                if let Some(button) = reset_button.upgrade() {
                    button.set_sensitive(true);
                }
                if let Some(button) = save_button.upgrade() {
                    button.set_sensitive(true);
                }
                if let Some(button) = reload_button.upgrade() {
                    button.set_sensitive(true);
                }
                status.set_text(&interpolate_error(
                    &gettext("Could not reload profile JSON"),
                    &error,
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                saving.set(false);
                if let Some(button) = reset_button.upgrade() {
                    button.set_sensitive(true);
                }
                if let Some(button) = save_button.upgrade() {
                    button.set_sensitive(true);
                }
                if let Some(button) = reload_button.upgrade() {
                    button.set_sensitive(true);
                }
                status.set_text(&gettext("Profile JSON reload worker stopped unexpectedly."));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

pub(super) fn confirmation_dialog(
    title: &str,
    detail: &str,
    close_response: &str,
    responses: &[(&str, String)],
) -> AlertDialog {
    let cancel = responses
        .iter()
        .position(|(id, _)| *id == close_response)
        .unwrap_or(0) as i32;
    let labels: Vec<&str> = responses.iter().map(|(_, label)| label.as_str()).collect();
    let dialog = AlertDialog::builder()
        .message(title)
        .detail(detail)
        .cancel_button(cancel)
        .default_button(cancel)
        .build();
    dialog.set_buttons(&labels);
    dialog
}

pub(super) fn interpolate_profile(template: &str, name: &str) -> String {
    template.replace("{name}", name).replace("{profile}", name)
}

pub(super) fn interpolate_error(prefix: &str, detail: &str) -> String {
    format!("{prefix}: {detail}")
}

pub(super) fn revision_matches(response: &Value, expected_revision: u64) -> bool {
    response
        .get("revision")
        .and_then(Value::as_u64)
        .is_some_and(|revision| {
            revision == expected_revision || expected_revision.checked_add(1) == Some(revision)
        })
}

pub(super) fn edit_fields(
    parent: &Window,
    manager: &ManagerClient,
    buffer: &gtk::TextBuffer,
    status: &Label,
) {
    let draft = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .to_string();
    let error = gettext(
        "Use a JSON object with simple fields. Check numbers and field sizes, or edit the JSON directly.",
    );
    let Ok(response) = manager.request(json!({"type": "config-fields", "config_json": draft}))
    else {
        status.set_text(&error);
        return;
    };
    let Some(fields) = response["fields"].as_array() else {
        status.set_text(&error);
        return;
    };
    let window = Window::builder()
        .title(gettext("Edit fields"))
        .modal(true)
        .transient_for(parent)
        .default_width(440)
        .default_height(360)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 10);
    let rows = GtkBox::new(Orientation::Vertical, 8);
    let mut readers: Vec<Box<dyn Fn() -> String>> = Vec::new();
    for field in fields {
        let name = field["name"].as_str().unwrap_or_default();
        let value = field["value"].as_str().unwrap_or_default();
        if field["kind"] == "boolean" {
            let check = gtk::CheckButton::with_label(name);
            check.set_active(value == "true");
            rows.append(&check);
            readers.push(Box::new(move || check.is_active().to_string()));
        } else {
            let input = gtk::Entry::builder().text(value).hexpand(true).build();
            input.update_property(&[gtk::accessible::Property::Label(name)]);
            rows.append(&Label::builder().label(name).xalign(0.0).wrap(true).build());
            rows.append(&input);
            readers.push(Box::new(move || input.text().to_string()));
        }
    }
    content.append(&ScrolledWindow::builder().vexpand(true).child(&rows).build());
    let warning = Label::builder().wrap(true).build();
    content.append(&warning);
    let apply = Button::with_label(&gettext("Apply to draft"));
    let actions = crate::responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    cancel.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        }
    });
    actions.append(&cancel);
    actions.append(&apply);
    content.append(&actions);
    window.set_child(Some(&content));
    let manager = manager.clone();
    let buffer = buffer.clone();
    let weak = window.downgrade();
    apply.connect_clicked(move |_| {
        let values = readers.iter().map(|read| read()).collect::<Vec<_>>();
        let result =
            manager.request(json!({"type":"config-fields","config_json":draft,"values":values}));
        if let Some(updated) = result
            .as_ref()
            .ok()
            .and_then(|data| data["config_json"].as_str())
        {
            buffer.set_text(updated);
            if let Some(window) = weak.upgrade() {
                window.close();
            }
        } else {
            warning.set_text(&error);
        }
    });
    window.present();
}
