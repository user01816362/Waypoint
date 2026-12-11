use std::{
    cell::RefCell,
    env, fs,
    io::Read,
    path::PathBuf,
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

use adw::{ColorScheme, StyleManager};
use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext, ngettext, textdomain};
use gtk::{
    AlertDialog, ApplicationWindow, Box as GtkBox, Button, DropDown, Entry, FileDialog, Label,
    Orientation, ScrolledWindow, Stack, StackSidebar, TextView, prelude::*,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

const APP_ID: &str = "com.waypoint.manager";
const GETTEXT_DOMAIN: &str = "waypoint";
const MAX_PROFILE_ARCHIVE_BYTES: u64 = 8 * 1024 * 1024;

fn main() -> gtk::glib::ExitCode {
    initialize_translations();
    let application = adw::Application::builder().application_id(APP_ID).build();
    application.connect_activate(build_window);
    application.run()
}

fn initialize_translations() {
    // Bind the catalog before GTK starts. GtkApplication initializes GTK and the
    // process locale before invoking the activation callback, where gettext is used.
    // Avoid gettextrs::setlocale and TextDomain::init: both mutate global locale state.
    let locale_directory = env::var_os("WAYPOINT_LOCALEDIR")
        .map(PathBuf::from)
        .or_else(|| {
            env::current_exe()
                .ok()?
                .parent()?
                .parent()
                .map(|prefix| prefix.join("share").join("locale"))
        })
        .unwrap_or_else(|| PathBuf::from("/usr/share/locale"));

    if let Err(error) = bindtextdomain(GETTEXT_DOMAIN, locale_directory) {
        eprintln!("Could not bind Waypoint translation directory: {error}");
    }
    if let Err(error) = bind_textdomain_codeset(GETTEXT_DOMAIN, "UTF-8") {
        eprintln!("Could not set Waypoint translation encoding: {error}");
    }
    if let Err(error) = textdomain(GETTEXT_DOMAIN) {
        eprintln!("Could not select the Waypoint translation domain: {error}");
    }
}

fn build_window(application: &adw::Application) {
    let window = ApplicationWindow::builder()
        .application(application)
        .title("Waypoint")
        .default_width(1180)
        .default_height(760)
        .build();

    let layout = GtkBox::new(Orientation::Horizontal, 0);
    let stack = Stack::builder()
        .hexpand(true)
        .vexpand(true)
        .transition_type(gtk::StackTransitionType::None)
        .build();
    let sidebar = StackSidebar::builder().stack(&stack).build();
    sidebar.set_width_request(220);
    layout.append(&sidebar);
    layout.append(&stack);

    let manager = data_directory().and_then(ManagerClient::open);
    add_library_page(&stack, manager.clone());
    add_profiles_page(&stack, manager.clone(), &window);
    add_read_only_page(
        &stack,
        "mods",
        gettext("Mods"),
        gettext("Browse and manage supported mods"),
        gettext("This release does not include catalog browsing or package installation."),
    );
    add_read_only_page(
        &stack,
        "configuration",
        gettext("Configuration"),
        gettext("Edit settings for the selected game and profile"),
        gettext("This release does not include a configuration editor."),
    );
    add_activity_page(&stack, manager.clone(), &window);
    add_settings_page(&stack, manager.clone());

    window.set_child(Some(&layout));
    window.present();
}

fn add_library_page(stack: &Stack, manager: Result<ManagerClient, String>) {
    let content = page_content(
        gettext("Library"),
        gettext("Check game support and manage your profiles."),
    );
    let state = Label::builder().label("").wrap(true).xalign(0.0).build();
    state.add_css_class("card");
    content.append(&state);

    match manager {
        Ok(manager) => match manager.request(json!({"type": "get-overview"})) {
            Ok(overview) => {
                let verified_cells = overview
                    .get("runtime_verified_cells")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let modded_launch = if overview
                    .get("modded_launch_available")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    gettext("available")
                } else {
                    gettext("unavailable")
                };
                if verified_cells == 0 {
                    state.set_text(&gettext(
                        "No game integration is runtime verified in this release. Modded launch is unavailable.",
                    ));
                } else {
                    state.set_text(&interpolate(
                        gettext(
                            "Runtime-verified support combinations: {count}. Modded launch status: {status}.",
                        ),
                        &[
                            ("count", &verified_cells.to_string()),
                            ("status", &modded_launch),
                        ],
                    ));
                }
            }
            Err(error) => state.set_text(&interpolate(
                gettext("Could not read game support status: {detail}"),
                &[("detail", &error)],
            )),
        },
        Err(error) => state.set_text(&interpolate(
            gettext("Could not read game support status: {detail}"),
            &[("detail", &error)],
        )),
    }

    let profiles = Button::with_label(&gettext("Manage profiles"));
    profiles.update_property(&[gtk::accessible::Property::Label(&gettext("Open profiles"))]);
    let stack_for_profiles = stack.clone();
    profiles.connect_clicked(move |_| stack_for_profiles.set_visible_child_name("profiles"));
    content.append(&profiles);
    stack.add_titled(&content, Some("library"), &gettext("Library"));
}

