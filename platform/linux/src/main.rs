mod activity;
mod dialogs;
mod errors;
mod navigation;
mod profiles;
mod settings;

use activity::events::format_activity_timestamp;
use activity::events::refresh_recent_activity;
use activity::events::render_recent_activity;
use activity::page::add_activity_page;
use activity::recovery::refresh_package_recovery;
use dialogs::ask_profile_name;
use dialogs::build_alert_dialog;
use dialogs::choose_alert;
use dialogs::confirm_action;
use dialogs::confirm_action_with_cancel;
use dialogs::plural_count;
use dialogs::plural_count_u64;
use navigation::navigation_shortcut_title;
use navigation::navigation_shortcuts_with_choices;
use navigation::register_navigation_actions;
use navigation::shortcut_choice_index;
use navigation::shortcut_conflict;
use navigation::shortcut_hint;
use navigation::shortcut_key;
use navigation::update_navigation_accelerators;
use profiles::history::show_profile_history;
use profiles::import_review::read_profile_archive;
use profiles::import_review::render_import_review;
use profiles::import_review::show_import_review;
use profiles::page::add_profiles_page;
use profiles::page::refresh_profiles;
use profiles::page::set_profiles_page_busy;
use profiles::scope::change_profile_scope;
use profiles::scope::confirm_profile_scope_change;
use profiles::scope::submit_profile_change;
use profiles::sync::choose_profile_sync_folder;
use profiles::transfer::choose_bundle_packages;
use profiles::transfer::export_profile;
use profiles::transfer::import_profile;
use settings::page::add_settings_page;
use settings::staging::confirm_app_update_stage;
use settings::staging::render_staged_update;
use settings::staging::request_app_update_check;
use settings::updates::AppUpdateRequestKind;
use settings::updates::format_available_update;
use settings::updates::start_app_update_request;
use settings::updates::update_channel_index;
use settings::updates::update_channel_name;
use settings::updates::update_has_complete_asset;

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
    ("open-library", "library"),
    ("open-profiles", "profiles"),
    ("open-mods", "mods"),
    ("open-configuration", "configuration"),
    ("open-activity", "activity"),
    ("open-settings", "settings"),
];

fn main() -> gtk::glib::ExitCode {
    initialize_translations();
    let application = adw::Application::builder().application_id(APP_ID).build();
    application.connect_activate(|application| {
        build_window(application);
    });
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

fn build_window(application: &adw::Application) -> (ApplicationWindow, ViewStack) {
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
    let header = adw::HeaderBar::new();
    let profiles = Button::from_icon_name("avatar-default-symbolic");
    profiles.set_tooltip_text(Some(&gettext("Manage profiles")));
    let profile_stack = stack.downgrade();
    profiles.connect_clicked(move |_| {
        if let Some(stack) = profile_stack.upgrade() {
            stack.set_visible_child_name("profiles");
        }
    });
    header.pack_end(&profiles);
    content_toolbar.add_top_bar(&header);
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
    let content_page_for_title = content_page.clone();
    stack.connect_visible_child_name_notify(move |stack| {
        synchronize_navigation_state(stack, &content_page_for_title, &split_view_for_navigation);
    });
    split_view.set_show_content(true);

    let manager = data_directory().and_then(|path| {
        ManagerClient::open(path)
            .map(|client| client.localized(errors::message))
            .map_err(|_| errors::message("manager_busy"))
    });
    let navigation_enabled = Rc::new(Cell::new(true));
    library::add_library_page(&stack, manager.clone(), &window);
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
    stack.set_visible_child_name("library");
    synchronize_navigation_state(&stack, &content_page, &split_view);

    window.set_content(Some(&split_view));
    window.present();
    (window, stack)
}

fn synchronize_navigation_state(
    stack: &ViewStack,
    content_page: &NavigationPage,
    split_view: &NavigationSplitView,
) {
    let section_title = match stack.visible_child_name().as_deref() {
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
