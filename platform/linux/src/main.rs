use std::{
    cell::RefCell,
    env, fs,
    path::PathBuf,
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext, ngettext, textdomain};
use gtk::{
    AlertDialog, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown,
    Entry, FileDialog, Label, Orientation, ScrolledWindow, SpinButton, Stack, StackSidebar,
    TextView, prelude::*,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

const APP_ID: &str = "com.waypoint.manager";
const GETTEXT_DOMAIN: &str = "waypoint";
const APPEARANCE_VALUES: [&str; 3] = ["system", "light", "dark"];
const UPDATE_CHANNEL_VALUES: [&str; 2] = ["stable", "nightly"];

fn main() -> gtk::glib::ExitCode {
    initialize_translations();
    let application = Application::builder().application_id(APP_ID).build();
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

fn build_window(application: &Application) {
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
    add_library_page(&stack, &window, manager.clone());
    add_profiles_page(&stack, manager.clone(), &window);
    add_read_only_page(
        &stack,
        "mods",
        gettext("Mods"),
        gettext("Catalogs and installable packages"),
        gettext(
            "Catalog browsing and package installation are being connected. Modded install and launch remain disabled until a game adapter is verified.",
        ),
    );
    add_read_only_page(
        &stack,
        "configuration",
        gettext("Configuration"),
        gettext("Profile-scoped mod settings"),
        gettext(
            "Choose a supported game and profile to edit configuration. No game currently has runtime-verified support.",
        ),
    );
    add_activity_page(&stack, manager.clone(), &window);
    add_settings_page(&stack, manager);

    window.set_child(Some(&layout));
    window.present();
}

fn add_library_page(
    stack: &Stack,
    window: &ApplicationWindow,
    manager: Result<ManagerClient, String>,
) {
    let content = page_content(
        gettext("Game library"),
        gettext(
            "Choose a game folder to inspect it. Waypoint only enables modded launch for an exact runtime-verified support entry.",
        ),
    );
    let state = Label::builder()
        .label(&gettext(
            "No game has runtime-verified support. Modded launch is unavailable.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    state.add_css_class("card");
    content.append(&state);

    let choose_folder = Button::with_label(&gettext("Choose game folder"));
    choose_folder.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Choose a game installation folder",
    ))]);
    let selected = Label::builder()
        .label(&gettext("No folder selected"))
        .wrap(true)
        .xalign(0.0)
        .build();
    let selected_for_dialog = selected.clone();
    let parent = window.clone();
    choose_folder.connect_clicked(move |_| {
        let dialog = FileDialog::builder().title(&gettext("Select game folder")).build();
        let selected = selected_for_dialog.clone();
        dialog.select_folder(Some(&parent), None::<&gtk::gio::Cancellable>, move |result| {
            if let Ok(folder) = result {
                let display = folder
                    .path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| gettext("Selected location is not a local filesystem path"));
                selected.set_text(&interpolate(
                    gettext("Selected: {display}. Identity and mod support still require a verified game adapter."),
                    &[("display", &display)],
                ));
            }
        });
    });
    content.append(&choose_folder);
    content.append(&selected);

    let setup = GtkBox::new(Orientation::Vertical, 8);
    let setup_status = Label::builder()
        .label(&gettext("Setup can be skipped and resumed later. Resetting it does not remove profiles or game files."))
        .wrap(true)
        .xalign(0.0)
        .build();
    let setup_actions = GtkBox::new(Orientation::Horizontal, 8);
    let begin = Button::with_label(&gettext("Start or resume setup"));
    let skip = Button::with_label(&gettext("Skip for now"));
    begin.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Start or resume onboarding setup",
    ))]);
    skip.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Skip onboarding for now",
    ))]);
    match manager {
        Ok(manager) => {
            refresh_onboarding(&manager, &setup_status);
            let manager_for_begin = manager.clone();
            let status_for_begin = setup_status.clone();
            begin.connect_clicked(move |_| {
                match manager_for_begin.request(json!({"type": "begin-or-resume-onboarding"})) {
                    Ok(_) => refresh_onboarding(&manager_for_begin, &status_for_begin),
                    Err(error) => status_for_begin.set_text(&error),
                }
            });
            let manager_for_skip = manager.clone();
            let status_for_skip = setup_status.clone();
            skip.connect_clicked(move |_| {
                match manager_for_skip.request(json!({"type": "skip-onboarding"})) {
                    Ok(_) => refresh_onboarding(&manager_for_skip, &status_for_skip),
                    Err(error) => status_for_skip.set_text(&error),
                }
            });
            let reset = Button::with_label(&gettext("Reset setup"));
            let manager_for_reset = manager.clone();
            let status_for_reset = setup_status.clone();
            reset.connect_clicked(move |button| {
                let Some(parent) = button.root().and_downcast::<ApplicationWindow>() else {
                    return;
                };
                let manager = manager_for_reset.clone();
                let status = status_for_reset.clone();
                confirm_action(
                    &parent,
                    &gettext("Reset setup?"),
                    &gettext(
                        "This resets onboarding only. Profiles and game files are not changed.",
                    ),
                    &gettext("Reset setup"),
                    move || match manager.request(json!({"type": "reset-onboarding"})) {
                        Ok(_) => refresh_onboarding(&manager, &status),
                        Err(error) => status.set_text(&error),
                    },
                );
            });
            setup_actions.append(&reset);
        }
        Err(error) => {
            setup_status.set_text(&error);
            begin.set_sensitive(false);
            skip.set_sensitive(false);
        }
    }
    setup_actions.prepend(&skip);
    setup_actions.prepend(&begin);
    setup.append(&setup_status);
    setup.append(&setup_actions);
    content.append(&setup);
    stack.add_titled(&content, Some("library"), &gettext("Library"));
}

