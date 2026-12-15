use super::*;

#[derive(Clone)]
struct CfgEntry {
    section: String,
    key: String,
    value: String,
    default_value: Option<String>,
    description: String,
    value_kind: String,
    acceptable_values: Vec<String>,
    min_value: Option<f64>,
    max_value: Option<f64>,
}

#[derive(Clone)]
struct CfgFile {
    relative_path: String,
    raw_text: String,
    has_override: bool,
    entries: Vec<CfgEntry>,
}

type FieldReader = Box<dyn Fn() -> String>;
type FieldReaders = Rc<RefCell<Vec<(String, String, FieldReader)>>>;

pub(super) fn load_package_editor(
    ws: &ConfigWorkspace,
    profile_id: String,
    profile_name: String,
    revision: Rc<Cell<u64>>,
    pkg: ConfigPackageSummary,
) {
    let generation = ws.editor_generation.get().wrapping_add(1);
    ws.editor_generation.set(generation);
    clear_box(&ws.editor_host);

    let loading = Label::builder()
        .label(gettext("Loading configuration files…"))
        .xalign(0.0)
        .css_classes(["dimmed"])
        .build();
    ws.editor_host.append(&loading);

    let worker_manager = ws.manager.clone();
    let req_profile = profile_id.clone();
    let req_package = pkg.package_id.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(worker_manager.request(json!({
            "type": "list-profile-config-files",
            "profile_id": req_profile,
            "package_id": req_package,
        })));
    });

    let ws_for_result = ws.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if ws_for_result.editor_generation.get() != generation {
                    return gtk::glib::ControlFlow::Break;
                }
                clear_box(&ws_for_result.editor_host);
                match result {
                    Ok(response) => {
                        if let Some(latest_rev) = response.get("revision").and_then(Value::as_u64) {
                            revision.set(latest_rev);
                        }
                        let files = parse_cfg_files(&response);
                        if files.is_empty() {
                            render_inline_json_editor(
                                &ws_for_result,
                                profile_id.clone(),
                                profile_name.clone(),
                                Rc::clone(&revision),
                                pkg.clone(),
                            );
                        } else {
                            render_cfg_ini_editor(
                                &ws_for_result,
                                profile_id.clone(),
                                profile_name.clone(),
                                Rc::clone(&revision),
                                pkg.clone(),
                                files,
                            );
                        }
                    }
                    Err(_) => {
                        render_inline_json_editor(
                            &ws_for_result,
                            profile_id.clone(),
                            profile_name.clone(),
                            Rc::clone(&revision),
                            pkg.clone(),
                        );
                    }
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
        }
    });
}

fn parse_cfg_files(response: &Value) -> Vec<CfgFile> {
    let Some(files) = response.get("files").and_then(Value::as_array) else {
        return Vec::new();
    };
    files.iter().filter_map(parse_single_cfg_file).collect()
}

