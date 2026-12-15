use super::*;

pub(crate) fn add_settings_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    application: &adw::Application,
    recovery_banner: adw::Banner,
) -> Rc<dyn Fn()> {
    let content = GtkBox::new(Orientation::Vertical, 20);
    content.set_margin_top(24);
    content.set_margin_bottom(28);
    content.set_margin_start(24);
    content.set_margin_end(24);

    let appearance_group = adw::PreferencesGroup::builder()
        .title(gettext("Appearance"))
        .build();
    let choices = [gettext("System"), gettext("Light"), gettext("Dark")];
    let choice_labels = choices.iter().map(String::as_str).collect::<Vec<_>>();
    let appearance = DropDown::from_strings(&choice_labels);
    appearance.update_property(&[gtk::accessible::Property::Label(&gettext("Color scheme"))]);
    appearance.set_valign(gtk::Align::Center);
    appearance.connect_selected_notify(move |dropdown| {
        apply_appearance(dropdown.selected());
    });
    let appearance_row = adw::ActionRow::builder()
        .title(gettext("Color scheme"))
        .build();
    appearance_row.add_suffix(&appearance);
    appearance_group.add(&appearance_row);
    content.append(&appearance_group);

    let update_group = adw::PreferencesGroup::builder()
        .title(gettext("App updates"))
        .build();
    let channels = [gettext("Stable"), gettext("Nightly")];
    let channel_labels = channels.iter().map(String::as_str).collect::<Vec<_>>();
    let update_channel = DropDown::from_strings(&channel_labels);
    update_channel.update_property(&[gtk::accessible::Property::Label(&gettext(
        "App update channel",
    ))]);
    update_channel.set_valign(gtk::Align::Center);
    let channel_row = adw::ActionRow::builder()
        .title(gettext("Update channel"))
        .build();
    channel_row.add_suffix(&update_channel);
    update_group.add(&channel_row);

    let startup_switch = Switch::new();
    startup_switch.set_valign(gtk::Align::Center);
    startup_switch.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Check for updates on startup",
    ))]);
    let startup_row = adw::ActionRow::builder()
        .title(gettext("Check on startup"))
        .build();
    startup_row.add_suffix(&startup_switch);
    update_group.add(&startup_row);

    let automatic_download_switch = Switch::new();
    automatic_download_switch.set_valign(gtk::Align::Center);
    automatic_download_switch.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Stage updates automatically at startup",
    ))]);
    let automatic_download_row = adw::ActionRow::builder()
        .title(gettext("Auto-stage at startup"))
        .subtitle(gettext(
            "Downloads and verifies without auto-installing or relaunching",
        ))
        .build();
    automatic_download_row.add_suffix(&automatic_download_switch);
    update_group.add(&automatic_download_row);

    let check_update = Button::with_label(&gettext("Check"));
    check_update.set_valign(gtk::Align::Center);
    check_update.set_tooltip_text(Some(&gettext(
        "Check the saved release channel for a newer Waypoint package.",
    )));
    let stage_update = Button::with_label(&gettext("Stage…"));
    stage_update.add_css_class("suggested-action");
    stage_update.set_valign(gtk::Align::Center);
    stage_update.set_sensitive(false);
    let release_row = adw::ActionRow::builder()
        .title(gettext("Release check"))
        .build();
    release_row.add_suffix(&check_update);
    release_row.add_suffix(&stage_update);
    update_group.add(&release_row);

    let update_status = Label::builder().wrap(true).xalign(0.0).build();
    update_status.add_css_class("dimmed");
    update_status.add_css_class("caption");
    let update_progress = ProgressBar::new();
    update_progress.update_property(&[gtk::accessible::Property::Label(&gettext(
        "App update progress",
    ))]);
    update_progress.set_visible(false);
    let update_details = TextView::new();
    update_details.set_editable(false);
    update_details.set_cursor_visible(false);
    update_details.set_wrap_mode(gtk::WrapMode::WordChar);
    update_details.update_property(&[gtk::accessible::Property::Label(&gettext(
        "App update release and package details",
    ))]);
    let details_scroll = ScrolledWindow::builder()
        .min_content_height(130)
        .child(&update_details)
        .build();
    details_scroll.set_visible(false);
    let details = details_scroll.downgrade();
    update_details.buffer().connect_changed(move |buffer| {
        if let Some(scroll) = details.upgrade() {
            scroll.set_visible(buffer.char_count() > 0);
        }
    });
    let update_feedback = GtkBox::new(Orientation::Vertical, 6);
    update_feedback.set_margin_top(6);
    update_feedback.append(&update_status);
    update_feedback.append(&update_progress);
    update_feedback.append(&details_scroll);
    update_group.add(&update_feedback);
    content.append(&update_group);

    let shortcuts_group = adw::PreferencesGroup::builder()
        .title(gettext("Shortcuts"))
        .build();
    let shortcuts_expander = adw::ExpanderRow::builder()
        .title(gettext("Navigation shortcuts"))
        .subtitle(gettext("Ctrl+Shift + number for each section"))
        .build();

    let shortcut_labels = [
        gettext("Off"),
        "1".to_owned(),
        "2".to_owned(),
        "3".to_owned(),
        "4".to_owned(),
        "5".to_owned(),
        "6".to_owned(),
        "7".to_owned(),
        "8".to_owned(),
        "9".to_owned(),
    ];
    let shortcut_label_refs = shortcut_labels
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let mut shortcut_controls = Vec::with_capacity(NAVIGATION_SHORTCUT_ACTIONS.len());
    let mut shortcut_hint_labels = Vec::with_capacity(NAVIGATION_SHORTCUT_ACTIONS.len());
    let shortcut_modifiers = Rc::new(RefCell::new(BTreeMap::<String, Vec<String>>::new()));
    for (action, _) in NAVIGATION_SHORTCUT_ACTIONS {
        let control = DropDown::from_strings(&shortcut_label_refs);
        control.set_valign(gtk::Align::Center);
        let title = navigation_shortcut_title(action);
        control.update_property(&[gtk::accessible::Property::Label(&interpolate(
            gettext("{section} navigation shortcut"),
            &[("section", &title)],
        ))]);
        let hint = Label::new(Some(&shortcut_hint(&[], "")));
        hint.add_css_class("dimmed");
        hint.set_valign(gtk::Align::Center);
        let row = adw::ActionRow::builder()
            .title(&title)
            .use_markup(false)
            .build();
        row.add_suffix(&hint);
        row.add_suffix(&control);
        shortcuts_expander.add_row(&row);
        shortcut_controls.push((action.to_owned(), control));
        shortcut_hint_labels.push((action.to_owned(), hint));
    }
    let shortcut_status = Label::builder().wrap(true).xalign(0.0).build();
    shortcut_status.add_css_class("error");
    shortcut_status.set_margin_start(12);
    shortcut_status.set_margin_end(12);
    shortcut_status.set_margin_bottom(8);
    shortcuts_expander.add_row(&shortcut_status);

    let shortcut_status_for_controls = shortcut_status.clone();
    for (_, control) in &shortcut_controls {
        let controls_for_change = shortcut_controls.clone();
        let hints_for_change = shortcut_hint_labels.clone();
        let modifiers_for_change = Rc::clone(&shortcut_modifiers);
        let status_for_change = shortcut_status_for_controls.clone();
        control.connect_selected_notify(move |_| {
            let modifiers = modifiers_for_change.borrow();
            refresh_shortcut_hints_and_status(
                &controls_for_change,
                &hints_for_change,
                &modifiers,
                &status_for_change,
            );
        });
    }
    shortcuts_group.add(&shortcuts_expander);
    content.append(&shortcuts_group);

    let save_bar = GtkBox::new(Orientation::Horizontal, 12);
    let save = Button::with_label(&gettext("Save settings"));
    save.add_css_class("suggested-action");
    let settings_status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .hexpand(true)
        .build();
    settings_status.add_css_class("dimmed");
    save_bar.append(&save);
    save_bar.append(&settings_status);
    content.append(&save_bar);

    let (diagnostics_group, open_diagnostics) =
        build_diagnostics_section(manager.clone(), window, recovery_banner);
    content.append(&diagnostics_group);

    let saved_update_channel = Rc::new(RefCell::new("stable".to_owned()));
    let saved_auto_download = Rc::new(RefCell::new(false));
    let current_update = Rc::new(RefCell::new(None::<Value>));
    let settings_snapshot = Rc::new(RefCell::new(None::<Value>));
    let settings_loaded = Rc::new(Cell::new(false));

    save.set_sensitive(false);
    appearance.set_sensitive(false);
    for (_, control) in &shortcut_controls {
        control.set_sensitive(false);
    }
    update_channel.set_sensitive(false);
    startup_switch.set_sensitive(false);
    automatic_download_switch.set_sensitive(false);
    check_update.set_sensitive(false);
    stage_update.set_sensitive(false);

    match manager {
        Ok(manager) => {
            let manager_for_check = manager.clone();
            let channel_for_check = update_channel.clone();
            let saved_channel_for_check = Rc::clone(&saved_update_channel);
            let current_for_check = Rc::clone(&current_update);
            let check_button_for_check = check_update.clone();
            let stage_button_for_check = stage_update.clone();
            let progress_for_check = update_progress.clone();
            let status_for_check = update_status.clone();
            let details_for_check = update_details.clone();
            let automatic_download_for_check = automatic_download_switch.clone();
            let saved_auto_for_check = Rc::clone(&saved_auto_download);
            check_update.connect_clicked(move |_| {
                request_app_update_check(
                    &manager_for_check,
                    &channel_for_check,
                    &saved_channel_for_check,
                    &automatic_download_for_check,
                    &saved_auto_for_check,
                    Rc::clone(&current_for_check),
                    &check_button_for_check,
                    &stage_button_for_check,
                    &progress_for_check,
                    &status_for_check,
                    &details_for_check,
                    false,
                );
            });

            let manager_for_stage = manager.clone();
            let channel_for_stage = update_channel.clone();
            let saved_channel_for_stage = Rc::clone(&saved_update_channel);
            let current_for_stage = Rc::clone(&current_update);
            let auto_download_for_stage = Rc::clone(&saved_auto_download);
            let parent_for_stage = window.clone();
            let check_button_for_stage = check_update.clone();
            let stage_button_for_stage = stage_update.clone();
            let progress_for_stage = update_progress.clone();
            let status_for_stage = update_status.clone();
            let details_for_stage = update_details.clone();
            stage_update.connect_clicked(move |_| {
                confirm_app_update_stage(
                    &manager_for_stage,
                    &channel_for_stage,
                    &saved_channel_for_stage,
                    &current_for_stage,
                    &auto_download_for_stage,
                    &parent_for_stage,
                    &check_button_for_stage,
                    &stage_button_for_stage,
                    &progress_for_stage,
                    &status_for_stage,
                    &details_for_stage,
                );
            });

            let downloads = automatic_download_switch.clone();
            let loaded_for_startup = Rc::clone(&settings_loaded);
            startup_switch.connect_active_notify(move |startup| {
                downloads.set_sensitive(loaded_for_startup.get() && startup.is_active());
                if !startup.is_active() {
                    downloads.set_active(false);
                }
            });

            let appearance_for_save = appearance.clone();
            let shortcut_controls_for_save = shortcut_controls.clone();
            let application_for_save = application.clone();
            let channel_for_save = update_channel.clone();
            let startup_for_save = startup_switch.clone();
            let automatic_download_for_save = automatic_download_switch.clone();
            let manager_for_save = manager.clone();
            let status_for_save = settings_status.clone();
            let saved_channel_for_save = Rc::clone(&saved_update_channel);
            let saved_auto_for_save = Rc::clone(&saved_auto_download);
            let current_for_save = Rc::clone(&current_update);
            let stage_for_save = stage_update.clone();
            let details_for_save = update_details.clone();
            let update_status_for_save = update_status.clone();
            let settings_for_save = Rc::clone(&settings_snapshot);
            let save_button_for_save = save.clone();
            save.connect_clicked(move |_| {
                let Some(mut settings) = settings_for_save.borrow().clone() else {
                    status_for_save.set_text(&gettext(
                        "Settings are unavailable. Reload the page before saving.",
                    ));
                    return;
                };
                let appearance_value = match appearance_for_save.selected() {
                    1 => "light",
                    2 => "dark",
                    _ => "system",
                };
                let channel_value = update_channel_name(channel_for_save.selected());
                let check_on_start_value = startup_for_save.is_active();
                let auto_download_value = automatic_download_for_save.is_active();
                let Some(settings) = settings.as_object_mut() else {
                    status_for_save.set_text(&gettext("Manager returned invalid settings."));
                    return;
                };
                settings.insert(
                    "appearance".to_owned(),
                    Value::String(appearance_value.to_owned()),
                );
                settings.insert(
                    "update_channel".to_owned(),
                    Value::String(channel_value.to_owned()),
                );
                settings.insert(
                    "check_for_updates_on_start".to_owned(),
                    Value::Bool(check_on_start_value),
                );
                settings.insert(
                    "download_updates_automatically".to_owned(),
                    Value::Bool(auto_download_value),
                );
                let shortcuts = navigation_shortcuts_with_choices(
                    &Value::Object(settings.clone()),
                    &shortcut_controls_for_save,
                );
                if let Some((first, second)) = shortcut_conflict(&shortcuts) {
                    status_for_save.set_text(&interpolate(
                        gettext("The same shortcut is assigned to {first} and {second}."),
                        &[
                            ("first", &navigation_shortcut_title(&first)),
                            ("second", &navigation_shortcut_title(&second)),
                        ],
                    ));
                    return;
                }
                settings.insert("shortcuts".to_owned(), shortcuts.clone());
                let saved_settings = Value::Object(settings.clone());
                let manager_for_request = manager_for_save.clone();
                let status_for_completion = status_for_save.clone();
                let application_for_completion = application_for_save.clone();
                let saved_channel_for_completion = Rc::clone(&saved_channel_for_save);
                let saved_auto_for_completion = Rc::clone(&saved_auto_for_save);
                let current_for_completion = Rc::clone(&current_for_save);
                let stage_for_completion = stage_for_save.clone();
                let details_for_completion = details_for_save.clone();
                let update_status_for_completion = update_status_for_save.clone();
                let settings_for_completion = Rc::clone(&settings_for_save);
                let save_button_for_completion = save_button_for_save.clone();
                let appearance_for_completion = appearance_for_save.clone();
                let shortcut_controls_for_completion = shortcut_controls_for_save.clone();
                let channel_for_completion = channel_for_save.clone();
                let startup_for_completion = startup_for_save.clone();
                let automatic_download_for_completion = automatic_download_for_save.clone();
                let settings_for_command = saved_settings.clone();
                let appearance_value = appearance_for_save.selected();
                let channel_value = channel_value.to_owned();
                save_button_for_save.set_sensitive(false);
                appearance_for_save.set_sensitive(false);
                for (_, control) in &shortcut_controls_for_save {
                    control.set_sensitive(false);
                }
                channel_for_save.set_sensitive(false);
                startup_for_save.set_sensitive(false);
                automatic_download_for_save.set_sensitive(false);
                library::submit_command(
                    &manager_for_request,
                    json!({
                        "type": "save-settings",
                        "settings": settings_for_command
                    }),
                    &status_for_save,
                    gettext("Saving settings…"),
                    move |result| {
                        save_button_for_completion.set_sensitive(true);
                        appearance_for_completion.set_sensitive(true);
                        for (_, control) in &shortcut_controls_for_completion {
                            control.set_sensitive(true);
                        }
                        channel_for_completion.set_sensitive(true);
                        startup_for_completion.set_sensitive(true);
                        automatic_download_for_completion
                            .set_sensitive(startup_for_completion.is_active());
                        match result {
                            Ok(_) => {
                                *settings_for_completion.borrow_mut() =
                                    Some(saved_settings.clone());
                                update_navigation_accelerators(
                                    &application_for_completion,
                                    &saved_settings,
                                );
                                apply_appearance(appearance_value);
                                let previous_channel =
                                    saved_channel_for_completion.replace(channel_value.clone());
                                saved_auto_for_completion.replace(auto_download_value);
                                if previous_channel != channel_value {
                                    *current_for_completion.borrow_mut() = None;
                                    stage_for_completion.set_sensitive(false);
                                    details_for_completion.buffer().set_text("");
                                    update_status_for_completion.set_text(&gettext(
                                        "Update channel saved. Check again to load releases.",
                                    ));
                                }
                                status_for_completion.set_text(&gettext("Settings saved."));
                            }
                            Err(error) => status_for_completion.set_text(&interpolate(
                                gettext("Could not save settings: {detail}"),
                                &[("detail", &error)],
                            )),
                        }
                    },
                );
            });

            let manager_for_load = manager.clone();
            let application_for_load = application.clone();
            let settings_snapshot_for_load = Rc::clone(&settings_snapshot);
            let settings_loaded_for_load = Rc::clone(&settings_loaded);
            let appearance_for_load = appearance.clone();
            let shortcut_controls_for_load = shortcut_controls.clone();
            let shortcut_modifiers_for_load = Rc::clone(&shortcut_modifiers);
            let shortcut_hints_for_load = shortcut_hint_labels.clone();
            let shortcut_status_for_load = shortcut_status.clone();
            let update_channel_for_load = update_channel.clone();
            let saved_channel_for_load = Rc::clone(&saved_update_channel);
            let startup_for_load = startup_switch.clone();
            let automatic_download_for_load = automatic_download_switch.clone();
            let saved_auto_for_load = Rc::clone(&saved_auto_download);
            let current_update_for_load = Rc::clone(&current_update);
            let save_for_load = save.clone();
            let check_update_for_load = check_update.clone();
            let stage_update_for_load = stage_update.clone();
            let progress_for_load = update_progress.clone();
            let update_status_for_load = update_status.clone();
            let update_details_for_load = update_details.clone();
            let settings_status_for_load = settings_status.clone();
            library::submit_command(
                &manager,
                json!({"type": "get-settings"}),
                &settings_status,
                gettext("Loading settings…"),
                move |result| match result {
                    Ok(settings) => {
                        *settings_snapshot_for_load.borrow_mut() = Some(settings.clone());
                        update_navigation_accelerators(&application_for_load, &settings);
                        let selected = match settings.get("appearance").and_then(Value::as_str) {
                            Some("light") => 1,
                            Some("dark") => 2,
                            _ => 0,
                        };
                        appearance_for_load.set_selected(selected);
                        apply_appearance(selected);

                        let shortcuts = settings.get("shortcuts").cloned().unwrap_or(Value::Null);
                        {
                            let mut modifiers_map = shortcut_modifiers_for_load.borrow_mut();
                            modifiers_map.clear();
                            for (action, _) in &shortcut_controls_for_load {
                                let modifiers = shortcuts
                                    .get(action)
                                    .and_then(|shortcut| shortcut.get("modifiers"))
                                    .and_then(Value::as_array)
                                    .map(|values| {
                                        values
                                            .iter()
                                            .filter_map(Value::as_str)
                                            .map(str::to_owned)
                                            .collect::<Vec<_>>()
                                    })
                                    .unwrap_or_else(|| {
                                        vec!["control".to_owned(), "shift".to_owned()]
                                    });
                                modifiers_map.insert(action.clone(), modifiers);
                            }
                        }
                        for (action, control) in &shortcut_controls_for_load {
                            control.set_selected(shortcut_choice_index(&shortcuts, action));
                        }
                        refresh_shortcut_hints_and_status(
                            &shortcut_controls_for_load,
                            &shortcut_hints_for_load,
                            &shortcut_modifiers_for_load.borrow(),
                            &shortcut_status_for_load,
                        );

                        let channel = settings
                            .get("update_channel")
                            .and_then(Value::as_str)
                            .unwrap_or("stable");
                        update_channel_for_load.set_selected(update_channel_index(channel));
                        *saved_channel_for_load.borrow_mut() =
                            update_channel_name(update_channel_index(channel)).to_owned();
                        let check_on_start = settings
                            .get("check_for_updates_on_start")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        startup_for_load.set_active(check_on_start);
                        let auto_download = check_on_start
                            && settings
                                .get("download_updates_automatically")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                        *saved_auto_for_load.borrow_mut() = auto_download;
                        automatic_download_for_load.set_active(auto_download);

                        settings_loaded_for_load.set(true);
                        save_for_load.set_sensitive(true);
                        appearance_for_load.set_sensitive(true);
                        for (_, control) in &shortcut_controls_for_load {
                            control.set_sensitive(true);
                        }
                        update_channel_for_load.set_sensitive(true);
                        startup_for_load.set_sensitive(true);
                        automatic_download_for_load.set_sensitive(startup_for_load.is_active());
                        check_update_for_load.set_sensitive(true);
                        settings_status_for_load.set_text("");

                        if check_on_start {
                            request_app_update_check(
                                &manager_for_load,
                                &update_channel_for_load,
                                &saved_channel_for_load,
                                &automatic_download_for_load,
                                &saved_auto_for_load,
                                Rc::clone(&current_update_for_load),
                                &check_update_for_load,
                                &stage_update_for_load,
                                &progress_for_load,
                                &update_status_for_load,
                                &update_details_for_load,
                                true,
                            );
                        } else {
                            update_status_for_load
                                .set_text(&gettext("Startup update checks are off."));
                        }
                    }
                    Err(error) => {
                        settings_status_for_load.set_text(&interpolate(
                            gettext("Could not read settings: {detail}"),
                            &[("detail", &error)],
                        ));
                        update_status_for_load.set_text(&gettext(
                            "App update controls are unavailable because settings could not be read.",
                        ));
                    }
                },
            );
        }
        Err(error) => {
            settings_status.set_text(&interpolate(
                gettext("Could not read settings: {detail}"),
                &[("detail", &error)],
            ));
            update_status.set_text(&gettext(
                "App update controls are unavailable because settings could not be read.",
            ));
        }
    }

    let clamp = adw::Clamp::builder()
        .maximum_size(760)
        .tightening_threshold(560)
        .child(&content)
        .build();
    let settings_page = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&clamp)
        .build();
    stack.add_titled_with_icon(
        &settings_page,
        Some("settings"),
        &gettext("Settings"),
        "preferences-system-symbolic",
    );
    open_diagnostics
}

