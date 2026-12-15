mod release;
mod requests;
mod results;
mod sources;

use requests::{
    clear_box, invalidate_catalog_search, is_lowercase_sha256, start_catalog_request,
    start_catalog_request_if_current, start_catalog_request_with_failure,
};
use results::append_catalog_result;
use sources::{
    CatalogSourcesUi, catalog_search_result_is_valid, catalog_summary_is_valid,
    load_catalog_sources, load_catalog_sources_with_status, populate_community_presets,
    selected_catalog,
};

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::{ApplicationWindow, prelude::*};
use gtk::{
    Box as GtkBox, Button, DropDown, Entry, Label, MenuButton, Orientation, Popover,
    ScrolledWindow, StringList,
};
use serde_json::{Value, json};

use crate::{
    DownloadNotifier, OpenConfigAction, WorkspaceContext,
    async_bridge::{format_bytes, request_async},
    dialogs::confirm_action,
    interpolate,
};

use gettextrs::gettext;
use waypoint_desktop_ffi::ManagerClient;

pub(super) fn add_catalogs_page(
    stack: &adw::ViewStack,
    manager: Result<ManagerClient, String>,
    parent: &ApplicationWindow,
    workspace: WorkspaceContext,
    open_config: OpenConfigAction,
    downloads: DownloadNotifier,
) -> (adw::ViewStackPage, Rc<dyn Fn()>) {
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
        workspace.clone(),
        open_config,
        downloads.clone(),
    );
    pages.add_titled(&installed, Some("installed"), &gettext("Installed"));

    let sources: Rc<RefCell<Vec<Value>>> = Rc::new(RefCell::new(Vec::new()));
    let all_sources = [gettext("All catalogs")];
    let all_sources_refs = all_sources.iter().map(String::as_str).collect::<Vec<_>>();
    let source_selector = DropDown::from_strings(&all_sources_refs);
    source_selector
        .update_property(&[gtk::accessible::Property::Label(&gettext("Catalog source"))]);

    // Browse tab
    let browse_root = GtkBox::new(Orientation::Vertical, 10);
    browse_root.set_hexpand(true);
    browse_root.set_vexpand(true);

    let search_controls = super::responsive_row();
    let search_query = Entry::builder()
        .placeholder_text(gettext("Search names, authors, descriptions, or IDs"))
        .hexpand(true)
        .build();
    search_query.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Search catalog packages",
    ))]);
    search_controls.append(&search_query);
    search_controls.append(&source_selector);

    let game_scopes = [gettext("Active Game"), gettext("All Games")];
    let game_scope_refs = game_scopes.iter().map(String::as_str).collect::<Vec<_>>();
    let game_scope_filter = DropDown::from_strings(&game_scope_refs);
    game_scope_filter.set_selected(0);
    game_scope_filter.update_property(&[gtk::accessible::Property::Label(&gettext("Game scope"))]);
    search_controls.append(&game_scope_filter);

    let filters = [
        gettext("All packages"),
        gettext("In active preset"),
        gettext("Not in active preset"),
    ];
    let filter_refs = filters.iter().map(String::as_str).collect::<Vec<_>>();
    let installed_filter = DropDown::from_strings(&filter_refs);
    installed_filter
        .update_property(&[gtk::accessible::Property::Label(&gettext("Package filter"))]);
    search_controls.append(&installed_filter);

    let search = Button::with_label(&gettext("Search"));
    search.add_css_class("suggested-action");
    search_controls.append(&search);
    browse_root.append(&search_controls);

    let search_status = Label::builder()
        .label(gettext(
            "Search cached catalog information or refresh a source first.",
        ))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    browse_root.append(&search_status);

    let results = GtkBox::new(Orientation::Vertical, 8);
    let results_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&results)
        .build();
    browse_root.append(&results_scroll);

    let search_generation = Rc::new(Cell::new(0_u64));
    pages.add_titled(&browse_root, Some("browse"), &gettext("Browse"));

    // Sources tab
    let sources_root = GtkBox::new(Orientation::Vertical, 16);
    sources_root.set_margin_top(6);
    sources_root.set_margin_bottom(16);

    let sources_header = GtkBox::new(Orientation::Horizontal, 10);
    let sources_title_box = GtkBox::new(Orientation::Vertical, 2);
    sources_title_box.set_hexpand(true);
    let source_heading = Label::builder()
        .label(gettext("Catalog Sources"))
        .xalign(0.0)
        .css_classes(["title-3"])
        .build();
    let state = Label::builder()
        .label(gettext(
            "Add HTTPS catalog sources you trust. Waypoint never enables third-party catalogs automatically.",
        ))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    sources_title_box.append(&source_heading);
    sources_title_box.append(&state);
    sources_header.append(&sources_title_box);

    let presets_list = GtkBox::new(Orientation::Vertical, 4);
    presets_list.set_margin_top(6);
    presets_list.set_margin_bottom(6);
    presets_list.set_margin_start(6);
    presets_list.set_margin_end(6);
    let presets_scroll = ScrolledWindow::builder()
        .min_content_width(300)
        .max_content_height(340)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&presets_list)
        .build();
    let presets_popover = Popover::builder().child(&presets_scroll).build();
    let community_button = MenuButton::builder()
        .label(gettext("Add Community Catalog"))
        .popover(&presets_popover)
        .valign(gtk::Align::Center)
        .build();
    sources_header.append(&community_button);
    sources_root.append(&sources_header);

    let sources_host = GtkBox::new(Orientation::Vertical, 10);
    sources_root.append(&sources_host);

    let custom_group = adw::PreferencesGroup::builder()
        .title(gettext("Add Custom Catalog"))
        .description(gettext(
            "Connect any trusted HTTPS Waypoint JSON index or Thunderstore community API endpoint.",
        ))
        .build();
    let source_id = adw::EntryRow::builder()
        .title(gettext("Source ID"))
        .build();
    let source_name = adw::EntryRow::builder()
        .title(gettext("Source Name"))
        .build();
    let source_url = adw::EntryRow::builder()
        .title(gettext("HTTPS Index URL"))
        .build();
    let format_labels = [
        gettext("Auto-detect"),
        gettext("Waypoint JSON"),
        gettext("Thunderstore"),
    ];
    let format_refs = format_labels.iter().map(String::as_str).collect::<Vec<_>>();
    let format_row = adw::ComboRow::builder()
        .title(gettext("Catalog Format"))
        .model(&StringList::new(&format_refs))
        .selected(0)
        .build();
    custom_group.add(&source_id);
    custom_group.add(&source_name);
    custom_group.add(&source_url);
    custom_group.add(&format_row);

    let add_source = Button::with_label(&gettext("Add Source"));
    add_source.add_css_class("suggested-action");
    add_source.set_valign(gtk::Align::Center);
    let add_row = adw::ActionRow::builder()
        .title(gettext("Save catalog source"))
        .subtitle(gettext("You can enable and refresh it after adding."))
        .build();
    add_row.add_suffix(&add_source);
    custom_group.add(&add_row);
    sources_root.append(&custom_group);

    let sources_scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&sources_root)
        .build();
    pages.add_titled(&sources_scroll, Some("sources"), &gettext("Sources"));

    if let Ok(manager) = &manager {
        let sources_ui = CatalogSourcesUi {
            manager: manager.clone(),
            parent: parent.clone(),
            selector: source_selector.clone(),
            sources: Rc::clone(&sources),
            sources_host,
            presets_popover: presets_popover.clone(),
            presets_list,
            state: state.clone(),
            results: results.clone(),
            search_status: search_status.clone(),
            search_generation: Rc::clone(&search_generation),
        };

        let ui_for_presets = sources_ui.clone();
        presets_popover.connect_show(move |_| {
            populate_community_presets(&ui_for_presets);
        });

        let ui_for_add = sources_ui.clone();
        let id_for_add = source_id.clone();
        let name_for_add = source_name.clone();
        let url_for_add = source_url.clone();
        let format_for_add = format_row.clone();
        add_source.connect_clicked(move |button| {
            let id = id_for_add.text().trim().to_owned();
            let name = name_for_add.text().trim().to_owned();
            let index_url = url_for_add.text().trim().to_owned();
            if id.is_empty() || name.is_empty() || index_url.is_empty() {
                ui_for_add
                    .state
                    .set_text(&gettext("Enter a source ID, name, and HTTPS index URL."));
                return;
            }
            let catalog_format = match format_for_add.selected() {
                1 => Some("waypoint-v1"),
                2 => Some("thunderstore-v1"),
                _ => None,
            };
            let ui_for_confirm = ui_for_add.clone();
            let id_for_clear = id_for_add.clone();
            let name_for_clear = name_for_add.clone();
            let url_for_clear = url_for_add.clone();
            let format_for_clear = format_for_add.clone();
            let button_for_confirm = button.clone();
            let parent = ui_for_add.parent.clone();
            confirm_action(
                &parent,
                &gettext("Add this catalog source?"),
                &gettext(
                    "Waypoint will request package metadata from this HTTPS source. Review the source owner and contents before using it.",
                ),
                &gettext("Add catalog"),
                move || {
                    let ui_for_done = ui_for_confirm.clone();
                    let expected_id = id.clone();
                    start_catalog_request(
                        ui_for_confirm.manager.clone(),
                        json!({
                            "type": "add-custom-catalog",
                            "id": id,
                            "name": name,
                            "index_url": index_url,
                            "catalog_format": catalog_format,
                            "confirmed": true
                        }),
                        Some(button_for_confirm),
                        ui_for_confirm.state.clone(),
                        gettext("Adding catalog source…"),
                        move |response| {
                            let valid = response.get("catalog").is_some_and(|source| {
                                catalog_summary_is_valid(source)
                                    && source.get("id").and_then(Value::as_str)
                                        == Some(expected_id.as_str())
                            });
                            if !valid {
                                ui_for_done.state.set_text(&gettext(
                                    "Manager returned an invalid catalog source result.",
                                ));
                                return;
                            }
                            id_for_clear.set_text("");
                            name_for_clear.set_text("");
                            url_for_clear.set_text("");
                            format_for_clear.set_selected(0);
                            invalidate_catalog_search(
                                &ui_for_done.results,
                                &ui_for_done.search_status,
                                &ui_for_done.search_generation,
                            );
                            load_catalog_sources_with_status(
                                &ui_for_done,
                                gettext("Catalog source added."),
                            );
                        },
                    );
                },
            );
        });

        let manager_for_search = manager.clone();
        let selector_for_search = source_selector.clone();
        let sources_for_search = Rc::clone(&sources);
        let query_for_search = search_query.clone();
        let scope_for_search = game_scope_filter.clone();
        let filter_for_search = installed_filter.clone();
        let results_for_search = results.clone();
        let status_for_search = search_status.clone();
        let search_generation_for_search = Rc::clone(&search_generation);
        let parent_for_search = parent.clone();
        let workspace_for_search = workspace;
        let downloads_for_search = downloads;
        let search_button = search.clone();
        let refresh_installed_for_search = Rc::clone(&refresh_installed);
        search.connect_clicked(move |_| {
            let generation = search_generation_for_search.get().wrapping_add(1);
            search_generation_for_search.set(generation);
            let generation_state = Rc::clone(&search_generation_for_search);
            let selected = selected_catalog(&selector_for_search, &sources_for_search);
            let source_id = selected
                .and_then(|source| source.get("id").and_then(Value::as_str).map(str::to_owned));
            let game_id = if scope_for_search.selected() == 0 {
                workspace_for_search.active_game_id()
            } else {
                None
            };
            let filter = match filter_for_search.selected() {
                1 => "installed",
                2 => "available",
                _ => "all",
            };
            let command = json!({
                "type": "search-catalogs",
                "query": query_for_search.text().to_string(),
                "source_id": source_id,
                "game_id": game_id,
                "installed_filter": filter
            });
            let manager = manager_for_search.clone();
            let manager_for_results = manager.clone();
            let results = results_for_search.clone();
            let status = status_for_search.clone();
            let parent_for_results = parent_for_search.clone();
            let downloads_for_results = downloads_for_search.clone();
            let refresh_installed_for_results = Rc::clone(&refresh_installed_for_search);
            clear_box(&results);
            start_catalog_request_if_current(
                manager,
                command,
                Some(search_button.clone()),
                status.clone(),
                gettext("Searching cached catalog metadata…"),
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
                            &status,
                            &parent_for_results,
                            row,
                            &downloads_for_results,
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
                            .css_classes(["dimmed"])
                            .build();
                        results.append(&empty);
                    }
                },
            );
        });
        let search_for_enter = search.clone();
        search_query.connect_activate(move |_| search_for_enter.emit_clicked());
        let search_for_scope = search.clone();
        game_scope_filter.connect_selected_notify(move |_| search_for_scope.emit_clicked());

        load_catalog_sources(&sources_ui);
    } else if let Err(error) = &manager {
        state.set_text(&interpolate(
            gettext("Catalog manager is unavailable: {detail}"),
            &[("detail", error)],
        ));
        source_selector.set_sensitive(false);
        source_id.set_sensitive(false);
        source_name.set_sensitive(false);
        source_url.set_sensitive(false);
        format_row.set_sensitive(false);
        add_source.set_sensitive(false);
        community_button.set_sensitive(false);
        game_scope_filter.set_sensitive(false);
        installed_filter.set_sensitive(false);
        search_query.set_sensitive(false);
        search.set_sensitive(false);
    }

    let mods_page = stack.add_titled_with_icon(
        &content,
        Some("mods"),
        &gettext("Mods"),
        "application-x-addon-symbolic",
    );
    let pages_for_open = pages.downgrade();
    let refresh_for_open = Rc::clone(&refresh_installed);
    let open_mods: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(pages) = pages_for_open.upgrade() {
            pages.set_visible_child_name("installed");
        }
        refresh_for_open();
    });
    (mods_page, open_mods)
}