fn add_profiles_page(
    stack: &Stack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Profiles"),
        gettext(
            "Profiles keep enabled mods, versions, order, and configuration isolated from one another.",
        ),
    );
    let status = Label::builder().wrap(true).xalign(0.0).build();
    let list = GtkBox::new(Orientation::Vertical, 8);
    let create = Button::with_label(&gettext("Create profile"));
    create.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Create a new profile",
    ))]);
    let import = Button::with_label(&gettext("Import profile"));

    match manager {
        Ok(manager) => {
            refresh_profiles(&manager, &list, &status, window);
            let manager_for_create = manager.clone();
            let list_for_create = list.clone();
            let status_for_create = status.clone();
            create.connect_clicked(move |button| {
                let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
                    return;
                };
                let manager = manager_for_create.clone();
                let list = list_for_create.clone();
                let status = status_for_create.clone();
                let window_for_submit = window.clone();
                ask_profile_name(
                    &window,
                    &gettext("Create profile"),
                    "",
                    &gettext("Create"),
                    move |name| match manager
                        .request(json!({"type": "create-profile", "name": name}))
                    {
                        Ok(_) => refresh_profiles(&manager, &list, &status, &window_for_submit),
                        Err(error) => status.set_text(&error),
                    },
                );
            });
            let manager_for_import = manager.clone();
            let list_for_import = list.clone();
            let status_for_import = status.clone();
            let window_for_import = window.clone();
            import.connect_clicked(move |_| {
                import_profile(
                    &window_for_import,
                    &manager_for_import,
                    &list_for_import,
                    &status_for_import,
                );
            });
        }
        Err(error) => {
            status.set_text(&error);
            create.set_sensitive(false);
            import.set_sensitive(false);
        }
    }

    content.append(&create);
    content.append(&import);
    content.append(&status);
    content.append(&list);
    stack.add_titled(&content, Some("profiles"), &gettext("Profiles"));
}

