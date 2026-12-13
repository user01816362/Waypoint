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

use super::{ManagerClient, confirm_action, gettext, interpolate, page_content};

pub(super) fn add_catalogs_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
) {
    let content = page_content(
        gettext("Mods"),
        gettext("Browse package catalogs and review mod information."),
    );
    let state = Label::builder()
        .label(gettext(
            "Catalogs are added by you. Waypoint does not assume or enable a catalog source.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    state.add_css_class("card");
    content.append(&state);

    let pages = gtk::Stack::builder()
        .vhomogeneous(false)
        .hhomogeneous(false)
        .build();
    let switcher = gtk::StackSwitcher::builder().stack(&pages).build();
    content.append(&switcher);
    content.append(&pages);
    let installed = GtkBox::new(Orientation::Vertical, 10);
    super::local_packages::add_local_packages_section(&installed, manager.clone(), parent, stack);
    pages.add_titled(&installed, Some("installed"), &gettext("Installed"));

    let source_group = GtkBox::new(Orientation::Vertical, 10);
    source_group.add_css_class("card");
    let source_heading = Label::builder()
        .label(gettext("Catalog sources"))
        .xalign(0.0)
        .build();
    source_heading.add_css_class("heading");
    source_group.append(&source_heading);

    let sources: Rc<RefCell<Vec<Value>>> = Rc::new(RefCell::new(Vec::new()));
    let all_sources = [gettext("All catalogs")];
    let all_sources_refs = all_sources.iter().map(String::as_str).collect::<Vec<_>>();
    let source_selector = DropDown::from_strings(&all_sources_refs);
    source_selector
        .update_property(&[gtk::accessible::Property::Label(&gettext("Catalog source"))]);
    content.insert_child_after(&source_selector, Some(&switcher));
    source_selector.set_visible(false);
    let selector = source_selector.clone();
    pages.connect_visible_child_name_notify(move |pages| {
        selector.set_visible(pages.visible_child_name().as_deref() != Some("installed"));
    });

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
            "Catalog packages can be verified and added to a profile. Waypoint stores them privately; no game files are changed and modded launch remains unavailable.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    search_group.append(&install_state);
    pages.add_titled(&search_group, Some("browse"), &gettext("Browse"));
    pages.add_titled(&source_group, Some("sources"), &gettext("Sources"));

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
                &gettext("Waypoint will request package metadata from this HTTPS source. Review the source owner and contents before using it."),
                &gettext("Add catalog"),
                move || {
                    let expected_id = id.clone();
                    start_catalog_request(
                        manager,
                        json!({"type":"add-custom-catalog","id":id,"name":name,"index_url":index_url,"confirmed":true}),
                        Some(button),
                        state.clone(),
                        gettext("Adding catalog source…"),
                        move |response| {
                            let Some(source) = response.get("catalog") else {
                                state_for_reload.set_text(&gettext("Manager returned an invalid catalog source result."));
                                return;
                            };
                            if !catalog_summary_is_valid(source)
                                || source.get("id").and_then(Value::as_str) != Some(expected_id.as_str())
                            {
                                state_for_reload.set_text(&gettext("Manager returned an invalid catalog source result."));
                                return;
                            }
                            id_for_clear.set_text("");
                            name_for_clear.set_text("");
                            url_for_clear.set_text("");
                            invalidate_catalog_search(
                                &results_for_add,
                                &package_details_for_add,
                                &release_actions_for_add,
                                &search_status_for_add,
                                &search_generation_for_add,
                            );
                            load_catalog_sources(&manager_for_reload, &selector, &sources, &details, &toggle, &refresh, &remove, &state_for_reload);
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
                json!({"type":"set-catalog-enabled","id":id,"enabled":!enabled}),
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
                    state.set_text(&gettext("Catalog source updated."));
                    invalidate_catalog_search(
                        &results_for_toggle,
                        &package_details_for_toggle,
                        &release_actions_for_toggle,
                        &search_status_for_toggle,
                        &search_generation_for_toggle,
                    );
                    load_catalog_sources(
                        &manager, &selector, &sources, &details, &toggle, &refresh, &remove, &state,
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
                json!({"type":"refresh-catalog","id":id}),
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
                        json!({"type":"remove-custom-catalog","id":id,"confirmed":true}),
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
                            state.set_text(&gettext("Catalog source removed."));
                            invalidate_catalog_search(
                                &results_for_remove,
                                &package_details_for_remove,
                                &release_actions_for_remove,
                                &search_status_for_remove,
                                &search_generation_for_remove,
                            );
                            load_catalog_sources(
                                &manager, &selector, &sources, &details, &toggle, &refresh,
                                &remove, &state,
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
                "type":"search-catalogs",
                "query":query_for_search.text().to_string(),
                "source_id":source_id,
                "game_id":null,
                "installed_filter":filter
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
                        status.set_text(&gettext("Manager returned an invalid catalog search result."));
                        return;
                    };
                    let Some(truncated) = response.get("truncated").and_then(Value::as_bool) else {
                        status.set_text(&gettext("Manager returned an invalid catalog search result."));
                        return;
                    };
                    if rows.len() > 200 || rows.iter().any(|row| !catalog_search_result_is_valid(row)) {
                        status.set_text(&gettext("Manager returned an invalid catalog search result."));
                        return;
                    }
                    let rows = rows.clone();
                    status.set_text(&interpolate(
                        gettext(if truncated { "Showing the first {count} matches. Refine your search to see other packages." } else { "Found {count} packages." }),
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
                        );
                    }
                    if results.first_child().is_none() {
                        let empty = Label::builder().label(gettext("No packages match this search. Refresh a source or change the filters." )).wrap(true).xalign(0.0).build();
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

    let page = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&content)
        .build();
    stack.add_titled_with_icon(
        &page,
        Some("mods"),
        &gettext("Mods"),
        "application-x-addon-symbolic",
    );
}

fn start_catalog_request(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_if_current(
        manager,
        command,
        pending_button,
        status,
        pending_message,
        None,
        || true,
        completed,
    );
}

fn start_catalog_request_with_failure(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    failed: impl FnOnce() + 'static,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_inner(
        manager,
        command,
        pending_button,
        status,
        pending_message,
        None,
        || true,
        Some(Box::new(failed)),
        completed,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn start_catalog_request_if_current(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    details_on_failure: Option<TextView>,
    is_current: impl Fn() -> bool + 'static,
    completed: impl FnOnce(Value) + 'static,
) {
    start_catalog_request_inner(
        manager,
        command,
        pending_button,
        status,
        pending_message,
        details_on_failure,
        is_current,
        None,
        completed,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn start_catalog_request_inner(
    manager: ManagerClient,
    command: Value,
    pending_button: Option<Button>,
    status: Label,
    pending_message: String,
    details_on_failure: Option<TextView>,
    is_current: impl Fn() -> bool + 'static,
    failed: Option<Box<dyn FnOnce()>>,
    completed: impl FnOnce(Value) + 'static,
) {
    status.set_text(&pending_message);
    if let Some(button) = &pending_button {
        button.set_sensitive(false);
    }
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager.request(command));
    });
    let completed = Rc::new(RefCell::new(Some(completed)));
    let completed_callback = completed.clone();
    let failed_callback = Rc::new(RefCell::new(failed));
    let failed_callback_for_error = Rc::clone(&failed_callback);
    let failed_callback_for_disconnect = Rc::clone(&failed_callback);
    let is_current = Rc::new(is_current);
    let is_current_callback = Rc::clone(&is_current);
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if is_current_callback() {
                    if let Some(callback) = completed_callback.borrow_mut().take() {
                        callback(response);
                    }
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if is_current_callback() {
                    status.set_text(&interpolate(
                        gettext("Catalog request failed: {detail}"),
                        &[("detail", &error)],
                    ));
                    if let Some(details) = &details_on_failure {
                        details.buffer().set_text(&gettext(
                            "Could not load package details. Review the status message and try again.",
                        ));
                    }
                    if let Some(callback) = failed_callback_for_error.borrow_mut().take() {
                        callback();
                    }
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                if let Some(button) = &pending_button {
                    button.set_sensitive(true);
                }
                if is_current_callback() {
                    status.set_text(&gettext(
                        "Catalog request stopped before returning a result.",
                    ));
                    if let Some(details) = &details_on_failure {
                        details.buffer().set_text(&gettext(
                            "Could not load package details. Review the status message and try again.",
                        ));
                    }
                    if let Some(callback) = failed_callback_for_disconnect.borrow_mut().take() {
                        callback();
                    }
                }
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn invalidate_catalog_search(
    results: &GtkBox,
    details: &TextView,
    release_actions: &GtkBox,
    status: &Label,
    generation: &Cell<u64>,
) {
    generation.set(generation.get().wrapping_add(1));
    clear_box(results);
    clear_box(release_actions);
    details
        .buffer()
        .set_text(&gettext("Select a package to review its metadata."));
    status.set_text(&gettext(
        "Catalogs changed. Search again to refresh package results.",
    ));
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn load_catalog_sources(
    manager: &ManagerClient,
    selector: &DropDown,
    sources: &Rc<RefCell<Vec<Value>>>,
    details: &Label,
    toggle: &Button,
    refresh: &Button,
    remove: &Button,
    status: &Label,
) {
    load_catalog_sources_with_status(
        manager,
        selector,
        sources,
        details,
        toggle,
        refresh,
        remove,
        status,
        gettext("Catalog sources loaded."),
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn load_catalog_sources_with_status(
    manager: &ManagerClient,
    selector: &DropDown,
    sources: &Rc<RefCell<Vec<Value>>>,
    details: &Label,
    toggle: &Button,
    refresh: &Button,
    remove: &Button,
    status: &Label,
    completion_status: String,
) {
    let manager = manager.clone();
    let selector = selector.clone();
    let sources = sources.clone();
    let details = details.clone();
    let toggle = toggle.clone();
    let refresh = refresh.clone();
    let remove = remove.clone();
    let status = status.clone();
    start_catalog_request(
        manager.clone(),
        json!({"type":"list-catalogs"}),
        None,
        status.clone(),
        gettext("Loading catalog sources…"),
        move |response| {
            let Some(items) = response.get("catalogs").and_then(Value::as_array) else {
                status.set_text(&gettext("Manager returned an invalid catalog source list."));
                return;
            };
            if items.iter().any(|source| !catalog_summary_is_valid(source)) {
                status.set_text(&gettext("Manager returned an invalid catalog source list."));
                return;
            }
            let values = items.clone();
            let selected_id = selected_catalog(&selector, &sources)
                .and_then(|source| source.get("id").and_then(Value::as_str).map(str::to_owned));
            let mut labels = vec![gettext("All catalogs")];
            labels.extend(values.iter().map(|source| {
                let name = source.get("name").and_then(Value::as_str).unwrap_or("—");
                let enabled = source
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if enabled {
                    name.to_owned()
                } else {
                    interpolate(gettext("{name} (disabled)"), &[("name", name)])
                }
            }));
            let label_refs = labels.iter().map(String::as_str).collect::<Vec<_>>();
            let model = StringList::new(&label_refs);
            selector.set_model(Some(&model));
            *sources.borrow_mut() = values;
            let selected_index = selected_id
                .and_then(|id| {
                    sources.borrow().iter().position(|source| {
                        source.get("id").and_then(Value::as_str) == Some(id.as_str())
                    })
                })
                .map(|index| index as u32 + 1)
                .unwrap_or(0);
            selector.set_selected(selected_index);
            update_selected_catalog(&selector, &sources, &details, &toggle, &refresh, &remove);
            status.set_text(&completion_status);
        },
    );
}

fn selected_catalog(selector: &DropDown, sources: &Rc<RefCell<Vec<Value>>>) -> Option<Value> {
    selector
        .selected()
        .checked_sub(1)
        .and_then(|index| sources.borrow().get(index as usize).cloned())
}

fn catalog_summary_is_valid(source: &Value) -> bool {
    let Some(id) = source.get("id").and_then(Value::as_str) else {
        return false;
    };
    let Some(name) = source.get("name").and_then(Value::as_str) else {
        return false;
    };
    let Some(index_url) = source.get("index_url").and_then(Value::as_str) else {
        return false;
    };
    let Some(origin) = source.get("origin").and_then(Value::as_str) else {
        return false;
    };
    let Some(freshness) = source.get("freshness").and_then(Value::as_str) else {
        return false;
    };
    let Some(last_refresh_status) = source.get("last_refresh_status").and_then(Value::as_str)
    else {
        return false;
    };
    let last_refresh_attempt = source.get("last_refresh_attempt_at_unix_seconds");
    let last_refresh_error = source.get("last_refresh_error_code");
    if source.get("enabled").and_then(Value::as_bool).is_none() {
        return false;
    }
    let cached_count = source.get("cached_package_count");
    let fetched_at = source.get("fetched_at_unix_seconds");
    let count_is_missing = cached_count.is_some_and(Value::is_null);
    let fetch_time_is_missing = fetched_at.is_some_and(Value::is_null);
    !id.is_empty()
        && !name.is_empty()
        && index_url.starts_with("https://")
        && matches!(origin, "included" | "user-added")
        && matches!(freshness, "missing" | "fresh" | "stale" | "clock-skew")
        && cached_count.is_some_and(|value| value.is_null() || value.as_u64().is_some())
        && fetched_at.is_some_and(|value| value.is_null() || value.as_u64().is_some())
        && (count_is_missing == fetch_time_is_missing)
        && ((freshness == "missing") == count_is_missing)
        && matches!(
            last_refresh_status,
            "not-checked" | "running" | "succeeded" | "failed"
        )
        && last_refresh_attempt.is_some_and(|value| value.is_null() || value.as_u64().is_some())
        && last_refresh_error.is_some_and(|value| value.is_null() || value.as_str().is_some())
        && match last_refresh_status {
            "not-checked" => {
                last_refresh_attempt.is_some_and(Value::is_null)
                    && last_refresh_error.is_some_and(Value::is_null)
            }
            "running" | "succeeded" => {
                last_refresh_attempt.is_some_and(|value| value.as_u64().is_some())
                    && last_refresh_error.is_some_and(Value::is_null)
            }
            "failed" => {
                last_refresh_attempt.is_some_and(|value| value.as_u64().is_some())
                    && last_refresh_error
                        .is_some_and(|value| value.as_str().is_some_and(|code| !code.is_empty()))
            }
            _ => false,
        }
}

fn catalog_search_result_is_valid(row: &Value) -> bool {
    let Some(catalog_id) = row.get("catalog_id").and_then(Value::as_str) else {
        return false;
    };
    let Some(catalog_name) = row.get("catalog_name").and_then(Value::as_str) else {
        return false;
    };
    let Some(origin) = row.get("origin").and_then(Value::as_str) else {
        return false;
    };
    let Some(freshness) = row.get("freshness").and_then(Value::as_str) else {
        return false;
    };
    let Some(package) = row.get("package") else {
        return false;
    };
    !catalog_id.is_empty()
        && !catalog_name.is_empty()
        && matches!(origin, "included" | "user-added")
        && matches!(freshness, "fresh" | "stale" | "clock-skew" | "missing")
        && package
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
        && package
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
        && package.get("author").and_then(Value::as_str).is_some()
        && package.get("description").and_then(Value::as_str).is_some()
}

fn update_selected_catalog(
    selector: &DropDown,
    sources: &Rc<RefCell<Vec<Value>>>,
    details: &Label,
    toggle: &Button,
    refresh: &Button,
    remove: &Button,
) {
    let Some(source) = selected_catalog(selector, sources) else {
        details.set_text(&gettext(
            "Choose a catalog to inspect its origin, cache freshness, and package count.",
        ));
        toggle.set_sensitive(false);
        refresh.set_sensitive(false);
        remove.set_sensitive(false);
        return;
    };
    let name = source.get("name").and_then(Value::as_str).unwrap_or("—");
    let id = source
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let index_url = source
        .get("index_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let enabled = source
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let origin = source
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let count = source
        .get("cached_package_count")
        .and_then(Value::as_u64)
        .map(|count| count.to_string())
        .unwrap_or_else(|| gettext("none"));
    let freshness = source
        .get("freshness")
        .and_then(Value::as_str)
        .unwrap_or("missing");
    let provenance = match origin {
        "included" => gettext("Included source"),
        "user-added" => gettext("User-added source; review its owner and metadata"),
        _ => gettext("Unknown source origin"),
    };
    let freshness_label = match freshness {
        "fresh" => gettext("Fresh cache"),
        "stale" => gettext("Stale cache"),
        "clock-skew" => gettext("System clock differs from cache timestamp"),
        _ => gettext("No cached metadata"),
    };
    let refresh_status = source
        .get("last_refresh_status")
        .and_then(Value::as_str)
        .unwrap_or("not-checked");
    let refresh_status_label = match refresh_status {
        "running" => gettext("In progress this session"),
        "succeeded" => gettext("Succeeded this session"),
        "failed" => gettext("Failed this session"),
        _ => gettext("Not checked this session"),
    };
    let refresh_error = source
        .get("last_refresh_error_code")
        .and_then(Value::as_str);
    let attempt_time = source
        .get("last_refresh_attempt_at_unix_seconds")
        .and_then(Value::as_u64)
        .map(|seconds| super::format_activity_timestamp(seconds.saturating_mul(1_000)));
    let refresh_detail = match attempt_time {
        Some(time) => interpolate(
            gettext("{label}: {status} · {time}"),
            &[
                ("label", &gettext("Last refresh this session")),
                ("status", &refresh_status_label),
                ("time", &time),
            ],
        ),
        None => format!(
            "{}: {}",
            gettext("Last refresh this session"),
            refresh_status_label
        ),
    };
    let refresh_detail = refresh_error
        .map(|code| format!("{refresh_detail} · {code}"))
        .unwrap_or(refresh_detail);
    details.set_text(&interpolate(
        gettext(
            "{name} · {id}\n{provenance}\n{freshness} · {count} cached packages\n{refresh}\n{url}",
        ),
        &[
            ("name", name),
            ("id", id),
            ("provenance", &provenance),
            ("freshness", &freshness_label),
            ("count", &count),
            ("refresh", &refresh_detail),
            ("url", index_url),
        ],
    ));
    toggle.set_label(&gettext(if enabled {
        "Disable catalog"
    } else {
        "Enable catalog"
    }));
    toggle.set_sensitive(true);
    refresh.set_sensitive(enabled);
    remove.set_sensitive(origin == "user-added");
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn append_catalog_result(
    manager: &ManagerClient,
    results: &GtkBox,
    details: &TextView,
    release_details_expander: &gtk::Expander,
    release_actions: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    row: &Value,
    search_generation: &Rc<Cell<u64>>,
) {
    let Some(package) = row.get("package") else {
        return;
    };
    let name = package.get("name").and_then(Value::as_str).unwrap_or("—");
    let author = package.get("author").and_then(Value::as_str).unwrap_or("—");
    let package_id = package
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let catalog_id = row
        .get("catalog_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let catalog_name = row
        .get("catalog_name")
        .and_then(Value::as_str)
        .unwrap_or("—");
    let freshness_code = row
        .get("freshness")
        .and_then(Value::as_str)
        .unwrap_or("missing");
    let freshness = match freshness_code {
        "fresh" => gettext("Fresh"),
        "stale" => gettext("Stale"),
        "clock-skew" => gettext("Clock skew"),
        _ => gettext("No cache"),
    };
    let origin = match row
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
    {
        "included" => gettext("Included source"),
        "user-added" => gettext("User-added source"),
        _ => gettext("Unknown source origin"),
    };
    let label = Label::builder()
        .label(interpolate(
            gettext("{name} by {author} · {catalog} · {origin} · {freshness}"),
            &[
                ("name", name),
                ("author", author),
                ("catalog", catalog_name),
                ("origin", &origin),
                ("freshness", &freshness),
            ],
        ))
        .xalign(0.0)
        .wrap(true)
        .build();
    let button = Button::new();
    button.set_child(Some(&label));
    button.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Review package {name}"),
        &[("name", name)],
    ))]);
    let manager = manager.clone();
    let details = details.clone();
    let catalog_name = catalog_name.to_owned();
    let status = status.clone();
    let release_actions = release_actions.clone();
    let parent = parent.clone();
    let expected_catalog_id = catalog_id.clone();
    let expected_package_id = package_id.clone();
    let release_details_expander = release_details_expander.clone();
    let search_generation = Rc::clone(search_generation);
    button.connect_clicked(move |button| {
        let details = details.clone();
        let status = status.clone();
        let expected_catalog_id = expected_catalog_id.clone();
        let expected_package_id = expected_package_id.clone();
        let catalog_name = catalog_name.clone();
        let manager = manager.clone();
        let parent = parent.clone();
        let release_actions = release_actions.clone();
        let release_details_expander = release_details_expander.clone();

        let generation = search_generation.get().wrapping_add(1);
        search_generation.set(generation);
        let generation_for_request = Rc::clone(&search_generation);
        let generation_for_response = Rc::clone(&search_generation);
        clear_box(&release_actions);
        release_details_expander.set_expanded(false);
        release_details_expander.set_visible(false);
        details.buffer().set_text(&gettext("Loading package details…"));
        start_catalog_request_if_current(
            manager.clone(),
            json!({"type":"get-catalog-package","catalog_id":catalog_id,"package_id":package_id}),
            Some(button.clone()),
            status.clone(),
            gettext("Loading package details…"),
            Some(details.clone()),
            move || generation_for_request.get() == generation,
            move |response| {
                let Some(package) = response.get("package") else {
                    details.buffer().set_text(&gettext("Manager returned invalid package details."));
                    status.set_text(&gettext("Manager returned invalid package details."));
                    return;
                };
                let Some(releases) = package.get("releases").and_then(Value::as_array) else {
                    details.buffer().set_text(&gettext("Manager returned invalid package details."));
                    status.set_text(&gettext("Manager returned invalid package details."));
                    return;
                };
                let origin_code = response.get("origin").and_then(Value::as_str).unwrap_or("unknown");
                let freshness_code = response.get("freshness").and_then(Value::as_str).unwrap_or("unknown");
                if response.get("catalog_id").and_then(Value::as_str) != Some(expected_catalog_id.as_str())
                    || response.get("catalog_name").and_then(Value::as_str).is_none()
                    || package.get("id").and_then(Value::as_str) != Some(expected_package_id.as_str())
                    || package.get("name").and_then(Value::as_str).is_none()
                    || package.get("author").and_then(Value::as_str).is_none()
                    || package.get("description").and_then(Value::as_str).is_none()
                    || releases.is_empty()
                    || !matches!(origin_code, "included" | "user-added")
                    || !matches!(freshness_code, "fresh" | "stale" | "clock-skew" | "missing")
                {
                    details.buffer().set_text(&gettext("Manager returned invalid package details."));
                    status.set_text(&gettext("Manager returned invalid package details."));
                    return;
                }
                let origin = match response.get("origin").and_then(Value::as_str).unwrap_or("unknown") {
                    "included" => gettext("Included source"),
                    "user-added" => gettext("User-added source; review its owner and metadata"),
                    _ => gettext("Unknown source origin"),
                };
                let freshness = match response.get("freshness").and_then(Value::as_str).unwrap_or("missing") {
                    "fresh" => gettext("Fresh cache"),
                    "stale" => gettext("Stale cache"),
                    "clock-skew" => gettext("System clock differs from cache timestamp"),
                    _ => gettext("No cached metadata"),
                };
                let package_name = package.get("name").and_then(Value::as_str).unwrap_or("—");
                let package_author = package.get("author").and_then(Value::as_str).unwrap_or("—");
                let package_description = package.get("description").and_then(Value::as_str).unwrap_or("");
                let catalog_name = response.get("catalog_name").and_then(Value::as_str).unwrap_or(&catalog_name);
                let package_name_for_actions = package_name.to_owned();
                let mut overview = interpolate(
                    gettext("{name}\nID: {id}\nBy {author}\nSource: {catalog}\n{origin} · {freshness}\n\n{description}"),
                    &[("name", package_name), ("id", &expected_package_id), ("author", package_author), ("catalog", catalog_name), ("origin", &origin), ("freshness", &freshness), ("description", package_description)],
                );
                for release in releases {
                    let version = release.get("version").and_then(Value::as_str).unwrap_or("unknown");
                    let release_card = GtkBox::new(Orientation::Vertical, 8);
                    release_card.add_css_class("card");
                    let version_heading = Label::builder()
                        .label(interpolate(gettext("Version {version}"), &[("version", version)]))
                        .xalign(0.0)
                        .wrap(true)
                        .build();
                    version_heading.add_css_class("heading");
                    release_card.append(&version_heading);
                    let has_download = append_catalog_release_action(
                        &manager,
                        &parent,
                        &release_card,
                        &status,
                        &expected_catalog_id,
                        &expected_package_id,
                        &package_name_for_actions,
                        release,
                        Rc::clone(&generation_for_response),
                        generation,
                    );
                    if !has_download {
                        release_card.append(
                            &Label::builder()
                                .label(gettext("No downloadable release artifact is available for this Linux system."))
                                .wrap(true)
                                .xalign(0.0)
                                .build(),
                        );
                    }
                    let mut technical_details = String::new();
                    if let Some(notes) = release.get("release_notes").and_then(Value::as_str).filter(|notes| !notes.is_empty()) {
                        technical_details.push('\n');
                        technical_details.push_str(notes);
                    }
                    if let Some(preview) = release.get("resolution_preview") {
                        let status = match preview.get("status").and_then(Value::as_str).unwrap_or("not-evaluated") {
                            "ready" => gettext("Dependency plan is ready"),
                            "blocked" => gettext("Dependency plan is blocked"),
                            _ => gettext("Dependency plan was not evaluated"),
                        };
                        technical_details.push('\n');
                        technical_details.push_str(&format!("{}: {status}", gettext("Dependency plan preview")));
                        if let Some(packages) = preview.get("packages").and_then(Value::as_array) {
                            for package in packages {
                                let package_id = package.get("package_id").and_then(Value::as_str).unwrap_or("");
                                let version = package.get("version").and_then(Value::as_str).unwrap_or("");
                                let catalog_id = package.get("catalog_id").and_then(Value::as_str).unwrap_or("");
                                let freshness = match package.get("catalog_freshness").and_then(Value::as_str).unwrap_or("unknown") {
                                    "fresh" => gettext("Fresh"),
                                    "stale" => gettext("Stale"),
                                    "clock-skew" => gettext("Clock skew"),
                                    "missing" => gettext("Unavailable"),
                                    _ => gettext("Unknown"),
                                };
                                technical_details.push_str(&format!(
                                    "\n• {package_id} · {version} · {catalog_id} · {} {freshness}",
                                    gettext("Cache state:")
                                ));
                            }
                        }
                        let error_code = preview.get("error_code").and_then(Value::as_str).unwrap_or("");
                        let package_id = preview.get("package_id").and_then(Value::as_str).unwrap_or("");
                        let conflicting_package_id = preview.get("conflicting_package_id").and_then(Value::as_str).unwrap_or("");
                        let error_line = match error_code {
                            "catalog-invalid" => Some(gettext("Catalog metadata could not be validated.")),
                            "catalog-unavailable" => Some(gettext("The selected catalog is disabled or unavailable.")),
                            "package-not-found" | "version-not-found" => Some(gettext("The selected package version is no longer available.")),
                            "dependency-missing" => Some(format!("{} {package_id}", gettext("Required package is missing from enabled catalog sources:"))),
                            "dependency-version-unavailable" => Some(format!("{} {package_id}", gettext("No compatible release is available for:"))),
                            "dependency-source-ambiguous" => Some(format!("{} {package_id}", gettext("Multiple enabled catalog sources provide this package. Disable the unwanted source under Catalog Sources, then refresh this preview:"))),
                            "package-conflict" => Some(format!("{} {package_id} · {conflicting_package_id}", gettext("The planned packages conflict:"))),
                            "dependency-cycle" => Some(format!("{} {package_id}", gettext("Dependency cycle detected at:"))),
                            "search-limit" => Some(gettext("The dependency plan is too large to preview safely.")),
                            "preview-limit" => Some(gettext("The preview limit has been reached.")),
                            _ => None,
                        };
                        if let Some(error_line) = error_line {
                            technical_details.push('\n');
                            technical_details.push_str(&error_line);
                        }
                        technical_details.push('\n');
                        technical_details.push_str(&gettext(
                            "This preview resolves cached dependency metadata only; it does not verify platform artifacts, active-profile conflicts, or game compatibility.",
                        ));
                    }
                    if let Some(dependencies) = release.get("dependencies").and_then(Value::as_array).filter(|items| !items.is_empty()) {
                        technical_details.push('\n');
                        technical_details.push_str(&format!("{}: ", gettext("Dependencies")));
                        technical_details.push_str(&dependencies.iter().filter_map(|item| {
                            let package_id = item.get("package_id").and_then(Value::as_str)?;
                            let version_requirement = item.get("version_requirement").and_then(Value::as_str)?;
                            Some(format!("{package_id} ({version_requirement})"))
                        }).collect::<Vec<_>>().join(", "));
                    }
                    if let Some(conflicts) = release.get("conflicts").and_then(Value::as_array).filter(|items| !items.is_empty()) {
                        technical_details.push('\n');
                        technical_details.push_str(&format!("{}: ", gettext("Conflicts")));
                        technical_details.push_str(&conflicts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
                    }
                    if let Some(targets) = release.get("targets").and_then(Value::as_array).filter(|items| !items.is_empty()) {
                        for target in targets {
                            let Some(game) = target.get("game_id").and_then(Value::as_str) else { continue };
                            let operating_system = target.get("operating_system").and_then(Value::as_str).unwrap_or("unknown");
                            let architecture = target.get("architecture").and_then(Value::as_str).unwrap_or("unknown");
                            let builds = target.get("game_builds").and_then(Value::as_array)
                                .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .filter(|value| !value.is_empty()).unwrap_or_else(|| gettext("Not specified"));
                            let runtimes = target.get("runtimes").and_then(Value::as_array)
                                .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .filter(|value| !value.is_empty()).unwrap_or_else(|| gettext("Not specified"));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(
                                gettext("Source-listed target: {game} · {operating_system} · {architecture} · builds: {builds} · runtimes: {runtimes}"),
                                &[("game", game), ("operating_system", operating_system), ("architecture", architecture), ("builds", &builds), ("runtimes", &runtimes)],
                            ));
                        }
                    }
                    if let Some(artifacts) = release.get("artifacts").and_then(Value::as_array) {
                        for artifact in artifacts {
                            let filename = artifact.get("filename").and_then(Value::as_str).unwrap_or("unknown");
                            let operating_system = artifact.get("operating_system").and_then(Value::as_str).unwrap_or("unknown");
                            let architecture = artifact.get("architecture").and_then(Value::as_str).unwrap_or("unknown");
                            let size = artifact.get("size_bytes").and_then(Value::as_u64).unwrap_or_default().to_string();
                            let sha256 = artifact.get("sha256").and_then(Value::as_str).unwrap_or("unknown");
                            let download_url = artifact.get("download_url").and_then(Value::as_str).unwrap_or("unknown");
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Artifact: {filename}"), &[("filename", filename)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Platform: {operating_system} · {architecture}"), &[("operating_system", operating_system), ("architecture", architecture)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Size: {size} bytes"), &[("size", &size)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("SHA-256: {sha256}"), &[("sha256", sha256)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Download URL: {url}"), &[("url", download_url)]));
                        }
                    }
                    if !technical_details.is_empty() {
                        let release_text = TextView::builder()
                            .editable(false)
                            .cursor_visible(false)
                            .wrap_mode(gtk::WrapMode::WordChar)
                            .build();
                        release_text.update_property(&[gtk::accessible::Property::Label(
                            &interpolate(gettext("Version {version} technical details"), &[("version", version)]),
                        )]);
                        release_text.buffer().set_text(&technical_details);
                        let release_scroll = ScrolledWindow::builder()
                            .min_content_height(80)
                            .max_content_height(220)
                            .child(&release_text)
                            .build();
                        let release_expander = gtk::Expander::builder()
                            .label(gettext("Release notes, dependencies, targets, and artifacts"))
                            .child(&release_scroll)
                            .build();
                        release_card.append(&release_expander);
                    }
                    release_actions.append(&release_card);
                }
                if let Some(readme_url) = package.get("readme_url").and_then(Value::as_str) {
                    overview.push_str("\n\n");
                    overview.push_str(&interpolate(gettext("Readme: {url}"), &[("url", readme_url)]));
                }
                overview.push_str("\n\n");
                overview.push_str(&gettext("Catalog metadata is supplied by the selected source. Waypoint can verify and store package archives in a profile; game installation and modded launch require a runtime-verified game integration."));
                details.buffer().set_text(&overview);
                release_details_expander.set_visible(release_actions.first_child().is_some());
                status.set_text(&gettext("Package details loaded."));
            },
        );
    });
    results.append(&button);
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn append_catalog_release_action(
    manager: &ManagerClient,
    parent: &ApplicationWindow,
    actions: &GtkBox,
    status: &Label,
    catalog_id: &str,
    package_id: &str,
    package_name: &str,
    release: &Value,
    generation_state: Rc<Cell<u64>>,
    expected_generation: u64,
) -> bool {
    let Some(version) = release.get("version").and_then(Value::as_str) else {
        return false;
    };
    let Some(artifact) = release
        .get("artifacts")
        .and_then(Value::as_array)
        .and_then(|artifacts| {
            artifacts.iter().find(|artifact| {
                artifact.get("operating_system").and_then(Value::as_str) == Some("linux")
                    && artifact.get("architecture").and_then(Value::as_str) == Some("x86-64")
            })
        })
    else {
        return false;
    };
    let Some(_size_bytes) = artifact
        .get("size_bytes")
        .and_then(Value::as_u64)
        .filter(|size| *size > 0)
    else {
        return false;
    };
    let Some(_sha256) = artifact
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|digest| {
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
    else {
        return false;
    };

    let button = Button::with_label(&interpolate(
        gettext("Download {name} {version} to profile"),
        &[("name", package_name), ("version", version)],
    ));
    button.set_halign(gtk::Align::Start);
    button.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Download {name} {version} and add it to a profile"),
        &[("name", package_name), ("version", version)],
    ))]);
    actions.append(&button);

    let manager = manager.clone();
    let parent = parent.clone();
    let status = status.clone();
    let catalog_id = catalog_id.to_owned();
    let package_id = package_id.to_owned();
    let version = version.to_owned();
    button.connect_clicked(move |button| {
        if generation_state.get() != expected_generation {
            return;
        }
        let status = status.clone();
        let manager = manager.clone();
        let catalog_id = catalog_id.clone();
        let package_id = package_id.clone();
        let version = version.clone();
        let parent = parent.clone();
        let download_button = button.clone();
        let generation_for_profile_request = Rc::clone(&generation_state);
        let generation_for_profile_result = Rc::clone(&generation_state);
        start_catalog_request_if_current(
            manager.clone(),
            json!({"type":"list-profiles"}),
            Some(download_button.clone()),
            status.clone(),
            gettext("Checking the active profile…"),
            None,
            move || generation_for_profile_request.get() == expected_generation,
            move |profile_list| {
                let Some(profiles) = profile_list.as_array() else {
                    status.set_text(&gettext("Manager returned an invalid profile list."));
                    return;
                };
                let Some(profile) = profiles.iter().find(|profile| {
                    profile.get("is_current").and_then(Value::as_bool) == Some(true)
                }) else {
                    status.set_text(&gettext("Create or select a profile before adding catalog packages."));
                    return;
                };
                let (Some(profile_id), Some(profile_name), Some(profile_revision)) = (
                    profile.get("id").and_then(Value::as_str),
                    profile.get("name").and_then(Value::as_str),
                    profile.get("revision").and_then(Value::as_u64),
                ) else {
                    status.set_text(&gettext("Manager returned an invalid active profile."));
                    return;
                };
                if profile_id.is_empty() || profile_name.is_empty() {
                    status.set_text(&gettext("Manager returned an invalid active profile."));
                    return;
                }
                let profile_id = profile_id.to_owned();
                let profile_name = profile_name.to_owned();
                let manager_for_preview = manager.clone();
                let status_for_preview = status.clone();
                let button_for_preview = download_button.clone();
                let generation_for_preview_request = Rc::clone(&generation_for_profile_result);
                let generation_for_preview_result = Rc::clone(&generation_for_profile_result);
                start_catalog_request_if_current(
                    manager_for_preview,
                    json!({
                        "type":"preview-catalog-package-install",
                        "catalog_id":catalog_id.clone(),
                        "package_id":package_id.clone(),
                        "version":version.clone(),
                        "profile_id":profile_id.clone(),
                        "expected_revision":profile_revision
                    }),
                    Some(button_for_preview),
                    status_for_preview.clone(),
                    gettext("Resolving the exact dependency plan for this profile…"),
                    None,
                    move || generation_for_preview_request.get() == expected_generation,
                    move |preview| {
                        let Some(plan_sha256) = preview.get("plan_sha256").and_then(Value::as_str) else {
                            status_for_preview.set_text(&gettext("The manager returned an invalid package plan."));
                            return;
                        };
                        let Some(plan_packages) = preview.get("plan_packages").and_then(Value::as_array) else {
                            status_for_preview.set_text(&gettext("The manager returned an invalid package plan."));
                            return;
                        };
                        let valid_plan = preview.get("catalog_id").and_then(Value::as_str) == Some(catalog_id.as_str())
                            && preview.get("package_id").and_then(Value::as_str) == Some(package_id.as_str())
                            && preview.get("version").and_then(Value::as_str) == Some(version.as_str())
                            && preview.get("profile_id").and_then(Value::as_str) == Some(profile_id.as_str())
                            && preview.get("revision").and_then(Value::as_u64) == Some(profile_revision)
                            && preview.get("game_files_modified").and_then(Value::as_bool) == Some(false)
                            && plan_sha256.len() == 64
                            && plan_sha256.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                            && !plan_packages.is_empty()
                            && plan_packages.len() <= 256
                            && plan_packages.iter().all(|package| {
                                package.get("package_id").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.get("version").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.get("catalog_id").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.get("action").and_then(Value::as_str).is_some_and(|value| matches!(value, "add" | "update" | "keep"))
                                    && package.get("enabled").and_then(Value::as_bool).is_some()
                                    && package.pointer("/artifact/filename").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.pointer("/artifact/size_bytes").and_then(Value::as_u64).is_some_and(|value| value > 0)
                                    && package.pointer("/artifact/sha256").and_then(Value::as_str).is_some_and(|value| {
                                        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                                    })
                            });
                        if !valid_plan {
                            status_for_preview.set_text(&gettext("The exact package plan is invalid or too large to review."));
                            return;
                        }
                        let mut root_artifact = None;
                        let packages_summary = plan_packages.iter().map(|package| {
                            let id = package.get("package_id").and_then(Value::as_str).unwrap_or("");
                            let version = package.get("version").and_then(Value::as_str).unwrap_or("");
                            let action = package.get("action").and_then(Value::as_str).unwrap_or("");
                            let previous = package.get("previous_version").and_then(Value::as_str).unwrap_or("");
                            let dependencies = package.get("dependencies").and_then(Value::as_array)
                                .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .unwrap_or_default();
                            let filename = package.pointer("/artifact/filename").and_then(Value::as_str).unwrap_or("");
                            let size = package.pointer("/artifact/size_bytes").and_then(Value::as_u64).unwrap_or_default();
                            let sha = package.pointer("/artifact/sha256").and_then(Value::as_str).unwrap_or("");
                            if id == package_id {
                                root_artifact = Some((version.to_owned(), filename.to_owned(), size, sha.to_owned()));
                            }
                            interpolate(
                                gettext("• {package} {version} · {action} · previous: {previous} · enabled after install: {enabled}\n  Dependencies: {dependencies}\n  Artifact: {filename} · {size} bytes · SHA-256: {sha}"),
                                &[
                                    ("package", id),
                                    ("version", version),
                                    ("action", action),
                                    ("previous", if previous.is_empty() { "—" } else { previous }),
                                    ("enabled", &if package.get("enabled").and_then(Value::as_bool) == Some(true) { gettext("Yes") } else { gettext("No") }),
                                    ("dependencies", &dependencies),
                                    ("filename", filename),
                                    ("size", &size.to_string()),
                                    ("sha", sha),
                                ],
                            )
                        }).collect::<Vec<_>>().join("\n");
                        let Some((_, root_filename, root_size, root_sha256)) = root_artifact
                            .filter(|(root_version, _, _, _)| root_version == &version)
                        else {
                            status_for_preview.set_text(&gettext("The exact package plan is invalid or too large to review."));
                            return;
                        };
                        let detail = interpolate(
                            gettext("Catalog: {catalog}\nProfile: {profile} · revision {revision}\nExact dependency plan:\n{packages}\nSelected release artifact: {filename} · {size} bytes · SHA-256 {sha256}\nReviewed plan SHA-256: {plan_sha256}\n\nWaypoint verifies each archive and keeps it in its private package store. No game files are changed; modded launch remains unavailable."),
                            &[
                                ("catalog", &catalog_id),
                                ("profile", &profile_name),
                                ("revision", &profile_revision.to_string()),
                                ("packages", &packages_summary),
                                ("filename", &root_filename),
                                ("size", &root_size.to_string()),
                                ("sha256", &root_sha256),
                                ("plan_sha256", plan_sha256),
                            ],
                        );
                        let manager_for_download = manager.clone();
                        let status_for_download = status_for_preview.clone();
                        let button_for_download = download_button.clone();
                        let parent_for_confirmation = parent.clone();
                        let expected_plan_sha256 = plan_sha256.to_owned();
                        let generation_for_confirmation = Rc::clone(&generation_for_preview_result);
                        confirm_action(
                            &parent_for_confirmation,
                            &gettext("Review catalog package download"),
                            &detail,
                            &gettext("Download and add to profile"),
                            move || {
                                if generation_for_confirmation.get() != expected_generation {
                                    return;
                                }
                                let manager_for_refresh = manager_for_download.clone();
                                let status_for_refresh = status_for_download.clone();
                                let profile_for_refresh = profile_id.clone();
                                start_catalog_request(
                                    manager_for_download,
                                    json!({
                                        "type":"download-catalog-package",
                                        "catalog_id":catalog_id.clone(),
                                        "package_id":package_id.clone(),
                                        "version":version.clone(),
                                        "profile_id":profile_id.clone(),
                                        "expected_revision":profile_revision,
                                        "expected_plan_sha256":expected_plan_sha256,
                                        "confirmed":true
                                    }),
                                    Some(button_for_download),
                                    status_for_download.clone(),
                                    gettext("Downloading and verifying package artifacts…"),
                                    move |result| {
                                if result.get("profile_id").and_then(Value::as_str)
                                    != Some(profile_for_refresh.as_str())
                                    || result.get("root_package_id").and_then(Value::as_str)
                                        != Some(package_id.as_str())
                                    || result.get("root_version").and_then(Value::as_str)
                                        != Some(version.as_str())
                                    || result.get("revision").and_then(Value::as_u64).is_none()
                                    || result.get("package_count").and_then(Value::as_u64).is_none()
                                    || result.get("downloaded_count").and_then(Value::as_u64).is_none()
                                    || result.get("reused_count").and_then(Value::as_u64).is_none()
                                    || result.get("game_files_modified").and_then(Value::as_bool)
                                        != Some(false)
                                    || result.get("modded_launch_available").and_then(Value::as_bool)
                                        != Some(false)
                                {
                                    status_for_refresh.set_text(&gettext("Manager returned an invalid catalog download result."));
                                    return;
                                }
                                let package_count = result.get("package_count").and_then(Value::as_u64).unwrap_or_default();
                                let downloaded_count = result.get("downloaded_count").and_then(Value::as_u64).unwrap_or_default();
                                let reused_count = result.get("reused_count").and_then(Value::as_u64).unwrap_or_default();
                                let revision = result.get("revision").and_then(Value::as_u64).unwrap_or_default();
                                start_catalog_request(
                                    manager_for_refresh,
                                    json!({"type":"list-profile-mods","profile_id":profile_for_refresh.clone()}),
                                    None,
                                    status_for_refresh.clone(),
                                    gettext("Refreshing profile package state…"),
                                    move |profile_state| {
                                        let valid = profile_state.get("profile_id").and_then(Value::as_str)
                                            == Some(profile_for_refresh.as_str())
                                            && profile_state.get("revision").and_then(Value::as_u64) == Some(revision)
                                            && profile_state.get("mods").and_then(Value::as_array)
                                                .is_some_and(|mods| mods.len() <= 50_000);
                                        if !valid {
                                            status_for_refresh.set_text(&gettext("Packages were staged, but the refreshed profile response was invalid."));
                                            return;
                                        }
                                        status_for_refresh.set_text(&interpolate(
                                            gettext("Verified {packages} package entries ({downloaded} downloaded, {reused} reused) in profile revision {revision}. No game files were changed."),
                                            &[
                                                ("packages", &package_count.to_string()),
                                                ("downloaded", &downloaded_count.to_string()),
                                                ("reused", &reused_count.to_string()),
                                                ("revision", &revision.to_string()),
                                            ],
                                        ));
                                    },
                                );
                                    },
                                );
                            },
                        );
                    },
                );
            },
        );
    });
    true
}
