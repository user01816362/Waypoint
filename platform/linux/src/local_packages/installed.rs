use super::*;

pub(super) fn load_active_profile(ws: &ModWorkspace, status_after_refresh: Option<String>) {
    let generation = ws.load_generation.get().wrapping_add(1);
    ws.load_generation.set(generation);
    clear_rows(&ws.rows);
    *ws.active_profile.borrow_mut() = None;
    ws.import.set_sensitive(false);
    ws.refresh.set_sensitive(false);
    ws.reset_for_reload();
    ws.hero_meta.set_text(&gettext("Loading active preset…"));
    ws.refresh_deployment_status();

    let ws_for_result = ws.clone();
    run_request(
        ws.manager.clone(),
        json!({"type": "open-mods"}),
        None,
        ws.status.clone(),
        gettext("Loading presets…"),
        move |response| {
            if ws_for_result.load_generation.get() != generation {
                return;
            }
            let profiles = match response {
                Ok(ref value) => match value.as_array() {
                    Some(profiles) => profiles,
                    None => {
                        ws_for_result.refresh.set_sensitive(true);
                        ws_for_result.workspace.set_profile(None);
                        ws_for_result.refresh_hero();
                        ws_for_result
                            .status
                            .set_text(&gettext("Manager returned an invalid preset list."));
                        return;
                    }
                },
                Err(error) => {
                    ws_for_result.refresh.set_sensitive(true);
                    ws_for_result.workspace.set_profile(None);
                    ws_for_result.refresh_hero();
                    ws_for_result.status.set_text(&interpolate(
                        gettext("Could not read presets: {detail}"),
                        &[("detail", &error)],
                    ));
                    return;
                }
            };
            let active = profiles.iter().find_map(|profile| {
                if !profile
                    .get("is_current")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    return None;
                }
                Some(ActiveProfile {
                    id: profile.get("id")?.as_str()?.to_owned(),
                    name: profile.get("name")?.as_str()?.to_owned(),
                    revision: profile.get("revision")?.as_u64()?,
                })
            });
            let Some(profile) = active else {
                ws_for_result.refresh.set_sensitive(true);
                ws_for_result.workspace.set_profile(None);
                ws_for_result.close_inspector();
                ws_for_result.refresh_hero();
                ws_for_result.status.set_text(&gettext(
                    "No active preset. Create and select a preset first.",
                ));
                return;
            };
            *ws_for_result.active_profile.borrow_mut() = Some(profile.clone());
            ws_for_result.import.set_sensitive(true);
            load_profile_mods(&ws_for_result, profile, status_after_refresh, generation);
        },
    );
}

fn load_profile_mods(
    ws: &ModWorkspace,
    profile: ActiveProfile,
    status_after_refresh: Option<String>,
    expected_generation: u64,
) {
    clear_rows(&ws.rows);
    ws.import.set_sensitive(false);
    let ws_for_result = ws.clone();
    let profile_id = profile.id.clone();
    run_request(
        ws.manager.clone(),
        json!({"type": "list-profile-mods", "profile_id": profile_id}),
        None,
        ws.status.clone(),
        gettext("Loading mods…"),
        move |response| {
            if ws_for_result.load_generation.get() != expected_generation {
                return;
            }
            ws_for_result.refresh.set_sensitive(true);
            let value = match response {
                Ok(value) => value,
                Err(error) => {
                    ws_for_result.status.set_text(&interpolate(
                        gettext("Could not read preset packages: {detail}"),
                        &[("detail", &error)],
                    ));
                    return;
                }
            };
            let Some(mods) = value.get("mods").and_then(Value::as_array) else {
                ws_for_result
                    .status
                    .set_text(&gettext("Manager returned an invalid preset package list."));
                return;
            };
            let Some(revision) = value.get("revision").and_then(Value::as_u64) else {
                ws_for_result
                    .status
                    .set_text(&gettext("Manager returned an invalid preset revision."));
                return;
            };
            if value.get("profile_id").and_then(Value::as_str) != Some(profile.id.as_str())
                || mods.iter().any(|item| !profile_mod_is_valid(item))
            {
                ws_for_result
                    .status
                    .set_text(&gettext("Manager returned an invalid preset package list."));
                return;
            }

            let current = ActiveProfile {
                revision,
                ..profile
            };
            *ws_for_result.active_profile.borrow_mut() = Some(current.clone());
            let profile_name = Some(current.name.clone());
            ws_for_result.workspace.set_profile(profile_name);

            let load_order = string_array(&value, "load_order");
            *ws_for_result.load_order.borrow_mut() = load_order;
            *ws_for_result.file_conflicts.borrow_mut() = parse_file_conflicts(&value);

            let mut parsed_mods = Vec::with_capacity(mods.len());
            let mut candidates = Vec::new();
            for item in mods {
                let parsed = parse_mod_item(item, &current);
                if let Some(candidate) = parsed.update_candidate.clone() {
                    candidates.push(candidate);
                }
                parsed_mods.push(parsed);
            }
            *ws_for_result.mods.borrow_mut() = parsed_mods;
            ws_for_result.set_candidates(candidates);
            ws_for_result.refresh_hero();
            ws_for_result.import.set_sensitive(true);
            let has_mods = !ws_for_result.mods.borrow().is_empty();
            ws_for_result.enable_all.set_sensitive(has_mods);
            ws_for_result.disable_all.set_sensitive(has_mods);
            ws_for_result.render_deploy_button_and_popover();

            render_mod_list(&ws_for_result);

            let inspected = ws_for_result.inspected_id.borrow().clone();
            if let Some(id) = inspected {
                let still_exists = ws_for_result
                    .mods
                    .borrow()
                    .iter()
                    .any(|item| item.package_id == id);
                if still_exists {
                    render_inspector(&ws_for_result, Some(&id));
                } else {
                    ws_for_result.close_inspector();
                }
            }

            let status_text = status_after_refresh.as_deref().unwrap_or("");
            ws_for_result.status.set_text(status_text);
            refresh_profile_health(&ws_for_result, current.id, expected_generation, false);
        },
    );
}

