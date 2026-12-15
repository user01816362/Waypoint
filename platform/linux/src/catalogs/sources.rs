use super::*;

#[derive(Clone)]
pub(super) struct CatalogSourcesUi {
    pub(super) manager: ManagerClient,
    pub(super) parent: ApplicationWindow,
    pub(super) selector: DropDown,
    pub(super) sources: Rc<RefCell<Vec<Value>>>,
    pub(super) sources_host: GtkBox,
    pub(super) presets_popover: gtk::Popover,
    pub(super) presets_list: GtkBox,
    pub(super) state: Label,
    pub(super) results: GtkBox,
    pub(super) search_status: Label,
    pub(super) search_generation: Rc<Cell<u64>>,
}

pub(super) fn load_catalog_sources(ui: &CatalogSourcesUi) {
    load_catalog_sources_with_status(ui, gettext("Catalog sources loaded."));
}

pub(super) fn load_catalog_sources_with_status(ui: &CatalogSourcesUi, completion_status: String) {
    let ui_for_result = ui.clone();
    start_catalog_request(
        ui.manager.clone(),
        json!({"type": "list-catalogs"}),
        None,
        ui.state.clone(),
        gettext("Loading catalog sources…"),
        move |response| {
            let Some(items) = response.get("catalogs").and_then(Value::as_array) else {
                ui_for_result
                    .state
                    .set_text(&gettext("Manager returned an invalid catalog source list."));
                return;
            };
            if items.iter().any(|source| !catalog_summary_is_valid(source)) {
                ui_for_result
                    .state
                    .set_text(&gettext("Manager returned an invalid catalog source list."));
                return;
            }
            let values = items.clone();
            let selected_id = selected_catalog(&ui_for_result.selector, &ui_for_result.sources)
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
            *ui_for_result.sources.borrow_mut() = values;
            ui_for_result.selector.set_model(Some(&model));
            let selected_index = selected_id
                .and_then(|id| {
                    ui_for_result.sources.borrow().iter().position(|source| {
                        source.get("id").and_then(Value::as_str) == Some(id.as_str())
                    })
                })
                .map(|index| index as u32 + 1)
                .unwrap_or(0);
            ui_for_result.selector.set_selected(selected_index);
            render_source_cards(&ui_for_result);
            ui_for_result.state.set_text(&completion_status);
        },
    );
}

fn render_source_cards(ui: &CatalogSourcesUi) {
    clear_box(&ui.sources_host);
    let sources = ui.sources.borrow().clone();
    if sources.is_empty() {
        let empty = Label::builder()
            .label(gettext("No catalog sources have been added."))
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dimmed"])
            .build();
        ui.sources_host.append(&empty);
        return;
    }

    let group = adw::PreferencesGroup::builder()
        .title(gettext("Configured Catalogs"))
        .build();
    for source in sources {
        let row = build_source_action_row(ui, &source);
        group.add(&row);
    }
    ui.sources_host.append(&group);
}

