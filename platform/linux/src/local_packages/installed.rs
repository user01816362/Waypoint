use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn load_active_profile(
    manager: &ManagerClient,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import: &Button,
    refresh: &Button,
    updates: &UpdateControls,
    status_after_refresh: Option<String>,
) {
    let generation = updates.load_generation.get().wrapping_add(1);
    updates.load_generation.set(generation);
    clear_rows(rows);
    *active_profile.borrow_mut() = None;
    import.set_sensitive(false);
    refresh.set_sensitive(false);
    updates.reset();
    profile_label.set_text(&gettext("Loading active profile…"));
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let status = status.clone();
    let import = import.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let manager = manager.clone();
    run_request(
        manager.clone(),
        json!({"type":"open-mods"}),
        None,
        status.clone(),
        gettext("Loading profiles…"),
        move |response| {
            if updates.load_generation.get() != generation {
                return;
            }
            let profiles = match response {
                Ok(ref value) => match value.as_array() {
                    Some(profiles) => profiles,
                    None => {
                        refresh.set_sensitive(true);
                        updates.workspace.set_profile(None);
                        profile_label
                            .set_text(&gettext("Manager returned an invalid profile list."));
                        status.set_text(&gettext("Refresh packages to try again."));
                        updates
                            .summary
                            .set_text(&gettext("Update information is unavailable."));
                        return;
                    }
                },
                Err(error) => {
                    refresh.set_sensitive(true);
                    updates.workspace.set_profile(None);
                    profile_label.set_text(&interpolate(
                        gettext("Could not read profiles: {detail}"),
                        &[("detail", &error)],
                    ));
                    updates
                        .summary
                        .set_text(&gettext("Update information is unavailable."));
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
                refresh.set_sensitive(true);
                updates.workspace.set_profile(None);
                profile_label.set_text(&gettext(
                    "No active profile. Create and select a profile to manage local packages.",
                ));
                status.set_text(&gettext("No profile packages to show."));
                updates.summary.set_text(&gettext(
                    "Create and select a profile to check for catalog updates.",
                ));
                return;
            };
            profile_label.set_text("");
            *active_profile.borrow_mut() = Some(profile.clone());
            import.set_sensitive(true);
            load_profile_mods(
                manager.clone(),
                profile,
                &active_profile,
                &profile_label,
                &rows,
                &status,
                &import,
                &refresh,
                &updates,
                status_after_refresh,
                generation,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn load_profile_mods(
    manager: ManagerClient,
    profile: ActiveProfile,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import: &Button,
    refresh: &Button,
    updates: &UpdateControls,
    status_after_refresh: Option<String>,
    expected_generation: u64,
) {
    clear_rows(rows);
    import.set_sensitive(false);
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let status = status.clone();
    let import = import.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    run_request(
        manager.clone(),
        json!({"type":"list-profile-mods","profile_id":profile.id.clone()}),
        None,
        status.clone(),
        gettext("Loading profile packages…"),
        move |response| {
            if updates.load_generation.get() != expected_generation {
                return;
            }
            refresh.set_sensitive(true);
            let value = match response {
                Ok(value) => value,
                Err(error) => {
                    status.set_text(&interpolate(
                        gettext("Could not read profile packages: {detail}"),
                        &[("detail", &error)],
                    ));
                    updates
                        .summary
                        .set_text(&gettext("Update information is unavailable."));
                    return;
                }
            };
            let Some(mods) = value.get("mods").and_then(Value::as_array) else {
                status.set_text(&gettext(
                    "Manager returned an invalid profile package list.",
                ));
                updates
                    .summary
                    .set_text(&gettext("Update information is unavailable."));
                return;
            };
            let Some(revision) = value.get("revision").and_then(Value::as_u64) else {
                status.set_text(&gettext("Manager returned an invalid profile revision."));
                updates
                    .summary
                    .set_text(&gettext("Update information is unavailable."));
                return;
            };
            if value.get("profile_id").and_then(Value::as_str) != Some(profile.id.as_str())
                || mods.iter().any(|item| !profile_mod_is_valid(item))
            {
                status.set_text(&gettext(
                    "Manager returned an invalid profile package list.",
                ));
                updates
                    .summary
                    .set_text(&gettext("Update information is unavailable."));
                return;
            }
            let current = ActiveProfile {
                revision,
                ..profile
            };
            *active_profile.borrow_mut() = Some(current.clone());
            updates.workspace.set_profile(Some(current.name.clone()));
            profile_label.set_text(&interpolate(
                gettext("Active profile: {name} · revision {revision}"),
                &[("name", &current.name), ("revision", &revision.to_string())],
            ));
            clear_rows(&rows);
            updates.search_rows.borrow_mut().clear();
            if mods.is_empty() {
                let empty = Label::builder()
                    .label(gettext("No packages are in this profile yet."))
                    .xalign(0.0)
                    .build();
                empty.add_css_class("dimmed");
                rows.append(&empty);
                updates.set_candidates(Vec::new());
                updates.search_empty.set_visible(false);
            } else {
                let Some(stack) = updates.stack.upgrade() else {
                    return;
                };
                let page = PackagePage {
                    manager: manager.clone(),
                    stack,
                    active_profile: active_profile.clone(),
                    profile_label: profile_label.clone(),
                    rows: rows.clone(),
                    status: status.clone(),
                    import: import.clone(),
                    refresh: refresh.clone(),
                    updates: updates.clone(),
                };
                let mut candidates = Vec::new();
                for item in mods {
                    if let Some(candidate) = append_profile_mod_row(&rows, &current, item, &page) {
                        candidates.push(candidate);
                    }
                }
                updates.set_candidates(candidates);
                updates.apply_search_filter();
            }
            status.set_text(&status_after_refresh.unwrap_or_else(|| {
                gettext("Profile packages loaded. Changes here affect profile data only.")
            }));
            import.set_sensitive(true);
        },
    );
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