pub(super) fn refresh_profile_health(
    ws: &ModWorkspace,
    profile_id: String,
    expected_generation: u64,
    reload_on_conflict_change: bool,
) {
    let ws_for_result = ws.clone();
    crate::async_bridge::request_async(
        &ws.manager,
        json!({
            "type": "analyze-profile-health",
            "profile_id": profile_id
        }),
        move |result| {
            let Ok(value) = result else {
                return;
            };
            if ws_for_result.load_generation.get() != expected_generation {
                return;
            }
            let snapshot = parse_health_snapshot(&value);
            let new_conflict_count = snapshot.file_conflict_count;
            *ws_for_result.health.borrow_mut() = snapshot;
            render_health_button_and_popover(&ws_for_result);
            if ws_for_result.is_any_busy() {
                return;
            }
            let current_conflict_count = ws_for_result
                .file_conflicts
                .borrow()
                .iter()
                .filter(|conflict| !conflict.identical_content)
                .count();
            if reload_on_conflict_change && new_conflict_count != current_conflict_count {
                let existing = ws_for_result.status.text().to_string();
                let preserved = (!existing.is_empty()).then_some(existing);
                load_active_profile(&ws_for_result, preserved);
                return;
            }
            update_rendered_rows_health_in_place(&ws_for_result);
            let inspected = ws_for_result.inspected_id.borrow().clone();
            if let Some(id) = inspected.as_deref() {
                render_inspector(&ws_for_result, Some(id));
            }
        },
    );
}

fn update_rendered_rows_health_in_place(ws: &ModWorkspace) {
    let health = ws.health.borrow().clone();
    let mods = ws.mods.borrow();
    let by_id: BTreeMap<&str, &ModItemData> = mods
        .iter()
        .map(|item| (item.package_id.as_str(), item))
        .collect();
    for row in ws.rendered_rows.borrow().iter() {
        let Some(item) = by_id.get(row.package_id.as_str()) else {
            continue;
        };
        let (subtitle_text, next_css) = build_mod_subtitle(item, &health);
        row.subtitle_label.set_text(&subtitle_text);
        let mut current_css = row.subtitle_css.borrow_mut();
        if *current_css != next_css {
            row.subtitle_label.remove_css_class(*current_css);
            row.subtitle_label.add_css_class(next_css);
            *current_css = next_css;
        }
    }
}

