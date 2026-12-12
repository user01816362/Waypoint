use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use adw::prelude::*;
use adw::{
    ApplicationWindow, Breakpoint, BreakpointCondition, ColorScheme, NavigationPage,
    NavigationSplitView, StyleManager, ViewStack, ViewSwitcherSidebar,
};
use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext, ngettext, textdomain};
use gtk::{
    AlertDialog, Box as GtkBox, Button, DropDown, Entry, FileDialog, Label, Orientation,
    ProgressBar, ScrolledWindow, Switch, TextView,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

mod catalogs;
mod configuration;
mod library;
mod local_packages;

const APP_ID: &str = "com.waypoint.manager";
const GETTEXT_DOMAIN: &str = "waypoint";
const MAX_PROFILE_ARCHIVE_BYTES: u64 = 8 * 1024 * 1024;
const NAVIGATION_SHORTCUT_ACTIONS: [(&str, &str); 6] = [
    ("open-library", "Library"),
    ("open-profiles", "Profiles"),
    ("open-mods", "Mods"),
    ("open-configuration", "Configuration"),
    ("open-activity", "Activity"),
    ("open-settings", "Settings"),
];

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

    let stack = ViewStack::builder().hexpand(true).vexpand(true).build();
    let sidebar = ViewSwitcherSidebar::builder()
        .stack(&stack)
        .mode(adw::SidebarMode::Sidebar)
        .vexpand(true)
        .build();

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&adw::HeaderBar::new());
    sidebar_toolbar.set_content(Some(&sidebar));
    let sidebar_page = NavigationPage::builder()
        .title("Waypoint")
        .tag("sections")
        .child(&sidebar_toolbar)
        .build();

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&adw::HeaderBar::new());
    content_toolbar.set_content(Some(&stack));
    let content_page = NavigationPage::builder()
        .title(gettext("Library"))
        .tag("content")
        .child(&content_toolbar)
        .build();

    let split_view = NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(180.0)
        .max_sidebar_width(280.0)
        .sidebar_width_fraction(0.23)
        .build();
    let narrow_layout = Breakpoint::new(
        BreakpointCondition::parse("max-width: 620sp")
            .expect("Waypoint's fixed responsive width condition is valid"),
    );
    narrow_layout.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    narrow_layout.add_setter(&sidebar, "mode", Some(&adw::SidebarMode::Page.to_value()));
    window.add_breakpoint(narrow_layout);

    let split_view_for_activation = split_view.clone();
    sidebar.connect_activated(move |_| split_view_for_activation.set_show_content(true));

    let split_view_for_navigation = split_view.clone();
    let stack_for_title = stack.clone();
    let content_page_for_title = content_page.clone();
    stack.connect_visible_child_name_notify(move |_| {
        synchronize_navigation_state(
            &stack_for_title,
            &content_page_for_title,
            &split_view_for_navigation,
        );
    });
    split_view.set_show_content(true);

    let manager = data_directory().and_then(ManagerClient::open);
    let navigation_enabled = Rc::new(Cell::new(true));
    library::add_library_page(&stack, manager.clone(), &window);
    add_onboarding_page(&stack, manager.clone(), &window);
    add_profiles_page(&stack, manager.clone(), &window);
    catalogs::add_catalogs_page(&stack, manager.clone(), &window);
    configuration::add_configuration_page(
        &stack,
        manager.clone(),
        &window,
        Rc::clone(&navigation_enabled),
    );
    add_activity_page(&stack, manager.clone(), &window);
    add_settings_page(&stack, manager.clone(), &window, application);
    register_navigation_actions(
        application,
        &window,
        &stack,
        &split_view,
        &navigation_enabled,
    );
    if let Ok(manager) = &manager {
        let manager = manager.clone();
        let application = application.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(manager.request(json!({"type": "get-settings"})));
        });
        gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
            match receiver.try_recv() {
                Ok(Ok(settings)) => update_navigation_accelerators(&application, &settings),
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    return gtk::glib::ControlFlow::Break;
                }
                Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            }
            gtk::glib::ControlFlow::Break
        });
    }
    // Onboarding is optional and resumable. Start on the Library consistently
    // with the other shells; Setup remains available from navigation.
    stack.set_visible_child_name("library");
    synchronize_navigation_state(&stack, &content_page, &split_view);

    window.set_content(Some(&split_view));
    window.present();
}

fn register_navigation_actions(
    application: &adw::Application,
    window: &ApplicationWindow,
    stack: &ViewStack,
    split_view: &NavigationSplitView,
    navigation_enabled: &Rc<Cell<bool>>,
) {
    for (action_name, page_name) in NAVIGATION_SHORTCUT_ACTIONS {
        let action = gtk::gio::SimpleAction::new(action_name, None);
        let stack = stack.clone();
        let split_view = split_view.clone();
        let navigation_enabled = Rc::clone(navigation_enabled);
        action.connect_activate(move |_, _| {
            if !navigation_enabled.get() {
                return;
            }
            stack.set_visible_child_name(page_name);
            split_view.set_show_content(true);
        });
        window.add_action(&action);
        application.set_accels_for_action(&format!("win.{action_name}"), &[]);
    }
}

fn update_navigation_accelerators(application: &adw::Application, settings: &Value) {
    let shortcuts = settings.get("shortcuts").and_then(Value::as_object);
    for (action_name, _) in NAVIGATION_SHORTCUT_ACTIONS {
        let accelerators = shortcuts
            .and_then(|shortcuts| shortcuts.get(action_name))
            .and_then(gtk_accelerator)
            .into_iter()
            .collect::<Vec<_>>();
        let references = accelerators.iter().map(String::as_str).collect::<Vec<_>>();
        application.set_accels_for_action(&format!("win.{action_name}"), &references);
    }
}

fn gtk_accelerator(value: &Value) -> Option<String> {
    let key = value.get("key")?.as_str()?;
    if key.len() != 1 || !key.as_bytes()[0].is_ascii_alphanumeric() {
        return None;
    }
    let modifiers = value.get("modifiers")?.as_array()?;
    let mut accelerator = String::new();
    for modifier in modifiers.iter().filter_map(Value::as_str) {
        accelerator.push_str(match modifier {
            "control" => "<Control>",
            "alt" => "<Alt>",
            "shift" => "<Shift>",
            "super" => "<Super>",
            _ => return None,
        });
    }
    accelerator.push_str(key);
    Some(accelerator)
}

fn navigation_shortcut_title(action: &str) -> String {
    match action {
        "open-library" => gettext("Library"),
        "open-profiles" => gettext("Profiles"),
        "open-mods" => gettext("Mods"),
        "open-configuration" => gettext("Configuration"),
        "open-activity" => gettext("Activity"),
        "open-settings" => gettext("Settings"),
        _ => action.to_owned(),
    }
}

fn shortcut_conflict(shortcuts: &Value) -> Option<(String, String)> {
    let shortcuts = shortcuts.as_object()?;
    let mut assigned = BTreeMap::<String, String>::new();
    for (action, shortcut) in shortcuts {
        let key = shortcut.get("key")?.as_str()?.to_ascii_lowercase();
        let mut modifiers = shortcut
            .get("modifiers")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        modifiers.sort_unstable();
        let signature = format!("{}:{key}", modifiers.join("+"));
        if let Some(previous) = assigned.insert(signature, action.clone()) {
            return Some((previous, action.clone()));
        }
    }
    None
}

fn shortcut_choice_index(shortcuts: &Value, action: &str) -> u32 {
    shortcuts
        .get(action)
        .and_then(|shortcut| shortcut.get("key"))
        .and_then(Value::as_str)
        .and_then(|key| key.parse::<u32>().ok())
        .filter(|key| (1..=9).contains(key))
        .unwrap_or(0)
}

fn shortcut_key(index: u32) -> Option<&'static str> {
    match index {
        1 => Some("1"),
        2 => Some("2"),
        3 => Some("3"),
        4 => Some("4"),
        5 => Some("5"),
        6 => Some("6"),
        7 => Some("7"),
        8 => Some("8"),
        9 => Some("9"),
        _ => None,
    }
}

fn navigation_shortcuts_with_choices(settings: &Value, choices: &[(String, DropDown)]) -> Value {
    let mut shortcuts = settings
        .get("shortcuts")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    for (action, dropdown) in choices {
        let key = shortcut_key(dropdown.selected());
        if let Some(key) = key {
            let mut shortcut = shortcuts
                .get(action)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(|| {
                    json!({"modifiers": ["control", "shift"]})
                        .as_object()
                        .cloned()
                        .unwrap_or_default()
                });
            shortcut.insert("key".to_owned(), Value::String(key.to_owned()));
            shortcuts.insert(action.to_string(), Value::Object(shortcut));
        } else {
            shortcuts.remove(action);
        }
    }
    Value::Object(shortcuts)
}

fn shortcut_hint(modifiers: &[String], key: &str) -> String {
    if key.is_empty() {
        return gettext("Off");
    }
    let labels = modifiers
        .iter()
        .map(|modifier| match modifier.as_str() {
            "control" => gettext("Ctrl"),
            "alt" => gettext("Alt"),
            "shift" => gettext("Shift"),
            "super" => gettext("Super"),
            _ => modifier.clone(),
        })
        .collect::<Vec<_>>();
    format!("{}{}", labels.join("+"), key.to_ascii_uppercase())
}

fn synchronize_navigation_state(
    stack: &ViewStack,
    content_page: &NavigationPage,
    split_view: &NavigationSplitView,
) {
    let section_title = match stack.visible_child_name().as_deref() {
        Some("setup") => gettext("Setup"),
        Some("profiles") => gettext("Profiles"),
        Some("mods") => gettext("Mods"),
        Some("configuration") => gettext("Configuration"),
        Some("activity") => gettext("Activity"),
        Some("settings") => gettext("Settings"),
        _ => gettext("Library"),
    };
    content_page.set_title(&section_title);

    if split_view.is_collapsed() {
        split_view.set_show_content(true);
    }
}

fn responsive_row() -> adw::WrapBox {
    adw::WrapBox::builder()
        .orientation(Orientation::Horizontal)
        .child_spacing(8)
        .line_spacing(8)
        .hexpand(true)
        .build()
}

