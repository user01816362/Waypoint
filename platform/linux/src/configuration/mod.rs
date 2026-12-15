mod cfg_form;
mod editor;
mod fields;
mod json_editor;
mod profiles;

use editor::load_package_editor;
use fields::edit_fields;
use fields::interpolate_error;
use fields::interpolate_profile;
use fields::reload_profile_configuration;
use fields::revision_matches;
use profiles::refresh_workspace;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use adw::{ApplicationWindow, Breakpoint, OverlaySplitView, prelude::*};
use gettextrs::gettext;
use gtk::{
    Box as GtkBox, Button, CheckButton, DropDown, Label, Orientation, ScrolledWindow, StringList,
    TextView, ToggleButton, Window,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

use crate::{
    WorkspaceContext,
    async_bridge::{request_async, spawn_blocking_ui},
    dialogs::{confirm_action, confirm_discard_unsaved, open_local_folder},
};

const MAX_CONFIGURATION_BYTES: usize = 1024 * 1024;

#[derive(Clone, Default)]
pub(crate) struct ConfigDirtyState(Rc<Cell<bool>>);

impl ConfigDirtyState {
    pub(crate) fn is_dirty(&self) -> bool {
        self.0.get()
    }

    pub(crate) fn set_dirty(&self, dirty: bool) {
        self.0.set(dirty);
    }

    pub(crate) fn clear(&self) {
        self.0.set(false);
    }
}

#[derive(Clone)]
struct ConfigPackageSummary {
    package_id: String,
    version: String,
    has_override: bool,
    config_json: String,
}

#[derive(Clone)]
struct ConfigWorkspace {
    manager: ManagerClient,
    parent: ApplicationWindow,
    workspace: WorkspaceContext,
    navigation_enabled: Rc<Cell<bool>>,
    dirty: ConfigDirtyState,
    split_view: OverlaySplitView,
    profile_generation: Rc<Cell<u64>>,
    editor_generation: Rc<Cell<u64>>,
    pending_package: Rc<RefCell<Option<String>>>,
    selected_package: Rc<RefCell<Option<String>>>,
    profile_label: Label,
    status: Label,
    package_rows: GtkBox,
    package_buttons: Rc<RefCell<Vec<(String, Button)>>>,
    editor_host: GtkBox,
}

impl ConfigWorkspace {
    fn set_status(&self, message: &str) {
        self.status.set_text(message);
    }
}

pub(crate) fn add_configuration_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    workspace: WorkspaceContext,
    navigation_enabled: Rc<Cell<bool>>,
    dirty: ConfigDirtyState,
    narrow_layout: &Breakpoint,
) -> (Rc<dyn Fn(String)>, Rc<dyn Fn()>) {
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let header_bar = GtkBox::new(Orientation::Horizontal, 10);
    let packages_toggle = ToggleButton::builder()
        .icon_name("sidebar-show-symbolic")
        .css_classes(["flat"])
        .valign(gtk::Align::Center)
        .visible(false)
        .build();
    let toggle_label = gettext("Show package list");
    packages_toggle.set_tooltip_text(Some(&toggle_label));
    packages_toggle.update_property(&[gtk::accessible::Property::Label(&toggle_label)]);
    header_bar.append(&packages_toggle);

    let title_box = GtkBox::new(Orientation::Vertical, 2);
    title_box.set_hexpand(true);
    let heading = Label::builder()
        .label(gettext("Configuration"))
        .xalign(0.0)
        .css_classes(["title-1"])
        .build();
    let profile_label = Label::builder()
        .label(gettext("Edit .cfg/.ini files and JSON overrides."))
        .xalign(0.0)
        .wrap(true)
        .css_classes(["dimmed", "caption"])
        .build();
    title_box.append(&heading);
    title_box.append(&profile_label);
    header_bar.append(&title_box);

    let refresh_button = Button::from_icon_name("view-refresh-symbolic");
    refresh_button.add_css_class("flat");
    refresh_button.set_valign(gtk::Align::Center);
    let refresh_label = gettext("Refresh configuration list");
    refresh_button.set_tooltip_text(Some(&refresh_label));
    refresh_button.update_property(&[gtk::accessible::Property::Label(&refresh_label)]);
    header_bar.append(&refresh_button);
    content.append(&header_bar);

    let status = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    content.append(&status);

    let package_rows = GtkBox::new(Orientation::Vertical, 6);
    package_rows.set_margin_end(8);
    let package_scroll = ScrolledWindow::builder()
        .min_content_width(210)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&package_rows)
        .build();

    let editor_host = GtkBox::new(Orientation::Vertical, 12);
    editor_host.set_hexpand(true);
    editor_host.set_vexpand(true);
    let editor_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&editor_host)
        .build();

    let split_view = OverlaySplitView::builder()
        .sidebar(&package_scroll)
        .content(&editor_scroll)
        .min_sidebar_width(210.0)
        .max_sidebar_width(270.0)
        .sidebar_width_fraction(0.28)
        .show_sidebar(true)
        .hexpand(true)
        .vexpand(true)
        .build();
    split_view
        .bind_property("show-sidebar", &packages_toggle, "active")
        .bidirectional()
        .sync_create()
        .build();
    split_view
        .bind_property("collapsed", &packages_toggle, "visible")
        .sync_create()
        .build();

    narrow_layout.add_setter(&split_view, "collapsed", Some(&true.to_value()));

    content.append(&split_view);

    let (open_package, reload_config): (Rc<dyn Fn(String)>, Rc<dyn Fn()>) = match manager {
        Ok(manager) => {
            let ws = ConfigWorkspace {
                manager,
                parent: parent.clone(),
                workspace,
                navigation_enabled: Rc::clone(&navigation_enabled),
                dirty,
                split_view,
                profile_generation: Rc::new(Cell::new(0_u64)),
                editor_generation: Rc::new(Cell::new(0_u64)),
                pending_package: Rc::new(RefCell::new(None)),
                selected_package: Rc::new(RefCell::new(None)),
                profile_label,
                status,
                package_rows,
                package_buttons: Rc::new(RefCell::new(Vec::new())),
                editor_host,
            };

            let ws_for_refresh = ws.clone();
            refresh_button.connect_clicked(move |_| {
                if ws_for_refresh.dirty.is_dirty() {
                    let ws_for_discard = ws_for_refresh.clone();
                    confirm_discard_unsaved(
                        &ws_for_refresh.parent,
                        &gettext("Discard unsaved changes?"),
                        &gettext("You have unsaved configuration edits. Refresh and discard them?"),
                        move || {
                            ws_for_discard.dirty.clear();
                            refresh_workspace(&ws_for_discard);
                        },
                        || {},
                    );
                } else {
                    refresh_workspace(&ws_for_refresh);
                }
            });

            let ws_for_nav = ws.clone();
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("configuration")
                    && ws_for_nav.navigation_enabled.get()
                    && !ws_for_nav.dirty.is_dirty()
                {
                    refresh_workspace(&ws_for_nav);
                }
            });
            refresh_workspace(&ws);

            let ws_for_reload = ws.clone();
            let reload_config: Rc<dyn Fn()> = Rc::new(move || {
                *ws_for_reload.pending_package.borrow_mut() = None;
                *ws_for_reload.selected_package.borrow_mut() = None;
                if ws_for_reload.navigation_enabled.get() {
                    refresh_workspace(&ws_for_reload);
                }
            });

            let ws_for_open = ws;
            let stack_for_open = stack.downgrade();
            let open_package: Rc<dyn Fn(String)> = Rc::new(move |package_id: String| {
                let on_config = stack_for_open
                    .upgrade()
                    .and_then(|stack| stack.visible_child_name())
                    .as_deref()
                    == Some("configuration");
                if ws_for_open.dirty.is_dirty() {
                    let ws_for_discard = ws_for_open.clone();
                    confirm_discard_unsaved(
                        &ws_for_open.parent,
                        &gettext("Discard unsaved changes?"),
                        &gettext(
                            "You have unsaved configuration edits. Switch to another package?",
                        ),
                        move || {
                            ws_for_discard.dirty.clear();
                            *ws_for_discard.pending_package.borrow_mut() = Some(package_id);
                            if on_config && ws_for_discard.navigation_enabled.get() {
                                refresh_workspace(&ws_for_discard);
                            }
                        },
                        || {},
                    );
                } else {
                    *ws_for_open.pending_package.borrow_mut() = Some(package_id);
                    if on_config && ws_for_open.navigation_enabled.get() {
                        refresh_workspace(&ws_for_open);
                    }
                }
            });
            (open_package, reload_config)
        }
        Err(error) => {
            refresh_button.set_sensitive(false);
            status.set_text(&format!(
                "{}: {error}",
                gettext("Configuration manager unavailable")
            ));
            (Rc::new(|_| {}), Rc::new(|| {}))
        }
    };

    stack.add_titled_with_icon(
        &content,
        Some("configuration"),
        &gettext("Configuration"),
        "preferences-other-symbolic",
    );
    (open_package, reload_config)
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