fn refresh_shortcut_hints_and_status(
    controls: &[(String, DropDown)],
    hints: &[(String, Label)],
    modifiers: &BTreeMap<String, Vec<String>>,
    status: &Label,
) {
    let default_modifiers = vec!["control".to_owned(), "shift".to_owned()];
    for (action, hint) in hints {
        let key = controls
            .iter()
            .find(|(candidate, _)| candidate == action)
            .and_then(|(_, control)| shortcut_key(control.selected()))
            .unwrap_or("");
        let hint_modifiers = modifiers.get(action).unwrap_or(&default_modifiers);
        hint.set_text(&shortcut_hint(hint_modifiers, key));
    }
    let mut assigned = BTreeMap::<String, String>::new();
    for (action, control) in controls {
        let index = control.selected();
        if index == 0 {
            continue;
        }
        let Some(key) = shortcut_key(index) else {
            continue;
        };
        let mut assigned_modifiers = modifiers
            .get(action)
            .cloned()
            .unwrap_or_else(|| default_modifiers.clone());
        assigned_modifiers.sort_unstable();
        let signature = format!("{}:{key}", assigned_modifiers.join("+"));
        if assigned.insert(signature, action.clone()).is_some() {
            status.set_text(&gettext(
                "Two navigation sections cannot share the same shortcut.",
            ));
            return;
        }
    }
    status.set_text("");
}

fn apply_appearance(selected: u32) {
    let scheme = match selected {
        1 => ColorScheme::ForceLight,
        2 => ColorScheme::ForceDark,
        _ => ColorScheme::Default,
    };
    StyleManager::default().set_color_scheme(scheme);
}
