mod actions;
mod cards;
mod installations;

use actions::confirm_remove_installation;
use actions::start_standard_handoff;
use cards::render_installations;
use installations::parse_installations;
use installations::parse_single_installation;
pub(super) use installations::valid_game_id;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use adw::{ApplicationWindow, ViewStack};
use gettextrs::{gettext, ngettext};
use gtk::{
    AlertDialog, Box as GtkBox, Button, FileDialog, FlowBox, FlowBoxChild, Label, Orientation,
    ScrolledWindow, gio, prelude::*,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

struct InstallationRow {
    id: String,
    game_id: Option<String>,
    display_name: String,
    path: String,
    source: String,
    provider_product_id: Option<String>,
    provider_build_id: Option<String>,
    identity_status: String,
    identity_evidence: Vec<String>,
    selected: bool,
    present: bool,
    standard_launch_available: bool,
    standard_launch_unavailable_reason: Option<String>,
}

pub(super) fn add_library_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
    workspace: crate::WorkspaceContext,
    on_open_mods: crate::OpenModsAction,
) {
    let content = GtkBox::new(Orientation::Vertical, 14);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(28);
    content.set_margin_end(28);

    let header_bar = GtkBox::new(Orientation::Horizontal, 12);
    let heading = Label::builder()
        .label(gettext("Library"))
        .xalign(0.0)
        .hexpand(true)
        .build();
    heading.add_css_class("title-1");
    header_bar.append(&heading);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_valign(gtk::Align::Center);
    let choose_folder = Button::with_label(&gettext("Add Folder…"));
    choose_folder.add_css_class("suggested-action");
    let discover = Button::with_label(&gettext("Scan Stores"));
    discover.set_tooltip_text(Some(&gettext(
        "Read available store and launcher metadata without modifying game files.",
    )));
    let refresh = Button::from_icon_name("view-refresh-symbolic");
    let refresh_label = gettext("Refresh library");
    refresh.set_tooltip_text(Some(&refresh_label));
    refresh.update_property(&[gtk::accessible::Property::Label(&refresh_label)]);
    actions.append(&choose_folder);
    actions.append(&discover);
    actions.append(&refresh);
    header_bar.append(&actions);
    content.append(&header_bar);

    let status = Label::builder()
        .label(gettext("Loading saved game installations…"))
        .wrap(true)
        .xalign(0.0)
        .build();
    status.add_css_class("dimmed");
    status.add_css_class("caption");
    content.append(&status);

    let prompt = gettext("Search games or folders");
    let search = gtk::Entry::builder()
        .placeholder_text(&prompt)
        .visible(false)
        .build();
    search.update_property(&[gtk::accessible::Property::Label(prompt.as_str())]);
    let empty_filter = Label::new(Some(&gettext("No matching games")));
    empty_filter.add_css_class("dimmed");
    empty_filter.set_visible(false);
    content.append(&search);
    content.append(&empty_filter);

    let grid = FlowBox::builder()
        .min_children_per_line(1)
        .max_children_per_line(3)
        .homogeneous(true)
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(12)
        .row_spacing(12)
        .valign(gtk::Align::Start)
        .hexpand(true)
        .build();
    let empty_state = GtkBox::new(Orientation::Vertical, 12);
    empty_state.set_visible(false);
    let scroll_body = GtkBox::new(Orientation::Vertical, 12);
    scroll_body.append(&empty_state);
    scroll_body.append(&grid);

    let rows = Rc::new(LibraryRows {
        stack: stack.downgrade(),
        grid,
        empty_state,
        search: search.downgrade(),
        empty_filter,
        cards: RefCell::default(),
        workspace,
        on_open_mods,
    });
    let weak = Rc::downgrade(&rows);
    search.connect_changed(move |_| {
        if let Some(rows) = weak.upgrade() {
            rows.filter();
        }
    });
    let scroller = ScrolledWindow::builder()
        .child(&scroll_body)
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    content.append(&scroller);

    let Some(manager) = manager.ok() else {
        status.set_text(&gettext("Could not connect to the Waypoint manager."));
        stack.add_titled_with_icon(
            &content,
            Some("library"),
            &gettext("Library"),
            "applications-games-symbolic",
        );
        return;
    };

    let manager_for_refresh = manager.clone();
    let rows_for_refresh = rows.clone();
    let status_for_refresh = status.clone();
    refresh.connect_clicked(move |button| {
        refresh_installations(
            &manager_for_refresh,
            &rows_for_refresh,
            &status_for_refresh,
            button,
            None,
        );
    });

    let manager_for_nav = manager.clone();
    let rows_for_nav = rows.clone();
    let status_for_nav = status.clone();
    let refresh_for_nav = refresh.clone();
    stack.connect_visible_child_name_notify(move |stack| {
        if stack.visible_child_name().as_deref() == Some("library")
            && refresh_for_nav.is_sensitive()
        {
            refresh_installations(
                &manager_for_nav,
                &rows_for_nav,
                &status_for_nav,
                &refresh_for_nav,
                None,
            );
        }
    });

    let manager_for_discovery = manager.clone();
    let rows_for_discovery = rows.clone();
    let status_for_discovery = status.clone();
    let refresh_for_discovery = refresh.clone();
    discover.connect_clicked(move |button| {
        button.set_sensitive(false);
        let manager_for_render = manager_for_discovery.clone();
        let rows_for_render = rows_for_discovery.clone();
        let status_for_render = status_for_discovery.clone();
        let button_for_render = button.clone();
        let refresh_for_render = refresh_for_discovery.clone();
        submit_command(
            &manager_for_discovery,
            json!({"type": "discover-games"}),
            &status_for_discovery,
            gettext("Scanning installed games…"),
            move |result| {
                button_for_render.set_sensitive(true);
                match result {
                    Ok(response)
                        if response
                            .get("game_files_modified")
                            .and_then(Value::as_bool)
                            == Some(false)
                            && response
                                .get("modded_launch_available")
                                .and_then(Value::as_bool)
                                == Some(false)
                            && response
                                .get("total_installations")
                                .and_then(Value::as_u64)
                                .zip(response.get("installations").and_then(Value::as_array))
                                .is_some_and(|(total, installations)| {
                                    total >= installations.len() as u64
                                        && installations
                                            .iter()
                                            .all(|value| parse_single_installation(value).is_ok())
                                }) =>
                    {
                        let warnings = response
                            .get("provider_warnings")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        let message = if warnings == 0 {
                            gettext("Store discovery completed. Game files were not modified.")
                        } else {
                            crate::interpolate(
                                gettext("Store discovery completed with {count} warning(s)."),
                                &[("count", &warnings.to_string())],
                            )
                        };
                        status_for_render.set_text(&message);
                        refresh_installations(
                            &manager_for_render,
                            &rows_for_render,
                            &status_for_render,
                            &refresh_for_render,
                            Some(message),
                        );
                    }
                    Ok(_) => status_for_render.set_text(&gettext(
                        "Store discovery returned an unexpected result; the library was not refreshed.",
                    )),
                    Err(error) => status_for_render.set_text(&format_message(
                        gettext("Store discovery failed: {detail}"),
                        &error,
                    )),
                }
            },
        );
    });

    let manager_for_picker = manager.clone();
    let rows_for_picker = rows.clone();
    let status_for_picker = status.clone();
    let window_for_picker = window.clone();
    let refresh_for_picker = refresh.clone();
    choose_folder.connect_clicked(move |button| {
        button.set_sensitive(false);
        let dialog = FileDialog::builder()
            .title(gettext("Choose Game Folder"))
            .build();
        let parent = window_for_picker.clone();
        let manager = manager_for_picker.clone();
        let rows = rows_for_picker.clone();
        let status = status_for_picker.clone();
        let refresh_button = refresh_for_picker.clone();
        let button = button.clone();
        dialog.select_folder(
            Some(&parent),
            None::<&gio::Cancellable>,
            move |result| {
                let folder_path = match result {
                    Ok(folder) => match folder.path() {
                        Some(path) => path,
                        None => {
                            button.set_sensitive(true);
                            status.set_text(&gettext(
                                "Choose a local game folder. Remote locations are not supported.",
                            ));
                            return;
                        }
                    },
                    Err(error) => {
                        button.set_sensitive(true);
                        status.set_text(&format_message(
                            gettext("Folder selection canceled or failed: {detail}"),
                            &error.to_string(),
                        ));
                        return;
                    }
                };
                let manager_for_render = manager.clone();
                let rows_for_render = rows.clone();
                let status_for_render = status.clone();
                let refresh_for_render = refresh_button.clone();
                submit_command(
                    &manager,
                    json!({
                        "type": "add-game-installation",
                        "path": folder_path.to_string_lossy()
                    }),
                    &status,
                    gettext("Checking and saving the selected game folder…"),
                    move |result| match result {
                        Ok(installation) if parse_single_installation(&installation).is_ok() => {
                            button.set_sensitive(true);
                            let fallback = gettext("game");
                            let name = installation
                                .get("display_name")
                                .and_then(Value::as_str)
                                .unwrap_or(&fallback);
                            let message = format_message(
                                gettext("Added {detail} to the library."),
                                name,
                            );
                            status_for_render.set_text(&message);
                            refresh_installations(
                                &manager_for_render,
                                &rows_for_render,
                                &status_for_render,
                                &refresh_for_render,
                                Some(message),
                            );
                        }
                        Ok(_) => {
                            button.set_sensitive(true);
                            set_live_status(
                                &status_for_render,
                                &gettext(
                                    "The manager returned an invalid game installation; refresh the library.",
                                ),
                            );
                        }
                        Err(error) => {
                            button.set_sensitive(true);
                            status_for_render.set_text(&format_message(
                                gettext("Could not add this game folder: {detail}"),
                                &error,
                            ));
                        }
                    },
                );
            },
        );
    });

    refresh_installations(&manager, &rows, &status, &refresh, None);
    stack.add_titled_with_icon(
        &content,
        Some("library"),
        &gettext("Library"),
        "applications-games-symbolic",
    );
}

