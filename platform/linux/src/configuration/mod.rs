mod editor;
mod fields;
mod profiles;

use editor::load_package_editor;
use fields::confirmation_dialog;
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
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use adw::ApplicationWindow;
use adw::prelude::*;
use gettextrs::gettext;
use gtk::{
    AlertDialog, Box as GtkBox, Button, DropDown, Label, Orientation, ScrolledWindow, StringList,
    TextView, ToggleButton, Window,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

const MAX_CONFIGURATION_BYTES: usize = 1024 * 1024;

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
    navigation_enabled: Rc<Cell<bool>>,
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

pub fn add_configuration_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
) -> Rc<dyn Fn(String)> {
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let header_bar = GtkBox::new(Orientation::Horizontal, 12);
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

    let body = GtkBox::new(Orientation::Horizontal, 16);
    body.set_hexpand(true);
    body.set_vexpand(true);

    let package_rows = GtkBox::new(Orientation::Vertical, 6);
    let package_scroll = ScrolledWindow::builder()
        .min_content_width(230)
        .max_content_width(270)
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

    body.append(&package_scroll);
    body.append(&editor_scroll);
    content.append(&body);

    let open_package: Rc<dyn Fn(String)> = match manager {
        Ok(manager) => {
            let ws = ConfigWorkspace {
                manager,
                parent: parent.clone(),
                navigation_enabled: Rc::clone(&navigation_enabled),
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
                refresh_workspace(&ws_for_refresh);
            });

            let ws_for_nav = ws.clone();
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("configuration")
                    && ws_for_nav.navigation_enabled.get()
                {
                    refresh_workspace(&ws_for_nav);
                }
            });
            refresh_workspace(&ws);

            let ws_for_open = ws;
            Rc::new(move |package_id: String| {
                *ws_for_open.pending_package.borrow_mut() = Some(package_id);
                if ws_for_open.navigation_enabled.get() {
                    refresh_workspace(&ws_for_open);
                }
            })
        }
        Err(error) => {
            refresh_button.set_sensitive(false);
            status.set_text(&format!(
                "{}: {error}",
                gettext("Configuration manager unavailable")
            ));
            Rc::new(|_| {})
        }
    };

    stack.add_titled_with_icon(
        &content,
        Some("configuration"),
        &gettext("Configuration"),
        "preferences-other-symbolic",
    );
    open_package
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