fn refresh_profiles(
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    match manager.request(json!({"type": "list-profiles"})) {
        Ok(profiles)
            if profiles
                .as_array()
                .is_some_and(|profiles| profiles.is_empty()) =>
        {
            window.set_title(Some(&gettext("Waypoint")));
            status.set_text(&gettext("No profiles yet. Create one to begin."))
        }
        Ok(profiles) => {
            let Some(profiles) = profiles.as_array() else {
                status.set_text(&gettext("Manager returned an invalid profile list."));
                return;
            };
            let active_profile = profiles.iter().find(|profile| {
                profile
                    .get("is_active")
                    .and_then(Value::as_bool)
                    .unwrap_or_default()
            });
            let window_title = active_profile
                .and_then(|profile| profile.get("name").and_then(Value::as_str))
                .map(|name| {
                    interpolate(
                        gettext("Waypoint · active profile: {name}"),
                        &[("name", name)],
                    )
                })
                .unwrap_or_else(|| gettext("Waypoint"));
            window.set_title(Some(&window_title));
            status.set_text(&interpolate(
                ngettext(
                    "{count} profile",
                    "{count} profiles",
                    plural_count(profiles.len()),
                ),
                &[("count", &profiles.len().to_string())],
            ));
            for profile in profiles {
                let id = profile
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let name = profile
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| gettext("Unnamed profile"));
                let revision = profile
                    .get("revision")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let installed_count = profile
                    .get("installed_package_count")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let enabled_count = profile
                    .get("enabled_package_count")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let is_active = profile
                    .get("is_active")
                    .and_then(Value::as_bool)
                    .unwrap_or_default();
                let active = if is_active {
                    gettext("active")
                } else {
                    String::new()
                };
                let row = GtkBox::new(Orientation::Horizontal, 12);
                let label = Label::builder()
                    .label(interpolate(
                        ngettext(
                            "{name} {active} · {enabled} enabled of {installed} mod · revision {revision}",
                            "{name} {active} · {enabled} enabled of {installed} mods · revision {revision}",
                            plural_count_u64(installed_count),
                        ),
                        &[
                            ("name", &name),
                            ("active", &active),
                            ("enabled", &enabled_count.to_string()),
                            ("installed", &installed_count.to_string()),
                            ("revision", &revision.to_string()),
                        ],
                    ))
                    .xalign(0.0)
                    .hexpand(true)
                    .build();
                row.append(&label);
                if !is_active {
                    let select = Button::with_label(&gettext("Use profile"));
                    let select_accessible_name =
                        interpolate(gettext("Use profile: {name}"), &[("name", &name)]);
                    select.update_property(&[gtk::accessible::Property::Label(
                        &select_accessible_name,
                    )]);
                    let manager = manager.clone();
                    let list = list.clone();
                    let status = status.clone();
                    let window = window.clone();
                    let profile_id_for_select = id.clone();
                    select.connect_clicked(move |_| {
                        match manager.request(
                            json!({"type": "select-profile", "profile_id": profile_id_for_select}),
                        ) {
                            Ok(_) => refresh_profiles(&manager, &list, &status, &window),
                            Err(error) => status.set_text(&error),
                        }
                    });
                    row.append(&select);
                }
                let actions = GtkBox::new(Orientation::Horizontal, 4);
                let duplicate = Button::with_label(&gettext("Duplicate"));
                let rename = Button::with_label(&gettext("Rename"));
                let export = Button::with_label(&gettext("Export"));
                let history = Button::with_label(&gettext("History"));
                let delete = Button::with_label(&gettext("Delete"));
                let duplicate_accessible_name =
                    interpolate(gettext("Duplicate profile: {name}"), &[("name", &name)]);
                duplicate.update_property(&[gtk::accessible::Property::Label(
                    &duplicate_accessible_name,
                )]);
                let rename_accessible_name =
                    interpolate(gettext("Rename profile: {name}"), &[("name", &name)]);
                rename
                    .update_property(&[gtk::accessible::Property::Label(&rename_accessible_name)]);
                let export_accessible_name =
                    interpolate(gettext("Export profile: {name}"), &[("name", &name)]);
                export
                    .update_property(&[gtk::accessible::Property::Label(&export_accessible_name)]);
                let history_accessible_name =
                    interpolate(gettext("View profile history: {name}"), &[("name", &name)]);
                history
                    .update_property(&[gtk::accessible::Property::Label(&history_accessible_name)]);
                let delete_accessible_name =
                    interpolate(gettext("Delete profile: {name}"), &[("name", &name)]);
                delete
                    .update_property(&[gtk::accessible::Property::Label(&delete_accessible_name)]);

                let profile_id = id.clone();
                let profile_name = name.clone();
                let manager_for_duplicate = manager.clone();
                let list_for_duplicate = list.clone();
                let status_for_duplicate = status.clone();
                let window_for_duplicate = window.clone();
                duplicate.connect_clicked(move |_| {
                    let manager = manager_for_duplicate.clone();
                    let list = list_for_duplicate.clone();
                    let status = status_for_duplicate.clone();
                    let window = window_for_duplicate.clone();
                    let source_id = profile_id.clone();
                    ask_profile_name(&window_for_duplicate, &gettext("Duplicate profile"), &interpolate(gettext("{name} Copy"), &[("name", &profile_name)]), &gettext("Duplicate"), move |new_name| {
                        match manager.request(json!({"type": "clone-profile", "source_id": source_id, "name": new_name})) {
                            Ok(_) => refresh_profiles(&manager, &list, &status, &window),
                            Err(error) => status.set_text(&error),
                        }
                    });
                });

                let profile_id = id.clone();
                let manager_for_rename = manager.clone();
                let list_for_rename = list.clone();
                let status_for_rename = status.clone();
                let window_for_rename = window.clone();
                let old_name = name.clone();
                rename.connect_clicked(move |_| {
                    let manager = manager_for_rename.clone();
                    let list = list_for_rename.clone();
                    let status = status_for_rename.clone();
                    let window = window_for_rename.clone();
                    let id = profile_id.clone();
                    ask_profile_name(&window_for_rename, &gettext("Rename profile"), &old_name, &gettext("Save"), move |new_name| {
                        match manager.request(json!({"type": "rename-profile", "profile_id": id, "name": new_name, "expected_revision": revision})) {
                            Ok(_) => refresh_profiles(&manager, &list, &status, &window),
                            Err(error) => status.set_text(&error),
                        }
                    });
                });

                let profile_id = id.clone();
                let profile_name = name.clone();
                let manager_for_export = manager.clone();
                let status_for_export = status.clone();
                let window_for_export = window.clone();
                export.connect_clicked(move |_| {
                    export_profile(
                        &window_for_export,
                        &manager_for_export,
                        &profile_id,
                        &profile_name,
                        &status_for_export,
                    );
                });

                let profile_id = id.clone();
                let profile_name = name.clone();
                let manager_for_history = manager.clone();
                let status_for_history = status.clone();
                let window_for_history = window.clone();
                history.connect_clicked(move |_| {
                    show_profile_history(
                        &window_for_history,
                        &manager_for_history,
                        &profile_id,
                        &profile_name,
                        revision,
                        &status_for_history,
                    );
                });

                let profile_id = id.clone();
                let profile_name = name.clone();
                let manager_for_delete = manager.clone();
                let list_for_delete = list.clone();
                let status_for_delete = status.clone();
                let window_for_delete = window.clone();
                delete.connect_clicked(move |_| {
                    let manager = manager_for_delete.clone();
                    let list = list_for_delete.clone();
                    let status = status_for_delete.clone();
                    let window = window_for_delete.clone();
                    let id = profile_id.clone();
                    let confirmation_title = interpolate(gettext("Delete {name}?"), &[("name", &profile_name)]);
                    confirm_action(&window_for_delete, &confirmation_title, &gettext("This removes the profile from Waypoint. Export it first if you may need it later."), &gettext("Delete profile"), move || {
                        match manager.request(json!({"type": "delete-profile", "profile_id": id, "expected_revision": revision, "confirmed": true})) {
                            Ok(_) => refresh_profiles(&manager, &list, &status, &window),
                            Err(error) => status.set_text(&error),
                        }
                    });
                });

                actions.append(&duplicate);
                actions.append(&rename);
                actions.append(&export);
                actions.append(&history);
                actions.append(&delete);
                row.append(&actions);
                list.append(&row);
            }
        }
        Err(error) => status.set_text(&error.to_string()),
    }
}

