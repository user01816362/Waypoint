use super::*;

use super::editor::{
    CfgEditorData, CfgEntry, CfgFile, open_active_config_folder, parse_single_cfg_file,
};
use super::json_editor::render_inline_json_editor;

type FieldReader = Box<dyn Fn() -> String>;
type FieldReaders = Rc<RefCell<Vec<(String, String, FieldReader)>>>;

fn is_syncable_config_path(relative_path: &str) -> bool {
    const ALLOWED_PREFIXES: &[&str] = &["bepinex/config/", "userdata/", "config/"];
    const BLOCKED_PREFIXES: &[&str] = &["userdata/saves", "userdata/savedata", "userdata/save"];
    let in_allowed_dir = ALLOWED_PREFIXES.iter().any(|prefix| {
        relative_path
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    });
    if !in_allowed_dir {
        return false;
    }
    !BLOCKED_PREFIXES.iter().any(|prefix| {
        relative_path
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && relative_path
                .as_bytes()
                .get(prefix.len())
                .is_none_or(|byte| *byte == b'/')
    })
}

pub(super) fn render_cfg_ini_editor(
    ws: &ConfigWorkspace,
    profile_id: String,
    profile_name: String,
    revision: Rc<Cell<u64>>,
    pkg: SharedConfigPackage,
    data: CfgEditorData,
) {
    ws.dirty.clear();
    let editor_generation = ws.next_editor_generation();
    let package_id = pkg.borrow().package_id.clone();
    let has_config_folders = data.has_config_folders;
    let files_state = Rc::new(RefCell::new(data.files));
    let saving = Rc::new(Cell::new(false));
    let active_index = Rc::new(Cell::new(0_u32));
    let syncing_dropdown = Rc::new(Cell::new(false));
    let syncing_raw = Rc::new(Cell::new(false));
    let last_sync_path: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let field_readers: FieldReaders = Rc::new(RefCell::new(Vec::new()));
    let raw_buffer: Rc<RefCell<Option<gtk::TextBuffer>>> = Rc::new(RefCell::new(None));

    let file_status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();

    let top_bar = GtkBox::new(Orientation::Horizontal, 8);
    let title = Label::builder()
        .label(&package_id)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["title-3"])
        .build();
    top_bar.append(&title);

    let open_folder_btn = Button::with_label(&gettext("Open Config Folder"));
    open_folder_btn.add_css_class("flat");
    open_folder_btn.set_sensitive(ws.workspace.active_installation_id().is_some());
    let ws_for_folder = ws.clone();
    let status_for_folder = file_status.clone();
    open_folder_btn.connect_clicked(move |_| {
        open_active_config_folder(&ws_for_folder, &status_for_folder);
    });
    top_bar.append(&open_folder_btn);

    let json_btn = Button::with_label(&gettext("Edit JSON"));
    json_btn.add_css_class("flat");
    let ws_for_json = ws.clone();
    let pid_for_json = profile_id.clone();
    let pname_for_json = profile_name.clone();
    let rev_for_json = Rc::clone(&revision);
    let pkg_for_json = Rc::clone(&pkg);
    let files_for_json = Rc::clone(&files_state);
    json_btn.connect_clicked(move |_| {
        let open_json = {
            let ws_for_open = ws_for_json.clone();
            let pid = pid_for_json.clone();
            let pname = pname_for_json.clone();
            let rev = Rc::clone(&rev_for_json);
            let pkg = Rc::clone(&pkg_for_json);
            let files_for_open = Rc::clone(&files_for_json);
            move || {
                let files_snapshot = files_for_open.borrow().clone();
                ws_for_open.dirty.clear();
                clear_box(&ws_for_open.editor_host);
                render_inline_json_editor(
                    &ws_for_open,
                    pid,
                    pname,
                    rev,
                    pkg,
                    Some(CfgEditorData {
                        files: files_snapshot,
                        has_config_folders,
                    }),
                );
            }
        };
        if ws_for_json.dirty.is_dirty() {
            confirm_unsaved_changes(
                &ws_for_json.parent,
                &ws_for_json.dirty,
                &gettext("Unsaved configuration changes"),
                &gettext(
                    "Save or discard your configuration edits before switching to the JSON editor?",
                ),
                open_json,
            );
        } else {
            open_json();
        }
    });
    top_bar.append(&json_btn);
    ws.editor_host.append(&top_bar);

    let controls = crate::responsive_row();
    let file_dropdown = DropDown::from_strings(&[]);
    file_dropdown.set_hexpand(true);
    file_dropdown.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Configuration file",
    ))]);
    sync_file_dropdown_model(&file_dropdown, &files_state.borrow(), 0, &syncing_dropdown);

    let raw_toggle = ToggleButton::with_label(&gettext("Raw Text"));
    let revert_button = Button::with_label(&gettext("Revert"));
    revert_button.set_sensitive(false);
    let reset_button = Button::with_label(&gettext("Reset to Default"));
    let save_button = Button::with_label(&gettext("Save"));
    save_button.add_css_class("suggested-action");

    controls.append(&file_dropdown);
    controls.append(&raw_toggle);
    controls.append(&revert_button);
    controls.append(&reset_button);
    controls.append(&save_button);
    ws.editor_host.append(&controls);

    let meta_row = crate::responsive_row();
    let source_badge = Label::builder()
        .css_classes(["waypoint-pill"])
        .valign(gtk::Align::Center)
        .build();
    let sync_badge = Label::builder()
        .css_classes(["waypoint-pill"])
        .valign(gtk::Align::Center)
        .visible(false)
        .build();
    let sync_check = CheckButton::with_label(&gettext("Sync to Game Folder"));
    sync_check.set_active(false);
    sync_check.set_sensitive(false);
    meta_row.append(&source_badge);
    meta_row.append(&sync_badge);
    meta_row.append(&sync_check);
    ws.editor_host.append(&meta_row);
    ws.editor_host.append(&file_status);

    let body = GtkBox::new(Orientation::Vertical, 14);
    body.set_hexpand(true);
    body.set_vexpand(true);
    ws.editor_host.append(&body);

    let recompute_dirty: Rc<dyn Fn()> = {
        let dirty = ws.dirty.clone();
        let files_state = Rc::clone(&files_state);
        let active_index = Rc::clone(&active_index);
        let raw_toggle = raw_toggle.clone();
        let field_readers = Rc::clone(&field_readers);
        let raw_buffer = Rc::clone(&raw_buffer);
        let revert_button = revert_button.clone();
        Rc::new(move || {
            let idx = active_index.get() as usize;
            let is_dirty = if raw_toggle.is_active() {
                raw_buffer.borrow().as_ref().is_some_and(|buffer| {
                    let current = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
                    files_state
                        .borrow()
                        .get(idx)
                        .is_some_and(|file| current.as_str() != file.raw_text.as_str())
                })
            } else {
                field_readers
                    .borrow()
                    .iter()
                    .any(|(_, original, read)| read() != *original)
            };
            dirty.set_dirty(is_dirty);
            revert_button.set_sensitive(is_dirty);
        })
    };

    let render_active_file: Rc<dyn Fn()> = {
        let dirty = ws.dirty.clone();
        let files_state = Rc::clone(&files_state);
        let active_index = Rc::clone(&active_index);
        let raw_toggle = raw_toggle.clone();
        let revert_button = revert_button.clone();
        let reset_button = reset_button.clone();
        let source_badge = source_badge.clone();
        let sync_badge = sync_badge.clone();
        let sync_check = sync_check.clone();
        let last_sync_path = Rc::clone(&last_sync_path);
        let body = body.clone();
        let field_readers = Rc::clone(&field_readers);
        let raw_buffer = Rc::clone(&raw_buffer);
        let recompute_dirty = Rc::clone(&recompute_dirty);
        Rc::new(move || {
            let index = active_index.get() as usize;
            let files = files_state.borrow();
            let Some(file) = files.get(index) else {
                return;
            };
            dirty.clear();
            revert_button.set_sensitive(false);
            reset_button.set_sensitive(file.has_override);
            update_file_badges(&source_badge, &sync_badge, file);
            let can_sync = has_config_folders && is_syncable_config_path(&file.relative_path);
            sync_check.set_sensitive(can_sync);
            if can_sync {
                let mut prev = last_sync_path.borrow_mut();
                if prev.as_deref() != Some(file.relative_path.as_str()) {
                    *prev = Some(file.relative_path.clone());
                    sync_check.set_active(true);
                }
                sync_check.set_tooltip_text(None);
            } else {
                *last_sync_path.borrow_mut() = Some(file.relative_path.clone());
                sync_check.set_active(false);
                let tooltip = if !has_config_folders {
                    gettext(
                        "Assign this preset to an available game installation to sync edits directly to its config folder.",
                    )
                } else {
                    gettext(
                        "Only files under BepInEx/config, UserData, or config can be synced directly to the game folder.",
                    )
                };
                sync_check.set_tooltip_text(Some(&tooltip));
            }
            clear_box(&body);
            field_readers.borrow_mut().clear();
            *raw_buffer.borrow_mut() = None;

            if raw_toggle.is_active() {
                let text_view = TextView::builder()
                    .editable(true)
                    .cursor_visible(true)
                    .monospace(true)
                    .wrap_mode(gtk::WrapMode::None)
                    .hexpand(true)
                    .vexpand(true)
                    .build();
                let buffer = text_view.buffer();
                buffer.set_text(&file.raw_text);
                let on_change = Rc::clone(&recompute_dirty);
                buffer.connect_changed(move |_| on_change());
                text_view.update_property(&[gtk::accessible::Property::Label(&file.relative_path)]);
                let scroll = ScrolledWindow::builder()
                    .min_content_height(340)
                    .hexpand(true)
                    .vexpand(true)
                    .child(&text_view)
                    .build();
                body.append(&scroll);
                *raw_buffer.borrow_mut() = Some(buffer);
            } else {
                build_typed_cfg_form(&body, file, &field_readers, &recompute_dirty);
            }
        })
    };

    let render_for_select = Rc::clone(&render_active_file);
    let syncing_for_select = Rc::clone(&syncing_dropdown);
    let active_for_select = Rc::clone(&active_index);
    let ws_for_select = ws.clone();
    file_dropdown.connect_selected_notify(move |dropdown| {
        if syncing_for_select.get() {
            return;
        }
        let next_idx = dropdown.selected();
        let prev_idx = active_for_select.get();
        if next_idx == prev_idx {
            return;
        }
        if ws_for_select.dirty.is_dirty() {
            syncing_for_select.set(true);
            dropdown.set_selected(prev_idx);
            syncing_for_select.set(false);
            let dropdown_for_switch = dropdown.clone();
            let syncing_for_switch = Rc::clone(&syncing_for_select);
            let active_for_switch = Rc::clone(&active_for_select);
            let render_for_switch = Rc::clone(&render_for_select);
            confirm_unsaved_changes(
                &ws_for_select.parent,
                &ws_for_select.dirty,
                &gettext("Unsaved configuration changes"),
                &gettext("Save or discard your configuration edits before switching files?"),
                move || {
                    active_for_switch.set(next_idx);
                    syncing_for_switch.set(true);
                    dropdown_for_switch.set_selected(next_idx);
                    syncing_for_switch.set(false);
                    render_for_switch();
                },
            );
        } else {
            active_for_select.set(next_idx);
            render_for_select();
        }
    });

    let render_for_toggle = Rc::clone(&render_active_file);
    let syncing_for_raw = Rc::clone(&syncing_raw);
    let ws_for_raw = ws.clone();
    raw_toggle.connect_toggled(move |toggle| {
        if syncing_for_raw.get() {
            return;
        }
        if ws_for_raw.dirty.is_dirty() {
            let target_raw = toggle.is_active();
            syncing_for_raw.set(true);
            toggle.set_active(!target_raw);
            syncing_for_raw.set(false);
            let toggle_for_switch = toggle.clone();
            let syncing_for_switch = Rc::clone(&syncing_for_raw);
            let render_for_switch = Rc::clone(&render_for_toggle);
            confirm_unsaved_changes(
                &ws_for_raw.parent,
                &ws_for_raw.dirty,
                &gettext("Unsaved configuration changes"),
                &gettext(
                    "Save or discard your configuration edits before switching between Form and Raw Text?",
                ),
                move || {
                    syncing_for_switch.set(true);
                    toggle_for_switch.set_active(target_raw);
                    syncing_for_switch.set(false);
                    render_for_switch();
                },
            );
        } else {
            render_for_toggle();
        }
    });

    let render_for_revert = Rc::clone(&render_active_file);
    let status_for_revert = file_status.clone();
    revert_button.connect_clicked(move |_| {
        render_for_revert();
        status_for_revert.set_text(&gettext("Unsaved edits reverted."));
    });

    let trigger_save: DirtySaveCallback = {
        let ws_for_save = ws.clone();
        let profile_for_save = profile_id.clone();
        let pkg_for_save = package_id.clone();
        let rev_for_save = Rc::clone(&revision);
        let files_for_save = Rc::clone(&files_state);
        let active_for_save = Rc::clone(&active_index);
        let dropdown_for_save = file_dropdown.clone();
        let raw_toggle_for_save = raw_toggle.clone();
        let sync_check_for_save = sync_check.clone();
        let readers_for_save = Rc::clone(&field_readers);
        let raw_buf_for_save = Rc::clone(&raw_buffer);
        let status_for_save = file_status.clone();
        let saving_for_save = Rc::clone(&saving);
        let syncing_for_save = Rc::clone(&syncing_dropdown);
        let save_btn_for_save = save_button.downgrade();
        let reset_for_save = reset_button.clone();
        let render_for_save = Rc::clone(&render_active_file);
        Rc::new(move |on_done: SaveCompletion| {
            if saving_for_save.get() {
                on_done(false);
                return;
            }
            let selected_idx = active_for_save.get() as usize;
            let Some(file) = files_for_save.borrow().get(selected_idx).cloned() else {
                on_done(false);
                return;
            };
            let sync_to_installation = has_config_folders
                && is_syncable_config_path(&file.relative_path)
                && sync_check_for_save.is_sensitive()
                && sync_check_for_save.is_active();
            let command = if raw_toggle_for_save.is_active() {
                let Some(buffer) = raw_buf_for_save.borrow().clone() else {
                    on_done(false);
                    return;
                };
                let raw = buffer
                    .text(&buffer.start_iter(), &buffer.end_iter(), true)
                    .to_string();
                json!({
                    "type": "save-profile-config-file",
                    "profile_id": profile_for_save,
                    "package_id": pkg_for_save,
                    "relative_path": file.relative_path,
                    "edits": {},
                    "raw_text": raw,
                    "expected_revision": rev_for_save.get(),
                    "sync_to_installation": sync_to_installation,
                })
            } else {
                let mut edits = BTreeMap::new();
                for (composite_key, original, read) in readers_for_save.borrow().iter() {
                    let updated = read();
                    if updated != *original {
                        edits.insert(composite_key.clone(), updated);
                    }
                }
                if edits.is_empty() && !sync_to_installation {
                    status_for_save.set_text(&gettext("No changes to save."));
                    ws_for_save.dirty.clear();
                    on_done(true);
                    return;
                }
                json!({
                    "type": "save-profile-config-file",
                    "profile_id": profile_for_save,
                    "package_id": pkg_for_save,
                    "relative_path": file.relative_path,
                    "edits": edits,
                    "raw_text": null,
                    "expected_revision": rev_for_save.get(),
                    "sync_to_installation": sync_to_installation,
                })
            };

            saving_for_save.set(true);
            if let Some(button) = save_btn_for_save.upgrade() {
                button.set_sensitive(false);
            }
            reset_for_save.set_sensitive(false);
            status_for_save.set_text(&gettext("Saving configuration file…"));

            let ws_after_save = ws_for_save.clone();
            let button_weak = save_btn_for_save.clone();
            let reset_weak = reset_for_save.downgrade();
            let saving = Rc::clone(&saving_for_save);
            let status = status_for_save.clone();
            let rev = Rc::clone(&rev_for_save);
            let files_state = Rc::clone(&files_for_save);
            let active = Rc::clone(&active_for_save);
            let dropdown = dropdown_for_save.clone();
            let syncing = Rc::clone(&syncing_for_save);
            let render = Rc::clone(&render_for_save);
            request_async(&ws_for_save.manager, command, move |result| {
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
                        if let Some(new_rev) = response.get("revision").and_then(Value::as_u64) {
                            rev.set(new_rev);
                        }
                        let synced = response
                            .get("synced_to_installation")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        if let Some(updated_file) =
                            response.get("file").and_then(parse_single_cfg_file)
                        {
                            if let Some(slot) = files_state.borrow_mut().get_mut(selected_idx) {
                                *slot = updated_file;
                            }
                            let current_idx = active.get();
                            sync_file_dropdown_model(
                                &dropdown,
                                &files_state.borrow(),
                                current_idx,
                                &syncing,
                            );
                            if current_idx as usize == selected_idx {
                                render();
                            } else if let Some(reset) = reset_weak.upgrade() {
                                let has_ov = files_state
                                    .borrow()
                                    .get(current_idx as usize)
                                    .is_some_and(|item| item.has_override);
                                reset.set_sensitive(has_ov);
                            }
                            status.set_text(&if synced {
                                gettext("Configuration saved and synced to game folder.")
                            } else {
                                gettext("Configuration saved.")
                            });
                            on_done(true);
                        } else {
                            if let Some(reset) = reset_weak.upgrade() {
                                let has_ov = active.get() as usize == selected_idx
                                    || files_state
                                        .borrow()
                                        .get(active.get() as usize)
                                        .is_some_and(|item| item.has_override);
                                reset.set_sensitive(has_ov);
                            }
                            status.set_text(&gettext("Saved configuration could not be parsed."));
                            on_done(false);
                        }
                    }
                    Err(error) => {
                        if let Some(reset) = reset_weak.upgrade() {
                            let has_ov = files_state
                                .borrow()
                                .get(active.get() as usize)
                                .is_some_and(|item| item.has_override);
                            reset.set_sensitive(has_ov);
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
    save_button.connect_clicked(move |_| {
        save_on_click(Box::new(|_| {}));
    });
    ws.dirty.set_save_handler(trigger_save);

    let ws_for_reset = ws.clone();
    let profile_for_reset = profile_id;
    let pname_for_reset = profile_name;
    let pkg_id_for_reset = package_id;
    let pkg_for_reset = pkg;
    let rev_for_reset = Rc::clone(&revision);
    let files_for_reset = Rc::clone(&files_state);
    let active_for_reset = Rc::clone(&active_index);
    let dropdown_for_reset = file_dropdown;
    let status_for_reset = file_status;
    let saving_for_reset = Rc::clone(&saving);
    let syncing_for_reset = syncing_dropdown;
    let save_for_reset = save_button;
    let render_for_reset = Rc::clone(&render_active_file);
    reset_button.connect_clicked(move |button| {
        if saving_for_reset.get() {
            return;
        }
        let selected_idx = active_for_reset.get() as usize;
        let Some(file) = files_for_reset.borrow().get(selected_idx).cloned() else {
            return;
        };
        let parent_for_dialog = ws_for_reset.parent.clone();
        let ws_confirm = ws_for_reset.clone();
        let profile_id = profile_for_reset.clone();
        let profile_name = pname_for_reset.clone();
        let package_id = pkg_id_for_reset.clone();
        let pkg = Rc::clone(&pkg_for_reset);
        let rev = Rc::clone(&rev_for_reset);
        let files_state = Rc::clone(&files_for_reset);
        let active = Rc::clone(&active_for_reset);
        let dropdown = dropdown_for_reset.clone();
        let syncing = Rc::clone(&syncing_for_reset);
        let status = status_for_reset.clone();
        let saving = Rc::clone(&saving_for_reset);
        let save_btn = save_for_reset.downgrade();
        let reset_btn = button.downgrade();
        let render = Rc::clone(&render_for_reset);
        confirm_action(
            &parent_for_dialog,
            &gettext("Reset configuration file?"),
            &gettext("Restore this configuration file to the package's default values?"),
            &gettext("Reset to Default"),
            move || {
                if ws_confirm.editor_generation.get() != editor_generation || saving.get() {
                    return;
                }
                saving.set(true);
                if let Some(btn) = save_btn.upgrade() {
                    btn.set_sensitive(false);
                }
                if let Some(btn) = reset_btn.upgrade() {
                    btn.set_sensitive(false);
                }
                status.set_text(&gettext("Resetting configuration file…"));
                let command = json!({
                    "type": "reset-profile-config-file",
                    "profile_id": profile_id,
                    "package_id": package_id,
                    "relative_path": file.relative_path,
                    "expected_revision": rev.get(),
                });
                let ws_done = ws_confirm.clone();
                request_async(&ws_confirm.manager, command, move |result| {
                    saving.set(false);
                    if let Some(btn) = save_btn.upgrade() {
                        btn.set_sensitive(true);
                    }
                    if ws_done.editor_generation.get() != editor_generation {
                        return;
                    }
                    match result {
                        Ok(response) => {
                            if let Some(new_rev) = response.get("revision").and_then(Value::as_u64)
                            {
                                rev.set(new_rev);
                            }
                            if let Some(reset_file) =
                                response.get("file").and_then(parse_single_cfg_file)
                            {
                                if let Some(slot) = files_state.borrow_mut().get_mut(selected_idx) {
                                    *slot = reset_file;
                                }
                                let current_idx = active.get();
                                sync_file_dropdown_model(
                                    &dropdown,
                                    &files_state.borrow(),
                                    current_idx,
                                    &syncing,
                                );
                                if current_idx as usize == selected_idx {
                                    render();
                                } else if let Some(btn) = reset_btn.upgrade() {
                                    let has_ov = files_state
                                        .borrow()
                                        .get(current_idx as usize)
                                        .is_some_and(|item| item.has_override);
                                    btn.set_sensitive(has_ov);
                                }
                                status.set_text(&gettext("Configuration reset to default."));
                            } else if response.get("file").is_some_and(Value::is_null) {
                                let remaining_len = {
                                    let mut files = files_state.borrow_mut();
                                    if selected_idx < files.len() {
                                        files.remove(selected_idx);
                                    }
                                    files.len()
                                };
                                if remaining_len == 0 {
                                    ws_done.dirty.clear();
                                    clear_box(&ws_done.editor_host);
                                    render_inline_json_editor(
                                        &ws_done,
                                        profile_id,
                                        profile_name,
                                        rev,
                                        pkg,
                                        None,
                                    );
                                    let msg = gettext("Configuration reset to default.");
                                    ws_done.set_status(&msg);
                                } else {
                                    let prev_active = active.get() as usize;
                                    let raw_idx = match prev_active.cmp(&selected_idx) {
                                        Ordering::Equal => selected_idx,
                                        Ordering::Greater => prev_active - 1,
                                        Ordering::Less => prev_active,
                                    };
                                    let next_idx = raw_idx.min(remaining_len - 1) as u32;
                                    active.set(next_idx);
                                    sync_file_dropdown_model(
                                        &dropdown,
                                        &files_state.borrow(),
                                        next_idx,
                                        &syncing,
                                    );
                                    if prev_active == selected_idx {
                                        ws_done.dirty.clear();
                                        render();
                                    } else if let Some(btn) = reset_btn.upgrade() {
                                        let has_ov = files_state
                                            .borrow()
                                            .get(next_idx as usize)
                                            .is_some_and(|item| item.has_override);
                                        btn.set_sensitive(has_ov);
                                    }
                                    status.set_text(&gettext("Configuration reset to default."));
                                }
                            } else {
                                if let Some(btn) = reset_btn.upgrade() {
                                    let has_ov = files_state
                                        .borrow()
                                        .get(active.get() as usize)
                                        .is_some_and(|item| item.has_override);
                                    btn.set_sensitive(has_ov);
                                }
                                status.set_text(&gettext(
                                    "The manager returned an invalid configuration reset result.",
                                ));
                            }
                        }
                        Err(error) => {
                            if let Some(btn) = reset_btn.upgrade() {
                                let has_ov = files_state
                                    .borrow()
                                    .get(active.get() as usize)
                                    .is_some_and(|item| item.has_override);
                                btn.set_sensitive(has_ov);
                            }
                            status.set_text(&interpolate_error(
                                &gettext("Could not reset configuration"),
                                &error,
                            ));
                        }
                    }
                });
            },
        );
    });

    render_active_file();
}

fn update_file_badges(source_badge: &Label, sync_badge: &Label, file: &CfgFile) {
    source_badge.remove_css_class("accent");
    source_badge.remove_css_class("dimmed");
    if file.config_source == "installation" {
        source_badge.set_text(&gettext("Game Folder"));
        source_badge.add_css_class("accent");
    } else {
        source_badge.set_text(&gettext("Package"));
        source_badge.add_css_class("dimmed");
    }

    sync_badge.remove_css_class("success");
    sync_badge.remove_css_class("warning");
    match file.synced_with_installation {
        Some(true) => {
            sync_badge.set_text(&gettext("Synced with Game Folder"));
            sync_badge.add_css_class("success");
            sync_badge.set_visible(true);
        }
        Some(false) => {
            sync_badge.set_text(&gettext("Out of sync with Game Folder"));
            sync_badge.add_css_class("warning");
            sync_badge.set_visible(true);
        }
        None => sync_badge.set_visible(false),
    }
}

fn sync_file_dropdown_model(
    dropdown: &DropDown,
    files: &[CfgFile],
    selected: u32,
    syncing: &Cell<bool>,
) {
    let labels: Vec<String> = files
        .iter()
        .map(|file| {
            let mut tags = Vec::new();
            if file.config_source == "installation" {
                tags.push(gettext("Game Folder"));
            }
            if file.has_override {
                tags.push(gettext("Modified"));
            }
            if tags.is_empty() {
                file.relative_path.clone()
            } else {
                format!("{} · {}", file.relative_path, tags.join(" · "))
            }
        })
        .collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    syncing.set(true);
    dropdown.set_model(Some(&StringList::new(&refs)));
    if !files.is_empty() {
        dropdown.set_selected(selected.min((files.len() - 1) as u32));
    }
    syncing.set(false);
}

fn build_typed_cfg_form(
    container: &GtkBox,
    file: &CfgFile,
    readers: &FieldReaders,
    on_change: &Rc<dyn Fn()>,
) {
    if file.entries.is_empty() {
        let empty = Label::builder()
            .label(gettext(
                "No typed entries parsed. Switch to Raw Text to edit this file directly.",
            ))
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dimmed"])
            .build();
        container.append(&empty);
        return;
    }

    let mut sections: Vec<(String, Vec<&CfgEntry>)> = Vec::new();
    for entry in &file.entries {
        if let Some((_, list)) = sections.iter_mut().find(|(sec, _)| *sec == entry.section) {
            list.push(entry);
        } else {
            sections.push((entry.section.clone(), vec![entry]));
        }
    }

    for (section_name, entries) in sections {
        let title = if section_name.is_empty() {
            gettext("General")
        } else {
            section_name
        };
        let group = adw::PreferencesGroup::builder().title(&title).build();
        for entry in entries {
            let composite_key = if entry.section.is_empty() {
                entry.key.clone()
            } else {
                format!("{}::{}", entry.section, entry.key)
            };
            let subtitle = entry_meta_subtitle(entry);
            match entry.value_kind.as_str() {
                "boolean" => {
                    let initial_bool = entry.value.eq_ignore_ascii_case("true");
                    let row = adw::SwitchRow::builder()
                        .title(&entry.key)
                        .use_markup(false)
                        .active(initial_bool)
                        .build();
                    if !subtitle.is_empty() {
                        row.set_subtitle(&subtitle);
                    }
                    let changed = Rc::clone(on_change);
                    row.connect_active_notify(move |_| changed());
                    group.add(&row);
                    let normalized_original = if initial_bool {
                        "true".to_owned()
                    } else {
                        "false".to_owned()
                    };
                    readers.borrow_mut().push((
                        composite_key,
                        normalized_original,
                        Box::new(move || {
                            if row.is_active() {
                                "true".to_owned()
                            } else {
                                "false".to_owned()
                            }
                        }),
                    ));
                }
                "enum" if !entry.acceptable_values.is_empty() => {
                    let mut choices = entry.acceptable_values.clone();
                    if !choices.iter().any(|choice| choice == &entry.value) {
                        choices.insert(0, entry.value.clone());
                    }
                    let selected_idx = choices
                        .iter()
                        .position(|choice| choice == &entry.value)
                        .unwrap_or(0) as u32;
                    let refs: Vec<&str> = choices.iter().map(String::as_str).collect();
                    let model = StringList::new(&refs);
                    let row = adw::ComboRow::builder()
                        .title(&entry.key)
                        .use_markup(false)
                        .model(&model)
                        .selected(selected_idx)
                        .build();
                    if !subtitle.is_empty() {
                        row.set_subtitle(&subtitle);
                    }
                    let changed = Rc::clone(on_change);
                    row.connect_selected_notify(move |_| changed());
                    group.add(&row);
                    readers.borrow_mut().push((
                        composite_key,
                        entry.value.clone(),
                        Box::new(move || {
                            choices
                                .get(row.selected() as usize)
                                .cloned()
                                .unwrap_or_default()
                        }),
                    ));
                }
                _ => {
                    let row = adw::EntryRow::builder()
                        .title(&entry.key)
                        .use_markup(false)
                        .build();
                    row.set_text(&entry.value);
                    let hint_text = entry_compact_hint(entry);
                    if !hint_text.is_empty() {
                        let hint = Label::new(Some(&hint_text));
                        hint.add_css_class("dimmed");
                        hint.add_css_class("caption");
                        hint.set_valign(gtk::Align::Center);
                        row.add_suffix(&hint);
                    }
                    let changed = Rc::clone(on_change);
                    row.connect_changed(move |_| changed());
                    group.add(&row);
                    if !entry.description.is_empty() {
                        let desc = Label::builder()
                            .label(entry.description.replace('\n', " "))
                            .wrap(true)
                            .xalign(0.0)
                            .margin_start(12)
                            .margin_end(12)
                            .margin_top(4)
                            .margin_bottom(6)
                            .css_classes(["dimmed", "caption"])
                            .build();
                        let desc_row = gtk::ListBoxRow::builder()
                            .activatable(false)
                            .selectable(false)
                            .child(&desc)
                            .build();
                        group.add(&desc_row);
                    }
                    let is_numeric = matches!(entry.value_kind.as_str(), "integer" | "float");
                    readers.borrow_mut().push((
                        composite_key,
                        entry.value.clone(),
                        Box::new(move || {
                            let text = row.text().to_string();
                            if is_numeric {
                                text.trim().to_owned()
                            } else {
                                text
                            }
                        }),
                    ));
                }
            }
        }
        container.append(&group);
    }
}

fn entry_meta_subtitle(entry: &CfgEntry) -> String {
    let mut parts = Vec::new();
    if !entry.description.is_empty() {
        parts.push(entry.description.replace('\n', " "));
    }
    let hint = entry_compact_hint(entry);
    if !hint.is_empty() {
        parts.push(hint);
    }
    parts.join(" · ")
}

fn entry_compact_hint(entry: &CfgEntry) -> String {
    let mut parts = Vec::new();
    if let Some(default_val) = entry.default_value.as_deref().filter(|val| !val.is_empty()) {
        parts.push(format!("{} {default_val}", gettext("Default:")));
    }
    match (entry.min_value, entry.max_value) {
        (Some(min), Some(max)) => parts.push(format!("{min}–{max}")),
        (Some(min), None) => parts.push(format!("≥ {min}")),
        (None, Some(max)) => parts.push(format!("≤ {max}")),
        (None, None) => {}
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::is_syncable_config_path;

    #[test]
    fn syncable_config_path_excludes_protected_save_prefixes() {
        assert!(is_syncable_config_path("BepInEx/config/mod.cfg"));
        assert!(is_syncable_config_path("UserData/MelonPreferences.cfg"));
        assert!(is_syncable_config_path("UserData/save.cfg"));
        assert!(is_syncable_config_path("config/settings.ini"));
        assert!(!is_syncable_config_path("mods/mod.cfg"));
        assert!(!is_syncable_config_path("UserData/Saves/slot1.cfg"));
        assert!(!is_syncable_config_path("userdata/savedata/slot1.ini"));
        assert!(!is_syncable_config_path("UserData/Save/slot1.cfg"));
        assert!(!is_syncable_config_path("userdata/saves"));
        assert!(!is_syncable_config_path("userdata/savedata"));
        assert!(!is_syncable_config_path("userdata/save"));
    }
}
