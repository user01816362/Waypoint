use std::{
    cell::RefCell,
    collections::BTreeSet,
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use adw::{ApplicationWindow, ViewStack};
use gettextrs::{gettext, ngettext};
use gtk::{
    AlertDialog, Box as GtkBox, Button, FileDialog, Label, Orientation, ScrolledWindow, gio,
    prelude::*,
};
use serde_json::{Value, json};
use waypoint_desktop_ffi::ManagerClient;

struct InstallationRow {
    id: String,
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

fn parse_installations(response: &Value) -> Result<Vec<InstallationRow>, ()> {
    let values = response
        .get("installations")
        .and_then(Value::as_array)
        .ok_or(())?;
    let mut rows = Vec::with_capacity(values.len());
    let mut ids = BTreeSet::new();
    let mut selected_count = 0_usize;
    for value in values {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or(())?;
        let game_id_value = value.get("game_id").ok_or(())?;
        let game_id: Option<String> = match game_id_value {
            Value::Null => None,
            Value::String(game_id) if valid_game_id(game_id) => Some(game_id.clone()),
            _ => return Err(()),
        };
        let display_name = value
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or(())?;
        let path = value
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| std::path::Path::new(path).is_absolute())
            .ok_or(())?;
        let source = value.get("source").and_then(Value::as_str).ok_or(())?;
        let product_value = value.get("provider_product_id").ok_or(())?;
        let provider_product_id = if product_value.is_null() {
            None
        } else {
            Some(
                product_value
                    .as_str()
                    .filter(|product_id| {
                        !product_id.is_empty()
                            && product_id.len() <= 256
                            && product_id.chars().all(|character| {
                                character.is_ascii_alphanumeric()
                                    || matches!(character, '-' | '_' | '.')
                            })
                    })
                    .ok_or(())?
                    .to_owned(),
            )
        };
        let build_value = value.get("provider_build_id").ok_or(())?;
        let provider_build_id = if build_value.is_null() {
            None
        } else {
            Some(
                build_value
                    .as_str()
                    .filter(|build| {
                        !build.is_empty()
                            && build.len() <= 256
                            && !build.chars().any(char::is_control)
                    })
                    .ok_or(())?
                    .to_owned(),
            )
        };
        let identity_status = value
            .get("identity_status")
            .and_then(Value::as_str)
            .filter(|status| {
                matches!(
                    *status,
                    "provider-reported" | "game-validated" | "unidentified"
                )
            })
            .ok_or(())?
            .to_owned();
        let evidence = value
            .get("identity_evidence")
            .and_then(Value::as_array)
            .ok_or(())?;
        let identity_evidence = evidence
            .iter()
            .map(|entry| entry.as_str().map(str::to_owned).ok_or(()))
            .collect::<Result<Vec<_>, _>>()?;
        let is_selected = value
            .get("is_selected")
            .and_then(Value::as_bool)
            .ok_or(())?;
        let present = value.get("present").and_then(Value::as_bool).ok_or(())?;
        let standard_launch_available = value
            .get("standard_launch_available")
            .and_then(Value::as_bool)
            .ok_or(())?;
        let reason_value = value.get("standard_launch_unavailable_reason").ok_or(())?;
        let standard_launch_unavailable_reason = if reason_value.is_null() {
            None
        } else {
            Some(reason_value.as_str().ok_or(())?.to_owned())
        };
        let modded_launch_available = value
            .get("modded_launch_available")
            .and_then(Value::as_bool)
            .ok_or(())?;
        let compatibility_status = value
            .get("compatibility_status")
            .and_then(Value::as_str)
            .ok_or(())?;
        let valid_evidence = identity_evidence.iter().all(|evidence| {
            matches!(
                evidence.as_str(),
                "provider-product-id"
                    | "provider-display-name"
                    | "user-selected-folder"
                    | "game-adapter-match"
            )
        });
        let has_adapter_match = identity_evidence
            .iter()
            .any(|entry| entry == "game-adapter-match");
        let has_provider_id = identity_evidence
            .iter()
            .any(|entry| entry == "provider-product-id");
        let has_provider_name = identity_evidence
            .iter()
            .any(|entry| entry == "provider-display-name");
        let has_user_folder = identity_evidence
            .iter()
            .any(|entry| entry == "user-selected-folder");
        let numeric_product_id = provider_product_id.as_deref().is_some_and(|id| {
            !id.is_empty() && id.chars().all(|character| character.is_ascii_digit())
        });
        let provider_evidence_count = usize::from(has_provider_id) + usize::from(has_provider_name);
        let valid_provider_identity = source != "manual"
            && provider_product_id.is_some()
            && provider_evidence_count == 2
            && !has_user_folder
            && if source == "steam" {
                numeric_product_id
            } else {
                true
            };
        let valid_identity = match (source == "manual", identity_status.as_str()) {
            (false, "provider-reported") => {
                game_id.is_none()
                    && valid_provider_identity
                    && !has_adapter_match
                    && identity_evidence.len() == 2
            }
            (false, "game-validated") => {
                game_id.is_some()
                    && valid_provider_identity
                    && has_adapter_match
                    && identity_evidence.len() == 3
            }
            (true, "unidentified") => {
                game_id.is_none()
                    && provider_product_id.is_none()
                    && provider_build_id.is_none()
                    && !has_provider_id
                    && !has_provider_name
                    && has_user_folder
                    && !has_adapter_match
                    && identity_evidence.len() == 1
            }
            (true, "game-validated") => {
                game_id.is_some()
                    && provider_product_id.is_none()
                    && provider_build_id.is_none()
                    && !has_provider_id
                    && !has_provider_name
                    && has_user_folder
                    && has_adapter_match
            }
            _ => false,
        };

        if !valid_source_id(source)
            || identity_evidence.is_empty()
            || !valid_evidence
            || !valid_identity
            || identity_evidence.iter().collect::<BTreeSet<_>>().len() != identity_evidence.len()
            || modded_launch_available
            || compatibility_status != "unsupported"
            || standard_launch_available != standard_launch_unavailable_reason.is_none()
            || standard_launch_unavailable_reason
                .as_deref()
                .is_some_and(|reason| {
                    !matches!(
                        reason,
                        "installation-missing"
                            | "launcher-route-unavailable"
                            | "multiple-steam-installations"
                    )
                })
            || (!present
                && standard_launch_unavailable_reason.as_deref() != Some("installation-missing"))
            || (present
                && source != "steam"
                && standard_launch_unavailable_reason.as_deref()
                    != Some("launcher-route-unavailable"))
            || (standard_launch_available
                && (!present || source != "steam" || provider_product_id.is_none()))
            || (present
                && source == "steam"
                && !standard_launch_available
                && standard_launch_unavailable_reason.as_deref()
                    != Some("multiple-steam-installations"))
            || (is_selected && !present)
            || !ids.insert(id.to_owned())
        {
            return Err(());
        }
        selected_count += usize::from(is_selected);
        rows.push(InstallationRow {
            id: id.to_owned(),
            display_name: display_name.to_owned(),
            path: path.to_owned(),
            source: source.to_owned(),
            provider_product_id,
            provider_build_id,
            identity_status,
            identity_evidence,
            selected: is_selected,
            present,
            standard_launch_available,
            standard_launch_unavailable_reason,
        });
    }
    if selected_count > 1 {
        return Err(());
    }
    Ok(rows)
}

pub(super) fn valid_game_id(value: &str) -> bool {
    let Some(first) = value.as_bytes().first() else {
        return false;
    };
    value.len() <= 80
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

fn valid_source_id(value: &str) -> bool {
    let Some(first) = value.as_bytes().first() else {
        return false;
    };
    value.len() <= 64
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

fn parse_single_installation(response: &Value) -> Result<InstallationRow, ()> {
    let mut rows = parse_installations(&json!({ "installations": [response.clone()] }))?;
    if rows.len() != 1 {
        return Err(());
    }
    Ok(rows.remove(0))
}

pub(super) fn add_library_page(
    stack: &ViewStack,
    manager: Result<ManagerClient, String>,
    window: &ApplicationWindow,
) {
    let content = GtkBox::new(Orientation::Vertical, 16);
    content.set_margin_top(28);
    content.set_margin_bottom(28);
    content.set_margin_start(32);
    content.set_margin_end(32);

    let heading = Label::builder()
        .label(gettext("Library"))
        .xalign(0.0)
        .build();
    heading.add_css_class("title-1");
    content.append(&heading);
    let actions = super::responsive_row();
    let discover = Button::with_label(&gettext("Discover installed games"));
    discover.set_tooltip_text(Some(&gettext(
        "Read available store and launcher metadata. This does not change game files or verify mod support.",
    )));
    let choose_folder = Button::with_label(&gettext("Choose Game Folder"));
    let refresh = Button::with_label(&gettext("Refresh"));

    choose_folder.add_css_class("suggested-action");
    actions.append(&choose_folder);
    actions.append(&discover);
    actions.append(&refresh);
    content.append(&actions);

    let status = Label::builder()
        .label(gettext("Loading saved game installations…"))
        .wrap(true)
        .xalign(0.0)
        .build();
    status.add_css_class("dim-label");
    content.append(&status);

    let prompt = gettext("Search games or folders");
    let search = gtk::Entry::builder()
        .placeholder_text(&prompt)
        .visible(false)
        .build();
    search.update_property(&[gtk::accessible::Property::Label(prompt.as_str())]);
    let empty = Label::new(Some(&gettext("No matching games")));
    empty.set_visible(false);
    content.append(&search);
    content.append(&empty);
    let rows = Rc::new(LibraryRows {
        stack: stack.downgrade(),
        container: GtkBox::new(Orientation::Vertical, 10),
        search: search.downgrade(),
        empty,
        cards: RefCell::default(),
    });
    let weak = Rc::downgrade(&rows);
    search.connect_changed(move |_| {
        if let Some(rows) = weak.upgrade() {
            rows.filter();
        }
    });
    let scroller = ScrolledWindow::builder()
        .child(&rows.container)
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
            gettext("Searching available store and launcher records…"),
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
                            gettext("Store discovery completed. Some provider metadata could not be read ({count} warning(s)); other results were kept.")
                                .replace("{count}", &warnings.to_string())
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
                            let name = installation
                                .get("display_name")
                                .and_then(Value::as_str)
                                .unwrap_or("game");
                            status_for_render.set_text(&format_message(
                                gettext("Added {detail} to the Waypoint library. Game files were not modified."),
                                name,
                            ));
                            refresh_installations(
                                &manager_for_render,
                                &rows_for_render,
                                &status_for_render,
                                &refresh_for_render,
                                None,
                            );
                        }
                        Ok(_) => {
                            button.set_sensitive(true);
                            set_live_status(
                                &status_for_render,
                                &gettext("The manager returned an invalid game installation; refresh the library."),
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
    let manager_for_render = manager.clone();
    let rows_for_render = rows.clone();
    let status_for_render = status.clone();
    let button_for_render = refresh_button.clone();
    submit_command(
        manager,
        json!({"type": "list-game-installations"}),
        status,
        gettext("Loading saved game installations…"),
        move |result| {
            button_for_render.set_sensitive(true);
            match result {
                Ok(response) => {
                    render_installations(
                        &manager_for_render,
                        &response,
                        &rows_for_render,
                        &status_for_render,
                        &button_for_render,
                    );
                    if let Some(message) = completion_status {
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
        },
    );
}

fn render_installations(
    manager: &ManagerClient,
    response: &Value,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) {
    let installations = match parse_installations(response) {
        Ok(installations) => installations,
        Err(()) => {
            clear_installation_rows(rows);
            set_live_status(
                status,
                &gettext("The manager returned an invalid installation list."),
            );
            return;
        }
    };
    clear_installation_rows(rows);
    if installations.is_empty() {
        let empty = GtkBox::new(Orientation::Vertical, 12);
        empty.add_css_class("card");
        empty.set_margin_top(16);
        empty.set_margin_bottom(16);
        let icon = gtk::Image::from_icon_name("applications-games-symbolic");
        icon.set_pixel_size(48);
        icon.add_css_class("dim-label");
        icon.set_halign(gtk::Align::Center);
        let title = Label::builder()
            .label(gettext("No game installations yet"))
            .xalign(0.5)
            .build();
        title.add_css_class("title-3");
        let detail = Label::builder()
            .label(gettext(
                "Choose a game folder or scan installed games from your stores.",
            ))
            .wrap(true)
            .xalign(0.5)
            .build();
        empty.append(&icon);
        empty.append(&title);
        empty.append(&detail);
        rows.container.append(&empty);
        set_live_status(status, &gettext("No saved game installations."));
        return;
    }

    let count = u32::try_from(installations.len()).unwrap_or(u32::MAX);
    let summary = ngettext(
        "{count} saved game installation. Modded launch is unavailable.",
        "{count} saved game installations. Modded launch is unavailable.",
        count,
    );
    set_live_status(
        status,
        &super::interpolate(summary, &[("count", &installations.len().to_string())]),
    );
    for installation in installations {
        let id = installation.id.clone();
        let source = match installation.source.as_str() {
            "steam" => gettext("Steam"),
            "heroic-epic" => gettext("Heroic · Epic Games Store"),
            "heroic-gog" => gettext("Heroic · GOG"),
            "epic-launcher" => gettext("Epic Games Launcher"),
            "manual" => gettext("Manually added installation"),
            _ => gettext("Store or launcher installation"),
        };
        let selected = installation.selected;
        let present = installation.present;
        let standard_launch_available = installation.standard_launch_available;
        let game_build = installation
            .provider_build_id
            .as_deref()
            .map(|build| format_message(gettext("Build {detail}"), build))
            .unwrap_or_else(|| gettext("Build not detected"));
        let app_id = installation
            .provider_product_id
            .as_deref()
            .map(|product_id| format_message(gettext("Store product ID {detail}"), product_id))
            .unwrap_or_default();
        let identity_status = match installation.identity_status.as_str() {
            "provider-reported" => gettext("Store reported; game identity not verified"),
            "game-validated" => gettext("Game identity validated"),
            _ => gettext("Folder selected; game identity unknown"),
        };
        let evidence = installation
            .identity_evidence
            .iter()
            .map(|evidence| match evidence.as_str() {
                "provider-product-id" => gettext("Store product ID evidence"),
                "provider-display-name" => gettext("Store reported name evidence"),
                "user-selected-folder" => gettext("User-selected folder; identity not verified"),
                "game-adapter-match" => gettext("Matched a Waypoint game identity adapter"),
                other => other.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let status_line = if !present {
            gettext("Folder is currently unavailable")
        } else if selected {
            gettext("Active installation")
        } else {
            gettext("Available installation")
        };

        let card = GtkBox::new(Orientation::Vertical, 10);
        card.add_css_class("card");
        card.set_hexpand(true);
        let top = GtkBox::new(Orientation::Horizontal, 10);
        top.set_hexpand(true);
        let game_icon = gtk::Image::from_icon_name("applications-games-symbolic");
        game_icon.set_pixel_size(32);
        game_icon.set_valign(gtk::Align::Start);
        let identity = GtkBox::new(Orientation::Vertical, 4);
        identity.set_hexpand(true);
        let title = Label::builder()
            .label(&installation.display_name)
            .xalign(0.0)
            .build();
        title.add_css_class("title-3");
        let metadata = Label::builder()
            .label(if app_id.is_empty() {
                format!("{identity_status} · {game_build}")
            } else {
                format!("{identity_status} · {app_id} · {game_build}")
            })
            .wrap(true)
            .xalign(0.0)
            .selectable(true)
            .build();
        metadata.add_css_class("dim-label");
        identity.append(&title);
        let details = gtk::Expander::new(Some(&source));
        let evidence_label = Label::builder()
            .label(format_message(
                gettext("Identity evidence: {detail}"),
                &evidence,
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        evidence_label.add_css_class("dim-label");
        let badge = Label::new(Some(&status_line));
        if !selected && present {
            badge.add_css_class("dim-label");
        }
        badge.set_valign(gtk::Align::Start);
        top.append(&game_icon);
        top.append(&identity);
        top.append(&badge);

        let location = Label::builder()
            .label(&installation.path)
            .wrap(true)
            .selectable(true)
            .xalign(0.0)
            .build();
        location.add_css_class("dim-label");
        let actions = super::responsive_row();

        if present {
            let select = Button::with_label(&gettext("Manage Mods"));
            let manager_for_select = manager.clone();
            let status_for_select = status.clone();
            let rows_for_select = Rc::downgrade(rows);
            let button_for_select = refresh_button.clone();
            let installation_id = id.clone();
            select.connect_clicked(move |button| {
                if selected {
                    if let Some(stack) = rows_for_select.upgrade().and_then(|rows| rows.stack.upgrade()) {
                        stack.set_visible_child_name("mods");
                    }
                    return;
                }
                button.set_sensitive(false);
                let button_for_result = button.clone();
                let manager_for_render = manager_for_select.clone();
                let status_for_render = status_for_select.clone();
                let Some(rows_for_render) = rows_for_select.upgrade() else { return; };
                let refresh_for_render = button_for_select.clone();
                let installation_id_for_validation = installation_id.clone();
                submit_command(
                    &manager_for_select,
                    json!({
                        "type": "select-game-installation",
                        "installation_id": installation_id
                    }),
                    &status_for_select,
                    gettext("Selecting the active installation…"),
                    move |result| {
                        button_for_result.set_sensitive(true);
                        match result {
                            Ok(response)
                                if response.get("installation_id").and_then(Value::as_str)
                                    == Some(installation_id_for_validation.as_str())
                                    && response.get("selected").and_then(Value::as_bool) == Some(true) =>
                            {
                                refresh_installations(&manager_for_render, &rows_for_render, &status_for_render, &refresh_for_render, None);
                                if let Some(stack) = rows_for_render.stack.upgrade() {
                                    stack.set_visible_child_name("mods");
                                }
                            }
                            Ok(_) => set_live_status(&status_for_render, &gettext("The manager returned an unexpected selection result; refresh the library.")),
                            Err(error) => status_for_render.set_text(&format_message(
                                gettext("Could not select this installation: {detail}"),
                                &error,
                            )),
                        }
                    },
                );
            });
            actions.append(&select);
        }

        if standard_launch_available && present && selected {
            let launch = Button::with_label(&gettext("Standard Launch"));
            launch.set_tooltip_text(Some(&gettext(
                "Ask the system to open this game through Steam. Waypoint cannot confirm that the game starts.",
            )));
            let manager_for_launch = manager.clone();
            let status_for_launch = status.clone();
            let installation_id = id.clone();
            let provider_product_id = installation.provider_product_id.clone().unwrap_or_default();
            launch.connect_clicked(move |button| {
                button.set_sensitive(false);
                start_standard_handoff(
                    &manager_for_launch,
                    installation_id.clone(),
                    provider_product_id.clone(),
                    button,
                    &status_for_launch,
                );
            });
            actions.append(&launch);
        } else if standard_launch_available && present {
            let active_required = Label::new(Some(&gettext(
                "Set this installation as active before opening it through Steam.",
            )));
            active_required.set_wrap(true);
            active_required.add_css_class("dim-label");
            actions.append(&active_required);
        } else if installation.standard_launch_unavailable_reason.as_deref()
            == Some("multiple-steam-installations")
        {
            let ambiguity = Label::new(Some(&gettext(
                "Multiple Steam installations are registered. Waypoint cannot choose which one to open.",
            )));
            ambiguity.set_wrap(true);
            ambiguity.add_css_class("dim-label");
            actions.append(&ambiguity);
        } else if !present {
            let unavailable = Label::new(Some(&gettext(
                "This folder is unavailable. Restore the game installation or remove this saved entry.",
            )));
            unavailable.set_wrap(true);
            unavailable.add_css_class("dim-label");
            actions.append(&unavailable);
        } else if installation.standard_launch_unavailable_reason.as_deref()
            == Some("launcher-route-unavailable")
        {
            let unavailable = Label::new(Some(&gettext(
                "This folder can be tracked in the library, but Waypoint has no verified standard launch route for it.",
            )));
            unavailable.set_wrap(true);
            unavailable.add_css_class("dim-label");
            actions.append(&unavailable);
        }

        let remove = Button::with_label(&gettext("Remove from Library"));
        remove.add_css_class("destructive-action");
        let manager_for_remove = manager.clone();
        let status_for_remove = status.clone();
        let rows_for_remove = Rc::downgrade(rows);
        let button_for_remove = refresh_button.clone();

        let installation_id = id;
        remove.connect_clicked(move |button| {
            let Some(rows_for_remove) = rows_for_remove.upgrade() else {
                return;
            };
            let Some(window) = button.root().and_downcast::<ApplicationWindow>() else {
                status_for_remove.set_text(&gettext("Could not open the removal confirmation."));
                return;
            };
            confirm_remove_installation(
                &window,
                &manager_for_remove,
                installation_id.clone(),
                button,
                &rows_for_remove,
                &status_for_remove,
                &button_for_remove,
            );
        });
        actions.append(&remove);

        card.append(&top);
        card.append(&actions);
        let info = GtkBox::new(Orientation::Vertical, 4);
        info.append(&metadata);
        info.append(&evidence_label);
        info.append(&location);
        details.set_child(Some(&info));
        card.append(&details);
        rows.container.append(&card);
        let key = format!("{}\n{}", installation.display_name, installation.path).to_lowercase();
        rows.cards.borrow_mut().push((card, key));
    }
    rows.filter();
}

fn confirm_remove_installation(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    installation_id: String,
    remove_button: &Button,
    rows: &Rc<LibraryRows>,
    status: &Label,
    refresh_button: &Button,
) {
    let title = gettext("Remove this installation from the library?");
    let detail = gettext(
        "This removes only Waypoint’s saved library entry. It does not delete or modify the game files.",
    );
    let dialog = AlertDialog::builder().message(title).detail(detail).build();
    let buttons = [gettext("Cancel"), gettext("Remove from Library")];
    dialog.set_buttons(&buttons.iter().map(String::as_str).collect::<Vec<_>>());
    dialog.set_cancel_button(0);
    dialog.set_default_button(0);
    let parent = parent.clone();
    let manager = manager.clone();
    let remove_button = remove_button.clone();
    let rows = rows.clone();
    let status = status.clone();
    let refresh_button = refresh_button.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let confirmed = dialog
            .choose_future(Some(&parent))
            .await
            .ok()
            == Some(1);
        if !confirmed {
            return;
        }
        remove_button.set_sensitive(false);
        let status_for_result = status.clone();
        let manager_for_render = manager.clone();
        let rows_for_render = rows.clone();
        let button_for_render = refresh_button.clone();
        let remove_button_for_result = remove_button.clone();
        let expected_installation_id = installation_id.clone();
        submit_command(
            &manager,
            json!({
                "type": "remove-game-installation",
                "installation_id": installation_id,
                "confirmed": true
            }),
            &status,
            gettext("Removing the saved library entry…"),
            move |result| {
                remove_button_for_result.set_sensitive(true);
                match result {
                Ok(response)
                    if response.get("installation_id").and_then(Value::as_str)
                        == Some(expected_installation_id.as_str())
                        && response.get("removed").and_then(Value::as_bool) == Some(true)
                        && response.get("game_files_modified").and_then(Value::as_bool) == Some(false) =>
                {
                    status_for_result.set_text(&gettext(
                        "The installation was removed from the library. Game files were not modified.",
                    ));
                    refresh_installations(
                        &manager_for_render,
                        &rows_for_render,
                        &status_for_result,
                        &button_for_render,
                        None,
                    );
                }
                Ok(_) => status_for_result.set_text(&gettext(
                    "The manager returned an unexpected removal result; refresh the library to verify its state.",
                )),
                Err(error) => status_for_result.set_text(&format_message(
                    gettext("Could not remove this library entry: {detail}"),
                    &error,
                )),
                }
            },
        );
    });
}

fn start_standard_handoff(
    manager: &ManagerClient,
    installation_id: String,
    provider_product_id: String,
    launch_button: &Button,
    status: &Label,
) {
    let button_for_uri = launch_button.clone();
    let manager_for_uri = manager.clone();
    let installation_for_uri = installation_id.clone();
    let provider_product_id_for_uri = provider_product_id.clone();
    let status_for_uri = status.clone();
    submit_command(
        manager,
        json!({
            "type": "get-standard-launch-uri",
            "installation_id": installation_id
        }),
        status,
        gettext("Preparing the standard game launcher handoff…"),
        move |result| {
            let response = match result {
                Ok(response) => response,
                Err(error) => {
                    button_for_uri.set_sensitive(true);
                    status_for_uri.set_text(&format_message(
                        gettext("Could not prepare the standard launch: {detail}"),
                        &error,
                    ));
                    return;
                }
            };
            let valid_handoff = response.get("handoff_only").and_then(Value::as_bool) == Some(true)
                && response
                    .get("game_process_tracked")
                    .and_then(Value::as_bool)
                    == Some(false)
                && response
                    .get("modded_launch_available")
                    .and_then(Value::as_bool)
                    == Some(false)
                && response.get("installation_id").and_then(Value::as_str)
                    == Some(installation_for_uri.as_str())
                && response.get("provider_product_id").and_then(Value::as_str)
                    == Some(provider_product_id_for_uri.as_str());
            let uri = response.get("uri").and_then(Value::as_str);
            if !valid_handoff
                || !uri.is_some_and(|uri| is_supported_steam_uri(uri, &provider_product_id_for_uri))
            {
                button_for_uri.set_sensitive(true);
                status_for_uri.set_text(&gettext(
                    "The manager returned an invalid standard launch route; no application was opened.",
                ));
                return;
            }
            status_for_uri.set_text(&gettext(
                "Opening the game through Steam. This handoff does not confirm that the game starts…",
            ));
            let uri = uri.unwrap_or_default().to_owned();
            let manager_for_record = manager_for_uri.clone();
            let installation_for_record = installation_for_uri.clone();
            let status_for_record = status_for_uri.clone();
            let button_for_record = button_for_uri.clone();
            gio::AppInfo::launch_default_for_uri_async(
                &uri,
                None::<&gio::AppLaunchContext>,
                None::<&gio::Cancellable>,
                move |result| {
                    let handed_off = result.is_ok();
                    let status_for_complete = status_for_record.clone();
                    let button_for_complete = button_for_record.clone();
                    submit_command(
                        &manager_for_record,
                        json!({
                            "type": "record-standard-launch-handoff",
                            "installation_id": installation_for_record,
                            "handed_off": handed_off
                        }),
                        &status_for_record,
                        gettext("Recording the launcher handoff result…"),
                        move |record_result| {
                            button_for_complete.set_sensitive(true);
                            let actual_result = match result {
                                Ok(()) => gettext(
                                    "The system accepted the Steam launch request. This does not confirm that the game started.",
                                ),
                                Err(error) => format_message(
                                    gettext(
                                        "The system could not open the Steam launch request: {detail}",
                                    ),
                                    &error.to_string(),
                                ),
                            };
                            match record_result {
                                Ok(response)
                                    if response.get("recorded").and_then(Value::as_bool)
                                        == Some(true) =>
                                {
                                    set_live_status(&status_for_complete, &actual_result);
                                }
                                Ok(_) => set_live_status(
                                    &status_for_complete,
                                    &super::interpolate(
                                        gettext(
                                            "{result} Waypoint returned an invalid handoff recording result.",
                                        ),
                                        &[("result", &actual_result)],
                                    ),
                                ),
                                Err(error) => {
                                    let message = super::interpolate(
                                        gettext(
                                            "{result} Waypoint could not record this handoff result: {detail}",
                                        ),
                                        &[("result", &actual_result), ("detail", &error)],
                                    );
                                    set_live_status(&status_for_complete, &message);
                                }
                            }
                        },
                    );
                },
            );
        },
    );
}

fn is_supported_steam_uri(uri: &str, expected_app_id: &str) -> bool {
    if expected_app_id.is_empty()
        || !expected_app_id
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return false;
    }
    uri == format!("steam://rungameid/{expected_app_id}")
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
    container: GtkBox,
    search: gtk::glib::WeakRef<gtk::Entry>,
    empty: Label,
    cards: RefCell<Vec<(GtkBox, String)>>,
}

impl LibraryRows {
    fn filter(&self) {
        let Some(search) = self.search.upgrade() else {
            return;
        };
        let query = search.text().trim().to_lowercase();
        let cards = self.cards.borrow();
        search.set_visible(!cards.is_empty());
        let mut any = false;
        for (card, key) in cards.iter() {
            let visible = key.contains(&query);
            card.set_visible(visible);
            any |= visible;
        }
        self.empty.set_visible(!cards.is_empty() && !any);
    }
}

fn clear_installation_rows(rows: &Rc<LibraryRows>) {
    rows.cards.borrow_mut().clear();
    rows.filter();
    while let Some(child) = rows.container.first_child() {
        rows.container.remove(&child);
    }
}

fn set_live_status(status: &Label, message: &str) {
    status.set_text(message);
    status.announce(message, gtk::AccessibleAnnouncementPriority::Medium);
}

fn format_message(template: String, detail: &str) -> String {
    super::interpolate(template, &[("detail", detail)])
}
