mod activity;
mod dialogs;
mod errors;
mod navigation;
mod profiles;
mod settings;

use activity::events::format_activity_timestamp;
use activity::events::refresh_recent_activity;
use activity::page::attach_header_downloads;
use activity::page::build_diagnostics_section;
use activity::recovery::RecoveryContext;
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
use profiles::import_review::render_share_code_review;
use profiles::import_review::show_import_review;
use profiles::page::add_profiles_page;
use profiles::page::refresh_profiles;
use profiles::page::set_profiles_page_busy;
use profiles::scope::change_profile_scope;
use profiles::scope::confirm_profile_scope_change;
use profiles::scope::submit_profile_change;
use profiles::sync::choose_profile_sync_folder;
use profiles::transfer::choose_bundle_packages;
use profiles::transfer::copy_profile_share_code;
use profiles::transfer::export_profile;
use profiles::transfer::import_profile;
use profiles::transfer::import_profile_code;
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
const APP_CSS: &str = "
.waypoint-card {
    padding: 16px;
}
.waypoint-game-card {
    padding: 14px;
}
.waypoint-mod-row {
    padding: 8px 12px;
}
.waypoint-card-active {
    outline-style: solid;
    outline-width: 2px;
    outline-color: var(--accent-bg-color);
    outline-offset: -2px;
}
.waypoint-badge {
    padding: 2px 10px;
    border-radius: 9999px;
    font-size: 0.85em;
    font-weight: 700;
    background-color: var(--accent-bg-color);
    color: var(--accent-fg-color);
}
.waypoint-pill {
    padding: 2px 8px;
    border-radius: 9999px;
    font-size: 0.85em;
    background-color: var(--card-shade-color);
}
.waypoint-bulk-bar {
    padding: 8px 12px;
    border-radius: 10px;
    background-color: var(--card-shade-color);
}
";
const NAVIGATION_SHORTCUT_ACTIONS: [(&str, &str); 6] = [
    ("open-library", "library"),
    ("open-mods", "mods"),
    ("open-profiles", "profiles"),
    ("open-configuration", "configuration"),
    ("open-activity", "settings"),
    ("open-settings", "settings"),
];

type ActionCallback = Rc<dyn Fn()>;
type ConfigCallback = Rc<dyn Fn(String)>;

#[derive(Clone, Default)]
pub(crate) struct OpenModsAction(Rc<RefCell<Option<ActionCallback>>>);

impl OpenModsAction {
    fn set(&self, action: ActionCallback) {
        *self.0.borrow_mut() = Some(action);
    }