fn ask_profile_name(
    parent: &ApplicationWindow,
    title: &str,
    initial: &str,
    action: &str,
    submit: impl FnOnce(String) + 'static,
) {
    let entry = Entry::builder()
        .text(initial)
        .placeholder_text(gettext("Profile name"))
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Profile name"))]);
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = Button::with_label(&gettext("Cancel"));
    let accept = Button::with_label(action);
    accept.set_sensitive(!entry.text().trim().is_empty());
    buttons.append(&cancel);
    buttons.append(&accept);
    content.append(&entry);
    content.append(&buttons);
    dialog.set_child(Some(&content));

    let accept_for_changed = accept.clone();
    entry.connect_changed(move |entry| {
        accept_for_changed.set_sensitive(!entry.text().trim().is_empty());
    });
    let accept_for_activate = accept.clone();
    entry.connect_activate(move |_| accept_for_activate.emit_clicked());

    let submit = Rc::new(RefCell::new(Some(submit)));
    let submit_for_accept = submit.clone();
    let entry_for_accept = entry.clone();
    let dialog_for_accept = dialog.clone();
    accept.connect_clicked(move |_| {
        let name = entry_for_accept.text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let submit = submit_for_accept.borrow_mut().take();
        if let Some(submit) = submit {
            submit(name);
        }
        dialog_for_accept.close();
    });
    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_for_cancel.close());
    dialog.present();
    entry.grab_focus();
}

fn confirm_action(
    parent: &ApplicationWindow,
    title: &str,
    detail: &str,
    action: &str,
    confirm: impl FnOnce() + 'static,
) {
    confirm_action_with_cancel(parent, title, detail, action, confirm, || {});
}

fn confirm_action_with_cancel(
    parent: &ApplicationWindow,
    title: &str,
    detail: &str,
    action: &str,
    confirm: impl FnOnce() + 'static,
    cancel: impl FnOnce() + 'static,
) {
    let buttons = [gettext("Cancel"), action.to_owned()];
    let dialog = build_alert_dialog(title, detail, &buttons, 0);
    choose_alert(parent, dialog, move |response| {
        if response == Some(1) {
            confirm();
        } else {
            cancel();
        }
    });
}

fn build_alert_dialog(
    title: &str,
    detail: &str,
    buttons: &[String],
    default_button: i32,
) -> AlertDialog {
    let button_labels = buttons.iter().map(String::as_str).collect::<Vec<_>>();
    let dialog = AlertDialog::builder().message(title).detail(detail).build();
    dialog.set_buttons(&button_labels);
    dialog.set_cancel_button(0);
    dialog.set_default_button(default_button);
    dialog
}

fn choose_alert(
    parent: &ApplicationWindow,
    dialog: AlertDialog,
    completed: impl FnOnce(Option<i32>) + 'static,
) {
    let parent = parent.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let response = dialog.choose_future(Some(&parent)).await.ok();
        completed(response);
    });
}

fn plural_count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn plural_count_u64(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn export_profile(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    status: &Label,
) {
    let exported =
        match manager.request(json!({"type": "export-profile", "profile_id": profile_id})) {
            Ok(value) => value
                .get("archive_json")
                .and_then(Value::as_str)
                .map(str::to_owned),
            Err(error) => {
                status.set_text(&error);
                return;
            }
        };
    let Some(archive) = exported else {
        status.set_text(&gettext("Manager returned an invalid profile archive."));
        return;
    };
    let dialog = FileDialog::builder()
        .title(gettext("Export profile"))
        .build();
    dialog.set_initial_name(Some(&format!(
        "Waypoint-{}.json",
        profile_name.replace(' ', "-")
    )));
    let status = status.clone();
    dialog.save(
        Some(parent),
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(file) => match file.path() {
                Some(path) => match fs::write(path, archive.as_bytes()) {
                    Ok(()) => status.set_text(&gettext("Profile exported.")),
                    Err(error) => status.set_text(&interpolate(
                        gettext("Could not save profile: {detail}"),
                        &[("detail", &error.to_string())],
                    )),
                },
                None => status.set_text(&gettext(
                    "The selected export location is not a local file.",
                )),
            },
            Err(error) => status.set_text(&interpolate(
                gettext("Profile export canceled or failed: {detail}"),
                &[("detail", &error.to_string())],
            )),
        },
    );
}

fn import_profile(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
) {
    let dialog = FileDialog::builder()
        .title(gettext("Import profile"))
        .build();
    let manager = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let parent_for_dialog = parent.clone();
    let parent_for_callback = parent.clone();
    dialog.open(
        Some(&parent_for_dialog),
        None::<&gtk::gio::Cancellable>,
        move |result| {
            let archive = match result {
                Ok(file) => match file.path() {
                    Some(path) => match read_profile_archive(&path) {
                        Ok(archive) => archive,
                        Err(error) => {
                            status.set_text(&error);
                            return;
                        }
                    },
                    None => {
                        status.set_text(&gettext("The selected profile file is not a local file."));
                        return;
                    }
                },
                Err(error) => {
                    status.set_text(&interpolate(
                        gettext("Profile import canceled or failed: {detail}"),
                        &[("detail", &error.to_string())],
                    ));
                    return;
                }
            };
            show_import_review(
                &parent_for_callback,
                &manager,
                &list,
                &status,
                archive,
                None,
            );
        },
    );
}