fn add_onboarding_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Setup"),
        gettext("Review setup status and resume when game support becomes available."),
    );
    let explanation = Label::builder()
        .label(gettext(
            "Waypoint does not have a runtime-verified game integration in this release. Setup will not install files or claim a game is ready.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    let body = GtkBox::new(Orientation::Vertical, 12);
    let status = Label::builder().wrap(true).xalign(0.0).build();
    content.append(&explanation);
    content.append(&body);
    content.append(&status);

    match manager {
        Ok(manager) => refresh_onboarding(&manager, &body, &status, window, stack),
        Err(error) => status.set_text(&error),
    }
    stack.add_titled_with_icon(
        &content,
        Some("setup"),
        &gettext("Setup"),
        "preferences-system-symbolic",
    );
}

fn refresh_onboarding(
    manager: &ManagerClient,
    body: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    stack: &ViewStack,
) {
    while let Some(child) = body.first_child() {
        body.remove(&child);
    }
    body.set_sensitive(false);
    let manager = manager.clone();
    let manager_for_render = manager.clone();
    let body = body.clone();
    let status = status.clone();
    let parent = parent.clone();
    let stack = stack.clone();
    status.set_text(&gettext("Loading setup…"));
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let loaded: Result<_, String> = (|| {
            let record = manager.request(json!({"type": "get-onboarding"}))?;
            let status_code = record
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("not-started");
            let step_code = record
                .get("step")
                .and_then(Value::as_str)
                .unwrap_or("welcome");
            let profiles = if step_code == "profile-selection" && status_code == "in-progress" {
                Some(manager.request(json!({"type": "list-profiles"}))?)
            } else {
                None
            };
            let installations = if matches!(step_code, "game-selection" | "profile-selection")
                && status_code == "in-progress"
            {
                Some(manager.request(json!({"type": "list-game-installations"}))?)
            } else {
                None
            };
            Ok((record, profiles, installations))
        })();
        let _ = sender.send(loaded);
    });
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok((record, profiles, installations))) => {
                body.set_sensitive(true);
                render_onboarding(
                    &manager_for_render,
                    &body,
                    &status,
                    &parent,
                    &stack,
                    record,
                    profiles,
                    installations,
                );
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                body.set_sensitive(true);
                status.set_text(&interpolate(
                    gettext("Could not load setup information: {detail}"),
                    &[("detail", &error)],
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                body.set_sensitive(true);
                status.set_text(&gettext(
                    "Setup information stopped before returning a result.",
                ));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn render_onboarding(
    manager: &ManagerClient,
    body: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    stack: &ViewStack,
    record: Value,
    profiles: Option<Value>,
    installations: Option<Value>,
) {
    status.set_text("");
    let Some(record) = record.as_object() else {
        status.set_text(&gettext("The manager returned invalid setup status."));
        return;
    };
    let status_code = record
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("not-started");
    let step_code = record
        .get("step")
        .and_then(Value::as_str)
        .unwrap_or("welcome");
    let selected_installation_id = record
        .get("selected_installation_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let selected_profile = record
        .get("selected_profile")
        .and_then(Value::as_str)
        .unwrap_or("");
    let setup_reviewed = record
        .get("setup_reviewed")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let step_label = onboarding_step_label(step_code);
    let state_label = onboarding_status_label(status_code);
    let summary = Label::builder()
        .label(interpolate(
            gettext("Status: {status} · Current step: {step}"),
            &[("status", &state_label), ("step", &step_label)],
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    summary.add_css_class("title-3");
    body.append(&summary);

    let description = Label::builder()
        .label(onboarding_step_description(step_code))
        .wrap(true)
        .xalign(0.0)
        .build();
    body.append(&description);

    if !selected_installation_id.is_empty() {
        let selected_installation_name = installations
            .as_ref()
            .and_then(|response| response.get("installations"))
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.get("id").and_then(Value::as_str) == Some(selected_installation_id)
                })
            })
            .and_then(|row| row.get("display_name"))
            .and_then(Value::as_str)
            .unwrap_or(selected_installation_id);
        let selected_installation_text = interpolate(
            gettext(
                "Selected installation: {installation}. Game identity and mod support are not verified.",
            ),
            &[("installation", selected_installation_name)],
        );
        body.append(
            &Label::builder()
                .label(selected_installation_text)
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
    }
    if !selected_profile.is_empty() && step_code != "profile-selection" {
        body.append(
            &Label::builder()
                .label(interpolate(
                    gettext("Selected profile: {profile}"),
                    &[("profile", selected_profile)],
                ))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
    }

    let actions = responsive_row();
    if status_code == "not-started" || status_code == "skipped" || status_code == "in-progress" {
        let start_label = if status_code == "not-started" {
            gettext("Start setup")
        } else {
            gettext("Resume setup")
        };
        actions.append(&onboarding_command_button(
            manager,
            body,
            status,
            parent,
            stack,
            start_label,
            json!({"type": "begin-or-resume-onboarding"}),
        ));
        if status_code != "skipped" {
            actions.append(&onboarding_command_button(
                manager,
                body,
                status,
                parent,
                stack,
                gettext("Skip for now"),
                json!({"type": "skip-onboarding"}),
            ));
        }
    }

    if step_code == "profile-selection" && status_code == "in-progress" {
        if let Some(profiles) = profiles {
            let profiles = profiles.as_array().cloned().unwrap_or_default();
            let mut labels = vec![gettext("Choose a profile")];
            let mut profile_ids = Vec::new();
            let mut selected_index = 0;
            let expected_target = onboarding_target_for_installation(
                installations.as_ref(),
                selected_installation_id,
            );
            let expected_target_name = installations
                .as_ref()
                .and_then(|response| response.get("installations"))
                .and_then(Value::as_array)
                .and_then(|rows| {
                    rows.iter().find(|row| {
                        row.get("id").and_then(Value::as_str) == Some(selected_installation_id)
                    })
                })
                .and_then(|row| row.get("display_name"))
                .and_then(Value::as_str);
            let expected_target_label = expected_target.label(expected_target_name);
            body.append(
                &Label::builder()
                    .label(interpolate(
                        gettext("Profiles must match setup target: {target}"),
                        &[("target", &expected_target_label)],
                    ))
                    .wrap(true)
                    .xalign(0.0)
                    .build(),
            );
            let total_profile_count = profiles.len();
            for profile in profiles {
                let (Some(id), Some(name)) = (
                    profile.get("id").and_then(Value::as_str),
                    profile.get("name").and_then(Value::as_str),
                ) else {
                    continue;
                };
                let profile_target = ProfileTargetUi::from_json(profile.get("target"));
                if profile_target != expected_target {
                    continue;
                }
                let profile_target_name =
                    profile.get("target_display_name").and_then(Value::as_str);
                let scope_label = profile_target.label(profile_target_name);
                profile_ids.push(id.to_owned());
                labels.push(interpolate(
                    gettext("{name} · {scope}"),
                    &[("name", name), ("scope", &scope_label)],
                ));
                if id == selected_profile {
                    selected_index = profile_ids.len() as u32;
                }
            }
            if profile_ids.is_empty() {
                body.append(
                    &Label::builder()
                        .label(if total_profile_count == 0 {
                            gettext("Create a profile before continuing setup.")
                        } else {
                            gettext("No profiles match this setup target. Create a profile for this installation or change an existing profile's scope.")
                        })
                        .wrap(true)
                        .xalign(0.0)
                        .build(),
                );
            } else {
                if profile_ids.len() < total_profile_count {
                    body.append(
                        &Label::builder()
                            .label(gettext(
                                "Profiles assigned to other installations are hidden here. Change a profile's scope in Profiles first.",
                            ))
                            .wrap(true)
                            .xalign(0.0)
                            .build(),
                    );
                }
                let options = labels.iter().map(String::as_str).collect::<Vec<_>>();
                let selector = DropDown::from_strings(&options);
                selector.set_selected(selected_index);
                selector.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "Setup profile",
                ))]);
                body.append(&selector);
                let save_profile = Button::with_label(&gettext("Use selected profile"));
                let manager_for_select = manager.clone();
                let body_for_select = body.clone();
                let status_for_select = status.clone();
                let parent_for_select = parent.clone();
                let stack_for_select = stack.clone();
                let save_profile_for_select = save_profile.clone();
                save_profile.connect_clicked(move |_| {
                    let index = selector.selected() as usize;
                    let Some(profile_id) = index
                        .checked_sub(1)
                        .and_then(|index| profile_ids.get(index))
                    else {
                        status_for_select.set_text(&gettext("Choose a profile first."));
                        return;
                    };
                    let button_for_completion = save_profile_for_select.clone();
                    let body_for_completion = body_for_select.clone();
                    let status_for_completion = status_for_select.clone();
                    let parent_for_completion = parent_for_select.clone();
                    let stack_for_completion = stack_for_select.clone();
                    let manager_for_request = manager_for_select.clone();
                    let manager_for_completion = manager_for_select.clone();
                    button_for_completion.set_sensitive(false);
                    library::submit_command(
                        &manager_for_request,
                        json!({
                            "type": "choose-onboarding-profile",
                            "profile_id": profile_id
                        }),
                        &status_for_select,
                        gettext("Saving setup profile…"),
                        move |result| match result {
                            Ok(_) => refresh_onboarding(
                                &manager_for_completion,
                                &body_for_completion,
                                &status_for_completion,
                                &parent_for_completion,
                                &stack_for_completion,
                            ),
                            Err(error) => {
                                button_for_completion.set_sensitive(true);
                                status_for_completion.set_text(&interpolate(
                                    gettext("Could not select setup profile: {detail}"),
                                    &[("detail", &error)],
                                ));
                            }
                        },
                    );
                });
                body.append(&save_profile);
            }
        }
    }

    let reset = Button::with_label(&gettext("Reset setup"));
    let manager_for_reset = manager.clone();
    let body_for_reset = body.clone();
    let status_for_reset = status.clone();
    let parent_for_reset = parent.clone();
    let stack_for_reset = stack.clone();
    reset.connect_clicked(move |_| {
        let manager = manager_for_reset.clone();
        let body = body_for_reset.clone();
        let status = status_for_reset.clone();
        let parent = parent_for_reset.clone();
        let stack = stack_for_reset.clone();
        confirm_action(
            &parent_for_reset,
            &gettext("Reset setup?"),
            &gettext(
                "This resets setup progress only. Profiles and game files are left untouched.",
            ),
            &gettext("Reset setup"),
            move || {
                let status_for_completion = status.clone();
                let manager_for_request = manager.clone();
                let manager_for_completion = manager.clone();
                library::submit_command(
                    &manager_for_request,
                    json!({"type": "reset-onboarding"}),
                    &status,
                    gettext("Resetting setup…"),
                    move |result| match result {
                        Ok(_) => refresh_onboarding(
                            &manager_for_completion,
                            &body,
                            &status_for_completion,
                            &parent,
                            &stack,
                        ),
                        Err(error) => status_for_completion.set_text(&interpolate(
                            gettext("Could not reset setup: {detail}"),
                            &[("detail", &error)],
                        )),
                    },
                );
            },
        );
    });
    actions.append(&reset);

    if step_code == "game-selection" && status_code == "in-progress" {
        if let Some(response) = installations {
            let installations = response
                .get("installations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut options = Vec::<(String, String)>::new();
            let mut known_installation_ids = std::collections::BTreeSet::new();
            for installation in installations {
                let (Some(installation_id), Some(display_name)) = (
                    installation.get("id").and_then(Value::as_str),
                    installation.get("display_name").and_then(Value::as_str),
                ) else {
                    continue;
                };
                if installation.get("present").and_then(Value::as_bool) != Some(true)
                    || !known_installation_ids.insert(installation_id.to_owned())
                {
                    continue;
                }
                options.push((installation_id.to_owned(), display_name.to_owned()));
            }

            if options.is_empty() {
                body.append(
                    &Label::builder()
                        .label(gettext("No present installations are available. Add a folder or scan an available source in the Library. Compatibility remains unverified."))
                        .wrap(true)
                        .xalign(0.0)
                        .build(),
                );
                let library = Button::with_label(&gettext("Open Library"));
                let stack_for_library = stack.clone();
                library.connect_clicked(move |_| {
                    stack_for_library.set_visible_child_name("library");
                });
                actions.append(&library);
            } else {
                let mut labels = vec![gettext("Choose an installation")];
                let mut installation_ids = Vec::with_capacity(options.len());
                let mut selected_index = 0;
                for (installation_id, display_name) in options {
                    installation_ids.push(installation_id.clone());
                    labels.push(display_name);
                    if installation_id == selected_installation_id {
                        selected_index = installation_ids.len() as u32;
                    }
                }
                let labels = labels.iter().map(String::as_str).collect::<Vec<_>>();
                let selector = DropDown::from_strings(&labels);
                selector.set_selected(selected_index);
                selector.update_property(&[gtk::accessible::Property::Label(&gettext(
                    "Setup installation",
                ))]);
                body.append(&selector);
                let choose_installation = Button::with_label(&gettext("Use selected installation"));
                let manager_for_select = manager.clone();
                let body_for_select = body.clone();
                let status_for_select = status.clone();
                let parent_for_select = parent.clone();
                let stack_for_select = stack.clone();
                let choose_installation_for_select = choose_installation.clone();
                choose_installation.connect_clicked(move |_| {
                    let Some(installation_id) = selector
                        .selected()
                        .checked_sub(1)
                        .and_then(|index| installation_ids.get(index as usize))
                    else {
                        status_for_select.set_text(&gettext("Choose an installation first."));
                        return;
                    };
                    let button_for_completion = choose_installation_for_select.clone();
                    let body_for_completion = body_for_select.clone();
                    let status_for_completion = status_for_select.clone();
                    let parent_for_completion = parent_for_select.clone();
                    let stack_for_completion = stack_for_select.clone();
                    let manager_for_request = manager_for_select.clone();
                    let manager_for_completion = manager_for_select.clone();
                    button_for_completion.set_sensitive(false);
                    library::submit_command(
                        &manager_for_request,
                        json!({
                            "type": "choose-onboarding-installation",
                            "installation_id": installation_id
                        }),
                        &status_for_select,
                        gettext("Saving setup installation…"),
                        move |result| match result {
                            Ok(_) => refresh_onboarding(
                                &manager_for_completion,
                                &body_for_completion,
                                &status_for_completion,
                                &parent_for_completion,
                                &stack_for_completion,
                            ),
                            Err(error) => {
                                button_for_completion.set_sensitive(true);
                                status_for_completion.set_text(&interpolate(
                                    gettext("Could not select setup installation: {detail}"),
                                    &[("detail", &error)],
                                ));
                            }
                        },
                    );
                });
                body.append(&choose_installation);
            }
        }
    }

    if matches!(
        step_code,
        "game-selection" | "compatibility" | "profile-selection"
    ) {
        let profiles_button = Button::with_label(&gettext("Manage profiles"));
        let stack_for_profiles = stack.clone();
        profiles_button.connect_clicked(move |_| {
            stack_for_profiles.set_visible_child_name("profiles");
        });
        actions.append(&profiles_button);
    }

    if step_code == "review" && status_code == "in-progress" {
        body.append(
            &Label::builder()
                .label(gettext(
                    "No loader or game files will be changed. This release has no runtime-verified game route, so modded launch remains unavailable.",
                ))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        if !setup_reviewed {
            let review = onboarding_command_button(
                manager,
                body,
                status,
                parent,
                stack,
                gettext("Confirm review"),
                json!({"type": "mark-setup-reviewed"}),
            );
            actions.append(&review);
        } else {
            body.append(
                &Label::builder()
                    .label(gettext("Review confirmed. No game files were changed."))
                    .wrap(true)
                    .xalign(0.0)
                    .build(),
            );
        }
    }

    if step_code == "ready" && status_code == "in-progress" {
        body.append(
            &Label::builder()
                .label(gettext(
                    "Manager setup is complete. Game launch support is still unavailable until an exact game route passes runtime verification.",
                ))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
    }

    if step_code == "ready" && status_code == "complete" {
        body.append(
            &Label::builder()
                .label(gettext(
                    "Manager setup is complete. Modded launch remains unavailable because no game route has passed runtime verification.",
                ))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
    }

    if status_code == "in-progress"
        && ((step_code == "welcome")
            || (step_code == "compatibility")
            || (step_code == "profile-selection" && !selected_profile.is_empty())
            || (step_code == "review" && setup_reviewed)
            || step_code == "ready")
    {
        let label = if step_code == "ready" {
            gettext("Finish setup")
        } else {
            gettext("Continue")
        };
        actions.append(&onboarding_command_button(
            manager,
            body,
            status,
            parent,
            stack,
            label,
            json!({"type": "advance-onboarding"}),
        ));
    }

    let refresh = Button::with_label(&gettext("Refresh setup"));
    let manager_for_refresh = manager.clone();
    let body_for_refresh = body.clone();
    let status_for_refresh = status.clone();
    let parent_for_refresh = parent.clone();
    let stack_for_refresh = stack.clone();
    refresh.connect_clicked(move |_| {
        refresh_onboarding(
            &manager_for_refresh,
            &body_for_refresh,
            &status_for_refresh,
            &parent_for_refresh,
            &stack_for_refresh,
        );
    });
    actions.append(&refresh);

    body.append(&actions);
}

fn onboarding_command_button(
    manager: &ManagerClient,
    body: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    stack: &ViewStack,
    label: String,
    command: Value,
) -> Button {
    let button = Button::with_label(&label);
    let manager = manager.clone();
    let body = body.clone();
    let status = status.clone();
    let parent = parent.clone();
    let stack = stack.clone();
    let button_for_request = button.clone();
    button.connect_clicked(move |_| {
        let manager_for_request = manager.clone();
        let manager_for_refresh = manager.clone();
        let body_for_refresh = body.clone();
        let status_for_completion = status.clone();
        let parent_for_refresh = parent.clone();
        let stack_for_refresh = stack.clone();
        let button_for_completion = button_for_request.clone();
        button_for_completion.set_sensitive(false);
        library::submit_command(
            &manager_for_request,
            command.clone(),
            &status,
            gettext("Updating setup…"),
            move |result| match result {
                Ok(_) => refresh_onboarding(
                    &manager_for_refresh,
                    &body_for_refresh,
                    &status_for_completion,
                    &parent_for_refresh,
                    &stack_for_refresh,
                ),
                Err(error) => {
                    button_for_completion.set_sensitive(true);
                    status_for_completion.set_text(&interpolate(
                        gettext("Could not update setup: {detail}"),
                        &[("detail", &error)],
                    ));
                }
            },
        );
    });
    button
}

fn onboarding_status_label(status: &str) -> String {
    match status {
        "in-progress" => gettext("In progress"),
        "skipped" => gettext("Skipped for now"),
        "complete" => gettext("Manager setup complete"),
        _ => gettext("Not started"),
    }
}

fn onboarding_step_label(step: &str) -> String {
    match step {
        "game-selection" => gettext("Choose an installation"),
        "compatibility" => gettext("Verify game support"),
        "profile-selection" => gettext("Choose a profile"),
        "review" => gettext("Review changes"),
        "ready" => gettext("Finish setup"),
        _ => gettext("Welcome"),
    }
}

fn onboarding_step_description(step: &str) -> String {
    match step {
        "game-selection" => gettext(
            "Choose a present installation from the Library. This records a location; game identity and mod support remain unverified.",
        ),
        "compatibility" => gettext(
            "No exact game, operating system, runtime, and loader combination has passed runtime verification. Modded launch remains unavailable, but you can still finish manager setup.",
        ),
        "profile-selection" => gettext(
            "Choose a profile assigned to the installation selected in setup. Legacy profiles stay unassigned until you assign them explicitly.",
        ),
        "review" => gettext(
            "Review the current setup. No loader or game-file changes are available because no game route is runtime verified.",
        ),
        "ready" => gettext(
            "Manager setup is complete. This does not mean game launch is ready; no game route has passed runtime verification.",
        ),
        _ => gettext(
            "Waypoint keeps setup progress separate from profiles and game files. You can skip now and resume later.",
        ),
    }
}

fn valid_installation_id(value: &str) -> bool {
    let Some(digest) = value.strip_prefix("install-") else {
        return false;
    };
    digest.len() == 24
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Eq, PartialEq)]
enum ProfileTargetUi {
    Unassigned,
    Installation { installation_id: String },
    Game { game_id: String },
}

impl ProfileTargetUi {
    fn from_json(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::Unassigned;
        };
        match value.get("kind").and_then(Value::as_str) {
            Some("installation") => value
                .get("installation_id")
                .and_then(Value::as_str)
                .filter(|id| valid_installation_id(id))
                .map(|installation_id| Self::Installation {
                    installation_id: installation_id.to_owned(),
                })
                .unwrap_or(Self::Unassigned),
            Some("game") => value
                .get("game_id")
                .and_then(Value::as_str)
                .filter(|id| library::valid_game_id(id))
                .map(|game_id| Self::Game {
                    game_id: game_id.to_owned(),
                })
                .unwrap_or(Self::Unassigned),
            _ => Self::Unassigned,
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Self::Unassigned => json!({"kind": "unassigned"}),
            Self::Installation { installation_id } => json!({
                "kind": "installation",
                "installation_id": installation_id
            }),
            Self::Game { game_id } => json!({"kind": "game", "game_id": game_id}),
        }
    }

    fn label(&self, display_name: Option<&str>) -> String {
        match self {
            Self::Unassigned => gettext("Unassigned"),
            Self::Installation { installation_id } => {
                let name = display_name.unwrap_or(installation_id);
                interpolate(gettext("Installation: {name}"), &[("name", name)])
            }
            Self::Game { game_id } => {
                let name = display_name.unwrap_or(game_id);
                interpolate(gettext("Game: {name}"), &[("name", name)])
            }
        }
    }
}

fn onboarding_target_for_installation(
    installations: Option<&Value>,
    installation_id: &str,
) -> ProfileTargetUi {
    if installation_id.is_empty() {
        return ProfileTargetUi::Unassigned;
    }
    let selected = installations
        .and_then(|response| response.get("installations"))
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(installation_id))
        });
    if let Some(row) = selected {
        if row.get("identity_status").and_then(Value::as_str) == Some("game-validated") {
            if let Some(game_id) = row
                .get("game_id")
                .and_then(Value::as_str)
                .filter(|game_id| library::valid_game_id(game_id))
            {
                return ProfileTargetUi::Game {
                    game_id: game_id.to_owned(),
                };
            }
        }
    }
    ProfileTargetUi::Installation {
        installation_id: installation_id.to_owned(),
    }
}