fn refresh_installations(
    manager: &ManagerClient,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
    completion_status: Option<String>,
) {
    refresh_button.set_sensitive(false);
    set_live_status(status, &gettext("Loading saved game installations…"));
    let manager_for_worker = manager.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let installations = manager_for_worker.request(json!({"type": "list-game-installations"}));
        let profiles = manager_for_worker
            .request(json!({"type": "list-profiles"}))
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        let _ = sender.send((installations, profiles));
    });

    let manager_for_render = manager.clone();
    let rows_for_render = rows.clone();
    let status_for_render = status.clone();
    let button_for_render = refresh_button.clone();
    let mut completion = completion_status;
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok((result, profiles)) => {
                button_for_render.set_sensitive(true);
                match result {
                    Ok(response) => {
                        render_installations(
                            &manager_for_render,
                            &response,
                            &profiles,
                            &rows_for_render,
                            &status_for_render,
                            &button_for_render,
                        );
                        if let Some(message) = completion.take() {
                            set_live_status(&status_for_render, &message);
                        }
                    }
                    Err(error) => {
                        clear_installation_rows(&rows_for_render);
                        set_live_status(
                            &status_for_render,
                            &format_message(
                                gettext("Could not load game installations: {detail}"),
                                &error,
                            ),
                        );
                    }
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                button_for_render.set_sensitive(true);
                set_live_status(
                    &status_for_render,
                    &gettext("The Waypoint manager stopped before returning a result."),
                );
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

pub(super) fn submit_command(
    manager: &ManagerClient,
    command: Value,
    status: &Label,
    pending: String,
    completed: impl FnOnce(Result<Value, String>) + 'static,
) {
    set_live_status(status, &pending);
    let status_for_announcement = status.clone();
    let manager = manager.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });

    let mut completed = Some(completed);
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some(completed) = completed.take() {
                    completed(result);
                }
                let message = status_for_announcement.text();
                set_live_status(&status_for_announcement, &message);
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                if let Some(completed) = completed.take() {
                    completed(Err(gettext(
                        "The Waypoint manager stopped before returning a result.",
                    )));
                }
                let message = status_for_announcement.text();
                set_live_status(&status_for_announcement, &message);
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

struct LibraryRows {
    stack: gtk::glib::WeakRef<ViewStack>,
    grid: FlowBox,
    empty_state: GtkBox,
    search: gtk::glib::WeakRef<gtk::Entry>,
    empty_filter: Label,
    cards: RefCell<Vec<(FlowBoxChild, String)>>,
    workspace: crate::WorkspaceContext,
    on_open_mods: crate::OpenModsAction,
}

impl LibraryRows {
    fn open_mods(&self) {
        self.on_open_mods.trigger();
        if let Some(stack) = self.stack.upgrade() {
            stack.set_visible_child_name("mods");
        }
    }

    fn filter(&self) {
        let Some(search) = self.search.upgrade() else {
            return;
        };
        let query = search.text().trim().to_lowercase();
        let cards = self.cards.borrow();
        search.set_visible(!cards.is_empty());
        let mut any = false;
        for (item, key) in cards.iter() {
            let visible = key.contains(&query);
            item.set_visible(visible);
            any |= visible;
        }
        self.empty_filter.set_visible(!cards.is_empty() && !any);
    }
}

fn clear_installation_rows(rows: &Rc<LibraryRows>) {
    rows.cards.borrow_mut().clear();
    rows.filter();
    rows.grid.remove_all();
    while let Some(child) = rows.empty_state.first_child() {
        rows.empty_state.remove(&child);
    }
    rows.empty_state.set_visible(false);
    rows.grid.set_visible(true);
}

fn set_live_status(status: &Label, message: &str) {
    status.set_text(message);
    status.announce(message, gtk::AccessibleAnnouncementPriority::Medium);
}

fn format_message(template: String, detail: &str) -> String {
    super::interpolate(template, &[("detail", detail)])
}
