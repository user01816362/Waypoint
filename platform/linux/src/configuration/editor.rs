use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn open_editor(
    parent: &ApplicationWindow,
    manager: ManagerClient,
    profile_id: String,
    profile_name: String,
    expected_revision: u64,
    package_id: String,
    package_name: String,
    config_json: String,
    has_override: bool,
    state_label: Label,
    on_saved: Rc<dyn Fn()>,
    navigation_enabled: Rc<Cell<bool>>,
) {
    let window = Window::builder()
        .title(interpolate_profile(
            &gettext("Configuration: {name}"),
            &package_name,
        ))
        .transient_for(parent)
        .modal(true)
        .default_width(700)
        .default_height(560)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);

    let note = Label::builder()
        .label(interpolate_profile(
            &gettext("Editing profile {profile}; these values are stored in Waypoint and are not applied to the game in this release."),
            &profile_name,
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    content.append(&note);

    let editor = TextView::builder()
        .editable(true)
        .cursor_visible(true)
        .wrap_mode(gtk::WrapMode::None)
        .monospace(true)
        .hexpand(true)
        .vexpand(true)
        .build();
    let editor_buffer = editor.buffer();
    editor.update_property(&[gtk::accessible::Property::Label(&interpolate_profile(
        &gettext("JSON configuration for {name}"),
        &package_name,
    ))]);
    editor_buffer.set_text(&config_json);
    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&editor)
        .build();
    content.append(&scrolled);

    let status = Label::builder().wrap(true).xalign(0.0).build();
    content.append(&status);
    let buttons = crate::responsive_row();
    let reset = Button::with_label(&gettext("Clear profile override"));
    reset.set_visible(has_override);
    let reload = Button::with_label(&gettext("Reload saved JSON"));
    reload.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Reload this package's configuration from the current profile",
    ))]);
    let cancel = Button::with_label(&gettext("Cancel"));
    let save = Button::with_label(&gettext("Save to profile"));
    save.add_css_class("suggested-action");
    buttons.append(&reset);
    buttons.append(&reload);
    buttons.append(&cancel);
    save.set_halign(gtk::Align::End);
    buttons.append(&save);
    content.append(&buttons);
    window.set_child(Some(&content));

    let original = Rc::new(RefCell::new(config_json));
    let revision = Rc::new(Cell::new(expected_revision));
    let allow_close = Rc::new(Cell::new(false));
    let saving = Rc::new(Cell::new(false));
    let fields = Button::with_label(&gettext("Edit fields"));
    buttons.append(&fields);
    fields.connect_clicked({
        let manager = manager.clone();
        let buffer = editor_buffer.clone();
        let parent = window.downgrade();
        let status = status.clone();
        let busy = saving.clone();
        move |button| {
            if busy.get() {
                return;
            }
            if let Some(parent) = parent.upgrade() {
                edit_fields(
                    &parent,
                    &manager,
                    &buffer,
                    &status,
                    button,
                    Rc::clone(&busy),
                );
            }
        }
    });
    navigation_enabled.set(false);
    let state_label = state_label.downgrade();
    window.connect_close_request({
        let editor_buffer = editor_buffer.clone();
        let original = Rc::clone(&original);
        let allow_close = Rc::clone(&allow_close);
        let saving = Rc::clone(&saving);
        let navigation_enabled = Rc::clone(&navigation_enabled);
        move |window| {
            if allow_close.get() {
                navigation_enabled.set(true);
                return gtk::glib::Propagation::Proceed;
            }
            if saving.get() {
                return gtk::glib::Propagation::Stop;
            }
            let buffer = editor_buffer.clone();
            let current = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
            if current.as_str() == original.borrow().as_str() {
                navigation_enabled.set(true);
                return gtk::glib::Propagation::Proceed;
            }
            let dialog = confirmation_dialog(
                &gettext("Discard unsaved configuration?"),
                &gettext("Your edits have not been saved to the profile."),
                "keep",
                &[
                    ("keep", gettext("Keep editing")),
                    ("discard", gettext("Discard changes")),
                ],
            );
            let parent = window.clone();
            let allow_close = Rc::clone(&allow_close);
            gtk::glib::MainContext::default().spawn_local(async move {
                if dialog.choose_future(Some(&parent)).await.ok() == Some(1) {
                    allow_close.set(true);
                    parent.close();
                }
            });
            gtk::glib::Propagation::Stop
        }
    });

    cancel.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        }
    });
    reload.connect_clicked({
        let manager = manager.clone();
        let profile_id = profile_id.clone();
        let package_id = package_id.clone();
        let editor_buffer = editor_buffer.clone();
        let original = Rc::clone(&original);
        let revision = Rc::clone(&revision);
        let saving = Rc::clone(&saving);
        let status = status.clone();
        let window = window.downgrade();
        let state_label = state_label.clone();
        let reset_button = reset.downgrade();
        let save_button = save.downgrade();
        let reload_button = reload.downgrade();
        move |_| {
            if saving.get() {
                return;
            }
            let current = editor_buffer.text(
                &editor_buffer.start_iter(),
                &editor_buffer.end_iter(),
                true,
            );
            if current.as_str() != original.borrow().as_str() {
                let dialog = confirmation_dialog(
                    &gettext("Discard unsaved configuration and reload?"),
                    &gettext("This replaces the editor draft with the current saved JSON for this package."),
                    "keep",
                    &[
                        ("keep", gettext("Keep editing")),
                        ("reload", gettext("Reload saved JSON")),
                    ],
                );
                let Some(parent) = window.upgrade() else { return };
                let manager = manager.clone();
                let profile_id = profile_id.clone();
                let package_id = package_id.clone();
                let editor_buffer = editor_buffer.clone();
                let original = Rc::clone(&original);
                let revision = Rc::clone(&revision);
                let saving = Rc::clone(&saving);
                let status = status.clone();
                let state_label = state_label.clone();
                let reset_button = reset_button.clone();
                let save_button = save_button.clone();
                let reload_button = reload_button.clone();
                gtk::glib::MainContext::default().spawn_local(async move {
                    if dialog.choose_future(Some(&parent)).await.ok() == Some(1) {
                        reload_profile_configuration(
                            manager,
                            profile_id,
                            package_id,
                            editor_buffer,
                            original,
                            revision,
                            saving,
                            status,
                            state_label,
                            reset_button,
                            save_button,
                            reload_button,
                        );
                    }
                });
            } else {
                reload_profile_configuration(
                    manager.clone(),
                    profile_id.clone(),
                    package_id.clone(),
                    editor_buffer.clone(),
                    Rc::clone(&original),
                    Rc::clone(&revision),
                    Rc::clone(&saving),
                    status.clone(),
                    state_label.clone(),
                    reset_button.clone(),
                    save_button.clone(),
                    reload_button.clone(),
                );
            }
        }
    });
    save.connect_clicked({
        let manager = manager.clone();
        let profile_id = profile_id.clone();
        let package_id = package_id.clone();
        let revision = Rc::clone(&revision);
        let status = status.clone();
        let saving = Rc::clone(&saving);
        let original = Rc::clone(&original);
        let allow_close = Rc::clone(&allow_close);
        let window = window.downgrade();
        let editor_buffer = editor_buffer.clone();
        let reset = reset.downgrade();
        let state_label = state_label.clone();
        let on_saved = Rc::clone(&on_saved);
        let save_button = save.downgrade();
        move |_| {
            let Some(button) = save_button.upgrade() else {
                return;
            };
            if saving.get() {
                return;
            }
            let buffer = editor_buffer.clone();
            let raw = buffer
                .text(&buffer.start_iter(), &buffer.end_iter(), true)
                .to_string();
            if raw.len() > MAX_CONFIGURATION_BYTES {
                status.set_text(&gettext("Configuration must be no larger than 1 MiB."));
                return;
            }
            if let Err(error) = serde_json::from_str::<Value>(&raw) {
                status.set_text(&interpolate_error(
                    &gettext("Invalid JSON"),
                    &error.to_string(),
                ));
                return;
            }
            saving.set(true);
            button.set_sensitive(false);
            if let Some(reset) = reset.upgrade() {
                reset.set_sensitive(false);
            }
            status.set_text(&gettext("Saving profile configuration…"));
            let expected_revision = revision.get();
            let command = json!({
                "type": "set-profile-mod-config",
                "profile_id": profile_id,
                "package_id": package_id,
                "config_json": raw,
                "expected_revision": expected_revision,
            });
            let (sender, receiver) = mpsc::channel();
            let manager = manager.clone();
            thread::spawn(move || {
                let _ = sender.send(manager.request(command));
            });
            let expected_profile_id = profile_id.clone();
            let expected_package_id = package_id.clone();
            gtk::glib::timeout_add_local(Duration::from_millis(80), {
                let status = status.clone();
                let saving = Rc::clone(&saving);
                let button = save_button.clone();
                let reset = reset.clone();
                let original = Rc::clone(&original);
                let allow_close = Rc::clone(&allow_close);
                let window = window.clone();
                let state_label = state_label.clone();
                let revision = Rc::clone(&revision);
                let on_saved = Rc::clone(&on_saved);
                move || match receiver.try_recv() {
                    Ok(Ok(response)) => {
                        let valid = response.get("profile_id").and_then(Value::as_str)
                            == Some(expected_profile_id.as_str())
                            && response.get("package_id").and_then(Value::as_str)
                                == Some(expected_package_id.as_str())
                            && revision_matches(&response, expected_revision)
                            && response.get("has_config_override").and_then(Value::as_bool)
                                == Some(true);
                        saving.set(false);
                        if valid {
                            if let Some(returned_revision) =
                                response.get("revision").and_then(Value::as_u64)
                            {
                                revision.set(returned_revision);
                            }
                            original.borrow_mut().clone_from(&raw);
                            if let Some(state_label) = state_label.upgrade() {
                                state_label.set_text(&gettext("Profile override saved"));
                            }
                            allow_close.set(true);
                            on_saved();
                            if let Some(window) = window.upgrade() {
                                window.close();
                            }
                            gtk::glib::ControlFlow::Break
                        } else {
                            if let Some(button) = button.upgrade() {
                                button.set_sensitive(true);
                            }
                            if let Some(reset) = reset.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext(
                                "The manager returned an invalid configuration save result.",
                            ));
                            gtk::glib::ControlFlow::Break
                        }
                    }
                    Ok(Err(error)) => {
                        saving.set(false);
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
                        if let Some(reset) = reset.upgrade() {
                            reset.set_sensitive(true);
                        }
                        status.set_text(&interpolate_error(
                            &gettext("Could not save configuration"),
                            &error,
                        ));
                        gtk::glib::ControlFlow::Break
                    }
                    Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    Err(TryRecvError::Disconnected) => {
                        saving.set(false);
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
                        if let Some(reset) = reset.upgrade() {
                            reset.set_sensitive(true);
                        }
                        status
                            .set_text(&gettext("Configuration save worker stopped unexpectedly."));
                        gtk::glib::ControlFlow::Break
                    }
                }
            });
        }
    });

    reset.connect_clicked({
        let manager = manager.clone();
        let profile_id = profile_id.clone();
        let package_id = package_id.clone();
        let revision = Rc::clone(&revision);
        let editor_buffer = editor_buffer.clone();
        let original = Rc::clone(&original);
        let status = status.clone();
        let state_label = state_label.clone();
        let saving = Rc::clone(&saving);
        let allow_close = Rc::clone(&allow_close);
        let window = window.downgrade();
        let on_saved = Rc::clone(&on_saved);
        let reset_button = reset.downgrade();
        move |_| {
            if saving.get() {
                return;
            }
            let current = editor_buffer.text(
                &editor_buffer.start_iter(),
                &editor_buffer.end_iter(),
                true,
            );
            let has_unsaved_edits = current.as_str() != original.borrow().as_str();
            let (title, detail) = if has_unsaved_edits {
                (
                    gettext("Clear the override and discard unsaved edits?"),
                    gettext("This removes only this package's saved configuration override from this profile and discards the editor draft. The runtime does not currently apply profile configuration."),
                )
            } else {
                (
                    gettext("Clear this profile override?"),
                    gettext("Waypoint will remove only this package's configuration override from this profile. The runtime does not currently apply profile configuration."),
                )
            };
            let dialog = confirmation_dialog(
                &title,
                &detail,
                "cancel",
                &[
                    ("cancel", gettext("Cancel")),
                    ("clear", gettext("Clear override")),
                ],
            );
            let Some(editor_window) = window.upgrade() else {
                return;
            };
            let manager = manager.clone();
            let profile_id = profile_id.clone();
            let package_id = package_id.clone();
            let revision = Rc::clone(&revision);
            let status = status.clone();
            let state_label = state_label.clone();
            let saving = Rc::clone(&saving);
            let reset = reset_button.clone();
            let allow_close = Rc::clone(&allow_close);
            let window = window.clone();
            let on_saved = Rc::clone(&on_saved);
            gtk::glib::MainContext::default().spawn_local(async move {
                if dialog.choose_future(Some(&editor_window)).await.ok() != Some(1) {
                    return;
                }
                saving.set(true);
                if let Some(button) = reset.upgrade() { button.set_sensitive(false); }
                status.set_text(&gettext("Clearing profile override…"));
                let expected_revision = revision.get();
                let command = json!({
                    "type": "clear-profile-mod-config",
                    "profile_id": profile_id,
                    "package_id": package_id,
                    "expected_revision": expected_revision,
                });
                let (sender, receiver) = mpsc::channel();
                let manager = manager.clone();
                thread::spawn(move || {
                    let _ = sender.send(manager.request(command));
                });
                gtk::glib::timeout_add_local(Duration::from_millis(80), {
                    let status = status.clone();
                    let saving = Rc::clone(&saving);
                    let reset = reset.clone();
                    let allow_close = Rc::clone(&allow_close);
                    let window = window.clone();
                    let state_label = state_label.clone();
                    let revision = Rc::clone(&revision);
                    let on_saved = Rc::clone(&on_saved);
                    move || match receiver.try_recv() {
                        Ok(Ok(response)) => {
                            let valid = response.get("profile_id").and_then(Value::as_str) == Some(profile_id.as_str())
                                && response.get("package_id").and_then(Value::as_str) == Some(package_id.as_str())
                                && revision_matches(&response, expected_revision)
                                && response.get("has_config_override").and_then(Value::as_bool) == Some(false);
                            saving.set(false);
                            if valid {
                                if let Some(returned_revision) = response.get("revision").and_then(Value::as_u64) {
                                    revision.set(returned_revision);
                                }
                                if let Some(state_label) = state_label.upgrade() {
                                    state_label.set_text(&gettext("No profile override"));
                                }
                                allow_close.set(true);
                                on_saved();
                                if let Some(window) = window.upgrade() {
                                    window.close();
                                }
                                gtk::glib::ControlFlow::Break
                            } else {
                                if let Some(reset) = reset.upgrade() {
                                    reset.set_sensitive(true);
                                }
                                status.set_text(&gettext("The manager returned an invalid configuration reset result."));
                                gtk::glib::ControlFlow::Break
                            }
                        }
                        Ok(Err(error)) => {
                            saving.set(false);
                            if let Some(reset) = reset.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&interpolate_error(&gettext("Could not clear configuration"), &error));
                            gtk::glib::ControlFlow::Break
                        }
                        Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                        Err(TryRecvError::Disconnected) => {
                            saving.set(false);
                            if let Some(reset) = reset.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext("Configuration reset worker stopped unexpectedly."));
                            gtk::glib::ControlFlow::Break
                        }
                    }
                });
            });
        }
    });

    window.present();
}