fn build_source_action_row(ui: &CatalogSourcesUi, source: &Value) -> adw::ActionRow {
    let id = source
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let name = source.get("name").and_then(Value::as_str).unwrap_or("—");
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
    let format = source
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("waypoint-v1");
    let count = source
        .get("cached_package_count")
        .and_then(Value::as_u64)
        .map(|count| count.to_string())
        .unwrap_or_else(|| gettext("none"));
    let freshness_label = match source
        .get("freshness")
        .and_then(Value::as_str)
        .unwrap_or("missing")
    {
        "fresh" => gettext("Fresh cache"),
        "stale" => gettext("Stale cache"),
        "clock-skew" => gettext("Clock skew"),
        _ => gettext("No cached metadata"),
    };
    let refresh_status_label = match source
        .get("last_refresh_status")
        .and_then(Value::as_str)
        .unwrap_or("not-checked")
    {
        "running" => gettext("Refreshing"),
        "succeeded" => gettext("Refreshed"),
        "failed" => gettext("Refresh failed"),
        _ => gettext("Not checked"),
    };
    let provenance = match origin {
        "included" => gettext("Included"),
        "user-added" => gettext("Custom"),
        _ => gettext("Unknown"),
    };
    let subtitle = interpolate(
        gettext("{provenance} · {freshness} · {count} packages · {status}\n{url}"),
        &[
            ("provenance", &provenance),
            ("freshness", &freshness_label),
            ("count", &count),
            ("status", &refresh_status_label),
            ("url", index_url),
        ],
    );

    let row = adw::ActionRow::builder()
        .title(name)
        .subtitle(&subtitle)
        .use_markup(false)
        .build();

    let format_pill = Label::new(Some(&if format == "thunderstore-v1" {
        gettext("Thunderstore")
    } else {
        gettext("Waypoint")
    }));
    format_pill.add_css_class("waypoint-pill");
    format_pill.add_css_class(if format == "thunderstore-v1" {
        "accent"
    } else {
        "dimmed"
    });
    format_pill.set_valign(gtk::Align::Center);
    row.add_suffix(&format_pill);

    let refresh_btn = Button::from_icon_name("view-refresh-symbolic");
    refresh_btn.add_css_class("flat");
    refresh_btn.set_valign(gtk::Align::Center);
    refresh_btn.set_sensitive(enabled);
    let refresh_tip = gettext("Refresh catalog");
    refresh_btn.set_tooltip_text(Some(&refresh_tip));
    refresh_btn.update_property(&[gtk::accessible::Property::Label(&refresh_tip)]);
    let ui_for_refresh = ui.clone();
    let id_for_refresh = id.clone();
    refresh_btn.connect_clicked(move |button| {
        let ui_for_success = ui_for_refresh.clone();
        let ui_for_failure = ui_for_refresh.clone();
        let expected_id = id_for_refresh.clone();
        start_catalog_request_with_failure(
            ui_for_refresh.manager.clone(),
            json!({"type": "refresh-catalog", "id": id_for_refresh}),
            Some(button.clone()),
            ui_for_refresh.state.clone(),
            gettext("Refreshing catalog metadata…"),
            move || {
                load_catalog_sources_with_status(
                    &ui_for_failure,
                    gettext("Catalog refresh failed. Existing cached data was preserved."),
                );
            },
            move |response| {
                let Some(count) = response.get("package_count").and_then(Value::as_u64) else {
                    ui_for_success.state.set_text(&gettext(
                        "Manager returned an invalid catalog refresh result.",
                    ));
                    return;
                };
                let Some(catalog) = response.get("catalog") else {
                    ui_for_success.state.set_text(&gettext(
                        "Manager returned an invalid catalog refresh result.",
                    ));
                    return;
                };
                if !catalog_summary_is_valid(catalog)
                    || catalog.get("id").and_then(Value::as_str) != Some(expected_id.as_str())
                    || catalog.get("last_refresh_status").and_then(Value::as_str)
                        != Some("succeeded")
                    || catalog.get("cached_package_count").and_then(Value::as_u64) != Some(count)
                {
                    ui_for_success.state.set_text(&gettext(
                        "Manager returned an invalid catalog refresh result.",
                    ));
                    return;
                }
                let message = interpolate(
                    gettext("Catalog refreshed: {count} packages."),
                    &[("count", &count.to_string())],
                );
                invalidate_catalog_search(
                    &ui_for_success.results,
                    &ui_for_success.search_status,
                    &ui_for_success.search_generation,
                );
                load_catalog_sources_with_status(&ui_for_success, message);
            },
        );
    });
    row.add_suffix(&refresh_btn);

    if origin == "user-added" {
        let remove_btn = Button::from_icon_name("user-trash-symbolic");
        remove_btn.add_css_class("flat");
        remove_btn.set_valign(gtk::Align::Center);
        let remove_tip = gettext("Remove catalog");
        remove_btn.set_tooltip_text(Some(&remove_tip));
        remove_btn.update_property(&[gtk::accessible::Property::Label(&remove_tip)]);
        let ui_for_remove = ui.clone();
        let id_for_remove = id.clone();
        remove_btn.connect_clicked(move |button| {
            let ui_for_confirm = ui_for_remove.clone();
            let id_for_confirm = id_for_remove.clone();
            let button_for_confirm = button.clone();
            let parent = ui_for_remove.parent.clone();
            confirm_action(
                &parent,
                &gettext("Remove catalog source?"),
                &gettext("This removes the source and its cached package metadata from Waypoint."),
                &gettext("Remove"),
                move || {
                    let ui_for_done = ui_for_confirm.clone();
                    let expected_id = id_for_confirm.clone();
                    start_catalog_request(
                        ui_for_confirm.manager.clone(),
                        json!({
                            "type": "remove-custom-catalog",
                            "id": id_for_confirm,
                            "confirmed": true
                        }),
                        Some(button_for_confirm),
                        ui_for_confirm.state.clone(),
                        gettext("Removing catalog source…"),
                        move |response| {
                            if response.get("removed_catalog_id").and_then(Value::as_str)
                                != Some(expected_id.as_str())
                            {
                                ui_for_done.state.set_text(&gettext(
                                    "Manager returned an invalid catalog removal result.",
                                ));
                                return;
                            }
                            invalidate_catalog_search(
                                &ui_for_done.results,
                                &ui_for_done.search_status,
                                &ui_for_done.search_generation,
                            );
                            load_catalog_sources_with_status(
                                &ui_for_done,
                                gettext("Catalog source removed."),
                            );
                        },
                    );
                },
            );
        });
        row.add_suffix(&remove_btn);
    }

    let switch = gtk::Switch::builder()
        .active(enabled)
        .state(enabled)
        .valign(gtk::Align::Center)
        .build();
    switch.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Enable {name}"),
        &[("name", name)],
    ))]);
    let suppress = Rc::new(Cell::new(false));
    let ui_for_switch = ui.clone();
    let id_for_switch = id;
    let suppress_for_signal = Rc::clone(&suppress);
    switch.connect_state_set(move |switch, requested| {
        if suppress_for_signal.get() {
            return gtk::glib::Propagation::Proceed;
        }
        switch.set_sensitive(false);
        let ui_for_done = ui_for_switch.clone();
        let expected_id = id_for_switch.clone();
        let switch_weak = switch.downgrade();
        let suppress_for_done = Rc::clone(&suppress_for_signal);
        ui_for_switch
            .state
            .set_text(&gettext("Updating catalog source…"));
        request_async(
            &ui_for_switch.manager,
            json!({
                "type": "set-catalog-enabled",
                "id": id_for_switch,
                "enabled": requested
            }),
            move |result| {
                if let Some(switch) = switch_weak.upgrade() {
                    switch.set_sensitive(true);
                }
                match result {
                    Ok(response) => {
                        let valid = response.get("catalog").is_some_and(|source| {
                            catalog_summary_is_valid(source)
                                && source.get("id").and_then(Value::as_str)
                                    == Some(expected_id.as_str())
                        });
                        if !valid {
                            if let Some(switch) = switch_weak.upgrade() {
                                suppress_for_done.set(true);
                                switch.set_active(!requested);
                                switch.set_state(!requested);
                                suppress_for_done.set(false);
                            }
                            ui_for_done.state.set_text(&gettext(
                                "Manager returned an invalid catalog source result.",
                            ));
                            return;
                        }
                        if let Some(switch) = switch_weak.upgrade() {
                            suppress_for_done.set(true);
                            switch.set_active(requested);
                            switch.set_state(requested);
                            suppress_for_done.set(false);
                        }
                        invalidate_catalog_search(
                            &ui_for_done.results,
                            &ui_for_done.search_status,
                            &ui_for_done.search_generation,
                        );
                        load_catalog_sources_with_status(
                            &ui_for_done,
                            gettext("Catalog source updated."),
                        );
                    }
                    Err(error) => {
                        if let Some(switch) = switch_weak.upgrade() {
                            suppress_for_done.set(true);
                            switch.set_active(!requested);
                            switch.set_state(!requested);
                            suppress_for_done.set(false);
                        }
                        ui_for_done.state.set_text(&interpolate(
                            gettext("Catalog request failed: {detail}"),
                            &[("detail", &error)],
                        ));
                    }
                }
            },
        );
        gtk::glib::Propagation::Stop
    });
    row.add_suffix(&switch);

    row
}

