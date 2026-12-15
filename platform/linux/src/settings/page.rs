use super::*;

use super::preferences::{
    appearance_index, appearance_name, apply_appearance, build_preferences_controls,
    wire_auto_persist_appearance,
};
use super::shortcuts::build_shortcuts_controls;
use super::staging::format_recovered_staged_update;

#[derive(Clone)]
struct UnusedPackageEntry {
    package_id: String,
    version: String,
    total_bytes: u64,
    retained_for_history: bool,
}

pub(crate) fn add_settings_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    application: &adw::Application,
    recovery_banner: adw::Banner,
    workspace: WorkspaceContext,
    downloads: DownloadNotifier,
) -> (ViewStackPage, Rc<dyn Fn()>) {
    let content = GtkBox::new(Orientation::Vertical, 20);
    content.set_margin_top(24);
    content.set_margin_bottom(28);
    content.set_margin_start(24);
    content.set_margin_end(24);

    let update_group = adw::PreferencesGroup::builder()
        .title(gettext("App updates"))
        .build();
    let prefs = build_preferences_controls(&update_group);
    content.append(&prefs.appearance_group);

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

    // Staged Update Recovery list inside App updates group
    let staged_recovery_box = GtkBox::new(Orientation::Vertical, 6);
    staged_recovery_box.set_margin_top(8);
    staged_recovery_box.set_visible(false);
    update_feedback.append(&staged_recovery_box);
    update_group.add(&update_feedback);
    content.append(&update_group);

    // Storage Cleanup section
    let cleanup_group = adw::PreferencesGroup::builder()
        .title(gettext("Storage Cleanup"))
        .description(gettext(
            "Reclaim disk space from package versions no longer used by any active preset.",
        ))
        .build();
    let cleanup_summary_row = adw::ActionRow::builder()
        .title(gettext("Stored packages"))
        .subtitle(gettext("Scan Waypoint storage to inspect unused packages."))
        .build();
    let scan_storage_btn = Button::from_icon_name("view-refresh-symbolic");
    scan_storage_btn.add_css_class("flat");
    scan_storage_btn.set_valign(gtk::Align::Center);
    let scan_tip = gettext("Scan unused packages");
    scan_storage_btn.set_tooltip_text(Some(&scan_tip));
    scan_storage_btn.update_property(&[gtk::accessible::Property::Label(&scan_tip)]);
    let prune_btn = Button::with_label(&gettext("Prune Unused…"));
    prune_btn.add_css_class("destructive-action");
    prune_btn.set_valign(gtk::Align::Center);
    prune_btn.set_sensitive(false);
    cleanup_summary_row.add_suffix(&scan_storage_btn);
    cleanup_summary_row.add_suffix(&prune_btn);
    cleanup_group.add(&cleanup_summary_row);

    let include_history_row = adw::SwitchRow::builder()
        .title(gettext("Include history-retained packages"))
        .subtitle(gettext(
            "Also remove versions only referenced by older preset history revisions",
        ))
        .active(false)
        .build();
    cleanup_group.add(&include_history_row);

    let cleanup_status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .margin_top(4)
        .css_classes(["dimmed", "caption"])
        .build();
    let cleanup_list = GtkBox::new(Orientation::Vertical, 4);
    let cleanup_footer = GtkBox::new(Orientation::Vertical, 6);
    cleanup_footer.append(&cleanup_status);
    cleanup_footer.append(&cleanup_list);
    cleanup_group.add(&cleanup_footer);
    content.append(&cleanup_group);

    let shortcuts = build_shortcuts_controls();
    content.append(&shortcuts.group);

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

    let (diagnostics_group, inner_open_diagnostics) =
        build_diagnostics_section(manager.clone(), window, recovery_banner, workspace);
    content.append(&diagnostics_group);

    let saved_update_channel = Rc::new(RefCell::new("stable".to_owned()));
    let saved_auto_download = Rc::new(RefCell::new(false));
    let current_update = Rc::new(RefCell::new(None::<Value>));
    let settings_snapshot = Rc::new(RefCell::new(None::<Value>));
    let settings_loaded = Rc::new(Cell::new(false));
    let unused_packages = Rc::new(RefCell::new(Vec::<UnusedPackageEntry>::new()));
    let last_scan_include_history = Rc::new(Cell::new(false));
    let cleanup_scan_generation = Rc::new(Cell::new(0_u64));

    save.set_sensitive(false);
    prefs.appearance.set_sensitive(false);
    shortcuts.set_sensitive(false);
    prefs.update_channel.set_sensitive(false);
    prefs.startup_switch.set_sensitive(false);
    prefs.automatic_download_switch.set_sensitive(false);
    check_update.set_sensitive(false);
    stage_update.set_sensitive(false);
    scan_storage_btn.set_sensitive(false);
    include_history_row.set_sensitive(false);

    match manager {
        Ok(manager) => {
            wire_auto_persist_appearance(&prefs, &manager, &settings_snapshot, &settings_status);

            let refresh_staged: Rc<dyn Fn()> = {
                let manager = manager.clone();
                let window = window.clone();
                let staged_box = staged_recovery_box.clone();
                let status = update_status.clone();
                let details = update_details.clone();
                Rc::new(move || {
                    refresh_staged_updates_list(&manager, &window, &staged_box, &status, &details);
                })
            };

            let refresh_storage: Rc<dyn Fn(bool)> = {
                let manager = manager.clone();
                let summary_row = cleanup_summary_row.clone();
                let prune_btn = prune_btn.clone();
                let scan_btn = scan_storage_btn.clone();
                let include_history = include_history_row.clone();
                let status = cleanup_status.clone();
                let list = cleanup_list.clone();
                let unused = Rc::clone(&unused_packages);
                let last_history = Rc::clone(&last_scan_include_history);
                let scan_gen = Rc::clone(&cleanup_scan_generation);
                Rc::new(move |clear_status: bool| {
                    refresh_unused_packages(
                        &manager,
                        &summary_row,
                        &prune_btn,
                        &scan_btn,
                        include_history.is_active(),
                        clear_status,
                        &status,
                        &list,
                        &unused,
                        &last_history,
                        &scan_gen,
                    );
                })
            };

            scan_storage_btn.set_sensitive(true);
            include_history_row.set_sensitive(true);
            let refresh_for_scan = Rc::clone(&refresh_storage);
            scan_storage_btn.connect_clicked(move |_| refresh_for_scan(true));
            let refresh_for_history = Rc::clone(&refresh_storage);
            let unused_for_history = Rc::clone(&unused_packages);
            let prune_for_history = prune_btn.clone();
            let list_for_history = cleanup_list.clone();
            include_history_row.connect_active_notify(move |_| {
                unused_for_history.borrow_mut().clear();
                prune_for_history.set_sensitive(false);
                while let Some(child) = list_for_history.first_child() {
                    list_for_history.remove(&child);
                }
                refresh_for_history(true);
            });

            {
                let manager = manager.clone();
                let parent = window.clone();
                let unused = Rc::clone(&unused_packages);
                let last_history = Rc::clone(&last_scan_include_history);
                let status = cleanup_status.clone();
                let refresh_after_prune = Rc::clone(&refresh_storage);
                prune_btn.connect_clicked(move |button| {
                    let entries = unused.borrow().clone();
                    if entries.is_empty() {
                        return;
                    }
                    let total_bytes: u64 = entries.iter().map(|entry| entry.total_bytes).sum();
                    let size_label = async_bridge::format_bytes(total_bytes);
                    let detail = interpolate(
                        ngettext(
                            "Permanently remove {count} unused package version from Waypoint storage ({size})?",
                            "Permanently remove {count} unused package versions from Waypoint storage ({size})?",
                            plural_count(entries.len()),
                        ),
                        &[
                            ("count", &entries.len().to_string()),
                            ("size", &size_label),
                        ],
                    );
                    let manager = manager.clone();
                    let button = button.clone();
                    let status = status.clone();
                    let include_flag = last_history.get();
                    let refresh = Rc::clone(&refresh_after_prune);
                    let payload_packages: Vec<Value> = entries
                        .iter()
                        .map(|entry| {
                            json!({
                                "package_id": entry.package_id,
                                "version": entry.version
                            })
                        })
                        .collect();
                    confirm_action(
                        &parent,
                        &gettext("Prune unused packages?"),
                        &detail,
                        &gettext("Prune"),
                        move || {
                            button.set_sensitive(false);
                            status.set_text(&gettext("Pruning unused packages…"));
                            async_bridge::request_async(
                                &manager,
                                json!({
                                    "type": "prune-unused-packages",
                                    "packages": payload_packages,
                                    "include_history_retained": include_flag,
                                    "confirmed": true
                                }),
                                move |result| {
                                    match result {
                                        Ok(response) => {
                                            status.set_text(&format_prune_outcome(&response));
                                        }
                                        Err(error) => {
                                            status.set_text(&interpolate(
                                                gettext(
                                                    "Could not prune unused packages: {detail}",
                                                ),
                                                &[("detail", &error)],
                                            ));
                                        }
                                    }
                                    refresh(false);
                                },
                            );
                        },
                    );
                });
            }

            let manager_for_check = manager.clone();
            let channel_for_check = prefs.update_channel.clone();
            let saved_channel_for_check = Rc::clone(&saved_update_channel);
            let current_for_check = Rc::clone(&current_update);
            let check_button_for_check = check_update.clone();
            let stage_button_for_check = stage_update.clone();
            let progress_for_check = update_progress.clone();
            let status_for_check = update_status.clone();
            let details_for_check = update_details.clone();
            let automatic_download_for_check = prefs.automatic_download_switch.clone();
            let saved_auto_for_check = Rc::clone(&saved_auto_download);
            let downloads_for_check = downloads.clone();
            let refresh_staged_for_check = Rc::clone(&refresh_staged);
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
                    downloads_for_check.clone(),
                    Rc::clone(&refresh_staged_for_check),
                    false,
                );
            });

            let manager_for_stage = manager.clone();
            let channel_for_stage = prefs.update_channel.clone();
            let saved_channel_for_stage = Rc::clone(&saved_update_channel);
            let current_for_stage = Rc::clone(&current_update);
            let auto_download_for_stage = Rc::clone(&saved_auto_download);
            let parent_for_stage = window.clone();
            let check_button_for_stage = check_update.clone();
            let stage_button_for_stage = stage_update.clone();
            let progress_for_stage = update_progress.clone();
            let status_for_stage = update_status.clone();
            let details_for_stage = update_details.clone();
            let downloads_for_stage = downloads.clone();
            let refresh_staged_for_stage = Rc::clone(&refresh_staged);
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
                    downloads_for_stage.clone(),
                    Rc::clone(&refresh_staged_for_stage),
                );
            });

            let auto_dl_switch = prefs.automatic_download_switch.clone();
            let loaded_for_startup = Rc::clone(&settings_loaded);
            prefs.startup_switch.connect_active_notify(move |startup| {
                auto_dl_switch.set_sensitive(loaded_for_startup.get() && startup.is_active());
                if !startup.is_active() {
                    auto_dl_switch.set_active(false);
                }
            });

            let prefs_for_save = prefs.clone();
            let shortcuts_for_save = shortcuts.clone();
            let application_for_save = application.clone();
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
                let appearance_value = appearance_name(prefs_for_save.appearance.selected());
                let channel_value = update_channel_name(prefs_for_save.update_channel.selected());
                let check_on_start_value = prefs_for_save.startup_switch.is_active();
                let auto_download_value = prefs_for_save.automatic_download_switch.is_active();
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
                let new_shortcuts = navigation_shortcuts_with_choices(
                    &Value::Object(settings.clone()),
                    &shortcuts_for_save.controls,
                    &shortcuts_for_save.modifiers.borrow(),
                );
                if let Some((first, second)) = shortcut_conflict(&new_shortcuts) {
                    status_for_save.set_text(&interpolate(
                        gettext("The same shortcut is assigned to {first} and {second}."),
                        &[
                            ("first", &navigation_shortcut_title(&first)),
                            ("second", &navigation_shortcut_title(&second)),
                        ],
                    ));
                    return;
                }
                settings.insert("shortcuts".to_owned(), new_shortcuts);
                let saved_settings = Value::Object(settings.clone());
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
                let prefs_for_completion = prefs_for_save.clone();
                let shortcuts_for_completion = shortcuts_for_save.clone();
                let appearance_selected = prefs_for_save.appearance.selected();
                let channel_value = channel_value.to_owned();
                save_button_for_save.set_sensitive(false);
                prefs_for_save.appearance.set_sensitive(false);
                shortcuts_for_save.set_sensitive(false);
                prefs_for_save.update_channel.set_sensitive(false);
                prefs_for_save.startup_switch.set_sensitive(false);
                prefs_for_save
                    .automatic_download_switch
                    .set_sensitive(false);
                library::submit_command(
                    &manager_for_save,
                    json!({
                        "type": "save-settings",
                        "settings": saved_settings
                    }),
                    &status_for_save,
                    gettext("Saving settings…"),
                    move |result| {
                        save_button_for_completion.set_sensitive(true);
                        prefs_for_completion.appearance.set_sensitive(true);
                        shortcuts_for_completion.set_sensitive(true);
                        prefs_for_completion.update_channel.set_sensitive(true);
                        prefs_for_completion.startup_switch.set_sensitive(true);
                        prefs_for_completion
                            .automatic_download_switch
                            .set_sensitive(prefs_for_completion.startup_switch.is_active());
                        match result {
                            Ok(_) => {
                                *settings_for_completion.borrow_mut() =
                                    Some(saved_settings.clone());
                                update_navigation_accelerators(
                                    &application_for_completion,
                                    &saved_settings,
                                );
                                apply_appearance(appearance_selected);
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
            let prefs_for_load = prefs.clone();
            let shortcuts_for_load = shortcuts.clone();
            let saved_channel_for_load = Rc::clone(&saved_update_channel);
            let saved_auto_for_load = Rc::clone(&saved_auto_download);
            let current_update_for_load = Rc::clone(&current_update);
            let save_for_load = save.clone();
            let check_update_for_load = check_update.clone();
            let stage_update_for_load = stage_update.clone();
            let progress_for_load = update_progress.clone();
            let update_status_for_load = update_status.clone();
            let update_details_for_load = update_details.clone();
            let settings_status_for_load = settings_status.clone();
            let downloads_for_load = downloads;
            let refresh_staged_for_load = Rc::clone(&refresh_staged);
            library::submit_command(
                &manager,
                json!({"type": "get-settings"}),
                &settings_status,
                gettext("Loading settings…"),
                move |result| match result {
                    Ok(settings) => {
                        prefs_for_load.loading.set(true);
                        *settings_snapshot_for_load.borrow_mut() = Some(settings.clone());
                        update_navigation_accelerators(&application_for_load, &settings);
                        let selected =
                            appearance_index(settings.get("appearance").and_then(Value::as_str));
                        prefs_for_load.appearance.set_selected(selected);
                        apply_appearance(selected);

                        let shortcuts_val =
                            settings.get("shortcuts").cloned().unwrap_or(Value::Null);
                        shortcuts_for_load.apply_loaded(&shortcuts_val);

                        let channel = settings
                            .get("update_channel")
                            .and_then(Value::as_str)
                            .unwrap_or("stable");
                        prefs_for_load
                            .update_channel
                            .set_selected(update_channel_index(channel));
                        *saved_channel_for_load.borrow_mut() =
                            update_channel_name(update_channel_index(channel)).to_owned();
                        let check_on_start = settings
                            .get("check_for_updates_on_start")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        prefs_for_load.startup_switch.set_active(check_on_start);
                        let auto_download = check_on_start
                            && settings
                                .get("download_updates_automatically")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                        *saved_auto_for_load.borrow_mut() = auto_download;
                        prefs_for_load
                            .automatic_download_switch
                            .set_active(auto_download);
                        prefs_for_load.loading.set(false);

                        settings_loaded_for_load.set(true);
                        save_for_load.set_sensitive(true);
                        prefs_for_load.appearance.set_sensitive(true);
                        shortcuts_for_load.set_sensitive(true);
                        prefs_for_load.update_channel.set_sensitive(true);
                        prefs_for_load.startup_switch.set_sensitive(true);
                        prefs_for_load
                            .automatic_download_switch
                            .set_sensitive(prefs_for_load.startup_switch.is_active());
                        check_update_for_load.set_sensitive(true);
                        settings_status_for_load.set_text("");

                        if check_on_start {
                            request_app_update_check(
                                &manager_for_load,
                                &prefs_for_load.update_channel,
                                &saved_channel_for_load,
                                &prefs_for_load.automatic_download_switch,
                                &saved_auto_for_load,
                                Rc::clone(&current_update_for_load),
                                &check_update_for_load,
                                &stage_update_for_load,
                                &progress_for_load,
                                &update_status_for_load,
                                &update_details_for_load,
                                downloads_for_load,
                                refresh_staged_for_load,
                                true,
                            );
                        } else {
                            update_status_for_load
                                .set_text(&gettext("Startup update checks are off."));
                        }
                    }
                    Err(error) => {
                        prefs_for_load.loading.set(false);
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

            refresh_staged();
            refresh_storage(false);

            let refresh_staged_for_nav = Rc::clone(&refresh_staged);
            let refresh_storage_for_nav = Rc::clone(&refresh_storage);
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("settings") {
                    refresh_staged_for_nav();
                    refresh_storage_for_nav(false);
                }
            });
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
    let settings_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&clamp)
        .build();
    let settings_page = stack.add_titled_with_icon(
        &settings_scroll,
        Some("settings"),
        &gettext("Settings"),
        "preferences-system-symbolic",
    );

    let scroll_weak = settings_scroll.downgrade();
    let diag_weak = diagnostics_group.downgrade();
    let open_diagnostics: Rc<dyn Fn()> = Rc::new(move || {
        inner_open_diagnostics();
        let scroll_weak = scroll_weak.clone();
        let diag_weak = diag_weak.clone();
        gtk::glib::idle_add_local_once(move || {
            if let Some((viewport, diag)) = scroll_weak
                .upgrade()
                .and_then(|scroll| scroll.child().and_downcast::<gtk::Viewport>())
                .zip(diag_weak.upgrade())
            {
                viewport.scroll_to(&diag, None);
            }
        });
    });
    (settings_page, open_diagnostics)
}

fn refresh_staged_updates_list(
    manager: &ManagerClient,
    window: &ApplicationWindow,
    container: &GtkBox,
    status: &Label,
    details: &TextView,
) {
    let manager_for_done = manager.clone();
    let window = window.clone();
    let container = container.clone();
    let status = status.clone();
    let details = details.clone();
    async_bridge::request_async(
        manager,
        json!({"type": "list-staged-updates"}),
        move |result| {
            while let Some(child) = container.first_child() {
                container.remove(&child);
            }
            let Ok(response) = result else {
                container.set_visible(false);
                return;
            };
            let tags: Vec<String> = response
                .get("tags")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|tag| !tag.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            if tags.is_empty() {
                container.set_visible(false);
                return;
            }
            let heading = Label::builder()
                .label(gettext("Previously staged updates"))
                .xalign(0.0)
                .css_classes(["heading"])
                .build();
            container.append(&heading);
            for tag in tags {
                let row = responsive_row();
                row.add_css_class("card");
                row.add_css_class("waypoint-mod-row");
                let tag_label = Label::builder()
                    .label(&tag)
                    .xalign(0.0)
                    .hexpand(true)
                    .build();
                let recover_btn = Button::with_label(&gettext("Verify & Inspect"));
                let open_btn = Button::with_label(&gettext("Open Folder"));
                open_btn.set_visible(false);
                let open_folder_path: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
                {
                    let win = window.clone();
                    let st = status.clone();
                    let folder_state = Rc::clone(&open_folder_path);
                    open_btn.connect_clicked(move |_| {
                        let Some(folder) = folder_state.borrow().clone() else {
                            return;
                        };
                        let st_done = st.clone();
                        dialogs::open_local_folder(&win, &folder, move |res| {
                            if let Err(error) = res {
                                st_done.set_text(&interpolate(
                                    gettext("Could not open staged update folder: {detail}"),
                                    &[("detail", &error)],
                                ));
                            }
                        });
                    });
                }
                let manager_for_recover = manager_for_done.clone();
                let status_for_recover = status.clone();
                let details_for_recover = details.clone();
                let open_btn_for_recover = open_btn.clone();
                let folder_for_recover = Rc::clone(&open_folder_path);
                let tag_for_recover = tag.clone();
                recover_btn.connect_clicked(move |button| {
                    button.set_sensitive(false);
                    status_for_recover.set_text(&gettext("Verifying staged update offline…"));
                    let button_weak = button.downgrade();
                    let status_for_done = status_for_recover.clone();
                    let details_for_done = details_for_recover.clone();
                    let open_btn_for_done = open_btn_for_recover.clone();
                    let folder_for_done = Rc::clone(&folder_for_recover);
                    async_bridge::request_async(
                        &manager_for_recover,
                        json!({
                            "type": "recover-staged-update",
                            "tag": tag_for_recover
                        }),
                        move |recover_result| {
                            if let Some(button) = button_weak.upgrade() {
                                button.set_sensitive(true);
                            }
                            match recover_result {
                                Ok(response) => {
                                    if let Some((path, summary)) =
                                        format_recovered_staged_update(&response)
                                    {
                                        details_for_done.buffer().set_text(&summary);
                                        status_for_done
                                            .set_text(&gettext("Staged update verified offline."));
                                        let folder = std::path::Path::new(&path)
                                            .parent()
                                            .map(|parent| parent.to_string_lossy().into_owned())
                                            .unwrap_or(path);
                                        *folder_for_done.borrow_mut() = Some(folder);
                                        open_btn_for_done.set_visible(true);
                                    } else {
                                        status_for_done.set_text(&gettext(
                                            "Recovered staged update metadata was incomplete.",
                                        ));
                                    }
                                }
                                Err(error) => {
                                    status_for_done.set_text(&interpolate(
                                        gettext("Could not verify staged update: {detail}"),
                                        &[("detail", &error)],
                                    ));
                                }
                            }
                        },
                    );
                });
                row.append(&tag_label);
                row.append(&recover_btn);
                row.append(&open_btn);
                container.append(&row);
            }
            container.set_visible(true);
        },
    );
}

fn format_prune_outcome(response: &Value) -> String {
    let removed = response
        .get("removed")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let reclaimed = response
        .get("reclaimed_bytes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let skipped_referenced = response
        .get("skipped_referenced")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let skipped_modified = response
        .get("skipped_modified")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let pending_recovery = response
        .get("pending_recovery")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let reclaimed_str = async_bridge::format_bytes(reclaimed);
    let mut message = interpolate(
        ngettext(
            "Removed {count} package version ({size} reclaimed).",
            "Removed {count} package versions ({size} reclaimed).",
            plural_count(removed),
        ),
        &[("count", &removed.to_string()), ("size", &reclaimed_str)],
    );
    let mut notes = Vec::new();
    if skipped_referenced > 0 {
        notes.push(interpolate(
            gettext("{count} still referenced"),
            &[("count", &skipped_referenced.to_string())],
        ));
    }
    if skipped_modified > 0 {
        notes.push(interpolate(
            gettext("{count} modified"),
            &[("count", &skipped_modified.to_string())],
        ));
    }
    if pending_recovery > 0 {
        notes.push(interpolate(
            gettext("{count} pending recovery"),
            &[("count", &pending_recovery.to_string())],
        ));
    }
    if !notes.is_empty() {
        message.push(' ');
        message.push_str(&interpolate(
            gettext("Skipped: {notes}."),
            &[("notes", &notes.join(", "))],
        ));
    }
    message
}

#[expect(
    clippy::too_many_arguments,
    reason = "Storage cleanup scan updates summary row, buttons, list, and cached candidates"
)]
fn refresh_unused_packages(
    manager: &ManagerClient,
    summary_row: &adw::ActionRow,
    prune_btn: &Button,
    scan_btn: &Button,
    include_history_retained: bool,
    clear_status: bool,
    status: &Label,
    list: &GtkBox,
    unused_packages: &Rc<RefCell<Vec<UnusedPackageEntry>>>,
    last_scan_include_history: &Rc<Cell<bool>>,
    scan_generation: &Rc<Cell<u64>>,
) {
    let expected_generation = scan_generation.get().wrapping_add(1);
    scan_generation.set(expected_generation);
    scan_btn.set_sensitive(false);
    prune_btn.set_sensitive(false);
    unused_packages.borrow_mut().clear();
    if clear_status {
        status.set_text("");
    }
    let summary_row = summary_row.clone();
    let prune_btn = prune_btn.clone();
    let scan_btn = scan_btn.clone();
    let status = status.clone();
    let list = list.clone();
    let unused_packages = Rc::clone(unused_packages);
    let last_scan_include_history = Rc::clone(last_scan_include_history);
    let scan_generation = Rc::clone(scan_generation);
    async_bridge::request_async(
        manager,
        json!({
            "type": "list-unused-packages",
            "include_history_retained": include_history_retained
        }),
        move |result| {
            if scan_generation.get() != expected_generation {
                return;
            }
            scan_btn.set_sensitive(true);
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            match result {
                Ok(response) => {
                    last_scan_include_history.set(include_history_retained);
                    let stored_count = response
                        .get("total_stored_count")
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    let stored_bytes = response
                        .get("total_stored_bytes")
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    let reclaimable_bytes = response
                        .get("total_reclaimable_bytes")
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    let stored_size = async_bridge::format_bytes(stored_bytes);
                    let reclaimable_size = async_bridge::format_bytes(reclaimable_bytes);
                    let entries: Vec<UnusedPackageEntry> = response
                        .get("packages")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| {
                                    Some(UnusedPackageEntry {
                                        package_id: item.get("package_id")?.as_str()?.to_owned(),
                                        version: item.get("version")?.as_str()?.to_owned(),
                                        total_bytes: item
                                            .get("total_bytes")
                                            .and_then(Value::as_u64)
                                            .unwrap_or_default(),
                                        retained_for_history: item
                                            .get("retained_for_history")
                                            .and_then(Value::as_bool)
                                            .unwrap_or(false),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    summary_row.set_subtitle(&interpolate(
                        gettext(
                            "{count} stored ({stored}) · {unused} unused ({reclaimable} reclaimable)",
                        ),
                        &[
                            ("count", &stored_count.to_string()),
                            ("stored", &stored_size),
                            ("unused", &entries.len().to_string()),
                            ("reclaimable", &reclaimable_size),
                        ],
                    ));
                    prune_btn.set_sensitive(!entries.is_empty());
                    for entry in entries.iter().take(12) {
                        let size_str = async_bridge::format_bytes(entry.total_bytes);
                        let label_text = if entry.retained_for_history {
                            interpolate(
                                gettext("{package} {version} · {size} · history"),
                                &[
                                    ("package", &entry.package_id),
                                    ("version", &entry.version),
                                    ("size", &size_str),
                                ],
                            )
                        } else {
                            interpolate(
                                gettext("{package} {version} · {size}"),
                                &[
                                    ("package", &entry.package_id),
                                    ("version", &entry.version),
                                    ("size", &size_str),
                                ],
                            )
                        };
                        let row_label = Label::builder()
                            .label(label_text)
                            .xalign(0.0)
                            .wrap(true)
                            .css_classes(["dimmed", "caption"])
                            .build();
                        list.append(&row_label);
                    }
                    if entries.len() > 12 {
                        let more = Label::builder()
                            .label(interpolate(
                                gettext("And {count} more unused package versions."),
                                &[("count", &(entries.len() - 12).to_string())],
                            ))
                            .xalign(0.0)
                            .css_classes(["dimmed", "caption"])
                            .build();
                        list.append(&more);
                    }
                    *unused_packages.borrow_mut() = entries;
                }
                Err(error) => {
                    unused_packages.borrow_mut().clear();
                    prune_btn.set_sensitive(false);
                    status.set_text(&interpolate(
                        gettext("Could not scan storage: {detail}"),
                        &[("detail", &error)],
                    ));
                }
            }
        },
    );
}