fn show_import_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    archive: String,
    failure_message: Option<String>,
) {
    let preview = match manager.request(json!({
        "type": "preview-profile-import",
        "archive_json": archive
    })) {
        Ok(preview) => preview,
        Err(error) => {
            status.set_text(&error);
            return;
        }
    };
    let profile_id = preview
        .get("profile_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let name = preview
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unnamed profile"));
    let mod_count = preview
        .get("mod_count")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let existing_revision = preview.get("existing_revision").and_then(Value::as_u64);
    let detail = if let Some(revision) = existing_revision {
        interpolate(
            ngettext(
                "{name} · {count} mod entry. Profile ID {id} already exists at revision {revision}. Choose whether to replace it or keep both.",
                "{name} · {count} mod entries. Profile ID {id} already exists at revision {revision}. Choose whether to replace it or keep both.",
                plural_count_u64(mod_count),
            ),
            &[
                ("name", &name),
                ("count", &mod_count.to_string()),
                ("id", &profile_id),
                ("revision", &revision.to_string()),
            ],
        )
    } else {
        interpolate(
            ngettext(
                "{name} · {count} mod entry. Review the archive contents before importing.",
                "{name} · {count} mod entries. Review the archive contents before importing.",
                plural_count_u64(mod_count),
            ),
            &[("name", &name), ("count", &mod_count.to_string())],
        )
    };
    let heading = gettext("Review profile import");
    let window = gtk::Window::builder()
        .title(heading)
        .transient_for(parent)
        .modal(true)
        .default_width(760)
        .default_height(620)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);
    content.set_vexpand(true);

    let summary = Label::builder()
        .label(detail)
        .wrap(true)
        .xalign(0.0)
        .build();
    let failure = failure_message.map(|detail| {
        let failure = Label::builder()
            .label(interpolate(
                gettext("The import did not complete: {detail}"),
                &[("detail", &detail)],
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        failure.add_css_class("error");
        failure
    });
    let instructions = Label::builder()
        .label(gettext(
            "Inspect the validated archive below: package versions, enabled state, load order, configuration, and asset metadata.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    let archive_heading = Label::builder()
        .label(gettext("Validated profile archive"))
        .xalign(0.0)
        .build();
    archive_heading.add_css_class("heading");
    let archive_text = TextView::new();
    archive_text.set_editable(false);
    archive_text.set_monospace(true);
    archive_text.set_wrap_mode(gtk::WrapMode::WordChar);
    archive_text.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Validated profile archive contents",
    ))]);
    let formatted_archive = serde_json::from_str::<Value>(&archive)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| archive.clone());
    archive_text.buffer().set_text(&formatted_archive);
    let archive_scroll = ScrolledWindow::builder()
        .min_content_height(320)
        .hexpand(true)
        .vexpand(true)
        .child(&archive_text)
        .build();
    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel = Button::with_label(&gettext("Cancel"));
    actions.append(&cancel);
    let import_action = Button::with_label(&if existing_revision.is_some() {
        gettext("Keep both")
    } else {
        gettext("Import")
    });
    import_action.add_css_class("suggested-action");
    actions.append(&import_action);
    let replace_action = existing_revision.map(|_| {
        let button = Button::with_label(&gettext("Replace existing"));
        button.add_css_class("destructive-action");
        actions.append(&button);
        button
    });
    content.append(&summary);
    if let Some(failure) = failure {
        content.append(&failure);
    }
    content.append(&instructions);
    content.append(&archive_heading);
    content.append(&archive_scroll);
    content.append(&actions);
    window.set_child(Some(&content));

    let manager = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let manager_for_import = manager.clone();
    let list_for_import = list.clone();
    let status_for_import = status.clone();
    let parent_for_import = parent.clone();
    let window_for_import = window.clone();
    let archive_for_import = archive.clone();
    import_action.connect_clicked(move |_| {
        let resolution = if existing_revision.is_some() {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            json!({"type": "keep-both", "new_id": format!("imported-{nonce}")})
        } else {
            json!({"type": "use-archive-id"})
        };
        if commit_profile_import(
            &parent_for_import,
            &manager_for_import,
            &list_for_import,
            &status_for_import,
            archive_for_import.clone(),
            resolution,
        ) {
            window_for_import.close();
        } else {
            window_for_import.close();
            show_import_review(
                &parent_for_import,
                &manager_for_import,
                &list_for_import,
                &status_for_import,
                archive_for_import.clone(),
                Some(status_for_import.text().to_string()),
            );
        }
    });
    if let (Some(revision), Some(replace_action)) = (existing_revision, replace_action) {
        let manager_for_replace = manager.clone();
        let list_for_replace = list.clone();
        let status_for_replace = status.clone();
        let parent_for_replace = parent.clone();
        let archive_for_replace = archive.clone();
        let profile_name = name.clone();
        let window_for_replace = window.clone();
        replace_action.connect_clicked(move |_| {
            window_for_replace.set_visible(false);
            let manager = manager_for_replace.clone();
            let list = list_for_replace.clone();
            let status = status_for_replace.clone();
            let archive = archive_for_replace.clone();
            let confirm_parent = parent_for_replace.clone();
            let commit_parent = parent_for_replace.clone();
            let reopen_parent = parent_for_replace.clone();
            let reopen_manager = manager_for_replace.clone();
            let reopen_list = list_for_replace.clone();
            let reopen_status = status_for_replace.clone();
            let window_for_success = window_for_replace.clone();
            let window_for_failure = window_for_replace.clone();
            let window_for_cancel = window_for_replace.clone();
            let cancel_parent = parent_for_replace.clone();
            let cancel_manager = manager_for_replace.clone();
            let cancel_list = list_for_replace.clone();
            let cancel_status = status_for_replace.clone();
            let cancel_archive = archive_for_replace.clone();
            let retry_archive = archive_for_replace.clone();
            let revision_text = revision.to_string();
            let confirmation = interpolate(
                gettext("Replace the existing profile at revision {revision} with this inspected archive?"),
                &[("revision", &revision_text)],
            );
            confirm_action_with_cancel(
                &confirm_parent,
                &interpolate(gettext("Replace {name}?"), &[("name", &profile_name)]),
                &confirmation,
                &gettext("Replace existing"),
                move || {
                    if commit_profile_import(
                        &commit_parent,
                        &manager,
                        &list,
                        &status,
                        archive,
                        json!({"type": "replace-existing", "expected_revision": revision}),
                    ) {
                        window_for_success.close();
                    } else {
                        show_import_review(
                            &reopen_parent,
                            &reopen_manager,
                            &reopen_list,
                            &reopen_status,
                            retry_archive.clone(),
                            Some(reopen_status.text().to_string()),
                        );
                        window_for_failure.close();
                    }
                },
                move || {
                    window_for_cancel.close();
                    show_import_review(
                        &cancel_parent,
                        &cancel_manager,
                        &cancel_list,
                        &cancel_status,
                        cancel_archive,
                        None,
                    );
                },
            );
        });
    }
    let window_for_cancel = window.clone();
    cancel.connect_clicked(move |_| window_for_cancel.close());
    window.present();
}