fn render_health_button_and_popover(ws: &ModWorkspace) {
    let health = ws.health.borrow().clone();
    if health.status.is_empty() {
        ws.health_button.set_visible(false);
        return;
    }

    let (icon_name, label_text, css_class) = match health.status.as_str() {
        "error" => {
            let count = health.error_count;
            (
                "dialog-error-symbolic",
                interpolate(
                    ngettext(
                        "{count} issue",
                        "{count} issues",
                        crate::plural_count(count),
                    ),
                    &[("count", &count.to_string())],
                ),
                "error",
            )
        }
        "warning" => {
            let count = health.warning_count;
            (
                "dialog-warning-symbolic",
                interpolate(
                    ngettext(
                        "{count} warning",
                        "{count} warnings",
                        crate::plural_count(count),
                    ),
                    &[("count", &count.to_string())],
                ),
                "warning",
            )
        }
        _ => ("emblem-ok-symbolic", gettext("Healthy"), "success"),
    };

    let pill = GtkBox::new(Orientation::Horizontal, 6);
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.add_css_class(css_class);
    let text = Label::new(Some(&label_text));
    text.add_css_class(css_class);
    pill.append(&icon);
    pill.append(&text);
    ws.health_button.set_child(Some(&pill));
    ws.health_button.set_visible(true);

    clear_rows(&ws.health_content);
    let heading = Label::builder()
        .label(gettext("Preset health"))
        .xalign(0.0)
        .build();
    heading.add_css_class("heading");
    ws.health_content.append(&heading);

    let counts = interpolate(
        gettext("{errors} errors · {warnings} warnings · {conflicts} conflicts"),
        &[
            ("errors", &health.error_count.to_string()),
            ("warnings", &health.warning_count.to_string()),
            ("conflicts", &health.file_conflict_count.to_string()),
        ],
    );
    let summary_label = Label::builder()
        .label(counts)
        .wrap(true)
        .xalign(0.0)
        .build();
    summary_label.add_css_class("dimmed");
    summary_label.add_css_class("caption");
    ws.health_content.append(&summary_label);

    let mut extra_notes = Vec::new();
    if health.missing_dependency_count > 0 {
        extra_notes.push(interpolate(
            gettext("{count} missing deps"),
            &[("count", &health.missing_dependency_count.to_string())],
        ));
    }
    if health.disabled_dependency_count > 0 {
        extra_notes.push(interpolate(
            gettext("{count} disabled deps"),
            &[("count", &health.disabled_dependency_count.to_string())],
        ));
    }
    if health.update_available_count > 0 {
        extra_notes.push(interpolate(
            gettext("{count} updates"),
            &[("count", &health.update_available_count.to_string())],
        ));
    }
    if !extra_notes.is_empty() {
        let extra = Label::builder()
            .label(extra_notes.join(" · "))
            .wrap(true)
            .xalign(0.0)
            .build();
        extra.add_css_class("dimmed");
        extra.add_css_class("caption");
        ws.health_content.append(&extra);
    }

    let mut fixable_deps = BTreeSet::new();
    for issue in &health.issues {
        if issue.fixable_action.as_deref() == Some("enable-dependencies") {
            for dep in &issue.related_packages {
                fixable_deps.insert(dep.clone());
            }
        }
    }
    if !fixable_deps.is_empty() {
        let fix_button = Button::with_label(&gettext("Enable Dependencies"));
        fix_button.add_css_class("suggested-action");
        let ws_for_fix = ws.clone();
        let deps: Vec<String> = fixable_deps.into_iter().collect();
        fix_button.connect_clicked(move |_| {
            ws_for_fix.health_popover.popdown();
            ws_for_fix.run_bulk_toggle(deps.clone(), true);
        });
        ws.health_content.append(&fix_button);
    }

    if health.issues.is_empty() {
        let clean = Label::builder()
            .label(gettext("No conflicts or dependency issues detected."))
            .wrap(true)
            .xalign(0.0)
            .build();
        clean.add_css_class("dimmed");
        ws.health_content.append(&clean);
        return;
    }

    let list = GtkBox::new(Orientation::Vertical, 6);
    for issue in health.issues.iter().take(18) {
        let row = GtkBox::new(Orientation::Vertical, 2);
        let prefix = match issue.severity.as_str() {
            "error" => gettext("Error"),
            "warning" => gettext("Warning"),
            _ => gettext("Info"),
        };
        let header_text = match &issue.package_id {
            Some(pkg) => format!("{prefix} · {pkg}"),
            None => prefix,
        };
        let header = Label::builder()
            .label(header_text)
            .wrap(true)
            .xalign(0.0)
            .build();
        header.add_css_class("caption");
        if issue.severity == "error" {
            header.add_css_class("error");
        } else if issue.severity == "warning" {
            header.add_css_class("warning");
        } else {
            header.add_css_class("dimmed");
        }
        let detail = Label::builder()
            .label(&issue.detail)
            .wrap(true)
            .xalign(0.0)
            .build();
        detail.add_css_class("caption");
        row.append(&header);
        row.append(&detail);
        list.append(&row);
    }
    if health.issues.len() > 18 {
        let more = Label::builder()
            .label(interpolate(
                gettext("+{count} more issues"),
                &[("count", &(health.issues.len() - 18).to_string())],
            ))
            .xalign(0.0)
            .build();
        more.add_css_class("dimmed");
        more.add_css_class("caption");
        list.append(&more);
    }
    let scroll = ScrolledWindow::builder()
        .min_content_height(100)
        .max_content_height(260)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    ws.health_content.append(&scroll);
}