fn refresh_onboarding(manager: &ManagerClient, status: &Label) {
    match manager.request(json!({"type": "get-onboarding"})) {
        Ok(record) => {
            let step = record
                .get("step")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let state = record
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            status.set_text(&interpolate(
                gettext("Setup: {state} · {step}. Game discovery is not connected yet; unknown game folders stay unsupported."),
                &[
                    ("state", &localized_onboarding_status(state)),
                    ("step", &localized_onboarding_step(step)),
                ],
            ));
        }
        Err(error) => status.set_text(&error),
    }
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
            status.set_text(&gettext("No profiles yet. Create one to begin."))
        }
        Ok(profiles) => {
            let Some(profiles) = profiles.as_array() else {
                status.set_text(&gettext("Manager returned an invalid profile list."));
                return;
            };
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
                    select.update_property(&[gtk::accessible::Property::Label(&gettext(
                        "Use this profile for future launches",
                    ))]);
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
                duplicate.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "Duplicate profile",
                ))]);
                rename.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "Rename profile",
                ))]);
                export.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "Export profile",
                ))]);
                history.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "View profile history",
                ))]);
                delete.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "Delete profile",
                ))]);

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
        .placeholder_text(&gettext("Profile name"))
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
    let buttons = [gettext("Cancel"), action.to_owned()];
    let dialog = build_alert_dialog(title, detail, &buttons, 0);
    choose_alert(parent, dialog, move |response| {
        if response == Some(1) {
            confirm();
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
    let dialog = AlertDialog::builder()
        .message(title)
        .detail(detail)
        .build();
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

fn localized_dropdown(localized: &[String]) -> DropDown {
    let references = localized.iter().map(String::as_str).collect::<Vec<_>>();
    DropDown::from_strings(&references)
}

fn set_dropdown_value(dropdown: &DropDown, values: &[&str], value: Option<&str>) {
    let index = values
        .iter()
        .position(|candidate| Some(*candidate) == value)
        .unwrap_or_default();
    dropdown.set_selected(u32::try_from(index).unwrap_or_default());
}

fn dropdown_value<'a>(dropdown: &DropDown, values: &'a [&'a str], fallback: &'a str) -> &'a str {
    values
        .get(usize::try_from(dropdown.selected()).unwrap_or_default())
        .copied()
        .unwrap_or(fallback)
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
        .title(&gettext("Export profile"))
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
        .title(&gettext("Import profile"))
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
                Ok(file) => match file.path().and_then(|path| fs::read_to_string(path).ok()) {
                    Some(archive) => archive,
                    None => {
                        status.set_text(&gettext("Could not read the selected profile file."));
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
            match manager
                .request(json!({"type": "preview-profile-import", "archive_json": archive}))
            {
                Ok(preview) => {
                    show_import_review(
                        &parent_for_callback,
                        &manager,
                        &list,
                        &status,
                        preview,
                        archive,
                    )
                }
                Err(error) => status.set_text(&error),
            }
        },
    );
}

fn show_import_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    preview: Value,
    archive: String,
) {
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
    let buttons = if existing_revision.is_some() {
        vec![
            gettext("Cancel"),
            gettext("Keep both"),
            gettext("Replace existing"),
        ]
    } else {
        vec![gettext("Cancel"), gettext("Import")]
    };
    let default_button = if existing_revision.is_some() { 0 } else { 1 };
    let dialog = build_alert_dialog(&heading, &detail, &buttons, default_button);
    let manager = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let parent_for_refresh = parent.clone();
    choose_alert(parent, dialog, move |response| {
        let resolution = match response {
            Some(1) if existing_revision.is_some() => {
                let nonce = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                Some(json!({"type": "keep-both", "new_id": format!("imported-{nonce}")}))
            }
            Some(2) if existing_revision.is_some() => existing_revision.map(|revision| {
                json!({"type": "replace-existing", "expected_revision": revision})
            }),
            Some(1) if existing_revision.is_none() => Some(json!({"type": "use-archive-id"})),
            _ => None,
        };
        if let Some(resolution) = resolution {
            match manager.request(json!({
                "type": "commit-profile-import",
                "archive_json": archive,
                "resolution": resolution
            })) {
                Ok(_) => {
                    status.set_text(&gettext("Profile import completed."));
                    refresh_profiles(&manager, &list, &status, &parent_for_refresh);
                }
                Err(error) => status.set_text(&error),
            }
        }
    });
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
            "Set appearance, accessibility, and update preferences for this manager installation.",
        ),
    );
    let appearance_labels = [gettext("System"), gettext("Light"), gettext("Dark")];
    let appearance = localized_dropdown(&appearance_labels);
    let scale = SpinButton::with_range(75.0, 200.0, 5.0);
    let high_contrast = CheckButton::with_label(&gettext("High contrast"));
    let reduced_motion = CheckButton::with_label(&gettext("Reduce motion"));
    let channel_labels = [gettext("Stable"), gettext("Nightly")];
    let update_channel = localized_dropdown(&channel_labels);
    let check_updates = CheckButton::with_label(&gettext("Check for updates at startup"));
    let automatic_download = CheckButton::with_label(&gettext("Download updates automatically"));
    let save = Button::with_label(&gettext("Save settings"));
    save.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Save manager settings",
    ))]);
    let status = Label::builder().wrap(true).xalign(0.0).build();

    match manager {
        Ok(manager) => match manager.request(json!({"type": "get-settings"})) {
            Ok(settings) => {
                set_dropdown_value(
                    &appearance,
                    &APPEARANCE_VALUES,
                    settings.get("appearance").and_then(Value::as_str),
                );
                scale.set_value(
                    settings
                        .get("ui_scale_percent")
                        .and_then(Value::as_u64)
                        .unwrap_or(100) as f64,
                );
                high_contrast.set_active(
                    settings
                        .get("high_contrast")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                );
                reduced_motion.set_active(
                    settings
                        .get("reduced_motion")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                );
                set_dropdown_value(
                    &update_channel,
                    &UPDATE_CHANNEL_VALUES,
                    settings.get("update_channel").and_then(Value::as_str),
                );
                check_updates.set_active(
                    settings
                        .get("check_for_updates_on_start")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                );
                automatic_download.set_active(
                    settings
                        .get("download_updates_automatically")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                );
                let shortcuts = settings
                    .get("shortcuts")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let locale = settings
                    .get("locale")
                    .and_then(Value::as_str)
                    .unwrap_or("system")
                    .to_owned();
                let appearance_for_save = appearance.clone();
                let scale_for_save = scale.clone();
                let contrast_for_save = high_contrast.clone();
                let motion_for_save = reduced_motion.clone();
                let channel_for_save = update_channel.clone();
                let check_for_save = check_updates.clone();
                let download_for_save = automatic_download.clone();
                let status_for_save = status.clone();
                save.connect_clicked(move |_| {
                    let settings = json!({
                        "schema_version": 1,
                        "appearance": dropdown_value(&appearance_for_save, &APPEARANCE_VALUES, "system"),
                        "ui_scale_percent": scale_for_save.value_as_int(),
                        "locale": locale,
                        "high_contrast": contrast_for_save.is_active(),
                        "reduced_motion": motion_for_save.is_active(),
                        "update_channel": dropdown_value(&channel_for_save, &UPDATE_CHANNEL_VALUES, "stable"),
                        "check_for_updates_on_start": check_for_save.is_active(),
                        "download_updates_automatically": download_for_save.is_active(),
                        "shortcuts": shortcuts
                    });
                    match manager.request(json!({"type": "save-settings", "settings": settings})) {
                        Ok(_) => status_for_save.set_text(&gettext("Settings saved.")),
                        Err(error) => status_for_save.set_text(&error),
                    }
                });
            }
            Err(error) => {
                status.set_text(&error);
                save.set_sensitive(false);
            }
        },
        Err(error) => {
            status.set_text(&error);
            save.set_sensitive(false);
        }
    }

    for (title, widget) in [
        (gettext("Color scheme"), appearance.upcast::<gtk::Widget>()),
        (gettext("UI scale (75–200%)"), scale.upcast::<gtk::Widget>()),
        (
            gettext("Accessibility"),
            high_contrast.upcast::<gtk::Widget>(),
        ),
        (String::new(), reduced_motion.upcast::<gtk::Widget>()),
        (
            gettext("Update channel"),
            update_channel.upcast::<gtk::Widget>(),
        ),
        (String::new(), check_updates.upcast::<gtk::Widget>()),
        (String::new(), automatic_download.upcast::<gtk::Widget>()),
    ] {
        if !title.is_empty() {
            content.append(&Label::builder().label(title).xalign(0.0).build());
        }
        content.append(&widget);
    }
    content.append(&save);
    content.append(&status);
    stack.add_titled(&content, Some("settings"), &gettext("Settings"));
}