fn read_profile_archive(path: &std::path::Path) -> Result<String, String> {
    let metadata =
        fs::metadata(path).map_err(|_| gettext("Could not read the selected profile file."))?;
    if !metadata.is_file() || metadata.len() > MAX_PROFILE_ARCHIVE_BYTES {
        return Err(gettext(
            "Choose a regular profile archive no larger than 8 MiB.",
        ));
    }
    let file =
        fs::File::open(path).map_err(|_| gettext("Could not read the selected profile file."))?;
    let mut bytes = Vec::with_capacity(MAX_PROFILE_ARCHIVE_BYTES as usize + 1);
    file.take(MAX_PROFILE_ARCHIVE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| gettext("Could not read the selected profile file."))?;
    if bytes.len() as u64 > MAX_PROFILE_ARCHIVE_BYTES {
        return Err(gettext(
            "Choose a regular profile archive no larger than 8 MiB.",
        ));
    }
    String::from_utf8(bytes).map_err(|_| gettext("Could not read the selected profile file."))
}

fn commit_profile_import(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    archive: String,
    resolution: Value,
) -> bool {
    match manager.request(json!({
        "type": "commit-profile-import",
        "archive_json": archive,
        "resolution": resolution
    })) {
        Ok(_) => {
            status.set_text(&gettext("Profile import completed."));
            refresh_profiles(manager, list, status, parent);
            true
        }
        Err(error) => {
            status.set_text(&error);
            false
        }
    }
}

