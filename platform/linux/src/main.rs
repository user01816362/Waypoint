mod activity;
mod async_bridge;
mod catalogs;
mod configuration;
mod dialogs;
mod errors;
mod library;
mod local_packages;
mod navigation;
mod profiles;
mod settings;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use activity::events::refresh_recent_activity;
use activity::page::attach_header_downloads;
use activity::page::build_diagnostics_section;
use activity::recovery::RecoveryContext;
use activity::recovery::refresh_package_recovery;
use adw::prelude::*;
use adw::{
    ApplicationWindow, Breakpoint, BreakpointCondition, ColorScheme, NavigationPage,
    NavigationSplitView, StyleManager, ViewStack, ViewStackPage, ViewSwitcherSidebar,
};
use configuration::ConfigDirtyState;
use dialogs::ask_profile_name;
use dialogs::build_alert_dialog;
use dialogs::choose_alert;
use dialogs::confirm_action;
use dialogs::confirm_action_with_cancel;
use dialogs::confirm_discard_unsaved;
use dialogs::plural_count;
use dialogs::plural_count_u64;
use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext, ngettext, textdomain};
use gtk::{
    AlertDialog, Box as GtkBox, Button, DropDown, Entry, FileDialog, Label, Orientation,
    ProgressBar, ScrolledWindow, Switch, TextView,
};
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
use serde_json::{Value, json};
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
use waypoint_desktop_ffi::ManagerClient;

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
.waypoint-drop-target {
    outline-style: solid;
    outline-width: 2px;
    outline-color: var(--accent-bg-color);
    outline-offset: -2px;
    background-color: alpha(var(--accent-bg-color), 0.12);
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

#[derive(Clone, Default)]
struct RefreshConfigAction(Rc<RefCell<Option<ActionCallback>>>);

impl RefreshConfigAction {
    fn set(&self, action: ActionCallback) {
        *self.0.borrow_mut() = Some(action);
    }

    fn trigger(&self) {
        if let Some(action) = self.0.borrow().as_ref() {
            action();
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct DownloadNotifier(Rc<RefCell<Option<ActionCallback>>>);

impl DownloadNotifier {
    pub(crate) fn set(&self, action: ActionCallback) {
        *self.0.borrow_mut() = Some(action);
    }

    pub(crate) fn notify(&self) {
        if let Some(action) = self.0.borrow().as_ref() {
            action();
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct ActiveInstallationInfo {
    pub(crate) id: String,
    pub(crate) game_id: Option<String>,
    pub(crate) display_name: String,
    pub(crate) provider_product_id: Option<String>,
    pub(crate) standard_launch_available: bool,
}

#[derive(Clone)]
pub(crate) struct WorkspaceContext {
    header: adw::HeaderBar,
    title: adw::WindowTitle,
    back_button: Button,
    switcher_button: gtk::MenuButton,
    switcher_label: Label,
    play_button: Button,
    mods_page: Rc<RefCell<Option<ViewStackPage>>>,
    settings_page: Rc<RefCell<Option<ViewStackPage>>>,
    game: Rc<RefCell<Option<String>>>,
    installation: Rc<RefCell<Option<ActiveInstallationInfo>>>,
    profile: Rc<RefCell<Option<String>>>,
    on_game_scoped_page: Rc<Cell<bool>>,
    listeners: Rc<RefCell<Vec<ActionCallback>>>,
}

impl WorkspaceContext {
    fn new(
        header: adw::HeaderBar,
        title: adw::WindowTitle,
        back_button: Button,
        switcher_button: gtk::MenuButton,
        switcher_label: Label,
        play_button: Button,
    ) -> Self {
        Self {
            header,
            title,
            back_button,
            switcher_button,
            switcher_label,
            play_button,
            mods_page: Rc::new(RefCell::new(None)),
            settings_page: Rc::new(RefCell::new(None)),
            game: Rc::new(RefCell::new(None)),
            installation: Rc::new(RefCell::new(None)),
            profile: Rc::new(RefCell::new(None)),
            on_game_scoped_page: Rc::new(Cell::new(false)),
            listeners: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn set_mods_page(&self, page: ViewStackPage) {
        page.set_starts_section(true);
        let section = self
            .game
            .borrow()
            .clone()
            .unwrap_or_else(|| gettext("Active Game"));
        page.set_section_title(Some(&section));
        *self.mods_page.borrow_mut() = Some(page);
    }

    fn set_settings_page(&self, page: ViewStackPage) {
        page.set_starts_section(true);
        page.set_section_title(Some(&gettext("Application")));
        *self.settings_page.borrow_mut() = Some(page);
    }

    pub(crate) fn set_recovery_badge(&self, count: usize) {
        if let Some(page) = self.settings_page.borrow().as_ref() {
            page.set_badge_number(plural_count(count));
        }
    }

    fn set_section(&self, section: &str, game_scoped: bool) {
        self.on_game_scoped_page.set(game_scoped);
        self.title.set_title(section);
        self.back_button.set_visible(game_scoped);
        if game_scoped {
            self.header.set_title_widget(Some(&self.switcher_button));
        } else {
            self.header.set_title_widget(Some(&self.title));
        }
        self.refresh_play_button();
    }

    pub(crate) fn set_active_installation(&self, info: Option<ActiveInstallationInfo>) {
        let name = info.as_ref().map(|entry| entry.display_name.clone());
        *self.installation.borrow_mut() = info;
        *self.game.borrow_mut() = name;
        self.refresh_sidebar_section();
        self.refresh_subtitle();
        self.refresh_play_button();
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

    pub(crate) fn active_installation(&self) -> Option<ActiveInstallationInfo> {
        self.installation.borrow().clone()
    }

    pub(crate) fn active_installation_id(&self) -> Option<String> {
        self.installation
            .borrow()
            .as_ref()
            .map(|entry| entry.id.clone())
    }

    pub(crate) fn active_game_id(&self) -> Option<String> {
        self.installation
            .borrow()
            .as_ref()
            .and_then(|entry| entry.game_id.clone())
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

    fn refresh_sidebar_section(&self) {
        if let Some(page) = self.mods_page.borrow().as_ref() {
            let section = self
                .game
                .borrow()
                .clone()
                .unwrap_or_else(|| gettext("Active Game"));
            page.set_section_title(Some(&section));
        }
    }

    fn refresh_play_button(&self) {
        let installation = self.installation.borrow();
        let show = self.on_game_scoped_page.get() && installation.is_some();
        self.play_button.set_visible(show);
        let launchable = installation
            .as_ref()
            .is_some_and(|entry| entry.standard_launch_available);
        self.play_button.set_sensitive(launchable);
        if launchable {
            self.play_button.add_css_class("suggested-action");
            self.play_button
                .set_tooltip_text(Some(&gettext("Launch through Steam (standard handoff).")));
        } else {
            self.play_button.remove_css_class("suggested-action");
            self.play_button.set_tooltip_text(Some(&gettext(
                "No automatic Steam launch route for this installation.",
            )));
        }
    }

    fn refresh_subtitle(&self) {
        let game = self.game.borrow();
        let profile = self.profile.borrow();
        let combined = match (game.as_deref(), profile.as_deref()) {
            (Some(game), Some(profile)) => interpolate(
                gettext("{game} · {profile}"),
                &[("game", game), ("profile", profile)],
            ),
            (Some(game), None) => game.to_owned(),
            (None, Some(profile)) => profile.to_owned(),
            (None, None) => String::new(),
        };
        self.title.set_subtitle(&combined);
        let switcher_text = if combined.is_empty() {
            gettext("Select Game & Preset")
        } else {
            combined
        };
        self.switcher_label.set_text(&switcher_text);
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

    let back_button = Button::from_icon_name("go-previous-symbolic");
    let back_label = gettext("Back to Library");
    back_button.set_tooltip_text(Some(&back_label));
    back_button.update_property(&[gtk::accessible::Property::Label(&back_label)]);
    back_button.set_visible(false);
    let back_stack = stack.downgrade();
    back_button.connect_clicked(move |_| {
        if let Some(stack) = back_stack.upgrade() {
            stack.set_visible_child_name("library");
        }
    });
    header.pack_start(&back_button);

    let switcher_popover = gtk::Popover::new();
    let switcher_content = GtkBox::new(Orientation::Vertical, 6);
    switcher_content.set_margin_top(10);
    switcher_content.set_margin_bottom(10);
    switcher_content.set_margin_start(10);
    switcher_content.set_margin_end(10);
    switcher_content.set_size_request(280, -1);
    switcher_popover.set_child(Some(&switcher_content));

    let switcher_box = GtkBox::new(Orientation::Horizontal, 6);
    let switcher_label = Label::builder()
        .label(gettext("Select Game & Preset"))
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(38)
        .build();
    switcher_label.add_css_class("heading");
    let switcher_arrow = gtk::Image::from_icon_name("pan-down-symbolic");
    switcher_box.append(&switcher_label);
    switcher_box.append(&switcher_arrow);
    let switcher_button = gtk::MenuButton::builder()
        .child(&switcher_box)
        .popover(&switcher_popover)
        .build();
    switcher_button.add_css_class("flat");
    let switcher_accessible = gettext("Switch active game or preset");
    switcher_button.set_tooltip_text(Some(&switcher_accessible));
    switcher_button.update_property(&[gtk::accessible::Property::Label(&switcher_accessible)]);

    let play_content = GtkBox::new(Orientation::Horizontal, 6);
    play_content.append(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
    play_content.append(&Label::new(Some(&gettext("Play"))));
    let play_button = Button::builder()
        .child(&play_content)
        .visible(false)
        .build();
    let play_accessible = gettext("Launch active game");
    play_button.update_property(&[gtk::accessible::Property::Label(&play_accessible)]);
    header.pack_end(&play_button);

    let workspace = WorkspaceContext::new(
        header.clone(),
        header_title,
        back_button,
        switcher_button,
        switcher_label,
        play_button.clone(),
    );

    let manager = data_directory().and_then(|path| {
        ManagerClient::open(path)
            .map(|client| client.localized(errors::message))
            .map_err(|_| errors::message("manager_busy"))
    });

    let downloads = attach_header_downloads(&header, manager.as_ref().ok().cloned());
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

    let split_view_for_activation = split_view.clone();
    sidebar.connect_activated(move |_| split_view_for_activation.set_show_content(true));

    let navigation_enabled = Rc::new(Cell::new(true));
    let config_dirty = ConfigDirtyState::default();
    let open_mods_action = OpenModsAction::default();
    let open_config_action = OpenConfigAction::default();
    let refresh_config_action = RefreshConfigAction::default();
    let open_diagnostics_action = OpenDiagnosticsAction::default();

    let last_page = Rc::new(RefCell::new(String::from("library")));
    let reverting_nav = Rc::new(Cell::new(false));
    let split_view_for_navigation = split_view.clone();
    let content_page_for_title = content_page.clone();
    let workspace_for_navigation = workspace.clone();
    let dirty_for_navigation = config_dirty.clone();
    let window_for_navigation = window.clone();
    let last_page_for_nav = Rc::clone(&last_page);
    let reverting_for_nav = Rc::clone(&reverting_nav);
    stack.connect_visible_child_name_notify(move |stack| {
        if reverting_for_nav.get() {
            return;
        }
        let target = stack
            .visible_child_name()
            .map(|name| name.to_string())
            .unwrap_or_else(|| "library".to_owned());
        let previous = last_page_for_nav.borrow().clone();
        if previous == "configuration"
            && target != "configuration"
            && dirty_for_navigation.is_dirty()
        {
            reverting_for_nav.set(true);
            stack.set_visible_child_name("configuration");
            reverting_for_nav.set(false);
            let stack_for_discard = stack.clone();
            let dirty_for_discard = dirty_for_navigation.clone();
            let target_for_discard = target;
            confirm_discard_unsaved(
                &window_for_navigation,
                &gettext("Discard unsaved changes?"),
                &gettext("You have unsaved configuration edits. Leave without saving?"),
                move || {
                    dirty_for_discard.clear();
                    stack_for_discard.set_visible_child_name(&target_for_discard);
                },
                || {},
            );
            return;
        }
        *last_page_for_nav.borrow_mut() = target;
        synchronize_navigation_state(
            stack,
            &content_page_for_title,
            &split_view_for_navigation,
            &workspace_for_navigation,
        );
    });
    split_view.set_show_content(true);

    let dirty_for_close = config_dirty.clone();
    window.connect_close_request(move |win| {
        if !dirty_for_close.is_dirty() {
            return gtk::glib::Propagation::Proceed;
        }
        let win_for_discard = win.clone();
        let dirty_for_discard = dirty_for_close.clone();
        confirm_discard_unsaved(
            win,
            &gettext("Discard unsaved changes?"),
            &gettext("You have unsaved configuration edits. Close Waypoint without saving?"),
            move || {
                dirty_for_discard.clear();
                win_for_discard.close();
            },
            || {},
        );
        gtk::glib::Propagation::Stop
    });

    if let Ok(manager_client) = &manager {
        wire_header_context_switcher(
            &switcher_popover,
            &switcher_content,
            HeaderSwitcherDeps {
                window: window.clone(),
                manager: manager_client.clone(),
                stack: stack.clone(),
                workspace: workspace.clone(),
                open_mods: open_mods_action.clone(),
                config_dirty: config_dirty.clone(),
                refresh_config: refresh_config_action.clone(),
            },
        );
        let manager_for_play = manager_client.clone();
        let workspace_for_play = workspace.clone();
        let window_for_play = window.clone();
        play_button.connect_clicked(move |button| {
            library::launch_active_installation(
                &manager_for_play,
                &workspace_for_play,
                button,
                &window_for_play,
            );
        });
    }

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
    let (mods_page, open_mods) = catalogs::add_catalogs_page(
        &stack,
        manager.clone(),
        &window,
        workspace.clone(),
        open_config_action.clone(),
        downloads.clone(),
    );
    workspace.set_mods_page(mods_page);
    open_mods_action.set(open_mods);
    add_profiles_page(&stack, manager.clone(), &window, workspace.clone());
    let (open_config, refresh_config) = configuration::add_configuration_page(
        &stack,
        manager.clone(),
        &window,
        workspace.clone(),
        Rc::clone(&navigation_enabled),
        config_dirty,
        &narrow_layout,
    );
    window.add_breakpoint(narrow_layout);
    open_config_action.set(open_config);
    refresh_config_action.set(refresh_config);
    let (settings_page, open_diagnostics) = add_settings_page(
        &stack,
        manager,
        &window,
        application,
        recovery_banner,
        workspace.clone(),
        downloads,
    );
    workspace.set_settings_page(settings_page);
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
    *last_page.borrow_mut() = "library".to_owned();
    synchronize_navigation_state(&stack, &content_page, &split_view, &workspace);

    window.set_content(Some(&split_view));
    window.present();
    (window, stack)
}

struct HeaderSwitcherDeps {
    window: ApplicationWindow,
    manager: ManagerClient,
    stack: ViewStack,
    workspace: WorkspaceContext,
    open_mods: OpenModsAction,
    config_dirty: ConfigDirtyState,
    refresh_config: RefreshConfigAction,
}

fn run_with_config_dirty_guard(
    window: &ApplicationWindow,
    stack: &gtk::glib::WeakRef<ViewStack>,
    config_dirty: &ConfigDirtyState,
    detail: &str,
    on_proceed: impl FnOnce() + 'static,
) {
    let on_config = stack
        .upgrade()
        .and_then(|stack| stack.visible_child_name())
        .as_deref()
        == Some("configuration");
    if on_config && config_dirty.is_dirty() {
        let dirty_for_discard = config_dirty.clone();
        confirm_discard_unsaved(
            window,
            &gettext("Discard unsaved changes?"),
            detail,
            move || {
                dirty_for_discard.clear();
                on_proceed();
            },
            || {},
        );
    } else {
        on_proceed();
    }
}

fn wire_header_context_switcher(
    popover: &gtk::Popover,
    content: &GtkBox,
    deps: HeaderSwitcherDeps,
) {
    let window = deps.window;
    let manager = deps.manager;
    let content = content.clone();
    let stack = deps.stack.downgrade();
    let workspace = deps.workspace;
    let open_mods = deps.open_mods;
    let config_dirty = deps.config_dirty;
    let refresh_config = deps.refresh_config;
    popover.connect_show(move |popover| {
        while let Some(child) = content.first_child() {
            content.remove(&child);
        }
        let loading = Label::builder()
            .label(gettext("Loading games and presets…"))
            .xalign(0.0)
            .css_classes(["dimmed", "caption"])
            .build();
        content.append(&loading);

        let worker_manager = manager.clone();
        let manager_for_ui = manager.clone();
        let window_for_ui = window.clone();
        let content_for_ui = content.clone();
        let popover_weak = popover.downgrade();
        let stack_for_ui = stack.clone();
        let workspace_for_ui = workspace.clone();
        let open_mods_for_ui = open_mods.clone();
        let config_dirty_for_ui = config_dirty.clone();
        let refresh_config_for_ui = refresh_config.clone();
        async_bridge::spawn_blocking_ui(
            move || {
                let installs = worker_manager.request(json!({"type": "list-game-installations"}));
                let profiles = worker_manager.request(json!({"type": "list-profiles"}));
                (installs, profiles)
            },
            move |result| {
                while let Some(child) = content_for_ui.first_child() {
                    content_for_ui.remove(&child);
                }
                let Some((installs_res, profiles_res)) = result else {
                    return;
                };
                let games_heading = Label::builder()
                    .label(gettext("Games"))
                    .xalign(0.0)
                    .css_classes(["caption", "dimmed", "heading"])
                    .build();
                content_for_ui.append(&games_heading);

                let installations = installs_res
                    .ok()
                    .and_then(|v| v.get("installations").and_then(Value::as_array).cloned())
                    .unwrap_or_default();
                let mut any_game = false;
                for item in &installations {
                    if item.get("present").and_then(Value::as_bool) != Some(true) {
                        continue;
                    }
                    let Some(id) = item.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(name) = item.get("display_name").and_then(Value::as_str) else {
                        continue;
                    };
                    let selected = item
                        .get("is_selected")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    any_game = true;
                    let info = ActiveInstallationInfo {
                        id: id.to_owned(),
                        game_id: item
                            .get("game_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        display_name: name.to_owned(),
                        provider_product_id: item
                            .get("provider_product_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        standard_launch_available: item
                            .get("standard_launch_available")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    };
                    let row_box = GtkBox::new(Orientation::Horizontal, 8);
                    let lbl = Label::builder()
                        .label(name)
                        .xalign(0.0)
                        .hexpand(true)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .build();
                    row_box.append(&lbl);
                    if selected {
                        row_box.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    let btn = Button::builder().child(&row_box).build();
                    btn.add_css_class("flat");
                    let window_click = window_for_ui.clone();
                    let manager_click = manager_for_ui.clone();
                    let ws_click = workspace_for_ui.clone();
                    let mods_click = open_mods_for_ui.clone();
                    let stack_click = stack_for_ui.clone();
                    let dirty_click = config_dirty_for_ui.clone();
                    let refresh_config_click = refresh_config_for_ui.clone();
                    let pop_click = popover_weak.clone();
                    let id_owned = id.to_owned();
                    btn.connect_clicked(move |_| {
                        if let Some(pop) = pop_click.upgrade() {
                            pop.popdown();
                        }
                        if selected {
                            return;
                        }
                        let worker = manager_click.clone();
                        let ws_done = ws_click.clone();
                        let mods_done = mods_click.clone();
                        let stack_done = stack_click.clone();
                        let refresh_config_done = refresh_config_click.clone();
                        let info_done = info.clone();
                        let id_for_switch = id_owned.clone();
                        run_with_config_dirty_guard(
                            &window_click,
                            &stack_click,
                            &dirty_click,
                            &gettext(
                                "You have unsaved configuration edits. Switch game without saving?",
                            ),
                            move || {
                                async_bridge::spawn_blocking_ui(
                                    move || {
                                        worker.request(json!({
                                            "type": "select-game-installation",
                                            "installation_id": id_for_switch
                                        }))?;
                                        let _ = worker.request(json!({"type": "open-mods"}));
                                        Ok::<(), String>(())
                                    },
                                    move |res| {
                                        if matches!(res, Some(Ok(()))) {
                                            ws_done.set_profile(None);
                                            ws_done.set_active_installation(Some(info_done));
                                            mods_done.trigger();
                                            if stack_done
                                                .upgrade()
                                                .and_then(|stack| stack.visible_child_name())
                                                .as_deref()
                                                == Some("configuration")
                                            {
                                                refresh_config_done.trigger();
                                            }
                                        }
                                    },
                                );
                            },
                        );
                    });
                    content_for_ui.append(&btn);
                }
                if !any_game {
                    let none_lbl = Label::builder()
                        .label(gettext("No games added yet."))
                        .xalign(0.0)
                        .css_classes(["dimmed", "caption"])
                        .build();
                    content_for_ui.append(&none_lbl);
                }

                let sep = gtk::Separator::new(Orientation::Horizontal);
                sep.set_margin_top(4);
                sep.set_margin_bottom(4);
                content_for_ui.append(&sep);

                let presets_heading = Label::builder()
                    .label(gettext("Presets"))
                    .xalign(0.0)
                    .css_classes(["caption", "dimmed", "heading"])
                    .build();
                content_for_ui.append(&presets_heading);

                let profiles = profiles_res
                    .ok()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                let active_install = workspace_for_ui.active_installation_id();
                let active_game = workspace_for_ui.active_game_id();
                let mut any_preset = false;
                for profile in &profiles {
                    let Some(pid) = profile.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(pname) = profile.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    let target = ProfileTargetUi::from_json(profile.get("target"));
                    let matches = match &target {
                        ProfileTargetUi::Installation { installation_id } => {
                            active_install.as_deref() == Some(installation_id.as_str())
                        }
                        ProfileTargetUi::Game { game_id } => {
                            active_game.as_deref() == Some(game_id.as_str())
                        }
                        ProfileTargetUi::Unassigned => active_install.is_none(),
                    };
                    if !matches {
                        continue;
                    }
                    any_preset = true;
                    let is_current = profile
                        .get("is_current")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let row_box = GtkBox::new(Orientation::Horizontal, 8);
                    let lbl = Label::builder()
                        .label(pname)
                        .xalign(0.0)
                        .hexpand(true)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .build();
                    row_box.append(&lbl);
                    if is_current {
                        row_box.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    let btn = Button::builder().child(&row_box).build();
                    btn.add_css_class("flat");
                    let window_click = window_for_ui.clone();
                    let manager_click = manager_for_ui.clone();
                    let ws_click = workspace_for_ui.clone();
                    let mods_click = open_mods_for_ui.clone();
                    let stack_click = stack_for_ui.clone();
                    let dirty_click = config_dirty_for_ui.clone();
                    let refresh_config_click = refresh_config_for_ui.clone();
                    let pop_click = popover_weak.clone();
                    let pid_owned = pid.to_owned();
                    let pname_owned = pname.to_owned();
                    btn.connect_clicked(move |_| {
                        if let Some(pop) = pop_click.upgrade() {
                            pop.popdown();
                        }
                        if is_current {
                            return;
                        }
                        let manager_for_switch = manager_click.clone();
                        let ws_done = ws_click.clone();
                        let mods_done = mods_click.clone();
                        let stack_done = stack_click.clone();
                        let refresh_config_done = refresh_config_click.clone();
                        let pid_for_switch = pid_owned.clone();
                        let next_name = pname_owned.clone();
                        run_with_config_dirty_guard(
                            &window_click,
                            &stack_click,
                            &dirty_click,
                            &gettext(
                                "You have unsaved configuration edits. Switch preset without saving?",
                            ),
                            move || {
                                async_bridge::request_async(
                                    &manager_for_switch,
                                    json!({
                                        "type": "select-profile",
                                        "profile_id": pid_for_switch
                                    }),
                                    move |res| {
                                        if res.is_ok() {
                                            ws_done.set_profile(Some(next_name));
                                            mods_done.trigger();
                                            if stack_done
                                                .upgrade()
                                                .and_then(|stack| stack.visible_child_name())
                                                .as_deref()
                                                == Some("configuration")
                                            {
                                                refresh_config_done.trigger();
                                            }
                                        }
                                    },
                                );
                            },
                        );
                    });
                    content_for_ui.append(&btn);
                }
                if !any_preset {
                    let none_lbl = Label::builder()
                        .label(gettext("No presets for this game yet."))
                        .xalign(0.0)
                        .css_classes(["dimmed", "caption"])
                        .build();
                    content_for_ui.append(&none_lbl);
                }

                let manage_btn = Button::with_label(&gettext("Manage Presets…"));
                manage_btn.add_css_class("flat");
                manage_btn.set_margin_top(4);
                let pop_manage = popover_weak.clone();
                let stack_manage = stack_for_ui.clone();
                manage_btn.connect_clicked(move |_| {
                    if let Some(pop) = pop_manage.upgrade() {
                        pop.popdown();
                    }
                    if let Some(stack) = stack_manage.upgrade() {
                        stack.set_visible_child_name("profiles");
                    }
                });
                content_for_ui.append(&manage_btn);
            },
        );
    });
}

fn synchronize_navigation_state(
    stack: &ViewStack,
    content_page: &NavigationPage,
    split_view: &NavigationSplitView,
    workspace: &WorkspaceContext,
) {
    let current = stack.visible_child_name();
    let (section_title, game_scoped) = match current.as_deref() {
        Some("profiles") => (gettext("Presets"), true),
        Some("mods") => (gettext("Mods"), true),
        Some("configuration") => (gettext("Configuration"), true),
        Some("settings") => (gettext("Settings"), false),
        _ => (gettext("Library"), false),
    };
    content_page.set_title(&section_title);
    workspace.set_section(&section_title, game_scoped);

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