fn add_activity_page(
    stack: &Stack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Activity & diagnostics"),
        gettext(
            "Review recent manager activity and preview redacted support data before saving it.",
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
    match manager {
        Ok(manager) => {
            let text_for_preview = text.clone();
            let status_for_preview = status.clone();
            let bundle_for_preview = Rc::clone(&bundle);
            preview_button.connect_clicked(move |_| {
                match manager.request(json!({"type": "preview-diagnostics"})) {
                    Ok(bundle) => match serde_json::to_string_pretty(&bundle) {
                        Ok(bundle) => {
                            text_for_preview.buffer().set_text(&bundle);
                            *bundle_for_preview.borrow_mut() = Some(bundle);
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
                    .title(&gettext("Save support bundle"))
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
    content.append(&Label::builder()
        .label(&gettext("Launch tracking, package operation history, and recovery actions are not connected yet."))
        .wrap(true)
        .xalign(0.0)
        .build());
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

fn localized_onboarding_status(value: &str) -> String {
    match value {
        "not-started" => gettext("Not started"),
        "in-progress" => gettext("In progress"),
        "skipped" => gettext("Skipped"),
        "complete" => gettext("Complete"),
        _ => gettext("Unknown"),
    }
}

fn localized_onboarding_step(value: &str) -> String {
    match value {
        "welcome" => gettext("Welcome"),
        "game-selection" => gettext("Game selection"),
        "compatibility" => gettext("Compatibility"),
        "profile-selection" => gettext("Profile selection"),
        "review" => gettext("Review"),
        "ready" => gettext("Ready"),
        _ => gettext("Unknown"),
    }
}