fn add_profiles_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Profiles"),
        gettext(
            "Profiles keep enabled mods, versions, order, and configuration isolated. Each profile can be assigned to an installation or left unassigned.",
        ),
    );
    let status = Label::builder().wrap(true).xalign(0.0).build();
    let list = GtkBox::new(Orientation::Vertical, 8);
    let search = Entry::builder()
        .placeholder_text(gettext("Search profiles"))
        .build();
    search.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Search profiles",
    ))]);
    let list_for_search = list.clone();
    search.connect_changed(move |_| apply_profiles_filter(&list_for_search));
    let create = Button::with_label(&gettext("Create profile"));
    create.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Create a new profile",
    ))]);
    let import = Button::with_label(&gettext("Import profile"));
    let mut manager_for_initial_refresh = None;

    match manager {
        Ok(manager) => {
            manager_for_initial_refresh = Some(manager.clone());
            let manager_for_create = manager.clone();
            let list_for_create = list.clone();
            let status_for_create = status.clone();
            create.connect_clicked(move |button| {
                if !list_for_create.is_sensitive() {
                    status_for_create
                        .set_text(&gettext("A profile request is already in progress."));
                    return;
                }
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
                    move |name| {
                        submit_profile_change(
                            &manager,
                            json!({"type": "create-profile", "name": name}),
                            &list,
                            &status,
                            &window_for_submit,
                            gettext("Creating profile…"),
                        )
                    },
                );
            });
            let manager_for_import = manager.clone();
            let list_for_import = list.clone();
            let status_for_import = status.clone();
            let window_for_import = window.clone();
            import.connect_clicked(move |_| {
                if !list_for_import.is_sensitive() {
                    status_for_import
                        .set_text(&gettext("A profile request is already in progress."));
                    return;
                }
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
    content.append(&search);
    content.append(&status);
    let profile_list = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&list)
        .build();
    content.append(&profile_list);
    stack.add_titled_with_icon(
        &content,
        Some("profiles"),
        &gettext("Profiles"),
        "system-users-symbolic",
    );
    if let Some(manager) = manager_for_initial_refresh {
        refresh_profiles(&manager, &list, &status, window);
    }
}

fn set_profiles_page_busy(list: &GtkBox, busy: bool) {
    list.set_sensitive(!busy);
}

fn refresh_profiles(
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A profile request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let manager = manager.clone();
    let manager_for_completion = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let window = window.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-profiles"}),
        &status.clone(),
        gettext("Loading profiles…"),
        move |result| {
            set_profiles_page_busy(&list, false);
            let manager = manager_for_completion;
            match result {
                Ok(profiles)
                    if profiles
                        .as_array()
                        .is_some_and(|profiles| profiles.is_empty()) =>
                {
                    while let Some(child) = list.first_child() {
                        list.remove(&child);
                    }
                    window.set_title(Some(&gettext("Waypoint")));
                    status.set_text(&gettext("No profiles yet. Create one to begin."))
                }
                Ok(profiles) => {
                    let Some(profiles) = profiles.as_array() else {
                        status.set_text(&gettext("Manager returned an invalid profile list."));
                        return;
                    };
                    while let Some(child) = list.first_child() {
                        list.remove(&child);
                    }
                    window.set_title(Some(&gettext("Waypoint")));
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
                        let target = ProfileTargetUi::from_json(profile.get("target"));
                        let target_display_name =
                            profile.get("target_display_name").and_then(Value::as_str);
                        let target_label = target.label(target_display_name);
                        let active = if is_active {
                            gettext("active")
                        } else {
                            String::new()
                        };
                        let row = responsive_row();
                        let label = Label::builder()
                    .label(interpolate(
                        ngettext(
                            "{name} {active} · {target} · {enabled} enabled of {installed} mod · revision {revision}",
                            "{name} {active} · {target} · {enabled} enabled of {installed} mods · revision {revision}",
                            plural_count_u64(installed_count),
                        ),
                        &[
                            ("name", &name),
                            ("active", &active),
                            ("target", &target_label),
                            ("enabled", &enabled_count.to_string()),
                            ("installed", &installed_count.to_string()),
                            ("revision", &revision.to_string()),
                        ],
                    ))
                    .xalign(0.0)
                    .hexpand(true)
                    .build();
                        label.set_wrap(true);
                        if is_active {
                            row.append(&label);
                        } else {
                            let select = Button::builder().has_frame(false).hexpand(true).build();
                            select.set_child(Some(&label));
                            let select_accessible_name =
                                interpolate(gettext("Use profile: {name}"), &[("name", &name)]);
                            select.update_property(&[gtk::accessible::Property::Label(
                                &select_accessible_name,
                            )]);
                            let manager_for_select = manager.clone();
                            let list_for_select = list.clone();
                            let status_for_select = status.clone();
                            let window_for_select = window.clone();
                            let profile_id_for_select = id.clone();
                            select.connect_clicked(move |_| {
                        submit_profile_change(
                            &manager_for_select,
                            json!({"type": "select-profile", "profile_id": profile_id_for_select}),
                            &list_for_select,
                            &status_for_select,
                            &window_for_select,
                            gettext("Selecting profile…"),
                        );
                    });
                            row.append(&select);
                        }

                        let popover = gtk::Popover::new();
                        let actions = GtkBox::new(Orientation::Vertical, 4);
                        let duplicate = Button::with_label(&gettext("Duplicate"));
                        let assign_scope =
                            Button::with_label(&gettext("Move to selected installation…"));
                        let unassign_scope = Button::with_label(&gettext("Move to Unassigned…"));
                        let rename = Button::with_label(&gettext("Rename"));
                        let export = Button::with_label(&gettext("Export"));
                        let history = Button::with_label(&gettext("History"));
                        let sync = Button::with_label(&gettext("Sync with folder…"));
                        let delete = Button::with_label(&gettext("Delete"));
                        let duplicate_accessible_name =
                            interpolate(gettext("Duplicate profile: {name}"), &[("name", &name)]);
                        duplicate.update_property(&[gtk::accessible::Property::Label(
                            &duplicate_accessible_name,
                        )]);
                        let assign_scope_accessible_name = interpolate(
                            gettext("Move profile to the selected installation: {name}"),
                            &[("name", &name)],
                        );
                        assign_scope.update_property(&[gtk::accessible::Property::Label(
                            &assign_scope_accessible_name,
                        )]);
                        let unassign_scope_accessible_name = interpolate(
                            gettext("Move profile to Unassigned: {name}"),
                            &[("name", &name)],
                        );
                        unassign_scope.update_property(&[gtk::accessible::Property::Label(
                            &unassign_scope_accessible_name,
                        )]);
                        let rename_accessible_name =
                            interpolate(gettext("Rename profile: {name}"), &[("name", &name)]);
                        rename.update_property(&[gtk::accessible::Property::Label(
                            &rename_accessible_name,
                        )]);
                        let export_accessible_name =
                            interpolate(gettext("Export profile: {name}"), &[("name", &name)]);
                        export.update_property(&[gtk::accessible::Property::Label(
                            &export_accessible_name,
                        )]);
                        let history_accessible_name = interpolate(
                            gettext("View profile history: {name}"),
                            &[("name", &name)],
                        );
                        history.update_property(&[gtk::accessible::Property::Label(
                            &history_accessible_name,
                        )]);
                        let sync_accessible_name = interpolate(
                            gettext("Sync profile with folder: {name}"),
                            &[("name", &name)],
                        );
                        sync.update_property(&[gtk::accessible::Property::Label(
                            &sync_accessible_name,
                        )]);
                        let delete_accessible_name =
                            interpolate(gettext("Delete profile: {name}"), &[("name", &name)]);
                        delete.update_property(&[gtk::accessible::Property::Label(
                            &delete_accessible_name,
                        )]);

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let manager_for_duplicate = manager.clone();
                        let list_for_duplicate = list.clone();
                        let status_for_duplicate = status.clone();
                        let window_for_duplicate = window.clone();
                        let popover_for_duplicate = popover.clone();
                        duplicate.connect_clicked(move |_| {
                    popover_for_duplicate.popdown();
                    let manager = manager_for_duplicate.clone();
                    let list = list_for_duplicate.clone();
                    let status = status_for_duplicate.clone();
                    let window = window_for_duplicate.clone();
                    let source_id = profile_id.clone();
                    ask_profile_name(&window_for_duplicate, &gettext("Duplicate profile"), &interpolate(gettext("{name} Copy"), &[("name", &profile_name)]), &gettext("Duplicate"), move |new_name| {
                        submit_profile_change(
                            &manager,
                            json!({"type": "clone-profile", "source_id": source_id, "name": new_name}),
                            &list,
                            &status,
                            &window,
                            gettext("Duplicating profile…"),
                        );
                    });
                });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let current_target = target.clone();
                        let current_target_display_name = target_display_name.map(str::to_owned);
                        let manager_for_assign = manager.clone();
                        let list_for_assign = list.clone();
                        let status_for_assign = status.clone();
                        let window_for_assign = window.clone();
                        let popover_for_assign = popover.clone();
                        assign_scope.connect_clicked(move |_| {
                            popover_for_assign.popdown();
                            change_profile_scope(
                                &window_for_assign,
                                &manager_for_assign,
                                &profile_id,
                                &profile_name,
                                revision,
                                &current_target,
                                current_target_display_name.as_deref(),
                                &list_for_assign,
                                &status_for_assign,
                            );
                        });

                        if !matches!(&target, ProfileTargetUi::Unassigned) {
                            let profile_id = id.clone();
                            let profile_name = name.clone();
                            let current_target = target.clone();
                            let current_target_display_name =
                                target_display_name.map(str::to_owned);
                            let manager_for_unassign = manager.clone();
                            let list_for_unassign = list.clone();
                            let status_for_unassign = status.clone();
                            let window_for_unassign = window.clone();
                            let popover_for_unassign = popover.clone();
                            unassign_scope.connect_clicked(move |_| {
                                popover_for_unassign.popdown();
                                confirm_profile_scope_change(
                                    &window_for_unassign,
                                    &manager_for_unassign,
                                    &profile_id,
                                    &profile_name,
                                    revision,
                                    &current_target,
                                    current_target_display_name.as_deref(),
                                    ProfileTargetUi::Unassigned,
                                    None,
                                    &list_for_unassign,
                                    &status_for_unassign,
                                );
                            });
                        }

                        let profile_id = id.clone();
                        let manager_for_rename = manager.clone();
                        let list_for_rename = list.clone();
                        let status_for_rename = status.clone();
                        let window_for_rename = window.clone();
                        let popover_for_rename = popover.clone();
                        let old_name = name.clone();
                        rename.connect_clicked(move |_| {
                    popover_for_rename.popdown();
                    let manager = manager_for_rename.clone();
                    let list = list_for_rename.clone();
                    let status = status_for_rename.clone();
                    let window = window_for_rename.clone();
                    let id = profile_id.clone();
                    ask_profile_name(&window_for_rename, &gettext("Rename profile"), &old_name, &gettext("Save"), move |new_name| {
                        submit_profile_change(
                            &manager,
                            json!({"type": "rename-profile", "profile_id": id, "name": new_name, "expected_revision": revision}),
                            &list,
                            &status,
                            &window,
                            gettext("Saving profile name…"),
                        );
                    });
                });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let export_zip = Button::with_label(&gettext("Export portable ZIP…"));
                        let bundle_manager = manager.clone();
                        let bundle_parent = window.clone();
                        let bundle_status = status.clone();
                        let bundle_profile = profile_id.clone();
                        let bundle_popover = popover.clone();
                        export_zip.connect_clicked(move |_| {
                            bundle_popover.popdown();
                            choose_bundle_packages(
                                &bundle_parent,
                                &bundle_manager,
                                &bundle_profile,
                                revision,
                                &bundle_status,
                            );
                        });
                        let manager_for_export = manager.clone();
                        let status_for_export = status.clone();
                        let window_for_export = window.clone();
                        let popover_for_export = popover.clone();
                        export.connect_clicked(move |_| {
                            popover_for_export.popdown();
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
                        let list_for_history = list.clone();
                        let popover_for_history = popover.clone();
                        history.connect_clicked(move |_| {
                            popover_for_history.popdown();
                            show_profile_history(
                                &window_for_history,
                                &manager_for_history,
                                &list_for_history,
                                &profile_id,
                                &profile_name,
                                revision,
                                &status_for_history,
                            );
                        });

                        let profile_id = id.clone();
                        let manager_for_sync = manager.clone();
                        let list_for_sync = list.clone();
                        let status_for_sync = status.clone();
                        let window_for_sync = window.clone();
                        let popover_for_sync = popover.clone();
                        let sync_for_callback = sync.clone();
                        sync.connect_clicked(move |_| {
                            popover_for_sync.popdown();
                            choose_profile_sync_folder(
                                &window_for_sync,
                                &manager_for_sync,
                                &profile_id,
                                &sync_for_callback,
                                &list_for_sync,
                                &status_for_sync,
                            );
                        });

                        let profile_id = id.clone();
                        let profile_name = name.clone();
                        let manager_for_delete = manager.clone();
                        let list_for_delete = list.clone();
                        let status_for_delete = status.clone();
                        let window_for_delete = window.clone();
                        let popover_for_delete = popover.clone();
                        delete.connect_clicked(move |_| {
                    popover_for_delete.popdown();
                    let manager = manager_for_delete.clone();
                    let list = list_for_delete.clone();
                    let status = status_for_delete.clone();
                    let window = window_for_delete.clone();
                    let id = profile_id.clone();
                    let confirmation_title = interpolate(gettext("Delete {name}?"), &[("name", &profile_name)]);
                    confirm_action(&window_for_delete, &confirmation_title, &gettext("This removes the profile from Waypoint. Export it first if you may need it later."), &gettext("Delete profile"), move || {
                        submit_profile_change(
                            &manager,
                            json!({"type": "delete-profile", "profile_id": id, "expected_revision": revision, "confirmed": true}),
                            &list,
                            &status,
                            &window,
                            gettext("Deleting profile…"),
                        );
                    });
                });

                        actions.append(&duplicate);
                        actions.append(&assign_scope);
                        if !matches!(&target, ProfileTargetUi::Unassigned) {
                            actions.append(&unassign_scope);
                        }
                        actions.append(&rename);
                        actions.append(&export);
                        actions.append(&export_zip);
                        actions.append(&history);
                        actions.append(&sync);
                        actions.append(&delete);
                        popover.set_child(Some(&actions));
                        let action_menu = gtk::MenuButton::new();
                        action_menu.set_child(Some(&Label::new(Some("⋯"))));
                        let action_menu_accessible_name =
                            interpolate(gettext("Actions for {name}"), &[("name", &name)]);
                        action_menu.update_property(&[gtk::accessible::Property::Label(
                            &action_menu_accessible_name,
                        )]);
                        action_menu.set_tooltip_text(Some(&action_menu_accessible_name));
                        action_menu.set_popover(Some(&popover));
                        row.append(&action_menu);
                        row.set_tooltip_text(Some(&name));
                        row.add_css_class("card");
                        row.set_margin_top(3);
                        row.set_margin_bottom(3);
                        list.append(&row);
                    }
                    let no_results = Label::builder()
                        .label(gettext(
                            "No profiles match this search. Clear the search to see all profiles.",
                        ))
                        .xalign(0.0)
                        .wrap(true)
                        .build();
                    no_results.set_visible(false);
                    list.append(&no_results);
                    apply_profiles_filter(&list);
                }
                Err(error) => status.set_text(&error),
            }
        },
    );
}

fn apply_profiles_filter(list: &GtkBox) {
    let query = list
        .parent()
        .and_then(|scrolled| scrolled.parent())
        .and_then(|content| content.downcast::<GtkBox>().ok())
        .and_then(|content| {
            let mut child = content.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                if let Ok(entry) = widget.downcast::<Entry>() {
                    return Some(entry.text().to_string());
                }
            }
            None
        })
        .unwrap_or_default()
        .trim()
        .to_lowercase();

    let mut visible_count = 0_usize;
    let mut child = list.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        if let Ok(row) = widget.clone().downcast::<GtkBox>() {
            let name = widget.tooltip_text().unwrap_or_default().to_string();
            let matches = query.is_empty() || name.to_lowercase().contains(&query);
            row.set_visible(matches);
            if matches {
                visible_count += 1;
            }
        } else if let Ok(message) = widget.downcast::<Label>() {
            message.set_visible(!query.is_empty() && visible_count == 0);
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn change_profile_scope(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    revision: u64,
    current_target: &ProfileTargetUi,
    current_target_display_name: Option<&str>,
    list: &GtkBox,
    status: &Label,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A profile request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let current_target = current_target.clone();
    let current_target_display_name = current_target_display_name.map(str::to_owned);
    let manager_for_completion = manager.clone();
    let manager = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let status = status.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-game-installations"}),
        &status.clone(),
        gettext("Checking the selected installation…"),
        move |result| {
            set_profiles_page_busy(&list, false);
            let response = match result {
                Ok(response) => response,
                Err(error) => {
                    status.set_text(&error);
                    return;
                }
            };
            let Some(installations) = response.get("installations").and_then(Value::as_array)
            else {
                status.set_text(&gettext("Manager returned invalid installation data."));
                return;
            };
            let mut selected = None;
            for installation in installations {
                if installation
                    .get("is_selected")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    if selected.is_some()
                        || installation.get("present").and_then(Value::as_bool) != Some(true)
                    {
                        status.set_text(&gettext(
                            "The selected installation is missing or ambiguous; choose one in Library first.",
                        ));
                        return;
                    }
                    let Some(id) = installation.get("id").and_then(Value::as_str) else {
                        status.set_text(&gettext("Manager returned invalid installation data."));
                        return;
                    };
                    let Some(name) = installation.get("display_name").and_then(Value::as_str)
                    else {
                        status.set_text(&gettext("Manager returned invalid installation data."));
                        return;
                    };
                    if !valid_installation_id(id) || name.trim().is_empty() {
                        status.set_text(&gettext("Manager returned invalid installation data."));
                        return;
                    }
                    let target = if installation.get("identity_status").and_then(Value::as_str)
                        == Some("game-validated")
                    {
                        installation
                            .get("game_id")
                            .and_then(Value::as_str)
                            .filter(|game_id| library::valid_game_id(game_id))
                            .map(|game_id| ProfileTargetUi::Game {
                                game_id: game_id.to_owned(),
                            })
                    } else {
                        None
                    }
                    .unwrap_or_else(|| ProfileTargetUi::Installation {
                        installation_id: id.to_owned(),
                    });
                    selected = Some((id.to_owned(), name.to_owned(), target));
                }
            }

            let Some((_installation_id, display_name, target)) = selected else {
                status.set_text(&gettext("Choose an installation first."));
                return;
            };
            confirm_profile_scope_change(
                &parent,
                &manager_for_completion,
                &profile_id,
                &profile_name,
                revision,
                &current_target,
                current_target_display_name.as_deref(),
                target,
                Some(&display_name),
                &list,
                &status,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn confirm_profile_scope_change(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    revision: u64,
    current_target: &ProfileTargetUi,
    current_target_display_name: Option<&str>,
    target: ProfileTargetUi,
    target_display_name: Option<&str>,
    list: &GtkBox,
    status: &Label,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A profile request is already in progress."));
        return;
    }
    if &target == current_target {
        status.set_text(&gettext("This profile already has the selected scope."));
        return;
    }

    let old_scope = current_target.label(current_target_display_name);
    let new_scope = target.label(target_display_name);
    let title = interpolate(
        gettext("Move {name} to {target}?"),
        &[("name", profile_name), ("target", &new_scope)],
    );
    let detail = interpolate(
        gettext(
            "This changes which installation owns the profile. Its data stays intact, and it is not copied. Move from {old_scope} to {new_scope}?",
        ),
        &[("old_scope", &old_scope), ("new_scope", &new_scope)],
    );
    let action = gettext("Move profile");
    let manager_for_submit = manager.clone();
    let list_for_submit = list.clone();
    let status_for_submit = status.clone();
    let parent_for_submit = parent.clone();
    let profile_id = profile_id.to_owned();
    confirm_action(parent, &title, &detail, &action, move || {
        submit_profile_change(
            &manager_for_submit,
            json!({
                "type": "set-profile-target",
                "profile_id": profile_id,
                "target": target.to_json(),
                "expected_revision": revision,
                "confirmed": true
            }),
            &list_for_submit,
            &status_for_submit,
            &parent_for_submit,
            gettext("Changing profile scope…"),
        );
    });
}

fn submit_profile_change(
    manager: &ManagerClient,
    command: Value,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
    pending_message: String,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A profile request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let manager_for_refresh = manager.clone();
    let list_for_refresh = list.clone();
    let status_for_completion = status.clone();
    let window_for_refresh = window.clone();
    library::submit_command(
        manager,
        command,
        status,
        pending_message,
        move |result| match result {
            Ok(_) => {
                set_profiles_page_busy(&list_for_refresh, false);
                refresh_profiles(
                    &manager_for_refresh,
                    &list_for_refresh,
                    &status_for_completion,
                    &window_for_refresh,
                );
            }
            Err(error) => {
                set_profiles_page_busy(&list_for_refresh, false);
                status_for_completion.set_text(&error);
            }
        },
    );
}

fn choose_profile_sync_folder(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    button: &Button,
    list: &GtkBox,
    status: &Label,
) {
    let dialog = FileDialog::builder()
        .title(gettext("Select a profile sync folder"))
        .build();
    let parent_for_dialog = parent.clone();
    let manager = manager.clone();
    let profile_id = profile_id.to_owned();
    let button = button.clone();
    let list = list.clone();
    let status = status.clone();
    let window = parent.clone();
    dialog.select_folder(
        Some(&parent_for_dialog),
        None::<&gtk::gio::Cancellable>,
        move |result| {
            let folder_path = match result {
                Ok(folder) => match folder.path() {
                    Some(path) => path,
                    None => {
                        status.set_text(&gettext(
                            "The selected sync location is not a local folder.",
                        ));
                        return;
                    }
                },
                Err(error) => {
                    status.set_text(&interpolate(
                        gettext("Profile sync folder selection canceled or failed: {detail}"),
                        &[("detail", &error.to_string())],
                    ));
                    return;
                }
            };
            let command = json!({
                "type": "sync-profile-folder",
                "profile_id": profile_id.clone(),
                "folder_path": folder_path.to_string_lossy()
            });
            start_profile_sync_request(
                &manager,
                command,
                profile_id,
                folder_path,
                false,
                &button,
                &list,
                &status,
                &window,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn start_profile_sync_request(
    manager: &ManagerClient,
    command: Value,
    profile_id: String,
    folder_path: PathBuf,
    resolving_conflict: bool,
    button: &Button,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
) {
    set_profiles_page_busy(list, true);
    status.set_text(&gettext(if resolving_conflict {
        "Applying the selected profile copy…"
    } else {
        "Synchronizing profile with the selected folder…"
    }));
    button.set_sensitive(false);

    let manager_for_worker = manager.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager_for_worker.request(command));
    });

    let manager = manager.clone();
    let button = button.clone();
    let list = list.clone();
    let status = status.clone();
    let window = window.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                set_profiles_page_busy(&list, false);
                button.set_sensitive(true);
                show_profile_sync_result(
                    &manager,
                    &response,
                    profile_id.clone(),
                    folder_path.clone(),
                    &button,
                    &list,
                    &status,
                    &window,
                );
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                set_profiles_page_busy(&list, false);
                button.set_sensitive(true);
                status.set_text(&interpolate(
                    gettext("Profile sync failed: {detail}"),
                    &[("detail", &error)],
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                set_profiles_page_busy(&list, false);
                button.set_sensitive(true);
                status.set_text(&gettext("Profile sync stopped before returning a result."));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn show_profile_sync_result(
    manager: &ManagerClient,
    response: &Value,
    profile_id: String,
    folder_path: PathBuf,
    button: &Button,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
) {
    let Some(sync) = response.get("sync") else {
        status.set_text(&gettext("Manager returned an invalid profile sync result."));
        return;
    };
    let Some(sync_status) = sync.get("status").and_then(Value::as_str) else {
        status.set_text(&gettext("Manager returned an invalid profile sync result."));
        return;
    };

    if sync_status == "conflict" {
        show_profile_sync_conflict(
            manager,
            sync,
            profile_id,
            folder_path,
            button,
            list,
            status,
            window,
        );
        return;
    }

    let revision = sync
        .get("shared_revision")
        .and_then(Value::as_u64)
        .map(|value| value.to_string())
        .unwrap_or_else(|| gettext("Unavailable"));
    let folder = folder_path.to_string_lossy().into_owned();
    let message = match sync_status {
        "published" => interpolate(
            gettext("Profile sent to {folder} at revision {revision}."),
            &[("folder", &folder), ("revision", &revision)],
        ),
        "pulled" => {
            let local_revision = sync
                .get("local_revision")
                .and_then(Value::as_u64)
                .map(|value| value.to_string())
                .unwrap_or_else(|| gettext("Unavailable"));
            interpolate(
                gettext(
                    "Profile updated from {folder} revision {revision}; local revision is {local_revision}.",
                ),
                &[
                    ("folder", &folder),
                    ("revision", &revision),
                    ("local_revision", &local_revision),
                ],
            )
        }
        "unchanged" => interpolate(
            gettext("Profile and {folder} already match at revision {revision}."),
            &[("folder", &folder), ("revision", &revision)],
        ),
        unknown => interpolate(
            gettext("Profile sync returned an unknown status: {status}"),
            &[("status", unknown)],
        ),
    };
    refresh_profiles(manager, list, status, window);
    status.set_text(&message);
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn show_profile_sync_conflict(
    manager: &ManagerClient,
    sync: &Value,
    profile_id: String,
    folder_path: PathBuf,
    button: &Button,
    list: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
) {
    let shared_revision = sync
        .get("shared_revision")
        .and_then(Value::as_u64)
        .map(|value| value.to_string())
        .unwrap_or_else(|| gettext("Unavailable"));
    let local_copy = sync
        .get("local_copy")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unavailable"));
    let shared_copy = sync
        .get("shared_copy")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unavailable"));
    let folder = folder_path.to_string_lossy().into_owned();
    let detail = interpolate(
        gettext(
            "The device profile and selected sync-folder copy at {folder} have diverged at shared revision {revision}. Waypoint saved both choices before resolving the conflict.\nDevice copy: {local_copy}\nSync-folder copy: {shared_copy}\nChoose which profile contents to keep. The device retains its own installation scope; installation IDs are not transferred between devices.",
        ),
        &[
            ("folder", &folder),
            ("revision", &shared_revision),
            ("local_copy", &local_copy),
            ("shared_copy", &shared_copy),
        ],
    );
    let buttons = [
        gettext("Cancel"),
        gettext("Use this device's profile"),
        gettext("Use the sync-folder profile"),
    ];
    let dialog = build_alert_dialog(&gettext("Profile sync conflict"), &detail, &buttons, 0);
    let manager = manager.clone();
    let button = button.clone();
    let list = list.clone();
    let status = status.clone();
    let window = window.clone();
    let folder_path_for_resolution = folder_path.clone();
    choose_alert(&window.clone(), dialog, move |choice| match choice {
        Some(1) | Some(2) => {
            let resolution = if choice == Some(1) {
                "use-local"
            } else {
                "use-shared"
            };
            let command = json!({
                "type": "resolve-profile-folder-sync",
                "profile_id": profile_id.clone(),
                "folder_path": folder_path_for_resolution.to_string_lossy(),
                "resolution": {"type": resolution}
            });
            start_profile_sync_request(
                &manager,
                command,
                profile_id,
                folder_path_for_resolution,
                true,
                &button,
                &list,
                &status,
                &window,
            );
        }
        _ => status.set_text(&gettext(
            "Conflict left unresolved. Both profile copies remain saved.",
        )),
    });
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
    let buttons = responsive_row();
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

fn choose_bundle_packages(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    id: &str,
    revision: u64,
    status: &Label,
) {
    let parent = parent.clone();
    let client = manager.clone();
    let profile_id = id.to_owned();
    let feedback = status.clone();
    library::submit_command(
        manager,
        json!({"type":"export-profile","profile_id":id}),
        status,
        gettext("Preparing profile export…"),
        move |result| {
            let document = match result {
                Ok(value) => value["archive_json"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok()),
                Err(error) => {
                    feedback.set_text(&error);
                    return;
                }
            };
            let Some(mods) = document
                .as_ref()
                .and_then(|v| v["profile"]["mods"].as_object())
            else {
                feedback.set_text(&gettext("Manager returned an invalid profile archive."));
                return;
            };
            let window = gtk::Window::builder()
                .transient_for(&parent)
                .modal(true)
                .title(gettext("Export portable ZIP…"))
                .default_width(420)
                .default_height(360)
                .build();
            let body = GtkBox::new(Orientation::Vertical, 12);
            body.append(
                &Label::builder()
                    .wrap(true)
                    .label(gettext(
                        "Select local packages to include. Save to a new ZIP file.",
                    ))
                    .build(),
            );
            let rows = GtkBox::new(Orientation::Vertical, 6);
            let mut choices = Vec::new();
            for (id, item) in mods {
                if item["source"]["kind"].as_str() == Some("local") {
                    let check = gtk::CheckButton::with_label(id);
                    rows.append(&check);
                    choices.push((id.clone(), check));
                }
            }
            body.append(&ScrolledWindow::builder().vexpand(true).child(&rows).build());
            let save = Button::with_label(&gettext("Export"));
            body.append(&save);
            window.set_child(Some(&body));
            window.present();
            let weak_window = window.downgrade();
            save.connect_clicked(move |_| {
                let Some(window) = weak_window.upgrade() else { return };
                let selected: Vec<_> = choices.iter().filter(|(_, c)| c.is_active()).map(|(id, _)| id.clone()).collect();
                let dialog = FileDialog::builder().initial_name("Waypoint.zip").build();
                let client = client.clone();
                let feedback = feedback.clone();
                let id = profile_id.clone();
                let close = window.clone();
                dialog.save(Some(&window), None::<&gtk::gio::Cancellable>, move |result| {
                    let Some(path) = result.ok().and_then(|file| file.path()) else { return };
                    close.close();
                    let finished = feedback.clone();
                    library::submit_command(&client, json!({"type":"export-profile-bundle",
                        "profile_id":id,"expected_revision":revision,"selected":selected,"archive_path":path}),
                        &feedback, gettext("Saving profile archive…"), move |result| match result {
                            Ok(_) => finished.set_text(&gettext("Portable profile saved.")),
                            Err(error) => finished.set_text(&error),
                        });
                });
            });
        },
    );
}

fn export_profile(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    status: &Label,
) {
    let manager = manager.clone();
    let parent = parent.clone();
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let status = status.clone();
    let status_for_dialog = status.clone();
    library::submit_command(
        &manager,
        json!({"type": "export-profile", "profile_id": profile_id}),
        &status,
        gettext("Preparing profile export…"),
        move |result| {
            let archive = match result {
                Ok(value) => value
                    .get("archive_json")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                Err(error) => {
                    status_for_dialog.set_text(&error);
                    return;
                }
            };
            let Some(archive) = archive else {
                status_for_dialog
                    .set_text(&gettext("Manager returned an invalid profile archive."));
                return;
            };
            let dialog = FileDialog::builder()
                .title(gettext("Export profile"))
                .build();
            dialog.set_initial_name(Some(&format!(
                "Waypoint-{}.json",
                profile_name.replace(' ', "-")
            )));
            let status = status_for_dialog.clone();
            dialog.save(
                Some(&parent),
                None::<&gtk::gio::Cancellable>,
                move |result| match result {
                    Ok(file) => match file.path() {
                        Some(path) => {
                            status.set_text(&gettext("Saving profile archive…"));
                            let (sender, receiver) = mpsc::channel();
                            thread::spawn(move || {
                                let result = write_user_file_atomically(&path, archive.as_bytes())
                                    .map_err(|error| error.to_string());
                                let _ = sender.send(result);
                            });
                            gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
                                match receiver.try_recv() {
                                    Ok(Ok(())) => {
                                        status.set_text(&gettext("Profile exported."));
                                        gtk::glib::ControlFlow::Break
                                    }
                                    Ok(Err(detail)) => {
                                        status.set_text(&interpolate(
                                            gettext("Could not save profile: {detail}"),
                                            &[("detail", &detail)],
                                        ));
                                        gtk::glib::ControlFlow::Break
                                    }
                                    Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                                    Err(TryRecvError::Disconnected) => {
                                        status.set_text(&gettext(
                                            "Profile archive writing stopped before completion.",
                                        ));
                                        gtk::glib::ControlFlow::Break
                                    }
                                }
                            });
                        }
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
        },
    );
}

fn import_profile(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A profile request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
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
            match result {
                Ok(file) => match file.path() {
                    Some(path) => {
                        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")) {
                            let client = manager.clone();
                            let feedback = status.clone();
                            library::submit_command(&manager, json!({"type":"preview-profile-bundle","archive_path":path}),
                                &status, gettext("Validating profile archive…"), move |result| match result {
                                    Ok(preview) => {
                                        let command = json!({"type":"import-profile-bundle","archive_path":path,
                                            "expected_sha256":preview["sha256"],"confirmed":true});
                                        render_import_review(&parent_for_callback, &client, &list, &feedback, command, preview);
                                    }
                                    Err(error) => {
                                        set_profiles_page_busy(&list, false);
                                        feedback.set_text(&error);
                                    }
                                });
                            return;
                        }
                        let (sender, receiver) = mpsc::channel();
                        thread::spawn(move || {
                            let _ = sender.send(read_profile_archive(&path));
                        });
                        status.set_text(&gettext("Reading profile archive…"));
                        let manager = manager.clone();
                        let list = list.clone();
                        let status_for_read = status.clone();
                        let parent = parent_for_callback.clone();
                        gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
                            match receiver.try_recv() {
                                Ok(Ok(archive)) => {
                                    show_import_review(
                                        &parent,
                                        &manager,
                                        &list,
                                        &status_for_read,
                                        archive,
                                    );
                                    gtk::glib::ControlFlow::Break
                                }
                                Ok(Err(error)) => {
                                    set_profiles_page_busy(&list, false);
                                    status_for_read.set_text(&error);
                                    gtk::glib::ControlFlow::Break
                                }
                                Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                                Err(TryRecvError::Disconnected) => {
                                    set_profiles_page_busy(&list, false);
                                    status_for_read.set_text(&gettext(
                                        "Profile archive reading stopped before returning a result.",
                                    ));
                                    gtk::glib::ControlFlow::Break
                                }
                            }
                        });
                    }
                    None => {
                        set_profiles_page_busy(&list, false);
                        status.set_text(&gettext("The selected profile file is not a local file."));
                    }
                },
                Err(error) => {
                    set_profiles_page_busy(&list, false);
                    status.set_text(&interpolate(
                        gettext("Profile import canceled or failed: {detail}"),
                        &[("detail", &error.to_string())],
                    ));
                }
            };

        },
    );
}

fn show_import_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    archive: String,
) {
    let manager = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let status = status.clone();
    let status_for_render = status.clone();
    let manager_for_render = manager.clone();
    let archive_for_render = archive.clone();
    library::submit_command(
        &manager,
        json!({
        "type": "preview-profile-import",
        "archive_json": archive
        }),
        &status,
        gettext("Validating profile archive…"),
        move |result| match result {
            Ok(preview) => render_import_review(
                &parent,
                &manager_for_render,
                &list,
                &status_for_render,
                json!({"type":"commit-profile-import","archive_json":archive_for_render}),
                preview,
            ),
            Err(error) => {
                set_profiles_page_busy(&list, false);
                status_for_render.set_text(&error);
            }
        },
    );
}

fn render_import_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    archive: Value,
    preview: Value,
) {
    set_profiles_page_busy(list, false);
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
    let target = preview
        .get("target")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({"kind": "unassigned"}));
    let source_target = ProfileTargetUi::from_json(preview.get("source_target"));
    let destination_target = ProfileTargetUi::from_json(Some(&target));
    let source_scope_name = preview
        .get("source_target_display_name")
        .and_then(Value::as_str);
    let destination_scope_name = preview.get("target_display_name").and_then(Value::as_str);
    let scope_changed = preview
        .get("scope_changed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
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

    let scope_label = if scope_changed {
        interpolate(
            gettext("Archive scope: {source}. Import destination: {target}."),
            &[
                ("source", &source_target.label(source_scope_name)),
                ("target", &destination_target.label(destination_scope_name)),
            ],
        )
    } else {
        interpolate(
            gettext("Import destination scope: {target}."),
            &[("target", &destination_target.label(destination_scope_name))],
        )
    };

    let summary = Label::builder()
        .label(detail)
        .wrap(true)
        .xalign(0.0)
        .build();
    let result_status = Label::builder().wrap(true).xalign(0.0).build();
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
    let raw = preview
        .get("archive_json")
        .or_else(|| archive.get("archive_json"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut formatted_archive = serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| raw.to_owned());
    if let Some(packages) = preview.get("packages") {
        let contents = json!({"packages":packages,"total_bytes":preview["total_bytes"]});
        formatted_archive = format!(
            "{}\n{}\n{}",
            gettext("Only import packages from a source you trust."),
            serde_json::to_string_pretty(&contents).unwrap_or_default(),
            formatted_archive
        );
    }
    archive_text.buffer().set_text(&formatted_archive);
    let archive_scroll = ScrolledWindow::builder()
        .min_content_height(320)
        .hexpand(true)
        .vexpand(true)
        .child(&archive_text)
        .build();
    let actions = responsive_row();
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
    let scope = Label::builder()
        .label(scope_label)
        .wrap(true)
        .xalign(0.0)
        .build();
    content.append(&scope);
    content.append(&instructions);
    content.append(&archive_heading);
    content.append(&archive_scroll);
    content.append(&result_status);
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
    let actions_for_import = actions.clone();
    let result_status_for_import = result_status.clone();
    let archive_for_import = archive.clone();
    let target_for_import = target.clone();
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
        commit_profile_import(
            &parent_for_import,
            &manager_for_import,
            &list_for_import,
            &status_for_import,
            &window_for_import,
            &actions_for_import,
            &result_status_for_import,
            archive_for_import.clone(),
            target_for_import.clone(),
            resolution,
        );
    });
    if let (Some(revision), Some(replace_action)) = (existing_revision, replace_action) {
        let manager_for_replace = manager.clone();
        let list_for_replace = list.clone();
        let status_for_replace = status.clone();
        let parent_for_replace = parent.clone();
        let actions_for_replace = actions.clone();
        let result_status_for_replace = result_status.clone();
        let archive_for_replace = archive.clone();
        let target_for_replace = target.clone();
        let profile_name = name.clone();
        let window_for_replace = window.clone();
        replace_action.connect_clicked(move |_| {
            let manager = manager_for_replace.clone();
            let list = list_for_replace.clone();
            let status = status_for_replace.clone();
            let archive = archive_for_replace.clone();
            let confirm_parent = parent_for_replace.clone();
            let commit_parent = parent_for_replace.clone();
            let window = window_for_replace.clone();
            let actions = actions_for_replace.clone();
            let result_status = result_status_for_replace.clone();
            let revision_text = revision.to_string();
            let confirmation = interpolate(
                gettext("Replace the existing profile at revision {revision} with this inspected archive?"),
                &[("revision", &revision_text)],
            );
            let target_for_replace = target_for_replace.clone();
            confirm_action_with_cancel(
                &confirm_parent,
                &interpolate(gettext("Replace {name}?"), &[("name", &profile_name)]),
                &confirmation,
                &gettext("Replace existing"),
                move || {
                    commit_profile_import(
                        &commit_parent,
                        &manager,
                        &list,
                        &status,
                        &window,
                        &actions,
                        &result_status,
                        archive,
                        target_for_replace.clone(),
                        json!({"type": "replace-existing", "expected_revision": revision}),
                    );
                },
                || {},
            );
        });
    }
    let window_for_cancel = window.clone();
    let list_for_cancel = list.clone();
    cancel.connect_clicked(move |_| {
        set_profiles_page_busy(&list_for_cancel, false);
        window_for_cancel.close();
    });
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

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn commit_profile_import(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    status: &Label,
    review_window: &gtk::Window,
    actions: &adw::WrapBox,
    result_status: &Label,
    mut archive: Value,
    target: Value,
    resolution: Value,
) {
    set_profiles_page_busy(list, true);
    let actions = actions.clone();
    actions.set_sensitive(false);
    let manager = manager.clone();
    let manager_for_completion = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let status = status.clone();
    let status_for_completion = status.clone();
    let review_window = review_window.clone();
    let result_status = result_status.clone();
    archive["resolution"] = resolution;
    archive["target"] = target;
    library::submit_command(
        &manager,
        archive,
        &status,
        gettext("Importing profile…"),
        move |result| match result {
            Ok(_) => {
                status_for_completion.set_text(&gettext("Profile import completed."));
                review_window.close();
                set_profiles_page_busy(&list, false);
                refresh_profiles(
                    &manager_for_completion,
                    &list,
                    &status_for_completion,
                    &parent,
                );
            }
            Err(error) => {
                set_profiles_page_busy(&list, false);
                actions.set_sensitive(true);
                let message = interpolate(
                    gettext("Profile import failed: {detail}"),
                    &[("detail", &error)],
                );
                result_status.set_text(&message);
                result_status.add_css_class("error");
                status_for_completion.set_text(&message);
            }
        },
    );
}

fn show_profile_history(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    profile_id: &str,
    profile_name: &str,
    current_revision: u64,
    status: &Label,
) {
    let manager = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let status = status.clone();
    let status_for_render = status.clone();
    let manager_for_render = manager.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-profile-history", "profile_id": profile_id}),
        &status,
        gettext("Loading profile history…"),
        move |result| match result {
            Ok(history) => render_profile_history(
                &parent,
                &manager_for_render,
                &list,
                &profile_id,
                &profile_name,
                current_revision,
                &status_for_render,
                history,
            ),
            Err(error) => status_for_render.set_text(&error),
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn render_profile_history(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &GtkBox,
    profile_id: &str,
    profile_name: &str,
    current_revision: u64,
    status: &Label,
    history: Value,
) {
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
        let row = responsive_row();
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
            let parent_for_restore = parent.clone();
            let list = list.clone();
            let restore_button = restore.clone();
            restore.connect_clicked(move |_| {
                let manager = manager.clone();
                let status = status.clone();
                let id = profile_id.clone();
                let history_window = window_for_restore.clone();
                let list = list.clone();
                let restore_button = restore_button.clone();
                let confirm_parent = parent_for_restore.clone();
                let parent_for_completion = parent_for_restore.clone();
                confirm_action(
                    &confirm_parent,
                    &gettext("Restore this revision?"),
                    &gettext("Waypoint saves the restored state as a new revision."),
                    &gettext("Restore"),
                    move || {
                        restore_button.set_sensitive(false);
                        set_profiles_page_busy(&list, true);
                        let button_for_completion = restore_button.clone();
                        let window_for_completion = history_window.clone();
                        let list_for_completion = list.clone();
                        let status_for_completion = status.clone();
                        let manager_for_completion = manager.clone();
                        let manager_for_request = manager.clone();
                        let parent_for_refresh = parent_for_completion.clone();
                        library::submit_command(
                            &manager_for_request,
                            json!({
                                "type": "restore-profile",
                                "profile_id": id,
                                "source_revision": revision,
                                "expected_current_revision": current_revision,
                                "confirmed": true
                            }),
                            &status,
                            gettext("Restoring profile revision…"),
                            move |result| match result {
                                Ok(_) => {
                                    status_for_completion.set_text(&gettext("Profile restored."));
                                    window_for_completion.close();
                                    set_profiles_page_busy(&list_for_completion, false);
                                    refresh_profiles(
                                        &manager_for_completion,
                                        &list_for_completion,
                                        &status_for_completion,
                                        &parent_for_refresh,
                                    );
                                }
                                Err(error) => {
                                    set_profiles_page_busy(&list_for_completion, false);
                                    button_for_completion.set_sensitive(true);
                                    status_for_completion.set_text(&error);
                                }
                            },
                        );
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

#[derive(Clone, Copy)]
enum AppUpdateRequestKind {
    Check {
        expected_channel: &'static str,
        allow_automatic_staging: bool,
    },
    Stage,
}

fn update_channel_index(channel: &str) -> u32 {
    match channel {
        "nightly" => 1,
        _ => 0,
    }
}

fn update_channel_name(selected: u32) -> &'static str {
    match selected {
        1 => "nightly",
        _ => "stable",
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn start_app_update_request(
    manager: &ManagerClient,
    command: Value,
    kind: AppUpdateRequestKind,
    current_update: Rc<RefCell<Option<Value>>>,
    saved_auto_download: Rc<RefCell<bool>>,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
) {
    let is_stage = matches!(kind, AppUpdateRequestKind::Stage);
    status.set_text(&gettext(if is_stage {
        "Downloading and verifying the selected package…"
    } else {
        "Checking the selected app update channel…"
    }));
    check_button.set_sensitive(false);
    stage_button.set_sensitive(false);
    progress.set_fraction(0.0);
    progress.set_visible(true);
    if !is_stage {
        *current_update.borrow_mut() = None;
        details.buffer().set_text("");
    }

    let manager_for_worker = manager.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager_for_worker.request(command));
    });

    let current_update = Rc::clone(&current_update);
    let manager_for_render = manager.clone();
    let check_button = check_button.clone();
    let stage_button = stage_button.clone();
    let progress = progress.clone();
    let status = status.clone();
    let details = details.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                progress.set_visible(false);
                progress.set_fraction(0.0);
                check_button.set_sensitive(true);
                match kind {
                    AppUpdateRequestKind::Check {
                        expected_channel,
                        allow_automatic_staging,
                    } => render_app_update_check(
                        &manager_for_render,
                        &response,
                        expected_channel,
                        allow_automatic_staging,
                        &current_update,
                        &saved_auto_download,
                        &check_button,
                        &stage_button,
                        &progress,
                        &status,
                        &details,
                    ),
                    AppUpdateRequestKind::Stage => render_staged_update(
                        &response,
                        &current_update,
                        &stage_button,
                        &status,
                        &details,
                    ),
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                progress.set_visible(false);
                progress.set_fraction(0.0);
                check_button.set_sensitive(true);
                stage_button.set_sensitive(current_update.borrow().is_some());
                status.set_text(&interpolate(
                    if is_stage {
                        gettext("Could not stage the app update: {detail}. Check for updates or retry.")
                    } else {
                        gettext("Could not check for app updates: {detail}. Check your connection or retry.")
                    },
                    &[("detail", &error)],
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => {
                progress.pulse();
                gtk::glib::ControlFlow::Continue
            }
            Err(TryRecvError::Disconnected) => {
                progress.set_visible(false);
                progress.set_fraction(0.0);
                check_button.set_sensitive(true);
                stage_button.set_sensitive(current_update.borrow().is_some());
                status.set_text(&gettext(
                    "The app update operation stopped before returning a result.",
                ));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn render_app_update_check(
    manager: &ManagerClient,
    response: &Value,
    expected_channel: &str,
    allow_automatic_staging: bool,
    current_update: &Rc<RefCell<Option<Value>>>,
    saved_auto_download: &Rc<RefCell<bool>>,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
) {
    match response.get("status").and_then(Value::as_str) {
        Some("up-to-date") => {
            let Some(channel) = response.get("channel").and_then(Value::as_str) else {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update service returned an unrecognized response. Check again or review diagnostics.",
                ));
                return;
            };
            if channel != expected_channel {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update service returned an unrecognized response. Check again or review diagnostics.",
                ));
                return;
            }
            *current_update.borrow_mut() = None;
            stage_button.set_sensitive(false);
            details.buffer().set_text("");
            status.set_text(&interpolate(
                gettext("Waypoint is up to date on the {channel} channel."),
                &[("channel", channel)],
            ));
        }
        Some("update-available") => {
            let Some(update) = response.get("update") else {
                status.set_text(&gettext(
                    "The update check returned incomplete release information. Check again before staging.",
                ));
                stage_button.set_sensitive(false);
                return;
            };
            let Some(channel) = update.get("channel").and_then(Value::as_str) else {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update details are incomplete. Staging is disabled; check again or review diagnostics.",
                ));
                return;
            };
            let has_complete_asset = update_has_complete_asset(update, expected_channel);
            if channel != expected_channel || !has_complete_asset {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update details are incomplete. Staging is disabled; check again or review diagnostics.",
                ));
                return;
            }
            let summary = format_available_update(update);
            *current_update.borrow_mut() = Some(update.clone());
            details.buffer().set_text(&summary);
            stage_button.set_sensitive(has_complete_asset);
            if has_complete_asset {
                if allow_automatic_staging && *saved_auto_download.borrow() {
                    let tag = update
                        .get("tag")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let expected_sha256 = update
                        .pointer("/asset/sha256")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let expected_size = update
                        .pointer("/asset/size_bytes")
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    status.set_text(&gettext(
                        "An update is available. Your saved automatic-download setting is enabled; Waypoint is staging and verifying the package.",
                    ));
                    start_app_update_request(
                        manager,
                        json!({
                            "type": "stage-app-update",
                            "expected_tag": tag,
                            "expected_sha256": expected_sha256,
                            "expected_size": expected_size,
                            "confirmed": true
                        }),
                        AppUpdateRequestKind::Stage,
                        Rc::clone(current_update),
                        Rc::clone(saved_auto_download),
                        check_button,
                        stage_button,
                        progress,
                        status,
                        details,
                    );
                } else if *saved_auto_download.borrow() {
                    status.set_text(&gettext(
                        "An update is available. Automatic staging is limited to startup checks; confirm to download from this manual check.",
                    ));
                } else {
                    status.set_text(&gettext(
                        "An update is available. Review its source, signature, and checksum before staging.",
                    ));
                }
            } else {
                status.set_text(&gettext(
                    "The update details are incomplete. Staging is disabled; check again or review diagnostics.",
                ));
            }
        }
        _ => {
            *current_update.borrow_mut() = None;
            stage_button.set_sensitive(false);
            details.buffer().set_text("");
            status.set_text(&gettext(
                "The update service returned an unrecognized response. Check again or review diagnostics.",
            ));
        }
    }
}

fn format_available_update(update: &Value) -> String {
    let unavailable = gettext("Unavailable");
    let unknown = gettext("Unknown");
    let tag = update
        .get("tag")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let version = update.get("version").and_then(Value::as_str).unwrap_or(tag);
    let channel = update
        .get("channel")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let published_at = update
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let source = update
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let asset = update.get("asset");
    let asset_name = asset
        .and_then(|asset| asset.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let download_url = asset
        .and_then(|asset| asset.get("download_url"))
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let size = asset
        .and_then(|asset| asset.get("size_bytes"))
        .and_then(Value::as_u64)
        .map(|size| format!("{size} B"))
        .unwrap_or_else(|| gettext("Unavailable"));
    let expected_sha256 = asset
        .and_then(|asset| asset.get("sha256"))
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let signature = asset
        .and_then(|asset| asset.get("signature_status"))
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let release_notes = update
        .get("release_notes")
        .and_then(Value::as_str)
        .filter(|notes| !notes.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("No release notes were provided."));

    interpolate(
        gettext(
            "Version: {version}\nRelease tag: {tag}\nChannel: {channel}\nPublished: {published_at}\nSource: {source}\nPackage: {asset_name}\nDownload URL: {download_url}\nPackage size: {size}\nExpected SHA-256: {sha256}\nPublisher signature: {signature}\n\nRelease notes\n{release_notes}",
        ),
        &[
            ("version", version),
            ("tag", tag),
            ("channel", channel),
            ("published_at", published_at),
            ("source", source),
            ("asset_name", asset_name),
            ("download_url", download_url),
            ("size", &size),
            ("sha256", expected_sha256),
            ("signature", signature),
            ("release_notes", &release_notes),
        ],
    )
}

fn trusted_github_release_url(value: &str) -> bool {
    let Some(authority_and_path) = value.strip_prefix("https://") else {
        return false;
    };
    let Some((authority, path)) = authority_and_path.split_once('/') else {
        return false;
    };
    authority == "github.com"
        && !path.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_graphic() && !matches!(character, '\\' | '#'))
}

fn update_has_complete_asset(update: &Value, expected_channel: &str) -> bool {
    let tag = update.get("tag").and_then(Value::as_str);
    let source = update.get("source").and_then(Value::as_str);
    let channel = update.get("channel").and_then(Value::as_str);
    let version = update.get("version");
    let published_at = update.get("published_at").and_then(Value::as_str);
    let release_notes = update.get("release_notes").and_then(Value::as_str);
    let asset_name = update.pointer("/asset/name").and_then(Value::as_str);
    let download_url = update
        .pointer("/asset/download_url")
        .and_then(Value::as_str);
    let size_bytes = update.pointer("/asset/size_bytes").and_then(Value::as_u64);
    let sha256 = update.pointer("/asset/sha256").and_then(Value::as_str);
    let signature_status = update
        .pointer("/asset/signature_status")
        .and_then(Value::as_str);

    let version_matches_channel = match expected_channel {
        "stable" => version.and_then(Value::as_str).is_some_and(|version| {
            !version.trim().is_empty()
                && version.len() <= 64
                && !version.chars().any(char::is_control)
        }),
        "nightly" => version.is_some_and(Value::is_null),
        _ => false,
    };
    let tag_matches_channel = tag.is_some_and(|tag| {
        tag.len() <= 64
            && !tag.is_empty()
            && !tag.chars().any(char::is_control)
            && !tag.contains('/')
            && !tag.contains('\\')
            && match expected_channel {
                "stable" => tag.starts_with('v'),
                "nightly" => tag.starts_with("nightly-"),
                _ => false,
            }
    });

    tag_matches_channel
        && channel == Some(expected_channel)
        && version_matches_channel
        && source == Some("GitHub Releases")
        && published_at.is_some_and(|value| !value.trim().is_empty() && value.len() <= 128)
        && release_notes.is_some_and(|value| value.len() <= 512 * 1024)
        && asset_name == Some("Waypoint-linux-x86_64.AppImage")
        && download_url.is_some_and(trusted_github_release_url)
        && size_bytes.is_some_and(|size| (1..=2 * 1024 * 1024 * 1024).contains(&size))
        && sha256.is_some_and(|digest| {
            digest.len() == 64
                && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                && digest.bytes().all(|byte| !byte.is_ascii_uppercase())
        })
        && signature_status == Some("unsigned")
}

fn render_staged_update(
    response: &Value,
    current_update: &Rc<RefCell<Option<Value>>>,
    stage_button: &Button,
    status: &Label,
    details: &TextView,
) {
    stage_button.set_sensitive(false);
    let path = response.get("path").and_then(Value::as_str);
    let tag = response.get("tag").and_then(Value::as_str);
    let size_bytes = response.get("size_bytes").and_then(Value::as_u64);
    let size = size_bytes.map(|size| format!("{size} B"));
    let sha256 = response.get("sha256").and_then(Value::as_str);
    let unknown = gettext("Unknown");
    let integrity = response
        .get("integrity_status")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let signature = response
        .get("signature_status")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let platform_target = response
        .get("platform_target")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let (Some(path), Some(tag), Some(size_bytes), Some(size), Some(sha256)) =
        (path, tag, size_bytes, size, sha256)
    else {
        status.set_text(&gettext(
            "The package was staged but the manager returned incomplete verification details. Do not open it; check again or review diagnostics.",
        ));
        return;
    };
    let expected_update = current_update.borrow().clone();
    let expected_tag = expected_update
        .as_ref()
        .and_then(|update| update.get("tag"))
        .and_then(Value::as_str);
    let expected_size = expected_update
        .as_ref()
        .and_then(|update| update.pointer("/asset/size_bytes"))
        .and_then(Value::as_u64);
    let expected_sha256 = expected_update
        .as_ref()
        .and_then(|update| update.pointer("/asset/sha256"))
        .and_then(Value::as_str);
    if path.trim().is_empty()
        || tag != expected_tag.unwrap_or_default()
        || size_bytes != expected_size.unwrap_or_default()
        || sha256 != expected_sha256.unwrap_or_default()
        || platform_target != "linux-x86_64"
        || signature != "unsigned"
    {
        status.set_text(&gettext(
            "The staged package details do not match the checked release or unsigned Linux target. Do not open it; check again or review diagnostics.",
        ));
        return;
    }
    if integrity != "sha256-verified" || sha256.trim().is_empty() {
        status.set_text(&gettext(
            "The staged package did not report verified SHA-256 integrity. Do not open it; check again or review diagnostics.",
        ));
        return;
    }

    let staged_details = interpolate(
        gettext(
            "Staged package: {path}\nRelease tag: {tag}\nPlatform target: {platform_target}\nPackage size: {size}\nVerified SHA-256: {sha256}\nIntegrity: {integrity}\nPublisher signature: {signature}\n\nWaypoint has not installed this update. Close Waypoint, then open the staged package manually.",
        ),
        &[
            ("path", path),
            ("tag", tag),
            ("platform_target", platform_target),
            ("size", &size),
            ("sha256", sha256),
            ("integrity", integrity),
            ("signature", signature),
        ],
    );
    let update_summary = current_update
        .borrow()
        .as_ref()
        .map(format_available_update)
        .unwrap_or_default();
    let complete_details = if update_summary.is_empty() {
        staged_details
    } else {
        format!("{update_summary}\n\n{staged_details}")
    };
    details.buffer().set_text(&complete_details);
    *current_update.borrow_mut() = None;
    status.set_text(&gettext(
        "Update package staged and SHA-256 verified. The running app was not changed.",
    ));
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn request_app_update_check(
    manager: &ManagerClient,
    update_channel: &DropDown,
    saved_channel: &Rc<RefCell<String>>,
    automatic_download_switch: &Switch,
    saved_auto_download: &Rc<RefCell<bool>>,
    current_update: Rc<RefCell<Option<Value>>>,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
    allow_automatic_staging: bool,
) {
    let selected_channel = update_channel_name(update_channel.selected());
    if selected_channel != saved_channel.borrow().as_str() {
        status.set_text(&gettext(
            "Save the selected update channel before checking for updates.",
        ));
        return;
    }
    if automatic_download_switch.is_active() != *saved_auto_download.borrow() {
        status.set_text(&gettext(
            "Save the automatic download preference before checking for updates.",
        ));
        return;
    }
    start_app_update_request(
        manager,
        json!({"type": "check-app-update"}),
        AppUpdateRequestKind::Check {
            expected_channel: selected_channel,
            allow_automatic_staging,
        },
        current_update,
        Rc::clone(saved_auto_download),
        check_button,
        stage_button,
        progress,
        status,
        details,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn confirm_app_update_stage(
    manager: &ManagerClient,
    update_channel: &DropDown,
    saved_channel: &Rc<RefCell<String>>,
    current_update: &Rc<RefCell<Option<Value>>>,
    saved_auto_download: &Rc<RefCell<bool>>,
    parent: &ApplicationWindow,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
) {
    let selected_channel = update_channel_name(update_channel.selected());
    if selected_channel != saved_channel.borrow().as_str() {
        status.set_text(&gettext(
            "Save the selected update channel before staging an update.",
        ));
        return;
    }
    let Some(update) = current_update.borrow().clone() else {
        status.set_text(&gettext("Check for app updates before staging a package."));
        return;
    };
    let Some(tag) = update.get("tag").and_then(Value::as_str).map(str::to_owned) else {
        status.set_text(&gettext(
            "The selected update has no release tag. Check again.",
        ));
        return;
    };
    let Some(expected_sha256) = update
        .pointer("/asset/sha256")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        status.set_text(&gettext(
            "The selected update has no SHA-256 checksum. Check again.",
        ));
        return;
    };
    let Some(expected_size) = update.pointer("/asset/size_bytes").and_then(Value::as_u64) else {
        status.set_text(&gettext(
            "The selected update has no valid size. Check again.",
        ));
        return;
    };
    if !update_has_complete_asset(&update, selected_channel) {
        stage_button.set_sensitive(false);
        status.set_text(&gettext(
            "The selected update details are incomplete or not marked unsigned. Check again before staging.",
        ));
        return;
    }
    let summary = format_available_update(&update);
    let confirmation = interpolate(
        gettext(
            "Download and verify this Waypoint package?\n\n{summary}\n\nWaypoint will stage this package only; it will not install it. The release is unsigned, so the operating system may show a trust warning. A matching SHA-256 confirms package bytes match release metadata but does not verify publisher identity.",
        ),
        &[("summary", &summary)],
    );
    let buttons = [gettext("Cancel"), gettext("Download and stage")];
    let dialog = build_alert_dialog(
        &gettext("Stage Waypoint update?"),
        &confirmation,
        &buttons,
        0,
    );
    let manager = manager.clone();
    let update = Rc::clone(current_update);
    let check_button = check_button.clone();
    let stage_button = stage_button.clone();
    let progress = progress.clone();
    let status = status.clone();
    let details = details.clone();
    let tag_for_request = tag.clone();
    let auto_download_for_request = Rc::clone(saved_auto_download);
    let channel_for_confirmation = update_channel.clone();
    let saved_channel_for_confirmation = Rc::clone(saved_channel);
    check_button.set_sensitive(false);
    stage_button.set_sensitive(false);
    choose_alert(parent, dialog, move |choice| {
        let selected_channel = update_channel_name(channel_for_confirmation.selected());
        if choice != Some(1) {
            check_button.set_sensitive(true);
            stage_button.set_sensitive(
                update
                    .borrow()
                    .as_ref()
                    .is_some_and(|update| update_has_complete_asset(update, selected_channel)),
            );
            status.set_text(&gettext(
                "App update staging canceled. No package was downloaded.",
            ));
            return;
        }
        let saved_channel = saved_channel_for_confirmation.borrow();
        let selected_tag = update
            .borrow()
            .as_ref()
            .and_then(|update| update.get("tag"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if selected_channel != saved_channel.as_str()
            || selected_tag.as_deref() != Some(tag_for_request.as_str())
        {
            check_button.set_sensitive(true);
            stage_button.set_sensitive(
                update
                    .borrow()
                    .as_ref()
                    .is_some_and(|update| update_has_complete_asset(update, selected_channel)),
            );
            status.set_text(&gettext(
                "The release selection changed while confirmation was open. Check again before staging.",
            ));
            return;
        }
        drop(saved_channel);
        start_app_update_request(
            &manager,
            json!({
                "type": "stage-app-update",
                "expected_tag": tag_for_request,
                "expected_sha256": expected_sha256,
                "expected_size": expected_size,
                "confirmed": true
            }),
            AppUpdateRequestKind::Stage,
            update,
            auto_download_for_request,
            &check_button,
            &stage_button,
            &progress,
            &status,
            &details,
        );
    });
}

fn add_settings_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    application: &adw::Application,
) {
    let content = page_content(
        gettext("Settings"),
        gettext("Choose how Waypoint looks and when it checks for app updates."),
    );

    let appearance_group = GtkBox::new(Orientation::Vertical, 10);
    appearance_group.add_css_class("card");
    appearance_group.set_margin_top(12);
    appearance_group.set_margin_bottom(12);
    appearance_group.set_margin_start(16);
    appearance_group.set_margin_end(16);

    let appearance_heading = Label::new(Some(&gettext("Appearance")));
    appearance_heading.add_css_class("heading");
    appearance_heading.set_xalign(0.0);
    appearance_group.append(&appearance_heading);

    let choices = [gettext("System"), gettext("Light"), gettext("Dark")];
    let choice_labels = choices.iter().map(String::as_str).collect::<Vec<_>>();
    let appearance = DropDown::from_strings(&choice_labels);
    appearance.update_property(&[gtk::accessible::Property::Label(&gettext("Color scheme"))]);
    appearance.set_hexpand(false);
    let appearance_row = GtkBox::new(Orientation::Horizontal, 16);
    let appearance_label = Label::new(Some(&gettext("Color scheme")));
    appearance_label.set_xalign(0.0);
    appearance_label.set_hexpand(true);
    appearance_row.append(&appearance_label);
    appearance_row.append(&appearance);
    appearance_group.append(&appearance_row);
    content.append(&appearance_group);

    let behavior_heading = Label::new(Some(&gettext("System behavior")));
    behavior_heading.add_css_class("heading");
    behavior_heading.set_xalign(0.0);
    content.append(&behavior_heading);
    let note = Label::builder()
        .label(gettext(
            "Text scaling, contrast, reduced motion, and keyboard accessibility follow the desktop environment. Waypoint does not override these system preferences. In-app language selection is not available yet. Waypoint stages verified update packages but does not install them.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    note.add_css_class("card");
    note.set_margin_start(4);
    note.set_margin_end(4);
    content.append(&note);

    let shortcuts_group = GtkBox::new(Orientation::Vertical, 10);
    shortcuts_group.add_css_class("card");
    shortcuts_group.set_margin_top(8);
    shortcuts_group.set_margin_bottom(8);
    shortcuts_group.set_margin_start(4);
    shortcuts_group.set_margin_end(4);
    let shortcuts_heading = Label::new(Some(&gettext("Navigation shortcuts")));
    shortcuts_heading.add_css_class("heading");
    shortcuts_heading.set_xalign(0.0);
    shortcuts_group.append(&shortcuts_heading);
    let shortcuts_description = Label::builder()
        .label(gettext(
            "Choose a number for each section. The shortcut uses Control+Shift; duplicate assignments are blocked.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    shortcuts_group.append(&shortcuts_description);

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
        let title = navigation_shortcut_title(action);
        control.update_property(&[gtk::accessible::Property::Label(&interpolate(
            gettext("{section} navigation shortcut"),
            &[("section", &title)],
        ))]);
        let row = GtkBox::new(Orientation::Horizontal, 12);
        let label = Label::new(Some(&title));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        row.append(&control);
        let hint = Label::new(Some(&shortcut_hint(
            &["control".to_owned(), "shift".to_owned()],
            "1",
        )));
        hint.add_css_class("dim-label");
        hint.set_xalign(1.0);
        row.append(&hint);
        shortcuts_group.append(&row);
        shortcut_controls.push((action.to_owned(), control));
        shortcut_hint_labels.push((action.to_owned(), hint));
    }
    let shortcut_status = Label::builder().wrap(true).xalign(0.0).build();
    shortcuts_group.append(&shortcut_status);
    let shortcut_status_for_controls = shortcut_status.clone();
    for (_, control) in &shortcut_controls {
        let controls_for_change = shortcut_controls.clone();
        let hints_for_change = shortcut_hint_labels.clone();
        let modifiers_for_change = Rc::clone(&shortcut_modifiers);
        let status_for_change = shortcut_status_for_controls.clone();
        control.connect_selected_notify(move |_| {
            let modifiers = modifiers_for_change.borrow();
            for (action, hint) in &hints_for_change {
                let key = controls_for_change
                    .iter()
                    .find(|(candidate, _)| candidate == action)
                    .and_then(|(_, control)| shortcut_key(control.selected()))
                    .unwrap_or("");
                let default_modifiers = vec!["control".to_owned(), "shift".to_owned()];
                hint.set_text(&shortcut_hint(
                    modifiers.get(action).unwrap_or(&default_modifiers),
                    key,
                ));
            }
            let mut assigned = BTreeMap::<String, String>::new();
            for (action, control) in &controls_for_change {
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
                    .unwrap_or_else(|| vec!["control".to_owned(), "shift".to_owned()]);
                assigned_modifiers.sort_unstable();
                let signature = format!("{}:{key}", assigned_modifiers.join("+"));
                if assigned.insert(signature, action.clone()).is_some() {
                    status_for_change.set_text(&gettext(
                        "Two navigation sections cannot share the same shortcut.",
                    ));
                    return;
                }
            }
            drop(modifiers);
            status_for_change.set_text("");
        });
    }
    content.append(&shortcuts_group);

    let update_group = GtkBox::new(Orientation::Vertical, 10);
    update_group.add_css_class("card");
    update_group.set_margin_top(8);
    update_group.set_margin_bottom(8);
    update_group.set_margin_start(4);
    update_group.set_margin_end(4);
    let update_heading = Label::new(Some(&gettext("Waypoint app updates")));
    update_heading.add_css_class("heading");
    update_heading.set_xalign(0.0);
    update_group.append(&update_heading);
    let update_description = Label::builder()
        .label(gettext(
            "Choose the stable or nightly release channel. A saved opt-in can stage an update found by the startup check; downloads from manual checks always require confirmation. Waypoint stages packages and never installs them.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    update_group.append(&update_description);

    let channels = [gettext("Stable"), gettext("Nightly")];
    let channel_labels = channels.iter().map(String::as_str).collect::<Vec<_>>();
    let update_channel = DropDown::from_strings(&channel_labels);
    update_channel.update_property(&[gtk::accessible::Property::Label(&gettext(
        "App update channel",
    ))]);
    let channel_row = GtkBox::new(Orientation::Horizontal, 12);
    let channel_label = Label::new(Some(&gettext("Update channel")));
    channel_label.set_xalign(0.0);
    channel_label.set_hexpand(true);
    channel_row.append(&channel_label);
    channel_row.append(&update_channel);
    update_group.append(&channel_row);

    let startup_switch = Switch::new();
    startup_switch.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Check for app updates on startup",
    ))]);
    let startup_row = GtkBox::new(Orientation::Horizontal, 12);
    let startup_label = Label::new(Some(&gettext("Check for app updates on startup")));
    startup_label.set_xalign(0.0);
    startup_label.set_hexpand(true);
    startup_row.append(&startup_label);
    startup_row.append(&startup_switch);
    update_group.append(&startup_row);

    let automatic_download_switch = Switch::new();
    automatic_download_switch.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Auto-update · Download and verify at startup",
    ))]);
    let automatic_download_row = GtkBox::new(Orientation::Horizontal, 12);
    let automatic_download_label = Label::new(Some(&gettext(
        "Auto-update · Download and verify at startup",
    )));
    automatic_download_label.set_xalign(0.0);
    automatic_download_label.set_hexpand(true);
    automatic_download_row.append(&automatic_download_label);
    automatic_download_row.append(&automatic_download_switch);
    update_group.append(&automatic_download_row);
    let automatic_download_note = Label::builder()
        .label(gettext(
            "When enabled with startup checks, an update found at startup is staged and verified. Manual downloads still require confirmation; Waypoint does not install or relaunch itself.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    update_group.append(&automatic_download_note);

    let update_actions = responsive_row();
    let check_update = Button::with_label(&gettext("Check for updates"));
    check_update.set_tooltip_text(Some(&gettext(
        "Check the saved release channel for a newer Waypoint package.",
    )));
    let stage_update = Button::with_label(&gettext("Download and stage…"));
    stage_update.add_css_class("suggested-action");
    stage_update.set_sensitive(false);
    update_actions.append(&check_update);
    update_actions.append(&stage_update);
    update_group.append(&update_actions);

    let update_status = Label::builder().wrap(true).xalign(0.0).build();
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
        .min_content_height(140)
        .child(&update_details)
        .build();
    details_scroll.set_size_request(-1, 220);
    update_group.append(&update_status);
    update_group.append(&update_progress);
    update_group.append(&details_scroll);
    content.append(&update_group);

    let save = Button::with_label(&gettext("Save settings"));
    save.add_css_class("suggested-action");
    let settings_status = Label::builder().wrap(true).xalign(0.0).build();
    let saved_update_channel = Rc::new(RefCell::new("stable".to_owned()));
    let saved_auto_download = Rc::new(RefCell::new(false));
    let current_update = Rc::new(RefCell::new(None::<Value>));
    let settings_snapshot = Rc::new(RefCell::new(None::<Value>));
    let mut check_on_start = false;

    match manager {
        Ok(manager) => {
            let settings_loaded = match manager.request(json!({"type": "get-settings"})) {
                Ok(settings) => {
                    *settings_snapshot.borrow_mut() = Some(settings.clone());
                    let selected = match settings.get("appearance").and_then(Value::as_str) {
                        Some("light") => 1,
                        Some("dark") => 2,
                        _ => 0,
                    };
                    appearance.set_selected(selected);
                    apply_appearance(selected);

                    let shortcuts = settings.get("shortcuts").cloned().unwrap_or(Value::Null);
                    for (action, control) in &shortcut_controls {
                        control.set_selected(shortcut_choice_index(&shortcuts, action));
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
                            .unwrap_or_else(|| vec!["control".to_owned(), "shift".to_owned()]);
                        shortcut_modifiers
                            .borrow_mut()
                            .insert(action.clone(), modifiers);
                    }
                    {
                        let modifiers = shortcut_modifiers.borrow();
                        for (action, hint) in &shortcut_hint_labels {
                            let key = shortcut_controls
                                .iter()
                                .find(|(candidate, _)| candidate == action)
                                .and_then(|(_, control)| shortcut_key(control.selected()))
                                .unwrap_or("");
                            let default_modifiers = vec!["control".to_owned(), "shift".to_owned()];
                            hint.set_text(&shortcut_hint(
                                modifiers.get(action).unwrap_or(&default_modifiers),
                                key,
                            ));
                        }
                    }

                    let channel = settings
                        .get("update_channel")
                        .and_then(Value::as_str)
                        .unwrap_or("stable");
                    update_channel.set_selected(update_channel_index(channel));
                    *saved_update_channel.borrow_mut() =
                        update_channel_name(update_channel_index(channel)).to_owned();
                    check_on_start = settings
                        .get("check_for_updates_on_start")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    startup_switch.set_active(check_on_start);
                    let auto_download = check_on_start
                        && settings
                            .get("download_updates_automatically")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                    *saved_auto_download.borrow_mut() = auto_download;
                    automatic_download_switch.set_active(auto_download);
                    true
                }
                Err(error) => {
                    settings_status.set_text(&interpolate(
                        gettext("Could not read settings: {detail}"),
                        &[("detail", &error)],
                    ));
                    update_status.set_text(&gettext(
                        "App update controls are unavailable because settings could not be read.",
                    ));
                    false
                }
            };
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
            save.set_sensitive(settings_loaded);
            appearance.set_sensitive(settings_loaded);
            for (_, control) in &shortcut_controls {
                control.set_sensitive(settings_loaded);
            }
            update_channel.set_sensitive(settings_loaded);
            startup_switch.set_sensitive(settings_loaded);
            automatic_download_switch.set_sensitive(settings_loaded && startup_switch.is_active());
            let downloads = automatic_download_switch.clone();
            startup_switch.connect_active_notify(move |startup| {
                downloads.set_sensitive(settings_loaded && startup.is_active());
                if !startup.is_active() {
                    downloads.set_active(false);
                }
            });
            check_update.set_sensitive(settings_loaded);
            save.connect_clicked(move |_| {
                let Some(mut settings) = settings_for_save.borrow().clone()
                else {
                    status_for_save.set_text(&gettext("Settings are unavailable. Reload the page before saving."));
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
                        automatic_download_for_completion.set_sensitive(true);
                        match result {
                            Ok(_) => {
                                *settings_for_completion.borrow_mut() = Some(saved_settings.clone());
                                update_navigation_accelerators(
                                    &application_for_completion,
                                    &saved_settings,
                                );
                                apply_appearance(appearance_value);
                                let previous_channel = saved_channel_for_completion
                                    .replace(channel_value.clone());
                                saved_auto_for_completion.replace(auto_download_value);
                                if previous_channel != channel_value {
                                    *current_for_completion.borrow_mut() = None;
                                    stage_for_completion.set_sensitive(false);
                                    details_for_completion.buffer().set_text("");
                                    update_status_for_completion.set_text(&gettext(
                                        "Update channel saved. Check again to load releases for this channel.",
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

            if settings_loaded {
                if check_on_start {
                    request_app_update_check(
                        &manager,
                        &update_channel,
                        &saved_update_channel,
                        &automatic_download_switch,
                        &saved_auto_download,
                        Rc::clone(&current_update),
                        &check_update,
                        &stage_update,
                        &update_progress,
                        &update_status,
                        &update_details,
                        true,
                    );
                } else {
                    update_status.set_text(&gettext(
                        "Startup update checks are off. Select Check for updates to check manually.",
                    ));
                }
            }
        }
        Err(error) => {
            appearance.set_sensitive(false);
            for (_, control) in &shortcut_controls {
                control.set_sensitive(false);
            }
            update_channel.set_sensitive(false);
            startup_switch.set_sensitive(false);
            automatic_download_switch.set_sensitive(false);
            save.set_sensitive(false);
            check_update.set_sensitive(false);
            stage_update.set_sensitive(false);
            settings_status.set_text(&interpolate(
                gettext("Could not read settings: {detail}"),
                &[("detail", &error)],
            ));
            update_status.set_text(&gettext(
                "App update controls are unavailable because settings could not be read.",
            ));
        }
    }
    save.set_halign(gtk::Align::Start);
    save.set_margin_top(8);
    content.append(&save);
    content.append(&settings_status);
    let settings_page = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&content)
        .build();
    stack.add_titled_with_icon(
        &settings_page,
        Some("settings"),
        &gettext("Settings"),
        "preferences-system-symbolic",
    );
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
    stack: &ViewStack,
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
    let activity_status = Label::builder().wrap(true).xalign(0.0).build();
    let bundle = Rc::new(RefCell::new(None::<String>));
    let manager_for_activity = manager.clone();
    save_button.set_sensitive(false);
    match manager {
        Ok(manager) => {
            let text_for_preview = text.clone();
            let status_for_preview = status.clone();
            let bundle_for_preview = Rc::clone(&bundle);
            let save_for_preview = save_button.clone();
            let manager_for_preview = manager.clone();
            preview_button.connect_clicked(move |_| {
                text_for_preview.buffer().set_text("");
                *bundle_for_preview.borrow_mut() = None;
                save_for_preview.set_sensitive(false);
                let status_for_completion = status_for_preview.clone();
                let text_for_preview = text_for_preview.clone();
                let bundle_for_preview = bundle_for_preview.clone();
                let save_for_preview = save_for_preview.clone();

                library::submit_command(
                    &manager_for_preview,
                    json!({"type": "preview-diagnostics"}),
                    &status_for_preview,
                    gettext("Preparing redacted support preview…"),
                    move |result| match result {
                        Ok(value) => match serde_json::to_string_pretty(&value) {
                            Ok(bundle) => {
                                text_for_preview.buffer().set_text(&bundle);
                                *bundle_for_preview.borrow_mut() = Some(bundle);
                                save_for_preview.set_sensitive(true);
                                status_for_completion.set_text(&gettext(
                                    "Preview is redacted. Review it before saving.",
                                ));
                            }
                            Err(error) => status_for_completion.set_text(&interpolate(
                                gettext("Could not format the support preview: {detail}"),
                                &[("detail", &error.to_string())],
                            )),
                        },
                        Err(error) => status_for_completion.set_text(&error),
                    },
                );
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
                            Some(path) => {
                                status.set_text(&gettext("Saving support bundle…"));
                                let (sender, receiver) = mpsc::channel();
                                thread::spawn(move || {
                                    let result =
                                        write_user_file_atomically(&path, contents.as_bytes())
                                            .map_err(|error| error.to_string());
                                    let _ = sender.send(result);
                                });
                                gtk::glib::timeout_add_local(
                                    Duration::from_millis(80),
                                    move || match receiver.try_recv() {
                                        Ok(Ok(())) => {
                                            status.set_text(&gettext("Support bundle saved."));
                                            gtk::glib::ControlFlow::Break
                                        }
                                        Ok(Err(detail)) => {
                                            status.set_text(&interpolate(
                                                gettext("Could not save support bundle: {detail}"),
                                                &[("detail", &detail)],
                                            ));
                                            gtk::glib::ControlFlow::Break
                                        }
                                        Err(TryRecvError::Empty) => {
                                            gtk::glib::ControlFlow::Continue
                                        }
                                        Err(TryRecvError::Disconnected) => {
                                            status.set_text(&gettext(
                                                "Support bundle writing stopped before completion.",
                                            ));
                                            gtk::glib::ControlFlow::Break
                                        }
                                    },
                                );
                            }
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
    let actions = responsive_row();
    actions.append(&preview_button);
    actions.append(&save_button);

    let activity_heading = Label::builder()
        .label(gettext("Recent activity"))
        .xalign(0.0)
        .build();
    activity_heading.add_css_class("title-3");
    let refresh_activity = Button::with_label(&gettext("Refresh activity"));
    refresh_activity.set_tooltip_text(Some(&gettext("Load the latest manager activity.")));
    let activity_rows = GtkBox::new(Orientation::Vertical, 6);
    let activity_scrolled = ScrolledWindow::builder()
        .min_content_height(180)
        .vexpand(true)
        .child(&activity_rows)
        .build();

    let recovery_heading = Label::builder()
        .label(gettext("Package-store recovery"))
        .xalign(0.0)
        .build();
    recovery_heading.add_css_class("title-3");
    let recovery_description = Label::builder()
        .label(gettext("Review incomplete operations in Waypoint's private package store. No game files are changed here."))
        .wrap(true)
        .xalign(0.0)
        .build();
    recovery_description.add_css_class("dim-label");
    let recovery_rows = GtkBox::new(Orientation::Vertical, 6);
    let recovery_scrolled = ScrolledWindow::builder()
        .min_content_height(120)
        .max_content_height(260)
        .child(&recovery_rows)
        .build();
    let recovery_status = Label::builder().wrap(true).xalign(0.0).build();
    let refresh_recovery = Button::with_label(&gettext("Refresh recovery items"));
    match manager_for_activity {
        Ok(manager) => {
            let downloads = GtkBox::new(Orientation::Vertical, 6);
            content.append(&downloads);
            let weak_rows = downloads.downgrade();
            let client = manager.clone();
            let feedback = activity_status.clone();
            let mut last_ids = Vec::new();
            let mut labels = Vec::<Label>::new();
            gtk::glib::timeout_add_local(Duration::from_millis(750), move || {
                let Some(rows) = weak_rows.upgrade() else {
                    return gtk::glib::ControlFlow::Break;
                };
                if !rows.is_mapped() {
                    return gtk::glib::ControlFlow::Continue;
                }
                if let Ok(result) = client.request(json!({"type":"list-downloads"})) {
                    let Some(items) = result["downloads"].as_array() else {
                        return gtk::glib::ControlFlow::Continue;
                    };
                    let ids = items
                        .iter()
                        .map(|item| item["id"].as_u64().unwrap_or_default())
                        .collect::<Vec<_>>();
                    if ids != last_ids {
                        while let Some(child) = rows.first_child() {
                            rows.remove(&child);
                        }
                        labels.clear();
                        for &id in &ids {
                            let row = GtkBox::new(Orientation::Horizontal, 8);
                            let text = Label::builder()
                                .xalign(0.0)
                                .hexpand(true)
                                .wrap(true)
                                .build();
                            row.append(&text);
                            labels.push(text);
                            let cancel = Button::with_label(&gettext("Cancel download"));
                            let client = client.clone();
                            let feedback = feedback.clone();
                            cancel.connect_clicked(move |button| {
                                match client.request(json!({"type":"cancel-download","id":id})) {
                                    Ok(_) => button.set_sensitive(false),
                                    Err(error) => feedback.set_text(&error),
                                }
                            });
                            row.append(&cancel);
                            rows.append(&row);
                        }
                        last_ids = ids;
                    }
                    for (label, item) in labels.iter().zip(items) {
                        let title = if item["kind"] == "manager" {
                            gettext("Waypoint")
                        } else {
                            gettext("Mods")
                        };
                        label.set_text(&interpolate(
                            gettext("{title} · {done} of {total} bytes"),
                            &[
                                ("title", &title),
                                ("done", &item["completed_bytes"].to_string()),
                                ("total", &item["total_bytes"].to_string()),
                            ],
                        ));
                    }
                }
                gtk::glib::ControlFlow::Continue
            });
            let rows_for_refresh = activity_rows.clone();
            let status_for_refresh = activity_status.clone();
            let activity_client = manager.clone();
            refresh_activity.connect_clicked(move |_| {
                refresh_recent_activity(&activity_client, &rows_for_refresh, &status_for_refresh);
            });
            refresh_recent_activity(&manager, &activity_rows, &activity_status);

            let manager_for_recovery = manager.clone();
            let recovery_rows_for_refresh = recovery_rows.clone();
            let recovery_status_for_refresh = recovery_status.clone();
            let window_for_recovery = window.clone();
            refresh_recovery.connect_clicked(move |_| {
                refresh_package_recovery(
                    &manager_for_recovery,
                    &recovery_rows_for_refresh,
                    &recovery_status_for_refresh,
                    &window_for_recovery,
                );
            });
            refresh_package_recovery(&manager, &recovery_rows, &recovery_status, window);
        }
        Err(error) => {
            refresh_activity.set_sensitive(false);
            activity_status.set_text(&error);
            refresh_recovery.set_sensitive(false);
            recovery_status.set_text(&error);
        }
    }

    content.append(&activity_heading);
    content.append(&refresh_activity);
    content.append(&activity_scrolled);
    content.append(&activity_status);
    content.append(&recovery_heading);
    content.append(&recovery_description);
    content.append(&refresh_recovery);
    content.append(&recovery_scrolled);
    content.append(&recovery_status);
    content.append(&actions);
    content.append(&scrolled);
    content.append(&status);
    stack.add_titled_with_icon(
        &content,
        Some("activity"),
        &gettext("Activity"),
        "view-list-symbolic",
    );
}

fn refresh_package_recovery(
    manager: &ManagerClient,
    rows: &GtkBox,
    status: &Label,
    window: &ApplicationWindow,
) {
    clear_recovery_rows(rows);
    status.set_text(&gettext("Checking Waypoint's package store…"));
    let manager = manager.clone();
    let rows = rows.clone();
    let status = status.clone();
    let window = window.clone();
    start_recovery_request(
        manager.clone(),
        json!({"type": "list-package-recovery"}),
        status.clone(),
        move |operations| {
            let Some(operations) = operations.as_array() else {
                status.set_text(&gettext("Manager returned an invalid recovery list."));
                return;
            };
            if operations.iter().any(|operation| {
                operation
                    .get("operation_id")
                    .and_then(Value::as_str)
                    .is_none()
                    || operation.get("kind").and_then(Value::as_str).is_none()
            }) {
                status.set_text(&gettext("Manager returned an invalid recovery list."));
                return;
            }
            if operations.is_empty() {
                rows.append(
                    &Label::builder()
                        .label(gettext("No incomplete package-store operations."))
                        .wrap(true)
                        .xalign(0.0)
                        .build(),
                );
                status.set_text(&gettext("Recovery check complete."));
                return;
            }
            clear_recovery_rows(&rows);
            for operation in operations {
                let operation_id = operation
                    .get("operation_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let kind = operation
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let kind_label = if kind == "interrupted-uninstall" {
                    gettext("Interrupted package removal")
                } else {
                    gettext("Incomplete package staging")
                };
                let label_text = interpolate(
                    gettext("{kind}: {id}"),
                    &[("kind", &kind_label), ("id", operation_id)],
                );
                let row = GtkBox::new(Orientation::Horizontal, 8);
                row.add_css_class("card");
                row.set_margin_top(3);
                row.set_margin_bottom(3);
                let label = Label::builder()
                    .label(label_text)
                    .hexpand(true)
                    .wrap(true)
                    .xalign(0.0)
                    .build();
                let review = Button::with_label(&gettext("Review"));
                review.set_tooltip_text(Some(&gettext(
                    "Inspect owned files and available recovery actions.",
                )));
                let manager_for_review = manager.clone();
                let rows_for_review = rows.clone();
                let status_for_review = status.clone();
                let window_for_review = window.clone();
                let operation_id = operation_id.to_owned();
                review.connect_clicked(move |_| {
                    review_package_recovery(
                        &manager_for_review,
                        &window_for_review,
                        &rows_for_review,
                        &status_for_review,
                        &operation_id,
                    );
                });
                row.append(&label);
                row.append(&review);
                rows.append(&row);
            }
            status.set_text(&interpolate(
                gettext(
                    "Found {count} incomplete package-store operation(s). Review before recovery.",
                ),
                &[("count", &operations.len().to_string())],
            ));
        },
    );
}

fn clear_recovery_rows(rows: &GtkBox) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
}

fn review_package_recovery(
    manager: &ManagerClient,
    window: &ApplicationWindow,
    rows: &GtkBox,
    status: &Label,
    operation_id: &str,
) {
    status.set_text(&gettext("Verifying the selected recovery operation…"));
    let manager = manager.clone();
    let window = window.clone();
    let rows = rows.clone();
    let status = status.clone();
    let operation_id = operation_id.to_owned();
    start_recovery_request(
        manager.clone(),
        json!({"type": "preview-package-recovery", "operation_id": operation_id}),
        status.clone(),
        move |preview| {
            let kind = preview
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let file_entries = preview
                .get("affected_files")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let files = file_entries
                .iter()
                .take(20)
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n");
            let package = preview
                .get("package_id")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let version = preview
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let byte_count = preview
                .get("total_file_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total_file_count = preview
                .get("total_file_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let shown_file_count = file_entries.len().min(20);
            let reason = match preview
                .get("reason_code")
                .and_then(Value::as_str)
                .unwrap_or("")
            {
                "ownership-record-missing" => {
                    gettext("The operation has no complete ownership record.")
                }
                "destination-exists" => {
                    gettext("A package with this ID and version already exists.")
                }
                "ownership-verification-failed" => {
                    gettext("The saved package files do not match their ownership record.")
                }
                "incomplete-staging" => {
                    gettext("Incomplete staging can only be discarded after review.")
                }
                "verification-required" => {
                    gettext("Review to verify these package files before restoring.")
                }
                _ => String::new(),
            };
            let operation_line = interpolate(gettext("Operation: {id}"), &[("id", &operation_id)]);
            let type_line = interpolate(gettext("Type: {kind}"), &[("kind", kind)]);
            let truncation = if total_file_count > shown_file_count as u64 {
                interpolate(
                    gettext("Showing {shown} of {total} owned files."),
                    &[
                        ("shown", &shown_file_count.to_string()),
                        ("total", &total_file_count.to_string()),
                    ],
                )
            } else {
                String::new()
            };
            let detail = if files.is_empty() {
                format!(
                    "{operation_line}\n{type_line}\n\n{}",
                    if reason.is_empty() {
                        gettext("No owned file list is available.")
                    } else {
                        reason.clone()
                    }
                )
            } else {
                let package_line = interpolate(
                    gettext("Package: {package} {version}"),
                    &[("package", package), ("version", version)],
                );
                let data_line = interpolate(
                    gettext("Owned data: {bytes} bytes"),
                    &[("bytes", &byte_count.to_string())],
                );
                let owned_files = interpolate(
                    gettext("Owned files: {count}"),
                    &[("count", &total_file_count.to_string())],
                );
                format!(
                    "{operation_line}\n{type_line}\n{package_line}\n{data_line}\n{owned_files}\n{}\n{}\n\n{}\n{}",
                    truncation,
                    reason,
                    gettext("Affected files:"),
                    files
                )
            };
            let can_restore = preview.get("can_restore").and_then(Value::as_bool) == Some(true);
            let is_uninstall = kind == "interrupted-uninstall";
            let action = if is_uninstall && can_restore {
                gettext("Restore package")
            } else if !is_uninstall {
                gettext("Discard incomplete data")
            } else {
                gettext("Close")
            };
            let manager_for_action = manager.clone();
            let rows_for_action = rows.clone();
            let status_for_action = status.clone();
            let window_for_action = window.clone();
            let command_type = if is_uninstall {
                "restore-package-recovery"
            } else {
                "discard-package-recovery"
            };
            let operation_id_for_action = operation_id.clone();
            confirm_action(
                &window,
                &gettext("Review package-store recovery"),
                &detail,
                &action,
                move || {
                    if !(is_uninstall && can_restore) && is_uninstall {
                        return;
                    }
                    status_for_action.set_text(&gettext("Applying the reviewed recovery action…"));
                    let manager_for_refresh = manager_for_action.clone();
                    let rows_for_refresh = rows_for_action.clone();
                    let status_for_refresh = status_for_action.clone();
                    let window_for_refresh = window_for_action.clone();
                    start_recovery_request(
                        manager_for_action,
                        json!({"type": command_type, "operation_id": operation_id_for_action, "confirmed": true}),
                        status_for_action.clone(),
                        move |_| {
                            status_for_refresh.set_text(&gettext("Recovery action completed."));
                            refresh_package_recovery(
                                &manager_for_refresh,
                                &rows_for_refresh,
                                &status_for_refresh,
                                &window_for_refresh,
                            );
                        },
                    );
                },
            );
        },
    );
}

fn start_recovery_request(
    manager: ManagerClient,
    command: Value,
    status: Label,
    completed: impl FnOnce(Value) + 'static,
) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });
    let completed = Rc::new(RefCell::new(Some(completed)));
    let completed_callback = completed.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                if let Some(callback) = completed_callback.borrow_mut().take() {
                    callback(response);
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                status.set_text(&interpolate(
                    gettext("Recovery request failed: {detail}"),
                    &[("detail", &error)],
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                status.set_text(&gettext(
                    "Recovery request stopped before returning a result.",
                ));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

fn refresh_recent_activity(manager: &ManagerClient, rows: &GtkBox, status: &Label) {
    while let Some(child) = rows.first_child() {
        rows.remove(&child);
    }
    let manager = manager.clone();
    let rows = rows.clone();
    let status = status.clone();
    let status_for_render = status.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-recent-activity", "limit": 100}),
        &status,
        gettext("Loading recent activity…"),
        move |result| match result {
            Ok(events) => render_recent_activity(&rows, &status_for_render, events),
            Err(error) => status_for_render.set_text(&interpolate(
                gettext("Could not load activity: {detail}"),
                &[("detail", &error)],
            )),
        },
    );
}

fn render_recent_activity(rows: &GtkBox, status: &Label, events: Value) {
    status.set_text("");
    let Some(events) = events.as_array() else {
        status.set_text(&gettext("The manager returned an invalid activity list."));
        return;
    };
    if events.is_empty() {
        rows.append(
            &Label::builder()
                .label(gettext("No activity has been recorded yet."))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        return;
    }
    for event in events {
        let timestamp = event
            .get("timestamp_unix_millis")
            .and_then(Value::as_u64)
            .map(format_activity_timestamp)
            .unwrap_or_else(|| gettext("Unknown time"));
        let code = event
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let component = event
            .get("component")
            .and_then(Value::as_str)
            .map(activity_component_label)
            .unwrap_or_else(|| gettext("Manager"));
        let level = event
            .get("level")
            .and_then(Value::as_str)
            .map(activity_level_label)
            .unwrap_or_else(|| gettext("Information"));

        let row = GtkBox::new(Orientation::Vertical, 4);
        row.add_css_class("card");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(6);
        row.set_margin_end(6);
        row.append(
            &Label::builder()
                .label(format!("{timestamp} · {}", activity_title(code)))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        row.append(
            &Label::builder()
                .label(format!("{component} · {level}"))
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        rows.append(&row);
    }
}

fn format_activity_timestamp(timestamp_unix_millis: u64) -> String {
    i64::try_from(timestamp_unix_millis / 1_000)
        .ok()
        .and_then(|timestamp| gtk::glib::DateTime::from_unix_local(timestamp).ok())
        .and_then(|date| date.format("%x %X").ok())
        .map(|formatted| formatted.to_string())
        .unwrap_or_else(|| gettext("Unknown time"))
}

fn write_user_file_atomically(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    for attempt in 0..16_u8 {
        let temporary = parent.join(format!(
            ".{name}.waypoint-{}-{timestamp}-{attempt}.tmp",
            std::process::id()
        ));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        if let Err(error) = file.write_all(contents).and_then(|()| file.sync_all()) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        drop(file);
        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        return Ok(());
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate a temporary export file",
    ))
}

fn activity_title(code: &str) -> String {
    let key = match code {
        "profile_created" => "Profile created",
        "profile_selected" => "Active profile changed",
        "profile_cloned" => "Profile duplicated",
        "profile_renamed" => "Profile renamed",
        "profile_deleted" => "Profile deleted",
        "profile_restored" => "Profile restored",
        "profile_exported" => "Profile exported",
        "profile_imported" => "Profile imported",
        "settings_saved" => "Settings saved",
        "setup_resumed" => "Setup opened or resumed",
        "setup_advanced" => "Setup step completed",
        "setup_skipped" => "Setup skipped for now",
        "setup_reset" => "Setup reset",
        "setup_installation_selected" => "Setup installation selection changed",
        "setup_profile_selected" => "Setup profile selected",
        "setup_reviewed" => "Setup changes reviewed",
        "manager_request_failed" => "Manager operation failed",
        _ => "Manager operation",
    };
    gettext(key)
}

fn activity_component_label(component: &str) -> String {
    match component {
        "catalog" => gettext("Catalog"),
        "package" => gettext("Package"),
        "profile" => gettext("Profile"),
        "loader" => gettext("Loader"),
        "payload" => gettext("Game integration"),
        "update" => gettext("Update"),
        "recovery" => gettext("Recovery"),
        _ => gettext("Manager"),
    }
}

fn activity_level_label(level: &str) -> String {
    match level {
        "warning" => gettext("Warning"),
        "error" => gettext("Error"),
        _ => gettext("Information"),
    }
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