fn show_profile_history(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    current_revision: u64,
    status: &Label,
) {
    let history =
        match manager.request(json!({"type": "list-profile-history", "profile_id": profile_id})) {
            Ok(history) => history,
            Err(error) => {
                status.set_text(&error);
                return;
            }
        };
    let title = interpolate(gettext("{name} history"), &[("name", profile_name)]);
    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(520)
        .default_height(480)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);
    let rows = GtkBox::new(Orientation::Vertical, 8);
    let items = history.as_array().cloned().unwrap_or_default();
    for item in items {
        let Some(revision) = item.get("revision").and_then(Value::as_u64) else {
            continue;
        };
        let deleted = item
            .get("deleted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let label = Label::builder()
            .label(if deleted {
                interpolate(
                    gettext("Revision {revision} · deleted"),
                    &[("revision", &revision.to_string())],
                )
            } else {
                interpolate(
                    gettext("Revision {revision}"),
                    &[("revision", &revision.to_string())],
                )
            })
            .hexpand(true)
            .xalign(0.0)
            .build();
        row.append(&label);
        if !deleted && revision != current_revision {
            let restore = Button::with_label(&gettext("Restore"));
            let manager = manager.clone();
            let status = status.clone();
            let profile_id = profile_id.to_owned();
            let window_for_restore = window.clone();
            let parent = parent.clone();
            restore.connect_clicked(move |_| {
                let manager = manager.clone();
                let status = status.clone();
                let id = profile_id.clone();
                let history_window = window_for_restore.clone();
                let parent = parent.clone();
                confirm_action(
                    &parent,
                    &gettext("Restore this revision?"),
                    &gettext("Waypoint saves the restored state as a new revision."),
                    &gettext("Restore"),
                    move || match manager.request(json!({
                        "type": "restore-profile",
                        "profile_id": id,
                        "source_revision": revision,
                        "expected_current_revision": current_revision,
                        "confirmed": true
                    })) {
                        Ok(_) => {
                            status.set_text(&gettext("Profile restored."));
                            history_window.close();
                        }
                        Err(error) => status.set_text(&error),
                    },
                );
            });
            row.append(&restore);
        }
        rows.append(&row);
    }
    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&rows)
        .build();
    content.append(&scrolled);
    let close = Button::with_label(&gettext("Close"));
    let window_for_close = window.clone();
    close.connect_clicked(move |_| window_for_close.close());
    content.append(&close);
    window.set_child(Some(&content));
    window.present();
}

fn add_read_only_page(
    stack: &Stack,
    name: &str,
    title: impl AsRef<str>,
    subtitle: impl AsRef<str>,
    message: impl AsRef<str>,
) {
    let title = title.as_ref();
    let content = page_content(title, subtitle);
    let state = Label::builder()
        .label(message.as_ref())
        .wrap(true)
        .xalign(0.0)
        .build();
    state.add_css_class("card");
    content.append(&state);
    stack.add_titled(&content, Some(name), title);
}

