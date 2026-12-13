use super::*;

pub(super) fn append_profile_mod_row(
    rows: &GtkBox,
    profile: &ActiveProfile,
    item: &Value,
    page: &PackagePage,
) -> Option<CatalogUpdateCandidate> {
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
    let source = item.get("source").cloned().unwrap_or(Value::Null);
    let source_description = match source.get("kind").and_then(Value::as_str) {
        Some("local") => {
            let filename = source
                .get("original_filename")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            interpolate(
                gettext("Local package · {filename}"),
                &[("filename", filename)],
            )
        }
        Some("catalog") => {
            let catalog = source
                .get("catalog_id")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            interpolate(
                gettext("Catalog package · {catalog}"),
                &[("catalog", catalog)],
            )
        }
        _ => gettext("Unknown package source"),
    };
    let dependencies = item
        .get("dependencies")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| gettext("None"));
    let pin = item
        .get("pinned_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let ignored = item
        .get("ignored_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let order = item
        .get("load_order_index")
        .and_then(Value::as_u64)
        .map(|value| {
            interpolate(
                gettext("Stored order position: {position}"),
                &[("position", &(value + 1).to_string())],
            )
        })
        .unwrap_or_else(|| gettext("Not in stored load order"));

    let card = GtkBox::new(Orientation::Vertical, 8);
    card.add_css_class("card");
    let title = Label::builder()
        .label(interpolate(
            gettext("{package_id} · version {version}"),
            &[("package_id", &package_id), ("version", &version)],
        ))
        .xalign(0.0)
        .selectable(true)
        .build();
    title.add_css_class("heading");
    card.append(&title);
    let metadata = Label::builder()
        .label(interpolate(
            gettext("{source} · Dependencies: {dependencies} · {order}"),
            &[
                ("source", &source_description),
                ("dependencies", &dependencies),
                ("order", &order),
            ],
        ))
        .wrap(true)
        .xalign(0.0)
        .selectable(true)
        .build();
    card.append(&metadata);

    let (update_description, update_candidate) = update_candidate_display(item, profile);
    let update_status = Label::builder()
        .label(update_description.clone())
        .wrap(true)
        .xalign(0.0)
        .selectable(true)
        .build();
    card.append(&update_status);
    let update_row = crate::responsive_row();
    let update_button = Button::with_label(&gettext("Update"));
    let update_accessible_name = update_candidate.as_ref().map_or_else(
        || {
            interpolate(
                gettext("Update status for {package_id}"),
                &[("package_id", &package_id)],
            )
        },
        |candidate| {
            interpolate(
                gettext("Update {package_id} from {current} to {candidate}"),
                &[
                    ("package_id", &package_id),
                    ("current", &candidate.current_version),
                    ("candidate", &candidate.candidate_version),
                ],
            )
        },
    );
    update_button.update_property(&[gtk::accessible::Property::Label(&update_accessible_name)]);
    update_button.set_sensitive(update_candidate.is_some());
    if update_candidate.is_none() {
        update_button.set_tooltip_text(Some(&update_description));
    }
    let update_page = page.clone();
    let update_candidate_for_action = update_candidate.clone();
    update_button.connect_clicked(move |_| {
        if let Some(candidate) = update_candidate_for_action.clone() {
            update_page.review_updates(vec![candidate]);
        }
    });
    update_row.append(&update_button);
    card.append(&update_row);

    let enabled_toggle = CheckButton::with_label(&gettext("Enabled in profile"));
    enabled_toggle.set_active(enabled);
    enabled_toggle.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Enable {package_id} in this profile"),
        &[("package_id", &package_id)],
    ))]);
    card.append(&enabled_toggle);
    let pin_row = crate::responsive_row();
    let pin_entry = Entry::builder()
        .placeholder_text(gettext("Pinned version"))
        .hexpand(true)
        .build();
    pin_entry.set_text(pin);
    pin_entry.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Pinned package version",
    ))]);
    let save_pin = Button::with_label(&gettext("Save pin"));
    save_pin.set_sensitive(!pin.trim().is_empty());
    let clear_pin = Button::with_label(&gettext("Clear pin"));
    clear_pin.set_sensitive(!pin.is_empty());
    pin_row.append(&pin_entry);
    pin_row.append(&save_pin);
    pin_row.append(&clear_pin);
    card.append(&pin_row);

    let ignore_row = crate::responsive_row();
    let ignore_entry = Entry::builder()
        .placeholder_text(gettext("Ignored version"))
        .hexpand(true)
        .build();
    ignore_entry.set_text(ignored);
    ignore_entry.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Ignored package version",
    ))]);
    let save_ignore = Button::with_label(&gettext("Save ignore"));
    save_ignore.set_sensitive(!ignored.trim().is_empty());
    let clear_ignore = Button::with_label(&gettext("Clear ignore"));
    clear_ignore.set_sensitive(!ignored.is_empty());
    ignore_row.append(&ignore_entry);
    ignore_row.append(&save_ignore);
    ignore_row.append(&clear_ignore);
    card.append(&ignore_row);

    let remove = Button::with_label(&gettext("Remove from profile"));
    remove.add_css_class("destructive-action");
    remove.set_halign(gtk::Align::Start);
    card.append(&remove);
    let search_terms = format!(
        "{} {} {}",
        package_id,
        version,
        serde_json::to_string(&source).unwrap_or_default()
    )
    .to_lowercase();
    page.updates
        .search_rows
        .borrow_mut()
        .push((card.clone(), search_terms));
    rows.append(&card);

    let page_for_enabled = page.clone();
    let profile_for_enabled = profile.clone();
    let id_for_enabled = package_id.clone();
    enabled_toggle.connect_toggled(move |toggle| {
        page_for_enabled.mutate(
            json!({"type":"set-profile-mod-enabled","profile_id":profile_for_enabled.id,"package_id":id_for_enabled,"enabled":toggle.is_active(),"expected_revision":profile_for_enabled.revision}),
            gettext("Updating profile package…"),
            gettext("Profile package state saved."),
        );
    });
    bind_version_policy(
        &pin_entry,
        &save_pin,
        &clear_pin,
        page,
        profile,
        &package_id,
        "set-profile-mod-pin",
        gettext("Saving version pin…"),
        gettext("Version pin saved."),
        gettext("Clearing version pin…"),
        gettext("Version pin cleared."),
    );
    bind_version_policy(
        &ignore_entry,
        &save_ignore,
        &clear_ignore,
        page,
        profile,
        &package_id,
        "set-profile-mod-ignore",
        gettext("Saving ignored version…"),
        gettext("Ignored version saved."),
        gettext("Clearing ignored version…"),
        gettext("Ignored version cleared."),
    );

    let parent_for_remove = page.rows.root().and_downcast::<ApplicationWindow>();
    let page_for_remove = page.clone();
    let profile_for_remove = profile.clone();
    let id_for_remove = package_id.clone();
    remove.connect_clicked(move |_| {
        let Some(parent) = parent_for_remove.as_ref() else { return; };
        let details = interpolate(
            gettext("Remove {package_id} from this profile? This removes the profile entry. Waypoint retains local package data so profile history can restore it."),
            &[("package_id", &id_for_remove)],
        );
        let command = json!({"type":"remove-profile-mod","profile_id":profile_for_remove.id,"package_id":id_for_remove,"expected_revision":profile_for_remove.revision,"confirmed":true});
        let page_for_remove = page_for_remove.clone();
        confirm_action(parent, &gettext("Remove package from profile?"), &details, &gettext("Remove package"), move || {
            page_for_remove.mutate(
                command,
                gettext("Removing profile package…"),
                gettext("Package removed from profile."),
            );
        });
    });
    update_candidate
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn bind_version_policy(
    entry: &Entry,
    save: &Button,
    clear: &Button,
    page: &PackagePage,
    profile: &ActiveProfile,
    package_id: &str,
    command_type: &'static str,
    save_pending: String,
    save_success: String,
    clear_pending: String,
    clear_success: String,
) {
    let save_for_change = save.clone();
    entry.connect_changed(move |entry| {
        save_for_change.set_sensitive(!entry.text().trim().is_empty());
    });
    let page_for_save = page.clone();
    let profile_for_save = profile.clone();
    let id_for_save = package_id.to_owned();
    let entry_for_save = entry.clone();
    save.connect_clicked(move |_| {
        let version = entry_for_save.text().trim().to_owned();
        if version.is_empty() {
            return;
        }
        page_for_save.mutate(
            json!({"type":command_type,"profile_id":profile_for_save.id,"package_id":id_for_save,"version":version,"expected_revision":profile_for_save.revision}),
            save_pending.clone(),
            save_success.clone(),
        );
    });
    let page_for_clear = page.clone();
    let profile_for_clear = profile.clone();
    let id_for_clear = package_id.to_owned();
    clear.connect_clicked(move |_| {
        page_for_clear.mutate(
            json!({"type":command_type,"profile_id":profile_for_clear.id,"package_id":id_for_clear,"version":null,"expected_revision":profile_for_clear.revision}),
            clear_pending.clone(),
            clear_success.clone(),
        );
    });
}
