use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn reload_profile_configuration(
    ws: ConfigWorkspace,
    profile_id: String,
    pkg: SharedConfigPackage,
    expected_generation: u64,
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
    if ws.editor_generation.get() != expected_generation || saving.get() {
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
    status.set_text(&gettext("Reloading saved preset JSON…"));

    let package_id = pkg.borrow().package_id.clone();
    let command = json!({
        "type": "list-profile-mods",
        "profile_id": profile_id,
    });
    let ws_done = ws.clone();
    request_async(&ws.manager, command, move |response| {
        saving.set(false);
        if ws_done.editor_generation.get() != expected_generation {
            return;
        }
        match response {
            Ok(response) => {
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
                if let Some((revision, has_override, config_json)) = result {
                    *original.borrow_mut() = config_json.clone();
                    editor_buffer.set_text(&config_json);
                    ws_done.update_package_summary(&pkg, config_json, has_override);
                    ws_done.dirty.clear();
                    expected_revision.set(revision);
                    if let Some(label) = state_label.upgrade() {
                        label.set_text(&if has_override {
                            gettext("Preset override saved")
                        } else {
                            gettext("No preset override")
                        });
                    }
                    if let Some(button) = reset_button.upgrade() {
                        button.set_visible(has_override);
                        button.set_sensitive(true);
                    }
                    status.set_text(&gettext(
                        "Saved JSON reloaded from the current preset revision.",
                    ));
                } else {
                    status.set_text(&gettext(
                        "The current preset JSON could not be loaded. Your draft is still available.",
                    ));
                    if let Some(button) = reset_button.upgrade() {
                        button.set_sensitive(true);
                    }
                }
            }
            Err(error) => {
                if let Some(button) = reset_button.upgrade() {
                    button.set_sensitive(true);
                }
                status.set_text(&interpolate_error(
                    &gettext("Could not reload preset JSON"),
                    &error,
                ));
            }
        }
        if let Some(button) = save_button.upgrade() {
            button.set_sensitive(true);
        }
        if let Some(button) = reload_button.upgrade() {
            button.set_sensitive(true);
        }
    });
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
    fields_button: &Button,
    saving: Rc<Cell<bool>>,
) {
    let draft = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .to_string();
    let error = gettext(
        "Use a JSON object with simple fields. Check numbers and field sizes, or edit the JSON directly.",
    );
    saving.set(true);
    fields_button.set_sensitive(false);
    status.set_text(&gettext("Loading configuration fields…"));

    let parent_weak = parent.downgrade();
    let manager_for_dialog = manager.clone();
    let buffer = buffer.clone();
    let status = status.clone();
    let fields_button = fields_button.downgrade();
    request_async(
        manager,
        json!({"type": "config-fields", "config_json": draft}),
        move |result| {
            saving.set(false);
            if let Some(button) = fields_button.upgrade() {
                button.set_sensitive(true);
            }
            let Ok(response) = result else {
                status.set_text(&error);
                return;
            };
            let Some(fields) = response["fields"].as_array() else {
                status.set_text(&error);
                return;
            };
            status.set_text("");
            let Some(parent) = parent_weak.upgrade() else {
                return;
            };
            present_fields_dialog(&parent, &manager_for_dialog, &buffer, draft, fields, &error);
        },
    );
}

fn present_fields_dialog(
    parent: &Window,
    manager: &ManagerClient,
    buffer: &gtk::TextBuffer,
    draft: String,
    fields: &[Value],
    error: &str,
) {
    let window = Window::builder()
        .title(gettext("Edit fields"))
        .modal(true)
        .transient_for(parent)
        .default_width(440)
        .default_height(360)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    let rows = GtkBox::new(Orientation::Vertical, 8);
    let mut readers: Vec<Box<dyn Fn() -> String>> = Vec::new();
    for field in fields {
        let name = field["name"].as_str().unwrap_or_default();
        let value = field["value"].as_str().unwrap_or_default();
        if field["kind"] == "boolean" {
            let check = CheckButton::with_label(name);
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
    let warning = Label::builder().wrap(true).xalign(0.0).build();
    content.append(&warning);
    let apply = Button::with_label(&gettext("Apply to draft"));
    apply.add_css_class("suggested-action");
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
    let error = error.to_owned();
    apply.connect_clicked(move |button| {
        let values = readers.iter().map(|read| read()).collect::<Vec<_>>();
        button.set_sensitive(false);
        warning.set_text(&gettext("Applying configuration fields…"));
        let button_weak = button.downgrade();
        let buffer = buffer.clone();
        let weak = weak.clone();
        let warning = warning.clone();
        let error = error.clone();
        request_async(
            &manager,
            json!({"type": "config-fields", "config_json": draft, "values": values}),
            move |result| {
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
                    if let Some(button) = button_weak.upgrade() {
                        button.set_sensitive(true);
                    }
                    warning.set_text(&error);
                }
            },
        );
    });
    window.present();
}
