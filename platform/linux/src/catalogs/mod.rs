mod release;
mod requests;
mod results;
mod sources;

use release::append_catalog_release_action;
use requests::clear_box;
use requests::invalidate_catalog_search;
use requests::start_catalog_request;
use requests::start_catalog_request_if_current;
use requests::start_catalog_request_with_failure;
use results::append_catalog_result;
use sources::catalog_search_result_is_valid;
use sources::catalog_summary_is_valid;
use sources::load_catalog_sources;
use sources::load_catalog_sources_with_status;
use sources::selected_catalog;
use sources::update_selected_catalog;

use adw::ApplicationWindow;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    thread,
    time::Duration,
};

use gtk::{
    Box as GtkBox, Button, DropDown, Entry, Label, Orientation, ScrolledWindow, StringList,
    TextView, prelude::*,
};
use serde_json::{Value, json};

use super::{ManagerClient, confirm_action, gettext, interpolate};

pub(super) fn add_catalogs_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    workspace: crate::WorkspaceContext,
    open_config: crate::OpenConfigAction,
) -> Rc<dyn Fn()> {
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let pages = gtk::Stack::builder()
        .vhomogeneous(false)
        .hhomogeneous(false)
        .hexpand(true)
        .vexpand(true)
        .build();
    let switcher = gtk::StackSwitcher::builder().stack(&pages).build();
    let top_bar = GtkBox::new(Orientation::Horizontal, 12);
    top_bar.append(&switcher);

    let sources: Rc<RefCell<Vec<Value>>> = Rc::new(RefCell::new(Vec::new()));
    let all_sources = [gettext("All catalogs")];
    let all_sources_refs = all_sources.iter().map(String::as_str).collect::<Vec<_>>();
    let source_selector = DropDown::from_strings(&all_sources_refs);
    source_selector
        .update_property(&[gtk::accessible::Property::Label(&gettext("Catalog source"))]);
    source_selector.set_visible(false);
    top_bar.append(&source_selector);
    content.append(&top_bar);
    content.append(&pages);

    let installed = GtkBox::new(Orientation::Vertical, 10);
    installed.set_hexpand(true);
    installed.set_vexpand(true);
    let refresh_installed = super::local_packages::add_local_packages_section(
        &installed,
        manager.clone(),
        parent,
        stack,
        workspace,
        open_config,
    );
    pages.add_titled(&installed, Some("installed"), &gettext("Installed"));

    let selector = source_selector.clone();
    pages.connect_visible_child_name_notify(move |pages| {
        selector.set_visible(pages.visible_child_name().as_deref() != Some("installed"));
    });

    let state = Label::builder()
        .label(gettext(
            "Add HTTPS catalog sources you trust. Waypoint never enables third-party catalogs automatically.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    state.add_css_class("dimmed");
    state.add_css_class("caption");

    let source_group = GtkBox::new(Orientation::Vertical, 10);
    source_group.add_css_class("card");
    source_group.add_css_class("waypoint-card");
    let source_heading = Label::builder()
        .label(gettext("Catalog sources"))
        .xalign(0.0)
        .build();
    source_heading.add_css_class("heading");
    source_group.append(&source_heading);
    source_group.append(&state);

    let source_details = Label::builder()
        .label(gettext("No catalog sources have been added."))
        .wrap(true)
        .xalign(0.0)
        .build();
    source_group.append(&source_details);

    let source_actions = super::responsive_row();
    let toggle_source = Button::with_label(&gettext("Enable catalog"));
    toggle_source.set_sensitive(false);
    let refresh_source = Button::with_label(&gettext("Refresh catalog"));
    refresh_source.set_sensitive(false);
    let remove_source = Button::with_label(&gettext("Remove catalog"));
    remove_source.set_sensitive(false);
    source_actions.append(&toggle_source);
    source_actions.append(&refresh_source);
    source_actions.append(&remove_source);
    source_group.append(&source_actions);

    let add_heading = Label::builder()
        .label(gettext("Add a catalog source"))
        .xalign(0.0)
        .build();
    add_heading.add_css_class("heading");
    source_group.append(&add_heading);
    let source_id = Entry::builder()
        .placeholder_text(gettext("Source ID"))
        .hexpand(true)
        .build();
    source_id.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Catalog source ID",
    ))]);
    let source_name = Entry::builder()
        .placeholder_text(gettext("Source name"))
        .hexpand(true)
        .build();
    source_name.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Catalog source name",
    ))]);
    let source_url = Entry::builder()
        .placeholder_text(gettext("HTTPS index URL"))
        .hexpand(true)
        .build();
    source_url.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Catalog index HTTPS URL",
    ))]);
    let source_form = super::responsive_row();
    source_form.append(&source_id);
    source_form.append(&source_name);
    source_form.append(&source_url);
    source_group.append(&source_form);
    let add_source = Button::with_label(&gettext("Add source"));
    add_source.set_halign(gtk::Align::End);
    source_group.append(&add_source);

    let search_group = GtkBox::new(Orientation::Vertical, 10);
    search_group.add_css_class("card");
    search_group.add_css_class("waypoint-card");
    let search_heading = Label::builder()
        .label(gettext("Browse packages"))
        .xalign(0.0)
        .build();
    search_heading.add_css_class("heading");
    search_group.append(&search_heading);
    let search_controls = super::responsive_row();
    let search_query = Entry::builder()
        .placeholder_text(gettext("Search names, authors, descriptions, or IDs"))
        .hexpand(true)
        .build();
    search_query.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Search catalog packages",
    ))]);
    search_controls.append(&search_query);
    let filters = [
        gettext("All packages"),
        gettext("In active profile"),
        gettext("Not in active profile"),
    ];
    let filter_refs = filters.iter().map(String::as_str).collect::<Vec<_>>();
    let installed_filter = DropDown::from_strings(&filter_refs);
    installed_filter
        .update_property(&[gtk::accessible::Property::Label(&gettext("Package filter"))]);
    search_controls.append(&installed_filter);
    let search = Button::with_label(&gettext("Search"));
    search_controls.append(&search);
    search_group.append(&search_controls);
    let search_status = Label::builder()
        .label(gettext(
            "Search cached catalog information or refresh a source first.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    search_status.add_css_class("dimmed");
    search_group.append(&search_status);

    let results = GtkBox::new(Orientation::Vertical, 6);
    let results_scroll = ScrolledWindow::builder()
        .min_content_height(220)
        .max_content_height(360)
        .child(&results)
        .build();
    search_group.append(&results_scroll);
    let details = TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .vexpand(true)
        .build();
    details.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Selected package details",
    ))]);
    details.add_css_class("card");
    details.add_css_class("waypoint-card");
    details.set_size_request(-1, 180);
    search_group.append(&details);
    let release_actions = GtkBox::new(Orientation::Vertical, 6);
    let release_details_expander = gtk::Expander::builder()
        .label(gettext("Available versions and package details"))
        .child(&release_actions)
        .build();
    release_details_expander.set_visible(false);
    search_group.append(&release_details_expander);
    let search_generation = Rc::new(Cell::new(0_u64));
    let install_state = Label::builder()
        .label(gettext(
            "Verified catalog packages are stored in Waypoint's private package store.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    install_state.add_css_class("dimmed");
    install_state.add_css_class("caption");
    search_group.append(&install_state);

    let browse_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&search_group)
        .build();
    let sources_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&source_group)
        .build();
    pages.add_titled(&browse_scroll, Some("browse"), &gettext("Browse"));
    pages.add_titled(&sources_scroll, Some("sources"), &gettext("Sources"));

    if let Ok(manager) = &manager {
        let manager = manager.clone();
        let manager_for_add = manager.clone();
        let parent_for_add = parent.clone();
        let state_for_add = state.clone();
        let id_for_add = source_id.clone();
        let name_for_add = source_name.clone();
        let url_for_add = source_url.clone();
        let selector_for_add = source_selector.clone();
        let sources_for_add = sources.clone();
        let details_for_add = source_details.clone();
        let toggle_for_add = toggle_source.clone();
        let refresh_for_add = refresh_source.clone();
        let remove_for_add = remove_source.clone();
        let results_for_add = results.clone();
        let search_status_for_add = search_status.clone();
        let package_details_for_add = details.clone();
        let release_expander_for_add = release_details_expander.clone();
        let release_actions_for_add = release_actions.clone();
        let search_generation_for_add = Rc::clone(&search_generation);
        add_source.connect_clicked(move |button| {
            let id = id_for_add.text().trim().to_owned();
            let name = name_for_add.text().trim().to_owned();
            let index_url = url_for_add.text().trim().to_owned();
            if id.is_empty() || name.is_empty() || index_url.is_empty() {
                state_for_add.set_text(&gettext("Enter a source ID, name, and HTTPS index URL."));
                return;
            }
            let manager = manager_for_add.clone();
            let results_for_add = results_for_add.clone();
            let search_status_for_add = search_status_for_add.clone();
            let package_details_for_add = package_details_for_add.clone();
            let release_expander_for_add = release_expander_for_add.clone();
            let release_actions_for_add = release_actions_for_add.clone();
            let search_generation_for_add = Rc::clone(&search_generation_for_add);
            let selector = selector_for_add.clone();
            let sources = sources_for_add.clone();
            let details = details_for_add.clone();
            let toggle = toggle_for_add.clone();
            let refresh = refresh_for_add.clone();
            let remove = remove_for_add.clone();
            let state = state_for_add.clone();
            let manager_for_reload = manager_for_add.clone();
            let state_for_reload = state_for_add.clone();
            let id_for_clear = id_for_add.clone();
            let name_for_clear = name_for_add.clone();
            let url_for_clear = url_for_add.clone();
            let button = button.clone();
            let parent = parent_for_add.clone();
            confirm_action(
                &parent,
                &gettext("Add this catalog source?"),
                &gettext(
                    "Waypoint will request package metadata from this HTTPS source. Review the source owner and contents before using it.",
                ),
                &gettext("Add catalog"),
                move || {
                    let expected_id = id.clone();
                    start_catalog_request(
                        manager,
                        json!({
                            "type": "add-custom-catalog",
                            "id": id,
                            "name": name,
                            "index_url": index_url,
                            "confirmed": true
                        }),
                        Some(button),
                        state.clone(),
                        gettext("Adding catalog source…"),
                        move |response| {
                            let Some(source) = response.get("catalog") else {
                                state_for_reload.set_text(&gettext(
                                    "Manager returned an invalid catalog source result.",
                                ));
                                return;
                            };
                            if !catalog_summary_is_valid(source)
                                || source.get("id").and_then(Value::as_str)
                                    != Some(expected_id.as_str())
                            {
                                state_for_reload.set_text(&gettext(
                                    "Manager returned an invalid catalog source result.",
                                ));
                                return;
                            }
                            id_for_clear.set_text("");
                            name_for_clear.set_text("");
                            url_for_clear.set_text("");
                            invalidate_catalog_search(
                                &results_for_add,
                                &package_details_for_add,
                                &release_expander_for_add,
                                &release_actions_for_add,
                                &search_status_for_add,
                                &search_generation_for_add,
                            );
                            load_catalog_sources_with_status(
                                &manager_for_reload,
                                &selector,
                                &sources,
                                &details,
                                &toggle,
                                &refresh,
                                &remove,
                                &state_for_reload,
                                gettext("Catalog source added."),
                            );
                        },
                    );
                },
            );
        });

        let sources_for_selection = sources.clone();
        let details_for_selection = source_details.clone();
        let toggle_for_selection = toggle_source.clone();
        let refresh_for_selection = refresh_source.clone();
        let remove_for_selection = remove_source.clone();
        source_selector.connect_selected_notify(move |selector| {
            update_selected_catalog(
                selector,
                &sources_for_selection,
                &details_for_selection,
                &toggle_for_selection,
                &refresh_for_selection,
                &remove_for_selection,
            );
        });

        let manager_for_toggle = manager.clone();
        let selector_for_toggle = source_selector.clone();
        let sources_for_toggle = sources.clone();
        let details_for_toggle = source_details.clone();
        let toggle_for_toggle = toggle_source.clone();
        let refresh_for_toggle = refresh_source.clone();
        let remove_for_toggle = remove_source.clone();
        let state_for_toggle = state.clone();
        let results_for_toggle = results.clone();
        let search_status_for_toggle = search_status.clone();
        let package_details_for_toggle = details.clone();
        let release_expander_for_toggle = release_details_expander.clone();
        let release_actions_for_toggle = release_actions.clone();
        let search_generation_for_toggle = Rc::clone(&search_generation);
        toggle_source.connect_clicked(move |_| {
            let Some(source) = selected_catalog(&selector_for_toggle, &sources_for_toggle) else {
                return;
            };
            let id = source.get("id").and_then(Value::as_str).unwrap_or_default();
            let enabled = source
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let manager = manager_for_toggle.clone();
            let results_for_toggle = results_for_toggle.clone();
            let search_status_for_toggle = search_status_for_toggle.clone();
            let package_details_for_toggle = package_details_for_toggle.clone();
            let release_expander_for_toggle = release_expander_for_toggle.clone();
            let release_actions_for_toggle = release_actions_for_toggle.clone();
            let search_generation_for_toggle = Rc::clone(&search_generation_for_toggle);
            let selector = selector_for_toggle.clone();
            let sources = sources_for_toggle.clone();
            let details = details_for_toggle.clone();
            let toggle = toggle_for_toggle.clone();
            let refresh = refresh_for_toggle.clone();
            let remove = remove_for_toggle.clone();
            let state = state_for_toggle.clone();
            let expected_id = id.to_owned();
            start_catalog_request(
                manager.clone(),
                json!({"type": "set-catalog-enabled", "id": id, "enabled": !enabled}),
                Some(toggle_for_toggle.clone()),
                state.clone(),
                gettext("Updating catalog source…"),
                move |response| {
                    let Some(source) = response.get("catalog") else {
                        state.set_text(&gettext(
                            "Manager returned an invalid catalog source result.",
                        ));
                        return;
                    };
                    if !catalog_summary_is_valid(source)
                        || source.get("id").and_then(Value::as_str) != Some(expected_id.as_str())
                    {
                        state.set_text(&gettext(
                            "Manager returned an invalid catalog source result.",
                        ));
                        return;
                    }
                    let message = gettext("Catalog source updated.");
                    state.set_text(&message);
                    invalidate_catalog_search(
                        &results_for_toggle,
                        &package_details_for_toggle,
                        &release_expander_for_toggle,
                        &release_actions_for_toggle,
                        &search_status_for_toggle,
                        &search_generation_for_toggle,
                    );
                    load_catalog_sources_with_status(
                        &manager, &selector, &sources, &details, &toggle, &refresh, &remove,
                        &state, message,
                    );
                },
            );
        });

        let manager_for_refresh = manager.clone();
        let selector_for_refresh = source_selector.clone();
        let sources_for_refresh = sources.clone();
        let details_for_refresh = source_details.clone();
        let toggle_for_refresh = toggle_source.clone();
        let refresh_for_refresh = refresh_source.clone();
        let remove_for_refresh = remove_source.clone();
        let state_for_refresh = state.clone();
        let results_for_refresh = results.clone();
        let search_status_for_refresh = search_status.clone();
        let package_details_for_refresh = details.clone();
        let release_expander_for_refresh = release_details_expander.clone();
        let release_actions_for_refresh = release_actions.clone();
        let search_generation_for_refresh = Rc::clone(&search_generation);
        refresh_source.connect_clicked(move |_| {
            let Some(source) = selected_catalog(&selector_for_refresh, &sources_for_refresh) else {
                return;
            };
            let id = source
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let manager = manager_for_refresh.clone();
            let results_for_refresh = results_for_refresh.clone();
            let search_status_for_refresh = search_status_for_refresh.clone();
            let package_details_for_refresh = package_details_for_refresh.clone();
            let release_expander_for_refresh = release_expander_for_refresh.clone();
            let release_actions_for_refresh = release_actions_for_refresh.clone();
            let search_generation_for_refresh = Rc::clone(&search_generation_for_refresh);
            let selector = selector_for_refresh.clone();
            let sources = sources_for_refresh.clone();
            let details = details_for_refresh.clone();
            let toggle = toggle_for_refresh.clone();
            let refresh = refresh_for_refresh.clone();
            let remove = remove_for_refresh.clone();
            let state = state_for_refresh.clone();
            let expected_id = id.clone();
            let manager_failure = manager.clone();
            let selector_failure = selector.clone();
            let sources_failure = sources.clone();
            let details_failure = details.clone();
            let toggle_failure = toggle.clone();
            let refresh_failure = refresh.clone();
            let remove_failure = remove.clone();
            let state_failure = state.clone();
            start_catalog_request_with_failure(
                manager.clone(),
                json!({"type": "refresh-catalog", "id": id}),
                Some(refresh.clone()),
                state.clone(),
                gettext("Refreshing catalog metadata…"),
                move || {
                    load_catalog_sources_with_status(
                        &manager_failure,
                        &selector_failure,
                        &sources_failure,
                        &details_failure,
                        &toggle_failure,
                        &refresh_failure,
                        &remove_failure,
                        &state_failure,
                        gettext("Catalog refresh failed. Existing cached data was preserved."),
                    )
                },
                move |response| {
                    let Some(count) = response.get("package_count").and_then(Value::as_u64) else {
                        state.set_text(&gettext(
                            "Manager returned an invalid catalog refresh result.",
                        ));
                        return;
                    };
                    let Some(catalog) = response.get("catalog") else {
                        state.set_text(&gettext(
                            "Manager returned an invalid catalog refresh result.",
                        ));
                        return;
                    };
                    if !catalog_summary_is_valid(catalog)
                        || catalog.get("id").and_then(Value::as_str) != Some(expected_id.as_str())
                        || catalog.get("last_refresh_status").and_then(Value::as_str)
                            != Some("succeeded")
                        || catalog.get("cached_package_count").and_then(Value::as_u64)
                            != Some(count)
                    {
                        state.set_text(&gettext(
                            "Manager returned an invalid catalog refresh result.",
                        ));
                        return;
                    }
                    let message = interpolate(
                        gettext("Catalog refreshed: {count} packages."),
                        &[("count", &count.to_string())],
                    );
                    invalidate_catalog_search(
                        &results_for_refresh,
                        &package_details_for_refresh,
                        &release_expander_for_refresh,
                        &release_actions_for_refresh,
                        &search_status_for_refresh,
                        &search_generation_for_refresh,
                    );
                    load_catalog_sources_with_status(
                        &manager, &selector, &sources, &details, &toggle, &refresh, &remove,
                        &state, message,
                    );
                },
            );
        });

        let manager_for_remove = manager.clone();
        let selector_for_remove = source_selector.clone();
        let sources_for_remove = sources.clone();
        let details_for_remove = source_details.clone();
        let toggle_for_remove = toggle_source.clone();
        let refresh_for_remove = refresh_source.clone();
        let remove_for_remove = remove_source.clone();
        let state_for_remove = state.clone();
        let parent_for_remove = parent.clone();
        let results_for_remove = results.clone();
        let search_status_for_remove = search_status.clone();
        let package_details_for_remove = details.clone();
        let release_expander_for_remove = release_details_expander.clone();
        let release_actions_for_remove = release_actions.clone();
        let search_generation_for_remove = Rc::clone(&search_generation);
        remove_source.connect_clicked(move |button| {
            let Some(source) = selected_catalog(&selector_for_remove, &sources_for_remove) else {
                return;
            };
            if source.get("origin").and_then(Value::as_str) != Some("user-added") {
                state_for_remove
                    .set_text(&gettext("Only user-added catalog sources can be removed."));
                return;
            }
            let id = source
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let manager = manager_for_remove.clone();
            let results_for_remove = results_for_remove.clone();
            let search_status_for_remove = search_status_for_remove.clone();
            let package_details_for_remove = package_details_for_remove.clone();
            let release_expander_for_remove = release_expander_for_remove.clone();
            let release_actions_for_remove = release_actions_for_remove.clone();
            let search_generation_for_remove = Rc::clone(&search_generation_for_remove);
            let selector = selector_for_remove.clone();
            let sources = sources_for_remove.clone();
            let details = details_for_remove.clone();
            let toggle = toggle_for_remove.clone();
            let refresh = refresh_for_remove.clone();
            let remove = remove_for_remove.clone();
            let state = state_for_remove.clone();
            let expected_id = id.clone();
            let button = button.clone();
            let parent = parent_for_remove.clone();
            confirm_action(
                &parent,
                &gettext("Remove catalog source?"),
                &gettext("This removes the source and its cached package metadata from Waypoint."),
                &gettext("Remove"),
                move || {
                    start_catalog_request(
                        manager.clone(),
                        json!({"type": "remove-custom-catalog", "id": id, "confirmed": true}),
                        Some(button),
                        state.clone(),
                        gettext("Removing catalog source…"),
                        move |response| {
                            if response.get("removed_catalog_id").and_then(Value::as_str)
                                != Some(expected_id.as_str())
                            {
                                state.set_text(&gettext(
                                    "Manager returned an invalid catalog removal result.",
                                ));
                                return;
                            }
                            let message = gettext("Catalog source removed.");
                            state.set_text(&message);
                            invalidate_catalog_search(
                                &results_for_remove,
                                &package_details_for_remove,
                                &release_expander_for_remove,
                                &release_actions_for_remove,
                                &search_status_for_remove,
                                &search_generation_for_remove,
                            );
                            load_catalog_sources_with_status(
                                &manager, &selector, &sources, &details, &toggle, &refresh,
                                &remove, &state, message,
                            );
                        },
                    )
                },
            );
        });

        let manager_for_search = manager.clone();
        let selector_for_search = source_selector.clone();
        let sources_for_search = sources.clone();
        let query_for_search = search_query.clone();
        let filter_for_search = installed_filter.clone();
        let results_for_search = results.clone();
        let status_for_search = search_status.clone();
        let details_for_search = details.clone();
        let release_details_expander_for_search = release_details_expander.clone();
        let release_actions_for_search = release_actions.clone();
        let search_generation_for_search = Rc::clone(&search_generation);
        let parent_for_search = parent.clone();
        let search_button = search.clone();
        let refresh_installed_for_search = Rc::clone(&refresh_installed);
        search.connect_clicked(move |_| {
            let generation = search_generation_for_search.get().wrapping_add(1);
            search_generation_for_search.set(generation);
            let generation_state = Rc::clone(&search_generation_for_search);
            let selected = selected_catalog(&selector_for_search, &sources_for_search);
            let source_id = selected
                .and_then(|source| source.get("id").and_then(Value::as_str).map(str::to_owned));
            let filter = match filter_for_search.selected() {
                1 => "installed",
                2 => "available",
                _ => "all",
            };
            let command = json!({
                "type": "search-catalogs",
                "query": query_for_search.text().to_string(),
                "source_id": source_id,
                "game_id": null,
                "installed_filter": filter
            });
            let manager = manager_for_search.clone();
            let manager_for_results = manager.clone();
            let results = results_for_search.clone();
            let status = status_for_search.clone();
            let details = details_for_search.clone();
            let release_details_expander = release_details_expander_for_search.clone();
            clear_box(&results);
            details
                .buffer()
                .set_text(&gettext("Select a package to review its metadata."));
            release_details_expander.set_visible(false);
            clear_box(&release_actions_for_search);
            status.set_text(&gettext("Searching cached catalog metadata…"));
            let parent_for_search = parent_for_search.clone();
            let release_actions_for_search = release_actions_for_search.clone();
            let generation_for_results = Rc::clone(&search_generation_for_search);
            let refresh_installed_for_results = Rc::clone(&refresh_installed_for_search);
            start_catalog_request_if_current(
                manager,
                command,
                Some(search_button.clone()),
                status.clone(),
                gettext("Searching cached catalog metadata…"),
                None,
                move || generation_state.get() == generation,
                move |response| {
                    let Some(rows) = response.get("results").and_then(Value::as_array) else {
                        status.set_text(&gettext(
                            "Manager returned an invalid catalog search result.",
                        ));
                        return;
                    };
                    let Some(truncated) = response.get("truncated").and_then(Value::as_bool) else {
                        status.set_text(&gettext(
                            "Manager returned an invalid catalog search result.",
                        ));
                        return;
                    };
                    if rows.len() > 200
                        || rows.iter().any(|row| !catalog_search_result_is_valid(row))
                    {
                        status.set_text(&gettext(
                            "Manager returned an invalid catalog search result.",
                        ));
                        return;
                    }
                    let rows = rows.clone();
                    status.set_text(&interpolate(
                        if truncated {
                            gettext(
                                "Showing the first {count} matches. Refine your search to see other packages.",
                            )
                        } else {
                            gettext("Found {count} packages.")
                        },
                        &[("count", &rows.len().to_string())],
                    ));
                    for row in rows {
                        append_catalog_result(
                            &manager_for_results,
                            &results,
                            &details,
                            &release_details_expander,
                            &release_actions_for_search,
                            &status,
                            &parent_for_search,
                            &row,
                            &generation_for_results,
                            Rc::clone(&refresh_installed_for_results),
                        );
                    }
                    if results.first_child().is_none() {
                        let empty = Label::builder()
                            .label(gettext(
                                "No packages match this search. Refresh a source or change the filters.",
                            ))
                            .wrap(true)
                            .xalign(0.0)
                            .build();
                        results.append(&empty);
                    }
                },
            );
        });
        let search_for_enter = search.clone();
        search_query.connect_activate(move |_| search_for_enter.emit_clicked());

        load_catalog_sources(
            &manager,
            &source_selector,
            &sources,
            &source_details,
            &toggle_source,
            &refresh_source,
            &remove_source,
            &state,
        );
    } else if let Err(error) = &manager {
        state.set_text(&interpolate(
            gettext("Catalog manager is unavailable: {detail}"),
            &[("detail", error)],
        ));
        source_selector.set_sensitive(false);
        source_id.set_sensitive(false);
        source_name.set_sensitive(false);
        source_url.set_sensitive(false);
        add_source.set_sensitive(false);
        installed_filter.set_sensitive(false);
        search_query.set_sensitive(false);
        search.set_sensitive(false);
        toggle_source.set_sensitive(false);
        refresh_source.set_sensitive(false);
        remove_source.set_sensitive(false);
    }

    stack.add_titled_with_icon(
        &content,
        Some("mods"),
        &gettext("Mods"),
        "application-x-addon-symbolic",
    );
    let pages_for_open = pages.downgrade();
    Rc::new(move || {
        if let Some(pages) = pages_for_open.upgrade() {
            pages.set_visible_child_name("installed");
        }
    })
}