    pub(crate) fn trigger(&self) {
        if let Some(action) = self.0.borrow().as_ref() {
            action();
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct OpenDiagnosticsAction(Rc<RefCell<Option<ActionCallback>>>);

impl OpenDiagnosticsAction {
    fn set(&self, action: ActionCallback) {
        *self.0.borrow_mut() = Some(action);
    }

    pub(crate) fn trigger(&self) {
        if let Some(action) = self.0.borrow().as_ref() {
            action();
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct OpenConfigAction(Rc<RefCell<Option<ConfigCallback>>>);

impl OpenConfigAction {
    fn set(&self, action: ConfigCallback) {
        *self.0.borrow_mut() = Some(action);
    }

    pub(crate) fn trigger(&self, package_id: String) {
        if let Some(action) = self.0.borrow().as_ref() {
            action(package_id);
        }
    }
}

#[derive(Clone)]
pub(crate) struct WorkspaceContext {
    title: adw::WindowTitle,
    game: Rc<RefCell<Option<String>>>,
    profile: Rc<RefCell<Option<String>>>,
    listeners: Rc<RefCell<Vec<ActionCallback>>>,
}

impl WorkspaceContext {
    fn new(title: adw::WindowTitle) -> Self {
        Self {
            title,
            game: Rc::new(RefCell::new(None)),
            profile: Rc::new(RefCell::new(None)),
            listeners: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn set_section(&self, section: &str) {
        self.title.set_title(section);
    }

    pub(crate) fn set_game(&self, game: Option<String>) {
        *self.game.borrow_mut() = game;
        self.refresh_subtitle();
        self.notify();
    }

    pub(crate) fn set_profile(&self, profile: Option<String>) {
        *self.profile.borrow_mut() = profile;
        self.refresh_subtitle();
        self.notify();
    }

    pub(crate) fn game_name(&self) -> Option<String> {
        self.game.borrow().clone()
    }

    pub(crate) fn profile_name(&self) -> Option<String> {
        self.profile.borrow().clone()
    }

    pub(crate) fn on_change(&self, callback: ActionCallback) {
        self.listeners.borrow_mut().push(callback);
    }

    fn notify(&self) {
        let callbacks = self.listeners.borrow().clone();
        for callback in callbacks {
            callback();
        }
    }

    fn refresh_subtitle(&self) {
        let game = self.game.borrow();
        let profile = self.profile.borrow();
        let subtitle = match (game.as_deref(), profile.as_deref()) {
            (Some(game), Some(profile)) => interpolate(
                gettext("{game} · {profile}"),
                &[("game", game), ("profile", profile)],
            ),
            (Some(game), None) => game.to_owned(),
            (None, Some(profile)) => profile.to_owned(),
            (None, None) => String::new(),
        };
        self.title.set_subtitle(&subtitle);
    }
}

pub(crate) fn current_platform_arch() -> &'static str {
    match env::consts::ARCH {
        "aarch64" => "aarch64",
        _ => "x86-64",
    }
}

pub(crate) fn current_update_platform_target() -> &'static str {
    match current_platform_arch() {
        "aarch64" => "linux-aarch64",
        _ => "linux-x86_64",
    }
}

pub(crate) fn current_update_asset_name() -> &'static str {
    match current_platform_arch() {
        "aarch64" => "Waypoint-linux-aarch64.AppImage",
        _ => "Waypoint-linux-x86_64.AppImage",
    }
}

fn install_css() {
    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    INSTALLED.with(|installed| {
        if installed.get() {
            return;
        }
        if let Some(display) = gtk::gdk::Display::default() {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(APP_CSS);
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            installed.set(true);
        }
    });
}

fn main() -> gtk::glib::ExitCode {
    initialize_translations();
    let application = adw::Application::builder().application_id(APP_ID).build();
    application.connect_startup(|_| install_css());
    application.connect_activate(|application| {
        if let Some(window) = application.active_window() {
            window.present();
            return;
        }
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
    install_css();
    let window = ApplicationWindow::builder()
        .application(application)
        .title("Waypoint")
        .default_width(1220)
        .default_height(780)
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
    let header_title = adw::WindowTitle::new(&gettext("Library"), "");
    header.set_title_widget(Some(&header_title));
    let workspace = WorkspaceContext::new(header_title);

    let manager = data_directory().and_then(|path| {
        ManagerClient::open(path)
            .map(|client| client.localized(errors::message))
            .map_err(|_| errors::message("manager_busy"))
    });

    let profiles = Button::from_icon_name("avatar-default-symbolic");
    let profiles_label = gettext("Manage profiles");
    profiles.set_tooltip_text(Some(&profiles_label));
    profiles.update_property(&[gtk::accessible::Property::Label(&profiles_label)]);
    let profile_stack = stack.downgrade();
    profiles.connect_clicked(move |_| {
        if let Some(stack) = profile_stack.upgrade() {
            stack.set_visible_child_name("profiles");
        }
    });
    header.pack_end(&profiles);
    attach_header_downloads(&header, manager.as_ref().ok().cloned());
    content_toolbar.add_top_bar(&header);

    let recovery_banner = adw::Banner::new("");
    recovery_banner.set_use_markup(false);
    recovery_banner.set_button_label(Some(&gettext("Review Recovery")));
    recovery_banner.set_revealed(false);
    content_toolbar.add_top_bar(&recovery_banner);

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
        .max_sidebar_width(260.0)
        .sidebar_width_fraction(0.20)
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
    let workspace_for_navigation = workspace.clone();
    stack.connect_visible_child_name_notify(move |stack| {
        synchronize_navigation_state(
            stack,
            &content_page_for_title,
            &split_view_for_navigation,
            &workspace_for_navigation,
        );
    });
    split_view.set_show_content(true);

    let navigation_enabled = Rc::new(Cell::new(true));
    let open_mods_action = OpenModsAction::default();
    let open_config_action = OpenConfigAction::default();
    let open_diagnostics_action = OpenDiagnosticsAction::default();

    let banner_stack = stack.downgrade();
    let banner_split = split_view.downgrade();
    let banner_open_diagnostics = open_diagnostics_action.clone();
    recovery_banner.connect_button_clicked(move |_| {
        if let Some(stack) = banner_stack.upgrade() {
            stack.set_visible_child_name("settings");
        }
        if let Some(split_view) = banner_split.upgrade() {
            split_view.set_show_content(true);
        }
        banner_open_diagnostics.trigger();
    });

    library::add_library_page(
        &stack,
        manager.clone(),
        &window,
        workspace.clone(),
        open_mods_action.clone(),
    );
    let open_mods = catalogs::add_catalogs_page(
        &stack,
        manager.clone(),
        &window,
        workspace.clone(),
        open_config_action.clone(),
    );
    open_mods_action.set(open_mods);
    add_profiles_page(&stack, manager.clone(), &window, workspace.clone());
    let open_config = configuration::add_configuration_page(
        &stack,
        manager.clone(),
        &window,
        Rc::clone(&navigation_enabled),
    );
    open_config_action.set(open_config);
    let open_diagnostics =
        add_settings_page(&stack, manager, &window, application, recovery_banner);
    open_diagnostics_action.set(open_diagnostics);

    register_navigation_actions(
        application,
        &window,
        &stack,
        &split_view,
        &navigation_enabled,
        &open_diagnostics_action,
    );
    stack.set_visible_child_name("library");
    synchronize_navigation_state(&stack, &content_page, &split_view, &workspace);

    window.set_content(Some(&split_view));
    window.present();
    (window, stack)
}

fn synchronize_navigation_state(
    stack: &ViewStack,
    content_page: &NavigationPage,
    split_view: &NavigationSplitView,
    workspace: &WorkspaceContext,
) {
    let section_title = match stack.visible_child_name().as_deref() {
        Some("profiles") => gettext("Profiles"),
        Some("mods") => gettext("Mods"),
        Some("configuration") => gettext("Configuration"),
        Some("settings") => gettext("Settings"),
        _ => gettext("Library"),
    };
    content_page.set_title(&section_title);
    workspace.set_section(&section_title);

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
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(28);
    content.set_margin_end(28);
    let heading = Label::builder().label(title.as_ref()).xalign(0.0).build();
    heading.add_css_class("title-1");
    content.append(&heading);
    if !subtitle.as_ref().is_empty() {
        let description = Label::builder()
            .label(subtitle.as_ref())
            .wrap(true)
            .xalign(0.0)
            .build();
        description.add_css_class("dimmed");
        content.append(&description);
    }
    content
}

fn data_directory() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(path.join("waypoint"));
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
