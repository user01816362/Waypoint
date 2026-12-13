use adw::ApplicationWindow;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use gettextrs::gettext;
use gtk::{
    AlertDialog, Box as GtkBox, Button, Label, Orientation, ScrolledWindow, TextView, Window,
    prelude::*,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

const MAX_CONFIGURATION_BYTES: usize = 1024 * 1024;

pub fn add_configuration_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
) {
    let content = page_content(
        &gettext("Configuration"),
        &gettext("Edit JSON overrides stored with the active profile."),
    );

    let note = Label::builder()
        .label(gettext(
            "Waypoint stores these JSON values in the selected profile. No runtime-verified game adapter currently applies them to a game.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    note.add_css_class("card");
    content.append(&note);

    let status = Label::builder().wrap(true).xalign(0.0).build();
    content.append(&status);
    let rows = GtkBox::new(Orientation::Vertical, 8);
    content.append(&rows);

    match manager {
        Ok(manager) => {
            let refresh = make_refresh_action(
                manager.clone(),
                &rows,
                &status,
                parent,
                Rc::clone(&navigation_enabled),
            );
            let refresh_button = Button::with_label(&gettext("Refresh configuration list"));
            refresh_button.connect_clicked({
                let refresh = Rc::clone(&refresh);
                move |_| refresh()
            });
            refresh_button.set_halign(gtk::Align::Start);
            content.append(&refresh_button);
            let refresh_for_navigation = Rc::clone(&refresh);
            let navigation_for_navigation = Rc::clone(&navigation_enabled);
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("configuration")
                    && navigation_for_navigation.get()
                {
                    refresh_for_navigation();
                }
            });
            refresh();
        }
        Err(error) => status.set_text(&format!(
            "{}: {error}",
            gettext("Configuration manager unavailable")
        )),
    }

    let page = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&content)
        .build();
    stack.add_titled_with_icon(
        &page,
        Some("configuration"),
        &gettext("Configuration"),
        "preferences-other-symbolic",
    );
}

fn page_content(title: &str, subtitle: &str) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 14);
    content.set_margin_top(28);
    content.set_margin_bottom(28);
    content.set_margin_start(32);
    content.set_margin_end(32);
    let heading = Label::builder()
        .label(title)
        .xalign(0.0)
        .css_classes(["title-1"])
        .build();
    let summary = Label::builder()
        .label(subtitle)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build();
    content.append(&heading);
    content.append(&summary);
    content
}

fn make_refresh_action(
    manager: ManagerClient,
    rows: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
) -> Rc<dyn Fn()> {
    let rows = rows.downgrade();
    let status = status.downgrade();
    let parent = parent.downgrade();
    Rc::new(move || {
        if let (Some(rows), Some(status), Some(parent)) =
            (rows.upgrade(), status.upgrade(), parent.upgrade())
        {
            refresh_rows(
                &manager,
                &rows,
                &status,
                &parent,
                Rc::clone(&navigation_enabled),
            );
        }
    })
}

