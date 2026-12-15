mod editor;
mod fields;
mod profiles;

use editor::open_editor;
use fields::confirmation_dialog;
use fields::edit_fields;
use fields::interpolate_error;
use fields::interpolate_profile;
use fields::reload_profile_configuration;
use fields::revision_matches;
use profiles::refresh_rows;

use adw::ApplicationWindow;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use gettextrs::gettext;
use gtk::{
    AlertDialog, Box as GtkBox, Button, Label, Orientation, ScrolledWindow, TextView, Window,
    prelude::*,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

const MAX_CONFIGURATION_BYTES: usize = 1024 * 1024;

pub fn add_configuration_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
) {
    let content = page_content(
        &gettext("Configuration"),
        &gettext("Edit JSON overrides stored with the active profile."),
    );

    let note = Label::builder()
        .label(gettext(
            "Waypoint stores these JSON values in the selected profile. No runtime-verified game adapter currently applies them to a game.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    note.add_css_class("card");
    note.add_css_class("waypoint-card");
    content.append(&note);

    let status = Label::builder().wrap(true).xalign(0.0).build();
    content.append(&status);
    let rows = GtkBox::new(Orientation::Vertical, 8);
    content.append(&rows);

    match manager {
        Ok(manager) => {
            let generation = Rc::new(Cell::new(0_u64));
            let refresh = make_refresh_action(
                manager.clone(),
                &rows,
                &status,
                parent,
                Rc::clone(&navigation_enabled),
                Rc::clone(&generation),
            );
            let refresh_button = Button::with_label(&gettext("Refresh configuration list"));
            refresh_button.connect_clicked({
                let refresh = Rc::clone(&refresh);
                move |_| refresh()
            });
            refresh_button.set_halign(gtk::Align::Start);
            content.append(&refresh_button);
            let refresh_for_navigation = Rc::clone(&refresh);
            let navigation_for_navigation = Rc::clone(&navigation_enabled);
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("configuration")
                    && navigation_for_navigation.get()
                {
                    refresh_for_navigation();
                }
            });
            refresh();
        }
        Err(error) => status.set_text(&format!(
            "{}: {error}",
            gettext("Configuration manager unavailable")
        )),
    }

    let page = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&content)
        .build();
    stack.add_titled_with_icon(
        &page,
        Some("configuration"),
        &gettext("Configuration"),
        "preferences-other-symbolic",
    );
}

fn page_content(title: &str, subtitle: &str) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 14);
    content.set_margin_top(28);
    content.set_margin_bottom(28);
    content.set_margin_start(32);
    content.set_margin_end(32);
    let heading = Label::builder()
        .label(title)
        .xalign(0.0)
        .css_classes(["title-1"])
        .build();
    let summary = Label::builder()
        .label(subtitle)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed"])
        .build();
    content.append(&heading);
    content.append(&summary);
    content
}

fn make_refresh_action(
    manager: ManagerClient,
    rows: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    navigation_enabled: Rc<Cell<bool>>,
    generation: Rc<Cell<u64>>,
) -> Rc<dyn Fn()> {
    let rows = rows.downgrade();
    let status = status.downgrade();
    let parent = parent.downgrade();
    Rc::new(move || {
        if let (Some(rows), Some(status), Some(parent)) =
            (rows.upgrade(), status.upgrade(), parent.upgrade())
        {
            refresh_rows(
                &manager,
                &rows,
                &status,
                &parent,
                Rc::clone(&navigation_enabled),
                Rc::clone(&generation),
            );
        }
    })
}