fn parse_mod_item(item: &Value, profile: &ActiveProfile) -> ModItemData {
    let package_id = item
        .get("package_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let version = item
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let enabled = item
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let unknown = gettext("Unknown");
    let source = item.get("source").cloned().unwrap_or(Value::Null);
    let (source_short, source_description, local_sha256) =
        match source.get("kind").and_then(Value::as_str) {
            Some("local") => {
                let filename = source
                    .get("original_filename")
                    .and_then(Value::as_str)
                    .unwrap_or(&unknown);
                let sha256 = source
                    .get("sha256")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                (
                    interpolate(gettext("Local · {filename}"), &[("filename", filename)]),
                    interpolate(
                        gettext("Local package · {filename}"),
                        &[("filename", filename)],
                    ),
                    sha256,
                )
            }
            Some("catalog") => {
                let catalog = source
                    .get("catalog_id")
                    .and_then(Value::as_str)
                    .unwrap_or(&unknown);
                (
                    interpolate(gettext("Catalog · {catalog}"), &[("catalog", catalog)]),
                    interpolate(
                        gettext("Catalog package · {catalog}"),
                        &[("catalog", catalog)],
                    ),
                    None,
                )
            }
            _ => (unknown, gettext("Unknown package source"), None),
        };
    let dependencies = string_array(item, "dependencies");
    let pinned_version = item
        .get("pinned_version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let ignored_version = item
        .get("ignored_version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let load_order_index = item
        .get("load_order_index")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok());
    let conflict_count = item
        .get("conflict_count")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(0);
    let conflicting_packages = string_array(item, "conflicting_packages");
    let (update_description, update_candidate) = update_candidate_display(item, profile);
    let search_terms = format!(
        "{package_id} {version} {source_short} {}",
        serde_json::to_string(&source).unwrap_or_default()
    )
    .to_lowercase();

    ModItemData {
        package_id,
        version,
        enabled,
        source_description,
        source_short,
        local_sha256,
        dependencies,
        pinned_version,
        ignored_version,
        load_order_index,
        conflict_count,
        conflicting_packages,
        update_description,
        update_candidate,
        search_terms,
    }
}

fn parse_file_conflicts(value: &Value) -> Vec<FileConflictData> {
    value
        .get("file_conflicts")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(FileConflictData {
                        relative_path: item.get("relative_path")?.as_str()?.to_owned(),
                        packages: string_array(item, "packages"),
                        winning_package_id: item.get("winning_package_id")?.as_str()?.to_owned(),
                        identical_content: item
                            .get("identical_content")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_health_snapshot(value: &Value) -> HealthSnapshot {
    let issues = value
        .get("issues")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(HealthIssueData {
                        severity: item.get("severity")?.as_str()?.to_owned(),
                        code: item.get("code")?.as_str()?.to_owned(),
                        package_id: item
                            .get("package_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        related_packages: string_array(item, "related_packages"),
                        detail: item.get("detail")?.as_str()?.to_owned(),
                        fixable_action: item
                            .get("fixable_action")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    HealthSnapshot {
        status: value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("healthy")
            .to_owned(),
        error_count: value
            .get("error_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        warning_count: value
            .get("warning_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        file_conflict_count: value
            .get("file_conflict_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        missing_dependency_count: value
            .get("missing_dependency_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        disabled_dependency_count: value
            .get("disabled_dependency_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        update_available_count: value
            .get("update_available_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        issues,
    }
}

fn profile_mod_is_valid(item: &Value) -> bool {
    let optional_text = |key: &str| {
        item.get(key)
            .is_some_and(|value| value.is_null() || value.as_str().is_some())
    };
    let optional_index = item
        .get("load_order_index")
        .is_some_and(|value| value.is_null() || value.as_u64().is_some());
    item.get("package_id").and_then(Value::as_str).is_some()
        && item.get("version").and_then(Value::as_str).is_some()
        && item.get("enabled").and_then(Value::as_bool).is_some()
        && item.get("source").is_some_and(|source| {
            match source.get("kind").and_then(Value::as_str) {
                Some("local") => {
                    source
                        .get("sha256")
                        .and_then(Value::as_str)
                        .is_some_and(is_sha256)
                        && source
                            .get("original_filename")
                            .and_then(Value::as_str)
                            .is_some()
                }
                Some("catalog") => source.get("catalog_id").and_then(Value::as_str).is_some(),
                _ => false,
            }
        })
        && item
            .get("dependencies")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().all(|dependency| dependency.as_str().is_some()))
        && optional_text("pinned_version")
        && optional_text("ignored_version")
        && optional_index
}