fn refresh_rows(
    manager: &ManagerClient,
    rows: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
    status.set_text("");

    let profiles = match manager.request(json!({"type": "list-profiles"})) {
        Ok(Value::Array(profiles)) => profiles,
        Ok(_) => {
            status.set_text(&gettext("The manager returned an invalid profile list."));
            return;
        }
        Err(error) => {
            status.set_text(&interpolate_error(
                &gettext("Could not load profiles"),
                &error,
            ));
            return;
        }
    };
    let Some(profile) = profiles.iter().find(|profile| {
        profile
            .get("is_current")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }) else {
        status.set_text(&gettext(
            "Select an active profile before editing configuration.",
        ));
        return;
    };
    let Some(profile_id) = profile.get("id").and_then(Value::as_str) else {
        status.set_text(&gettext("The active profile has an invalid identity."));
        return;
    };
    let Some(profile_name) = profile.get("name").and_then(Value::as_str) else {
        status.set_text(&gettext("The active profile has an invalid name."));
        return;
    };
    let Some(profile_revision) = profile.get("revision").and_then(Value::as_u64) else {
        status.set_text(&gettext("The active profile has an invalid revision."));
        return;
    };

    let snapshot = match manager.request(json!({
        "type": "list-profile-mods",
        "profile_id": profile_id,
    })) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            status.set_text(&interpolate_error(
                &gettext("Could not load profile packages"),
                &error,
            ));
            return;
        }
    };
    if snapshot.get("profile_id").and_then(Value::as_str) != Some(profile_id) {
        status.set_text(&gettext(
            "The manager returned packages for a different profile.",
        ));
        return;
    }
    let Some(revision) = snapshot.get("revision").and_then(Value::as_u64) else {
        status.set_text(&gettext("The active profile has an invalid revision."));
        return;
    };
    if revision != profile_revision {
        status.set_text(&gettext(
            "The profile changed while loading. Refresh before editing.",
        ));
        return;
    }
    let Some(mods) = snapshot.get("mods").and_then(Value::as_array) else {
        status.set_text(&gettext(
            "The manager returned an invalid profile package list.",
        ));
        return;
    };
    if mods.is_empty() {
        status.set_text(&gettext("This profile has no packages to configure."));
        return;
    }

    let refresh = make_refresh_action(
        manager.clone(),
        rows,
        status,
        parent,
        Rc::clone(&navigation_enabled),
    );
    for item in mods {
        let Some(package_id) = item.get("package_id").and_then(Value::as_str) else {
            status.set_text(&gettext(
                "The manager returned a package without an identity.",
            ));
            return;
        };
        let Some(version) = item.get("version").and_then(Value::as_str) else {
            status.set_text(&gettext(
                "The manager returned a package without a version.",
            ));
            return;
        };
        let Some(has_override) = item.get("has_config_override").and_then(Value::as_bool) else {
            status.set_text(&gettext(
                "The manager returned an invalid configuration state.",
            ));
            return;
        };
        let Some(config_json) = item.get("config_json").and_then(Value::as_str) else {
            status.set_text(&gettext(
                "The manager returned invalid package configuration.",
            ));
            return;
        };

        let row = super::responsive_row();
        row.set_child_spacing(14);
        row.add_css_class("card");
        let details = GtkBox::new(Orientation::Vertical, 4);
        details.set_hexpand(true);
        let package_label = Label::builder().label(package_id).xalign(0.0).build();
        package_label.add_css_class("heading");
        let version_label = Label::builder()
            .label(format!("{} {version}", gettext("Version")))
            .xalign(0.0)
            .build();
        version_label.add_css_class("dim-label");
        let state_label = Label::new(Some(&if has_override {
            gettext("Profile override saved")
        } else {
            gettext("No profile override")
        }));
        state_label.set_xalign(0.0);
        details.append(&package_label);
        details.append(&version_label);
        details.append(&state_label);

        let edit = Button::with_label(&gettext("Edit JSON"));
        edit.set_valign(gtk::Align::Center);
        row.append(&details);
        row.append(&edit);
        rows.append(&row);

        edit.connect_clicked({
            let manager = manager.clone();
            let parent = parent.clone();
            let package_id = package_id.to_owned();
            let package_name = package_id.to_owned();
            let profile_id = profile_id.to_owned();
            let profile_name = profile_name.to_owned();
            let config_json = config_json.to_owned();
            let state_label = state_label.clone();
            let refresh = Rc::clone(&refresh);
            let navigation_enabled = Rc::clone(&navigation_enabled);
            move |_| {
                open_editor(
                    &parent,
                    manager.clone(),
                    profile_id.clone(),
                    profile_name.clone(),
                    revision,
                    package_id.clone(),
                    package_name.clone(),
                    config_json.clone(),
                    has_override,
                    state_label.clone(),
                    Rc::clone(&refresh),
                    Rc::clone(&navigation_enabled),
                );
            }
        });
    }
    status.set_text(&interpolate_profile(
        &gettext("Editing configuration in profile: {name}"),
        profile_name,
    ));
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn open_editor(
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
    let buttons = super::responsive_row();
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
        move |_| {
            if busy.get() {
                return;
            }
            if let Some(parent) = parent.upgrade() {
                edit_fields(&parent, &manager, &buffer, &status);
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
        let parent = parent.downgrade();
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
            let Some(parent_window) = parent.upgrade() else { return };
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
                if dialog.choose_future(Some(&parent_window)).await.ok() != Some(1) {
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

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn reload_profile_configuration(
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

fn confirmation_dialog(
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

fn interpolate_profile(template: &str, name: &str) -> String {
    template.replace("{name}", name).replace("{profile}", name)
}

fn interpolate_error(prefix: &str, detail: &str) -> String {
    format!("{prefix}: {detail}")
}

fn revision_matches(response: &Value, expected_revision: u64) -> bool {
    response
        .get("revision")
        .and_then(Value::as_u64)
        .is_some_and(|revision| {
            revision == expected_revision || expected_revision.checked_add(1) == Some(revision)
        })
}

fn edit_fields(parent: &Window, manager: &ManagerClient, buffer: &gtk::TextBuffer, status: &Label) {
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
    let actions = super::responsive_row();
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