fn add_settings_page(stack: &Stack, manager: Result<ManagerClient, String>) {
    let content = page_content(
        gettext("Settings"),
        gettext(
            "Waypoint follows the appearance and accessibility preferences of your desktop environment.",
        ),
    );
    let appearance_heading = Label::new(Some(&gettext("Appearance")));
    appearance_heading.add_css_class("heading");
    content.append(&appearance_heading);
    let choices = [gettext("System"), gettext("Light"), gettext("Dark")];
    let choice_labels = choices.iter().map(String::as_str).collect::<Vec<_>>();
    let appearance = DropDown::from_strings(&choice_labels);
    appearance.update_property(&[gtk::accessible::Property::Label(&gettext("Color scheme"))]);
    let appearance_row = GtkBox::new(Orientation::Horizontal, 12);
    appearance_row.append(&Label::new(Some(&gettext("Color scheme"))));
    appearance_row.append(&appearance);
    content.append(&appearance_row);
    let note = Label::builder()
        .label(gettext(
            "Automatic update controls are not available in this release. Accessibility and text scaling follow your desktop settings.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    note.add_css_class("card");
    content.append(&note);
    let save = Button::with_label(&gettext("Save settings"));
    save.add_css_class("suggested-action");
    let status = Label::builder().wrap(true).xalign(0.0).build();
    match manager {
        Ok(manager) => {
            match manager.request(json!({"type": "get-settings"})) {
                Ok(settings) => {
                    let selected = match settings.get("appearance").and_then(Value::as_str) {
                        Some("light") => 1,
                        Some("dark") => 2,
                        _ => 0,
                    };
                    appearance.set_selected(selected);
                    apply_appearance(selected);
                }
                Err(error) => status.set_text(&interpolate(
                    gettext("Could not read settings: {detail}"),
                    &[("detail", &error)],
                )),
            }
            let appearance_for_save = appearance.clone();
            let manager_for_save = manager.clone();
            let status_for_save = status.clone();
            save.connect_clicked(move |_| {
                let Some(mut settings) = manager_for_save
                    .request(json!({"type": "get-settings"}))
                    .ok()
                else {
                    status_for_save.set_text(&gettext("Could not read settings."));
                    return;
                };
                let value = match appearance_for_save.selected() {
                    1 => "light",
                    2 => "dark",
                    _ => "system",
                };
                let Some(settings) = settings.as_object_mut() else {
                    status_for_save.set_text(&gettext("Manager returned invalid settings."));
                    return;
                };
                settings.insert("appearance".to_owned(), Value::String(value.to_owned()));
                match manager_for_save.request(json!({
                    "type": "save-settings",
                    "settings": settings
                })) {
                    Ok(_) => {
                        apply_appearance(appearance_for_save.selected());
                        status_for_save.set_text(&gettext("Settings saved."));
                    }
                    Err(error) => status_for_save.set_text(&interpolate(
                        gettext("Could not save settings: {detail}"),
                        &[("detail", &error)],
                    )),
                }
            });
        }
        Err(error) => {
            appearance.set_sensitive(false);
            save.set_sensitive(false);
            status.set_text(&interpolate(
                gettext("Could not read settings: {detail}"),
                &[("detail", &error)],
            ));
        }
    }
    content.append(&save);
    content.append(&status);
    stack.add_titled(&content, Some("settings"), &gettext("Settings"));
}

fn apply_appearance(selected: u32) {
    let scheme = match selected {
        1 => ColorScheme::ForceLight,
        2 => ColorScheme::ForceDark,
        _ => ColorScheme::PreferLight,
    };
    StyleManager::default().set_color_scheme(scheme);
}

fn add_activity_page(
    stack: &Stack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Activity & diagnostics"),
        gettext(
            "The support preview is a snapshot. Preview again after an operation you want included.",
        ),
    );
    let preview_button = Button::with_label(&gettext("Preview support bundle"));
    let save_button = Button::with_label(&gettext("Save preview"));
    let text = TextView::new();
    text.set_editable(false);
    text.set_monospace(true);
    text.set_wrap_mode(gtk::WrapMode::WordChar);
    text.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Redacted support bundle preview",
    ))]);
    let scrolled = ScrolledWindow::builder()
        .min_content_height(240)
        .vexpand(true)
        .child(&text)
        .build();
    let status = Label::builder().wrap(true).xalign(0.0).build();
    let bundle = Rc::new(RefCell::new(None::<String>));
    save_button.set_sensitive(false);
    match manager {
        Ok(manager) => {
            let text_for_preview = text.clone();
            let status_for_preview = status.clone();
            let bundle_for_preview = Rc::clone(&bundle);
            let save_for_preview = save_button.clone();
            preview_button.connect_clicked(move |_| {
                text_for_preview.buffer().set_text("");
                *bundle_for_preview.borrow_mut() = None;
                save_for_preview.set_sensitive(false);
                match manager.request(json!({"type": "preview-diagnostics"})) {
                    Ok(bundle) => match serde_json::to_string_pretty(&bundle) {
                        Ok(bundle) => {
                            text_for_preview.buffer().set_text(&bundle);
                            *bundle_for_preview.borrow_mut() = Some(bundle);
                            save_for_preview.set_sensitive(true);
                            status_for_preview.set_text(&gettext(
                                "Preview is redacted. Review it before saving.",
                            ));
                        }
                        Err(error) => status_for_preview.set_text(&interpolate(
                            gettext("Could not format the support preview: {detail}"),
                            &[("detail", &error.to_string())],
                        )),
                    },
                    Err(error) => status_for_preview.set_text(&error),
                }
            });
            let parent = window.clone();
            let status_for_save = status.clone();
            save_button.connect_clicked(move |_| {
                let Some(contents) = bundle.borrow().clone() else {
                    status_for_save
                        .set_text(&gettext("Create a support preview before saving it."));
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
                            Some(path) => match fs::write(path, contents.as_bytes()) {
                                Ok(()) => status.set_text(&gettext("Support bundle saved.")),
                                Err(error) => status.set_text(&interpolate(
                                    gettext("Could not save support bundle: {detail}"),
                                    &[("detail", &error.to_string())],
                                )),
                            },
                            None => status.set_text(&gettext(
                                "The selected save location is not a local file.",
                            )),
                        },
                        Err(error) => status.set_text(&interpolate(
                            gettext("Saving support bundle was canceled or failed: {detail}"),
                            &[("detail", &error.to_string())],
                        )),
                    },
                );
            });
        }
        Err(error) => {
            status.set_text(&error);
            preview_button.set_sensitive(false);
            save_button.set_sensitive(false);
        }
    }
    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.append(&preview_button);
    actions.append(&save_button);
    content.append(&actions);
    content.append(&scrolled);
    content.append(&status);
    content.append(
        &Label::builder()
            .label(gettext(
                "Launch and package operation history are unavailable in this release.",
            ))
            .wrap(true)
            .xalign(0.0)
            .build(),
    );
    stack.add_titled(&content, Some("activity"), &gettext("Activity"));
}

fn page_content(title: impl AsRef<str>, subtitle: impl AsRef<str>) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 16);
    content.set_margin_top(28);
    content.set_margin_bottom(28);
    content.set_margin_start(32);
    content.set_margin_end(32);
    let heading = Label::builder().label(title.as_ref()).xalign(0.0).build();
    heading.add_css_class("title-1");
    let description = Label::builder()
        .label(subtitle.as_ref())
        .wrap(true)
        .xalign(0.0)
        .build();
    description.add_css_class("dim-label");
    content.append(&heading);
    content.append(&description);
    content
}

fn data_directory() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        if path.is_absolute() {
            return Ok(path.join("waypoint"));
        }
    }
    let home = env::var_os("HOME").map(PathBuf::from).ok_or_else(|| {
        gettext("Cannot locate the user data directory. Set HOME or XDG_DATA_HOME.")
    })?;
    Ok(home.join(".local").join("share").join("waypoint"))
}

fn interpolate(template: String, values: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut remaining = template.as_str();
    while let Some(open) = remaining.find('{') {
        let (prefix, after_open) = remaining.split_at(open);
        output.push_str(prefix);
        let Some(close) = after_open.find('}') else {
            output.push_str(after_open);
            return output;
        };
        let key = &after_open[1..close];
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            output.push_str(value);
        } else {
            output.push_str(&after_open[..=close]);
        }
        remaining = &after_open[close + 1..];
    }
    output.push_str(remaining);
    output
}
