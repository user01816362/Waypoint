use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn load_catalog_sources(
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
pub(super) fn load_catalog_sources_with_status(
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
            *sources.borrow_mut() = values;
            selector.set_model(Some(&model));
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

pub(super) fn update_selected_catalog(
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
    let unknown = gettext("Unknown");
    let name = source.get("name").and_then(Value::as_str).unwrap_or("—");
    let id = source
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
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
        .map(|seconds| crate::format_activity_timestamp(seconds.saturating_mul(1_000)));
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
    toggle.set_label(&if enabled {
        gettext("Disable catalog")
    } else {
        gettext("Enable catalog")
    });
    toggle.set_sensitive(true);
    refresh.set_sensitive(enabled);
    remove.set_sensitive(origin == "user-added");
}