fn parse_single_cfg_file(value: &Value) -> Option<CfgFile> {
    let relative_path = value.get("relative_path")?.as_str()?.to_owned();
    let raw_text = value.get("raw_text")?.as_str()?.to_owned();
    let has_override = value
        .get("has_override")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let entries = value
        .get("entries")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|entry| {
                    Some(CfgEntry {
                        section: entry
                            .get("section")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        key: entry.get("key")?.as_str()?.to_owned(),
                        value: entry
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        default_value: entry
                            .get("default_value")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        description: entry
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        value_kind: entry
                            .get("value_kind")
                            .and_then(Value::as_str)
                            .unwrap_or("string")
                            .to_owned(),
                        acceptable_values: entry
                            .get("acceptable_values")
                            .and_then(Value::as_array)
                            .map(|vals| {
                                vals.iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default(),
                        min_value: entry.get("min_value").and_then(Value::as_f64),
                        max_value: entry.get("max_value").and_then(Value::as_f64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(CfgFile {
        relative_path,
        raw_text,
        has_override,
        entries,
    })
}

fn render_cfg_ini_editor(
    ws: &ConfigWorkspace,
    profile_id: String,
    profile_name: String,
    revision: Rc<Cell<u64>>,
    pkg: ConfigPackageSummary,
    files: Vec<CfgFile>,
) {
    let files_state = Rc::new(RefCell::new(files));
    let saving = Rc::new(Cell::new(false));
    let syncing_dropdown = Rc::new(Cell::new(false));
    let field_readers: FieldReaders = Rc::new(RefCell::new(Vec::new()));
    let raw_buffer: Rc<RefCell<Option<gtk::TextBuffer>>> = Rc::new(RefCell::new(None));

    // Toolbar row
    let top_bar = GtkBox::new(Orientation::Horizontal, 10);
    let title = Label::builder()
        .label(&pkg.package_id)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["title-3"])
        .build();
    top_bar.append(&title);

    let json_btn = Button::with_label(&gettext("JSON Override"));
    json_btn.add_css_class("flat");
    let ws_for_json = ws.clone();
    let pid_for_json = profile_id.clone();
    let pname_for_json = profile_name.clone();
    let rev_for_json = Rc::clone(&revision);
    let pkg_for_json = pkg.clone();
    json_btn.connect_clicked(move |_| {
        clear_box(&ws_for_json.editor_host);
        render_inline_json_editor(
            &ws_for_json,
            pid_for_json.clone(),
            pname_for_json.clone(),
            Rc::clone(&rev_for_json),
            pkg_for_json.clone(),
        );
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
    let reset_button = Button::with_label(&gettext("Reset to Default"));
    let save_button = Button::with_label(&gettext("Save"));
    save_button.add_css_class("suggested-action");

    controls.append(&file_dropdown);
    controls.append(&raw_toggle);
    controls.append(&reset_button);
    controls.append(&save_button);
    ws.editor_host.append(&controls);

    let file_status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    ws.editor_host.append(&file_status);

    let body = GtkBox::new(Orientation::Vertical, 14);
    body.set_hexpand(true);
    body.set_vexpand(true);
    ws.editor_host.append(&body);

    let render_active_file: Rc<dyn Fn()> = {
        let files_state = Rc::clone(&files_state);
        let file_dropdown = file_dropdown.clone();
        let raw_toggle = raw_toggle.clone();
        let reset_button = reset_button.clone();
        let body = body.clone();
        let field_readers = Rc::clone(&field_readers);
        let raw_buffer = Rc::clone(&raw_buffer);
        Rc::new(move || {
            let index = file_dropdown.selected() as usize;
            let files = files_state.borrow();
            let Some(file) = files.get(index) else {
                return;
            };
            reset_button.set_sensitive(file.has_override);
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
                build_typed_cfg_form(&body, file, &field_readers);
            }
        })
    };

    let render_for_select = Rc::clone(&render_active_file);
    let syncing_for_select = Rc::clone(&syncing_dropdown);
    file_dropdown.connect_selected_notify(move |_| {
        if syncing_for_select.get() {
            return;
        }
        render_for_select();
    });
    let render_for_toggle = Rc::clone(&render_active_file);
    raw_toggle.connect_toggled(move |_| render_for_toggle());

    // Save handler
    let ws_for_save = ws.clone();
    let profile_for_save = profile_id.clone();
    let pkg_for_save = pkg.package_id.clone();
    let rev_for_save = Rc::clone(&revision);
    let files_for_save = Rc::clone(&files_state);
    let dropdown_for_save = file_dropdown.clone();
    let raw_toggle_for_save = raw_toggle.clone();
    let readers_for_save = Rc::clone(&field_readers);
    let raw_buf_for_save = Rc::clone(&raw_buffer);
    let status_for_save = file_status.clone();
    let saving_for_save = Rc::clone(&saving);
    let syncing_for_save = Rc::clone(&syncing_dropdown);
    let reset_for_save = reset_button.clone();
    let render_for_save = Rc::clone(&render_active_file);
    save_button.connect_clicked(move |button| {
        if saving_for_save.get() {
            return;
        }
        let selected_idx = dropdown_for_save.selected() as usize;
        let Some(file) = files_for_save.borrow().get(selected_idx).cloned() else {
            return;
        };
        let command = if raw_toggle_for_save.is_active() {
            let Some(buffer) = raw_buf_for_save.borrow().clone() else {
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
            })
        } else {
            let mut edits = BTreeMap::new();
            for (composite_key, original, read) in readers_for_save.borrow().iter() {
                let updated = read();
                if updated != *original {
                    edits.insert(composite_key.clone(), updated);
                }
            }
            if edits.is_empty() {
                status_for_save.set_text(&gettext("No changes to save."));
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
            })
        };

        saving_for_save.set(true);
        button.set_sensitive(false);
        reset_for_save.set_sensitive(false);
        status_for_save.set_text(&gettext("Saving configuration file…"));

        let worker_manager = ws_for_save.manager.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(worker_manager.request(command));
        });

        let button = button.downgrade();
        let reset = reset_for_save.downgrade();
        let saving = Rc::clone(&saving_for_save);
        let status = status_for_save.clone();
        let rev = Rc::clone(&rev_for_save);
        let files_state = Rc::clone(&files_for_save);
        let dropdown = dropdown_for_save.clone();
        let syncing = Rc::clone(&syncing_for_save);
        let render = Rc::clone(&render_for_save);
        gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
            match receiver.try_recv() {
                Ok(Ok(response)) => {
                    saving.set(false);
                    if let Some(button) = button.upgrade() {
                        button.set_sensitive(true);
                    }
                    if let Some(new_rev) = response.get("revision").and_then(Value::as_u64) {
                        rev.set(new_rev);
                    }
                    if let Some(updated_file) = response.get("file").and_then(parse_single_cfg_file)
                    {
                        if let Some(slot) = files_state.borrow_mut().get_mut(selected_idx) {
                            *slot = updated_file;
                        }
                        sync_file_dropdown_model(
                            &dropdown,
                            &files_state.borrow(),
                            selected_idx as u32,
                            &syncing,
                        );
                        render();
                        status.set_text(&gettext("Configuration saved."));
                    } else {
                        if let Some(reset) = reset.upgrade() {
                            reset.set_sensitive(true);
                        }
                        status.set_text(&gettext("Saved configuration could not be parsed."));
                    }
                    gtk::glib::ControlFlow::Break
                }
                Ok(Err(error)) => {
                    saving.set(false);
                    if let Some(button) = button.upgrade() {
                        button.set_sensitive(true);
                    }
                    if let Some(reset) = reset.upgrade() {
                        let has_ov = files_state
                            .borrow()
                            .get(selected_idx)
                            .is_some_and(|item| item.has_override);
                        reset.set_sensitive(has_ov);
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
                    status.set_text(&gettext("Configuration save stopped unexpectedly."));
                    gtk::glib::ControlFlow::Break
                }
            }
        });
    });

    // Reset to Default handler
    let ws_for_reset = ws.clone();
    let profile_for_reset = profile_id;
    let pkg_for_reset = pkg.package_id;
    let rev_for_reset = Rc::clone(&revision);
    let files_for_reset = Rc::clone(&files_state);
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
        let selected_idx = dropdown_for_reset.selected() as usize;
        let Some(file) = files_for_reset.borrow().get(selected_idx).cloned() else {
            return;
        };
        let dialog = confirmation_dialog(
            &gettext("Reset configuration file?"),
            &gettext("Restore this configuration file to the package's default values?"),
            "cancel",
            &[
                ("cancel", gettext("Cancel")),
                ("reset", gettext("Reset to Default")),
            ],
        );
        let parent_for_dialog = ws_for_reset.parent.clone();
        let manager = ws_for_reset.manager.clone();
        let profile_id = profile_for_reset.clone();
        let package_id = pkg_for_reset.clone();
        let rev = Rc::clone(&rev_for_reset);
        let files_state = Rc::clone(&files_for_reset);
        let dropdown = dropdown_for_reset.clone();
        let syncing = Rc::clone(&syncing_for_reset);
        let status = status_for_reset.clone();
        let saving = Rc::clone(&saving_for_reset);
        let save_btn = save_for_reset.downgrade();
        let reset_btn = button.downgrade();
        let render = Rc::clone(&render_for_reset);
        gtk::glib::MainContext::default().spawn_local(async move {
            if dialog.choose_future(Some(&parent_for_dialog)).await.ok() != Some(1) {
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
            let (sender, receiver) = mpsc::channel();
            thread::spawn(move || {
                let _ = sender.send(manager.request(command));
            });
            gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
                match receiver.try_recv() {
                    Ok(Ok(response)) => {
                        saving.set(false);
                        if let Some(btn) = save_btn.upgrade() {
                            btn.set_sensitive(true);
                        }
                        if let Some(new_rev) = response.get("revision").and_then(Value::as_u64) {
                            rev.set(new_rev);
                        }
                        if let Some(reset_file) =
                            response.get("file").and_then(parse_single_cfg_file)
                        {
                            if let Some(slot) = files_state.borrow_mut().get_mut(selected_idx) {
                                *slot = reset_file;
                            }
                            sync_file_dropdown_model(
                                &dropdown,
                                &files_state.borrow(),
                                selected_idx as u32,
                                &syncing,
                            );
                            render();
                            status.set_text(&gettext("Configuration reset to default."));
                        } else {
                            status.set_text(&gettext(
                                "The manager returned an invalid configuration reset result.",
                            ));
                        }
                        gtk::glib::ControlFlow::Break
                    }
                    Ok(Err(error)) => {
                        saving.set(false);
                        if let Some(btn) = save_btn.upgrade() {
                            btn.set_sensitive(true);
                        }
                        if let Some(btn) = reset_btn.upgrade() {
                            btn.set_sensitive(true);
                        }
                        status.set_text(&interpolate_error(
                            &gettext("Could not reset configuration"),
                            &error,
                        ));
                        gtk::glib::ControlFlow::Break
                    }
                    Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    Err(TryRecvError::Disconnected) => {
                        saving.set(false);
                        if let Some(btn) = save_btn.upgrade() {
                            btn.set_sensitive(true);
                        }
                        status.set_text(&gettext("Configuration reset stopped unexpectedly."));
                        gtk::glib::ControlFlow::Break
                    }
                }
            });
        });
    });

    render_active_file();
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
            if file.has_override {
                format!("{} · {}", file.relative_path, gettext("Modified"))
            } else {
                file.relative_path.clone()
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

fn build_typed_cfg_form(container: &GtkBox, file: &CfgFile, readers: &FieldReaders) {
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
                    let row = adw::SwitchRow::builder()
                        .title(&entry.key)
                        .use_markup(false)
                        .active(entry.value.eq_ignore_ascii_case("true"))
                        .build();
                    if !subtitle.is_empty() {
                        row.set_subtitle(&subtitle);
                    }
                    group.add(&row);
                    readers.borrow_mut().push((
                        composite_key,
                        entry.value.clone(),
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
                    if !subtitle.is_empty() {
                        row.set_tooltip_text(Some(&subtitle));
                    }
                    group.add(&row);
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

fn render_inline_json_editor(
    ws: &ConfigWorkspace,
    profile_id: String,
    profile_name: String,
    revision: Rc<Cell<u64>>,
    pkg: ConfigPackageSummary,
) {
    let header = GtkBox::new(Orientation::Horizontal, 8);
    let heading = Label::builder()
        .label(interpolate_profile(
            &gettext("{name} · JSON configuration"),
            &pkg.package_id,
        ))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["title-3"])
        .build();
    let state_label = Label::new(Some(&if pkg.has_override {
        gettext("Profile override saved")
    } else {
        gettext("No profile override")
    }));
    state_label.add_css_class("waypoint-pill");
    state_label.set_valign(gtk::Align::Center);
    header.append(&heading);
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
        &pkg.package_id,
    ))]);
    editor_buffer.set_text(&pkg.config_json);
    let scrolled = ScrolledWindow::builder()
        .min_content_height(300)
        .hexpand(true)
        .vexpand(true)
        .child(&editor)
        .build();
    ws.editor_host.append(&scrolled);

    let status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    ws.editor_host.append(&status);

    let buttons = crate::responsive_row();
    let reset = Button::with_label(&gettext("Clear override"));
    reset.set_visible(pkg.has_override);
    let reload = Button::with_label(&gettext("Reload"));
    let fields_btn = Button::with_label(&gettext("Edit fields"));
    let save = Button::with_label(&gettext("Save to profile"));
    save.add_css_class("suggested-action");
    buttons.append(&reset);
    buttons.append(&reload);
    buttons.append(&fields_btn);
    buttons.append(&save);
    ws.editor_host.append(&buttons);

    let original = Rc::new(RefCell::new(pkg.config_json));
    let saving = Rc::new(Cell::new(false));
    let parent_window: Window = ws.parent.clone().upcast();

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
        let manager = ws.manager.clone();
        let profile_id = profile_id.clone();
        let package_id = pkg.package_id.clone();
        let editor_buffer = editor_buffer.clone();
        let original = Rc::clone(&original);
        let revision = Rc::clone(&revision);
        let saving = Rc::clone(&saving);
        let status = status.clone();
        let parent = parent_window.downgrade();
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
                let dialog = confirmation_dialog(
                    &gettext("Discard unsaved configuration and reload?"),
                    &gettext("This replaces the draft with the current saved JSON."),
                    "keep",
                    &[
                        ("keep", gettext("Keep editing")),
                        ("reload", gettext("Reload")),
                    ],
                );
                let Some(parent) = parent.upgrade() else {
                    return;
                };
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
        let manager = ws.manager.clone();
        let profile_id = profile_id.clone();
        let package_id = pkg.package_id.clone();
        let revision = Rc::clone(&revision);
        let status = status.clone();
        let saving = Rc::clone(&saving);
        let original = Rc::clone(&original);
        let editor_buffer = editor_buffer.clone();
        let reset = reset.downgrade();
        let state_label = state_label.downgrade();
        let save_button = save.downgrade();
        move |_| {
            let Some(button) = save_button.upgrade() else {
                return;
            };
            if saving.get() {
                return;
            }
            let raw = editor_buffer
                .text(&editor_buffer.start_iter(), &editor_buffer.end_iter(), true)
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
                let state_label = state_label.clone();
                let revision = Rc::clone(&revision);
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
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(true);
                        }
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
                            if let Some(reset) = reset.upgrade() {
                                reset.set_visible(true);
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext("Configuration saved."));
                        } else {
                            if let Some(reset) = reset.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext(
                                "The manager returned an invalid configuration save result.",
                            ));
                        }
                        gtk::glib::ControlFlow::Break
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
        let manager = ws.manager.clone();
        let revision = Rc::clone(&revision);
        let original = Rc::clone(&original);
        let state_label = state_label.downgrade();
        let saving = Rc::clone(&saving);
        let parent = parent_window.downgrade();
        let reset_button = reset.downgrade();
        let package_id = pkg.package_id;
        move |_| {
            if saving.get() {
                return;
            }
            let dialog = confirmation_dialog(
                &gettext("Clear this profile override?"),
                &gettext(
                    "Remove this package's saved JSON configuration override from the profile.",
                ),
                "cancel",
                &[
                    ("cancel", gettext("Cancel")),
                    ("clear", gettext("Clear override")),
                ],
            );
            let Some(parent) = parent.upgrade() else {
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
            let editor_buffer = editor_buffer.clone();
            let original = Rc::clone(&original);
            gtk::glib::MainContext::default().spawn_local(async move {
                if dialog.choose_future(Some(&parent)).await.ok() != Some(1) {
                    return;
                }
                saving.set(true);
                if let Some(button) = reset.upgrade() {
                    button.set_sensitive(false);
                }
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
                gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
                    match receiver.try_recv() {
                        Ok(Ok(response)) => {
                            let valid = response.get("profile_id").and_then(Value::as_str)
                                == Some(profile_id.as_str())
                                && response.get("package_id").and_then(Value::as_str)
                                    == Some(package_id.as_str())
                                && revision_matches(&response, expected_revision)
                                && response.get("has_config_override").and_then(Value::as_bool)
                                    == Some(false);
                            saving.set(false);
                            if valid {
                                if let Some(returned_revision) =
                                    response.get("revision").and_then(Value::as_u64)
                                {
                                    revision.set(returned_revision);
                                }
                                if let Some(defaults) =
                                    response.get("config_json").and_then(Value::as_str)
                                {
                                    editor_buffer.set_text(defaults);
                                    *original.borrow_mut() = defaults.to_owned();
                                }
                                if let Some(state_label) = state_label.upgrade() {
                                    state_label.set_text(&gettext("No profile override"));
                                }
                                if let Some(reset) = reset.upgrade() {
                                    reset.set_visible(false);
                                    reset.set_sensitive(true);
                                }
                                status.set_text(&gettext("Profile override cleared."));
                            } else {
                                if let Some(reset) = reset.upgrade() {
                                    reset.set_sensitive(true);
                                }
                                status.set_text(&gettext(
                                    "The manager returned an invalid configuration reset result.",
                                ));
                            }
                            gtk::glib::ControlFlow::Break
                        }
                        Ok(Err(error)) => {
                            saving.set(false);
                            if let Some(reset) = reset.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&interpolate_error(
                                &gettext("Could not clear configuration"),
                                &error,
                            ));
                            gtk::glib::ControlFlow::Break
                        }
                        Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                        Err(TryRecvError::Disconnected) => {
                            saving.set(false);
                            if let Some(reset) = reset.upgrade() {
                                reset.set_sensitive(true);
                            }
                            status.set_text(&gettext(
                                "Configuration reset worker stopped unexpectedly.",
                            ));
                            gtk::glib::ControlFlow::Break
                        }
                    }
                });
            });
        }
    });
}
