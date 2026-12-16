use super::*;

use super::cfg_form::render_cfg_ini_editor;
use super::editor::{CfgEditorData, open_active_config_folder};

pub(super) fn render_inline_json_editor(
    ws: &ConfigWorkspace,
    profile_id: String,
    profile_name: String,
    revision: Rc<Cell<u64>>,
    pkg: SharedConfigPackage,
    cfg_data: Option<CfgEditorData>,
) {
    ws.dirty.clear();
    let editor_generation = ws.next_editor_generation();
    let summary = pkg.borrow();
    let package_id = summary.package_id.clone();
    let has_override = summary.has_override;
    let initial_config_json = summary.config_json.clone();
    drop(summary);
    let status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();

    let header = GtkBox::new(Orientation::Horizontal, 8);
    let heading = Label::builder()
        .label(interpolate_profile(
            &gettext("{name} · JSON configuration"),
            &package_id,
        ))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["title-3"])
        .build();
    header.append(&heading);

    let open_folder_btn = Button::with_label(&gettext("Open Config Folder"));
    open_folder_btn.add_css_class("flat");
    open_folder_btn.set_sensitive(ws.workspace.active_installation_id().is_some());
    let ws_for_folder = ws.clone();
    let status_for_folder = status.clone();
    open_folder_btn.connect_clicked(move |_| {
        open_active_config_folder(&ws_for_folder, &status_for_folder);
    });
    header.append(&open_folder_btn);

    if let Some(cfg_data) = cfg_data.filter(|data| !data.files.is_empty()) {
        let back_btn = Button::with_label(&gettext("Back to .cfg"));
        back_btn.add_css_class("flat");
        let ws_for_back = ws.clone();
        let pid_for_back = profile_id.clone();
        let pname_for_back = profile_name.clone();
        let rev_for_back = Rc::clone(&revision);
        let pkg_for_back = Rc::clone(&pkg);
        back_btn.connect_clicked(move |_| {
            let open_cfg = {
                let ws_for_open = ws_for_back.clone();
                let pid = pid_for_back.clone();
                let pname = pname_for_back.clone();
                let rev = Rc::clone(&rev_for_back);
                let pkg = Rc::clone(&pkg_for_back);
                let cfg_data = cfg_data.clone();
                move || {
                    ws_for_open.dirty.clear();
                    clear_box(&ws_for_open.editor_host);
                    render_cfg_ini_editor(&ws_for_open, pid, pname, rev, pkg, cfg_data);
                }
            };
            if ws_for_back.dirty.is_dirty() {
                confirm_unsaved_changes(
                    &ws_for_back.parent,
                    &ws_for_back.dirty,
                    &gettext("Unsaved configuration changes"),
                    &gettext(
                        "Save or discard your JSON edits before switching back to .cfg editing?",
                    ),
                    open_cfg,
                );
            } else {
                open_cfg();
            }
        });
        header.append(&back_btn);
    }

    let state_label = Label::new(Some(&if has_override {
        gettext("Preset override saved")
    } else {
        gettext("No preset override")
    }));
    state_label.add_css_class("waypoint-pill");
    state_label.set_valign(gtk::Align::Center);
    header.append(&state_label);
    ws.editor_host.append(&header);

    let note = Label::builder()
        .label(interpolate_profile(
            &gettext("Stored in preset {profile}."),
            &profile_name,
        ))
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    ws.editor_host.append(&note);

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
        &package_id,
    ))]);
    editor_buffer.set_text(&initial_config_json);
    let scrolled = ScrolledWindow::builder()
        .min_content_height(300)
        .hexpand(true)
        .vexpand(true)
        .child(&editor)
        .build();
    ws.editor_host.append(&scrolled);
    ws.editor_host.append(&status);

    let buttons = crate::responsive_row();
    let reset = Button::with_label(&gettext("Clear override"));
    reset.set_visible(has_override);
    let reload = Button::with_label(&gettext("Reload"));
    let fields_btn = Button::with_label(&gettext("Edit fields"));
    let save = Button::with_label(&gettext("Save to preset"));
    save.add_css_class("suggested-action");
    buttons.append(&reset);
    buttons.append(&reload);
    buttons.append(&fields_btn);
    buttons.append(&save);
    ws.editor_host.append(&buttons);

    let original = Rc::new(RefCell::new(initial_config_json));
    let saving = Rc::new(Cell::new(false));
    let parent_window: Window = ws.parent.clone().upcast();

    let original_for_dirty = Rc::clone(&original);
    let dirty_for_buffer = ws.dirty.clone();
    editor_buffer.connect_changed(move |buffer| {
        let current = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        dirty_for_buffer.set_dirty(current.as_str() != original_for_dirty.borrow().as_str());
    });

    fields_btn.connect_clicked({
        let manager = ws.manager.clone();
        let buffer = editor_buffer.clone();
        let parent = parent_window.downgrade();
        let status = status.clone();
        let busy = Rc::clone(&saving);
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

    reload.connect_clicked({
        let ws = ws.clone();
        let profile_id = profile_id.clone();
        let pkg = Rc::clone(&pkg);
        let editor_buffer = editor_buffer.clone();
        let original = Rc::clone(&original);
        let revision = Rc::clone(&revision);
        let saving = Rc::clone(&saving);
        let status = status.clone();
        let state_label = state_label.downgrade();
        let reset_button = reset.downgrade();
        let save_button = save.downgrade();
        let reload_button = reload.downgrade();
        move |_| {
            if saving.get() {
                return;
            }
            let current =
                editor_buffer.text(&editor_buffer.start_iter(), &editor_buffer.end_iter(), true);
            if current.as_str() != original.borrow().as_str() {
                let parent = ws.parent.clone();
                let ws = ws.clone();
                let profile_id = profile_id.clone();
                let pkg = Rc::clone(&pkg);
                let editor_buffer = editor_buffer.clone();
                let original = Rc::clone(&original);
                let revision = Rc::clone(&revision);
                let saving = Rc::clone(&saving);
                let status = status.clone();
                let state_label = state_label.clone();
                let reset_button = reset_button.clone();
                let save_button = save_button.clone();
                let reload_button = reload_button.clone();
                confirm_discard_unsaved(
                    &parent,
                    &gettext("Discard unsaved configuration and reload?"),
                    &gettext("This replaces the draft with the current saved JSON."),
                    move || {
                        reload_profile_configuration(
                            ws,
                            profile_id,
                            pkg,
                            editor_generation,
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
                    },
                    || {},
                );
            } else {
                reload_profile_configuration(
                    ws.clone(),
                    profile_id.clone(),
                    Rc::clone(&pkg),
                    editor_generation,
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

    let trigger_save: DirtySaveCallback = {
        let ws_for_save = ws.clone();
        let manager = ws.manager.clone();
        let profile_id = profile_id.clone();
        let package_id = package_id.clone();
        let pkg = Rc::clone(&pkg);
        let revision = Rc::clone(&revision);
        let status = status.clone();
        let saving = Rc::clone(&saving);
        let dirty = ws.dirty.clone();
        let original = Rc::clone(&original);
        let editor_buffer = editor_buffer.clone();
        let reset = reset.downgrade();
        let state_label = state_label.downgrade();
        let save_button = save.downgrade();
        Rc::new(move |on_done: SaveCompletion| {
            let Some(button) = save_button.upgrade() else {
                on_done(false);
                return;
            };
            if saving.get() {
                on_done(false);
                return;
            }
            let raw = editor_buffer
                .text(&editor_buffer.start_iter(), &editor_buffer.end_iter(), true)
                .to_string();
            if raw.len() > MAX_CONFIGURATION_BYTES {
                status.set_text(&gettext("Configuration must be no larger than 1 MiB."));
                on_done(false);
                return;
            }
            if let Err(error) = serde_json::from_str::<Value>(&raw) {
                status.set_text(&interpolate_error(
                    &gettext("Invalid JSON"),
                    &error.to_string(),
                ));
                on_done(false);
                return;
            }
            saving.set(true);
            button.set_sensitive(false);
            if let Some(reset) = reset.upgrade() {
                reset.set_sensitive(false);
            }
            status.set_text(&gettext("Saving preset configuration…"));
            let expected_revision = revision.get();
            let command = json!({
                "type": "set-profile-mod-config",
                "profile_id": profile_id,
                "package_id": package_id,
                "config_json": raw,
                "expected_revision": expected_revision,
            });
            let ws_after_save = ws_for_save.clone();
            let expected_profile_id = profile_id.clone();
            let expected_package_id = package_id.clone();
            let pkg = Rc::clone(&pkg);
            let status = status.clone();
            let saving = Rc::clone(&saving);
            let dirty = dirty.clone();
            let button_weak = save_button.clone();
            let reset_weak = reset.clone();
            let original = Rc::clone(&original);
            let state_label = state_label.clone();
            let revision = Rc::clone(&revision);
            request_async(&manager, command, move |result| {
                saving.set(false);
                if let Some(button) = button_weak.upgrade() {
                    button.set_sensitive(true);
                }
                if ws_after_save.editor_generation.get() != editor_generation {
                    on_done(false);
                    return;
                }
                match result {
                    Ok(response) => {
                        let has_override =
                            response.get("has_config_override").and_then(Value::as_bool);
                        let valid = response.get("profile_id").and_then(Value::as_str)
                            == Some(expected_profile_id.as_str())
                            && response.get("package_id").and_then(Value::as_str)
                                == Some(expected_package_id.as_str())
                            && revision_matches(&response, expected_revision)
                            && has_override.is_some();
                        if let (true, Some(has_override)) = (valid, has_override) {
                            if let Some(returned_revision) =
                                response.get("revision").and_then(Value::as_u64)
                            {
                                revision.set(returned_revision);
                            }
                            original.borrow_mut().clone_from(&raw);
                            ws_after_save.update_package_summary(&pkg, raw, has_override);
                            dirty.clear();
                            if let Some(state_label) = state_label.upgrade() {
                                state_label.set_text(&if has_override {
                                    gettext("Preset override saved")
                                } else {
                                    gettext("No preset override")
                                });
                            }
                            if let Some(reset) = reset_weak.upgrade() {
                                reset.set_visible(has_override);
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext("Configuration saved."));
                            on_done(true);
                        } else {
                            if let Some(reset) = reset_weak.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext(
                                "The manager returned an invalid configuration save result.",
                            ));
                            on_done(false);
                        }
                    }
                    Err(error) => {
                        if let Some(reset) = reset_weak.upgrade() {
                            reset.set_sensitive(true);
                        }
                        status.set_text(&interpolate_error(
                            &gettext("Could not save configuration"),
                            &error,
                        ));
                        on_done(false);
                    }
                }
            });
        })
    };
    let save_on_click = Rc::clone(&trigger_save);
    save.connect_clicked(move |_| {
        save_on_click(Box::new(|_| {}));
    });
    ws.dirty.set_save_handler(trigger_save);

    reset.connect_clicked({
        let ws = ws.clone();
        let revision = Rc::clone(&revision);
        let original = Rc::clone(&original);
        let state_label = state_label.downgrade();
        let saving = Rc::clone(&saving);
        let reset_button = reset.downgrade();
        move |_| {
            if saving.get() {
                return;
            }
            let parent = ws.parent.clone();
            let ws_confirm = ws.clone();
            let profile_id = profile_id.clone();
            let package_id = package_id.clone();
            let pkg = Rc::clone(&pkg);
            let revision = Rc::clone(&revision);
            let status = status.clone();
            let state_label = state_label.clone();
            let saving = Rc::clone(&saving);
            let reset = reset_button.clone();
            let editor_buffer = editor_buffer.clone();
            let original = Rc::clone(&original);
            confirm_action(
                &parent,
                &gettext("Clear this preset override?"),
                &gettext(
                    "Remove this package's saved JSON configuration override from the preset.",
                ),
                &gettext("Clear override"),
                move || {
                    if ws_confirm.editor_generation.get() != editor_generation || saving.get() {
                        return;
                    }
                    saving.set(true);
                    if let Some(button) = reset.upgrade() {
                        button.set_sensitive(false);
                    }
                    status.set_text(&gettext("Clearing preset override…"));
                    let expected_revision = revision.get();
                    let command = json!({
                        "type": "clear-profile-mod-config",
                        "profile_id": profile_id,
                        "package_id": package_id,
                        "expected_revision": expected_revision,
                    });
                    let ws_done = ws_confirm.clone();
                    request_async(&ws_confirm.manager, command, move |result| {
                        saving.set(false);
                        if ws_done.editor_generation.get() != editor_generation {
                            return;
                        }
                        match result {
                            Ok(response) => {
                                let valid = response.get("profile_id").and_then(Value::as_str)
                                    == Some(profile_id.as_str())
                                    && response.get("package_id").and_then(Value::as_str)
                                        == Some(package_id.as_str())
                                    && revision_matches(&response, expected_revision)
                                    && response.get("has_config_override").and_then(Value::as_bool)
                                        == Some(false);
                                if valid {
                                    if let Some(returned_revision) =
                                        response.get("revision").and_then(Value::as_u64)
                                    {
                                        revision.set(returned_revision);
                                    }
                                    if let Some(defaults) =
                                        response.get("config_json").and_then(Value::as_str)
                                    {
                                        *original.borrow_mut() = defaults.to_owned();
                                        editor_buffer.set_text(defaults);
                                    }
                                    let latest_json = original.borrow().clone();
                                    ws_done.update_package_summary(&pkg, latest_json, false);
                                    ws_done.dirty.clear();
                                    if let Some(state_label) = state_label.upgrade() {
                                        state_label.set_text(&gettext("No preset override"));
                                    }
                                    if let Some(reset) = reset.upgrade() {
                                        reset.set_visible(false);
                                        reset.set_sensitive(true);
                                    }
                                    status.set_text(&gettext("Preset override cleared."));
                                } else {
                                    if let Some(reset) = reset.upgrade() {
                                        reset.set_sensitive(true);
                                    }
                                    status.set_text(&gettext(
                                        "The manager returned an invalid configuration reset result.",
                                    ));
                                }
                            }
                            Err(error) => {
                                if let Some(reset) = reset.upgrade() {
                                    reset.set_sensitive(true);
                                }
                                status.set_text(&interpolate_error(
                                    &gettext("Could not clear configuration"),
                                    &error,
                                ));
                            }
                        }
                    });
                },
            );
        }
    });
}