pub(super) fn populate_community_presets(ui: &CatalogSourcesUi) {
    clear_box(&ui.presets_list);
    let loading = Label::builder()
        .label(gettext("Loading community catalogs…"))
        .xalign(0.0)
        .css_classes(["dimmed", "caption"])
        .build();
    ui.presets_list.append(&loading);

    let ui_for_result = ui.clone();
    request_async(
        &ui.manager,
        json!({"type": "list-catalog-presets"}),
        move |result| {
            clear_box(&ui_for_result.presets_list);
            let presets = match result {
                Ok(response) => response
                    .get("presets")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
                Err(error) => {
                    let err_label = Label::builder()
                        .label(interpolate(
                            gettext("Could not load community catalogs: {detail}"),
                            &[("detail", &error)],
                        ))
                        .wrap(true)
                        .xalign(0.0)
                        .css_classes(["dimmed", "caption"])
                        .build();
                    ui_for_result.presets_list.append(&err_label);
                    return;
                }
            };
            if presets.is_empty() {
                let empty = Label::builder()
                    .label(gettext("No community catalog presets are available."))
                    .xalign(0.0)
                    .css_classes(["dimmed", "caption"])
                    .build();
                ui_for_result.presets_list.append(&empty);
                return;
            }
            for preset in presets {
                let Some(id) = preset.get("id").and_then(Value::as_str).map(str::to_owned) else {
                    continue;
                };
                let Some(name) = preset
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                else {
                    continue;
                };
                let Some(index_url) = preset
                    .get("index_url")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                else {
                    continue;
                };
                let format = preset
                    .get("catalog_format")
                    .and_then(Value::as_str)
                    .unwrap_or("thunderstore-v1")
                    .to_owned();
                let already_added = preset
                    .get("already_added")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);

                let row_box = GtkBox::new(Orientation::Horizontal, 8);
                let title = Label::builder()
                    .label(&name)
                    .xalign(0.0)
                    .hexpand(true)
                    .build();
                row_box.append(&title);
                let badge = Label::new(Some(&if already_added {
                    gettext("Added")
                } else {
                    gettext("Thunderstore")
                }));
                badge.add_css_class("waypoint-pill");
                badge.add_css_class(if already_added { "success" } else { "accent" });
                row_box.append(&badge);

                let button = Button::builder()
                    .has_frame(false)
                    .child(&row_box)
                    .sensitive(!already_added)
                    .build();
                let ui_for_add = ui_for_result.clone();
                button.connect_clicked(move |_| {
                    ui_for_add.presets_popover.popdown();
                    let detail = interpolate(
                        gettext(
                            "Add {name} ({url}) as a Thunderstore catalog source? Waypoint will fetch package metadata from this HTTPS endpoint when you refresh it.",
                        ),
                        &[("name", &name), ("url", &index_url)],
                    );
                    let ui_for_confirm = ui_for_add.clone();
                    let id_for_confirm = id.clone();
                    let name_for_confirm = name.clone();
                    let url_for_confirm = index_url.clone();
                    let format_for_confirm = format.clone();
                    let parent = ui_for_add.parent.clone();
                    confirm_action(
                        &parent,
                        &gettext("Add community catalog?"),
                        &detail,
                        &gettext("Add catalog"),
                        move || {
                            let ui_for_done = ui_for_confirm.clone();
                            let expected_id = id_for_confirm.clone();
                            start_catalog_request(
                                ui_for_confirm.manager.clone(),
                                json!({
                                    "type": "add-custom-catalog",
                                    "id": id_for_confirm,
                                    "name": name_for_confirm,
                                    "index_url": url_for_confirm,
                                    "catalog_format": format_for_confirm,
                                    "confirmed": true
                                }),
                                None,
                                ui_for_confirm.state.clone(),
                                gettext("Adding community catalog…"),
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
                                    invalidate_catalog_search(
                                        &ui_for_done.results,
                                        &ui_for_done.search_status,
                                        &ui_for_done.search_generation,
                                    );
                                    load_catalog_sources_with_status(
                                        &ui_for_done,
                                        gettext(
                                            "Community catalog added. Refresh it to browse packages.",
                                        ),
                                    );
                                },
                            );
                        },
                    );
                });
                ui_for_result.presets_list.append(&button);
            }
        },
    );
}

pub(super) fn selected_catalog(
    selector: &DropDown,
    sources: &Rc<RefCell<Vec<Value>>>,
) -> Option<Value> {
    selector
        .selected()
        .checked_sub(1)
        .and_then(|index| sources.borrow().get(index as usize).cloned())
}

pub(super) fn catalog_summary_is_valid(source: &Value) -> bool {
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
    let format_ok = source.get("format").is_none_or(|val| {
        val.as_str()
            .is_some_and(|fmt| matches!(fmt, "waypoint-v1" | "thunderstore-v1"))
    });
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
        && format_ok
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

pub(super) fn catalog_search_result_is_valid(row: &Value) -> bool {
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
    let format_ok = row.get("format").is_none_or(|val| {
        val.as_str()
            .is_some_and(|fmt| matches!(fmt, "waypoint-v1" | "thunderstore-v1"))
    });
    !catalog_id.is_empty()
        && !catalog_name.is_empty()
        && format_ok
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
