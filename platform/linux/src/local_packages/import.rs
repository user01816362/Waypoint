use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn choose_local_package(
    dropped: Option<gtk::gio::File>,
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile: ActiveProfile,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import: &Button,
    refresh: &Button,
    updates: &UpdateControls,
) {
    let dialog = FileDialog::builder()
        .title(gettext("Choose a local mod"))
        .build();
    let manager = manager.clone();
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let status = status.clone();
    let import_button = import.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let dialog_parent = parent.clone();
    let parent = parent.clone();
    let review = move |result: Result<gtk::gio::File, gtk::glib::Error>| {
        let path = match result {
            Ok(file) => match file.path() {
                Some(path) => path,
                None => {
                    status.set_text(&gettext("The selected package is not a local file."));
                    return;
                }
            },
            Err(error) => {
                status.set_text(&interpolate(
                    gettext("Package selection canceled or failed: {detail}"),
                    &[("detail", &error.to_string())],
                ));
                return;
            }
        };
        let Some(path) = path.to_str().map(str::to_owned) else {
            status.set_text(&gettext(
                "The selected package path cannot be represented safely for Waypoint.",
            ));
            return;
        };
        run_request(
            manager.clone(),
            json!({"type":"review-local-package","archive_path":path}),
            Some(import_button.clone()),
            status.clone(),
            gettext("Inspecting package archive without installing it…"),
            move |response| match response {
                Ok(review) => {
                    if !local_package_review_is_valid(&review) {
                        if let Some(review_id) = review.get("review_id").and_then(Value::as_str) {
                            discard_local_package_review(&manager, review_id);
                        }
                        status.set_text(&gettext("Manager returned an invalid package review."));
                        return;
                    }
                    show_package_review(
                        &parent,
                        &manager,
                        &profile,
                        review,
                        &active_profile,
                        &profile_label,
                        &rows,
                        &status,
                        &import_button,
                        &refresh,
                        &updates,
                    );
                }
                Err(error) => status.set_text(&interpolate(
                    gettext("Could not inspect package archive: {detail}"),
                    &[("detail", &error)],
                )),
            },
        );
    };
    if let Some(file) = dropped {
        review(Ok(file));
    } else {
        dialog.open(Some(&dialog_parent), None::<&gtk::gio::Cancellable>, review);
    }
}

fn local_package_review_is_valid(review: &Value) -> bool {
    let Some(entries) = review.get("entries").and_then(Value::as_array) else {
        return false;
    };
    review.get("review_id").and_then(Value::as_str).is_some()
        && review.get("file_name").and_then(Value::as_str).is_some()
        && review
            .get("archive_sha256")
            .and_then(Value::as_str)
            .is_some_and(is_sha256)
        && review
            .get("archive_bytes")
            .and_then(Value::as_u64)
            .is_some()
        && review
            .get("uncompressed_bytes")
            .and_then(Value::as_u64)
            .is_some()
        && entries.iter().all(|entry| {
            entry.get("relative_path").and_then(Value::as_str).is_some()
                && entry
                    .get("uncompressed_bytes")
                    .and_then(Value::as_u64)
                    .is_some()
                && entry.get("is_directory").and_then(Value::as_bool).is_some()
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn show_package_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile: &ActiveProfile,
    review: Value,
    active_profile: &Rc<RefCell<Option<ActiveProfile>>>,
    profile_label: &Label,
    rows: &GtkBox,
    status: &Label,
    import_button: &Button,
    refresh: &Button,
    updates: &UpdateControls,
) {
    let window = gtk::Window::builder()
        .title(gettext("Review local package"))
        .transient_for(parent)
        .modal(true)
        .default_width(640)
        .default_height(620)
        .build();
    let layout = GtkBox::new(Orientation::Vertical, 12);
    layout.set_margin_top(20);
    layout.set_margin_bottom(20);
    layout.set_margin_start(20);
    layout.set_margin_end(20);

    let filename = review
        .get("file_name")
        .and_then(Value::as_str)
        .unwrap_or("package.zip");
    let archive_bytes = review
        .get("archive_bytes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let expanded_bytes = review
        .get("uncompressed_bytes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let digest = review
        .get("archive_sha256")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let entries = review
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let summary = Label::builder()
        .label(interpolate(
            gettext("File: {filename}\nArchive size: {archive_bytes} bytes\nExpanded size: {expanded_bytes} bytes\nSHA-256: {sha256}\nEntries: {entry_count}"),
            &[("filename", filename), ("archive_bytes", &archive_bytes.to_string()), ("expanded_bytes", &expanded_bytes.to_string()), ("sha256", digest), ("entry_count", &entries.len().to_string())],
        ))
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .build();
    layout.append(&summary);
    let mut entry_text = String::new();
    let invalid_path = gettext("Invalid path");
    for entry in entries.iter().take(200) {
        let relative = entry
            .get("relative_path")
            .and_then(Value::as_str)
            .unwrap_or(&invalid_path);
        let is_directory = entry
            .get("is_directory")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let bytes = entry
            .get("uncompressed_bytes")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        entry_text.push_str(if is_directory { "▸ " } else { "  " });
        entry_text.push_str(relative);
        if !is_directory {
            entry_text.push_str(&interpolate(
                gettext(" · {bytes} bytes"),
                &[("bytes", &bytes.to_string())],
            ));
        }
        entry_text.push('\n');
    }
    let entries_view = TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::None)
        .monospace(true)
        .build();
    entries_view.buffer().set_text(&entry_text);
    entries_view.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Inspected package archive entries",
    ))]);
    let entries_scroll = ScrolledWindow::builder()
        .min_content_height(180)
        .vexpand(true)
        .child(&entries_view)
        .build();
    layout.append(&entries_scroll);
    if entries.len() > 200 {
        let entry_note = Label::builder()
            .label(gettext(
                "Showing the first 200 entries. The full archive was validated.",
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        layout.append(&entry_note);
    }

    let id = Entry::builder()
        .placeholder_text(gettext(
            "Package ID (lowercase letters, digits, and hyphens)",
        ))
        .build();
    id.update_property(&[gtk::accessible::Property::Label(&gettext("Package ID"))]);
    let version = Entry::builder()
        .placeholder_text(gettext("Package version"))
        .build();
    version.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Package version",
    ))]);
    if let Some(fields) = review.get("suggestions") {
        id.set_text(fields["package_id"].as_str().unwrap_or_default());
        version.set_text(fields["version"].as_str().unwrap_or_default());
        if let Some(text) = fields["details"].as_str().filter(|text| !text.is_empty()) {
            let details = Label::builder()
                .label(text)
                .wrap(true)
                .selectable(true)
                .xalign(0.0)
                .build();
            layout.append(&details);
        }
    }
    layout.append(&id);
    layout.append(&version);
    let disabled_note = Label::builder()
        .label(gettext("The package will be stored with this profile as disabled. It will not be copied into a game folder."))
        .wrap(true)
        .xalign(0.0)
        .build();
    layout.append(&disabled_note);

    let buttons = crate::responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    let add = Button::with_label(&gettext("Import disabled package"));
    add.add_css_class("suggested-action");
    add.set_sensitive(!id.text().trim().is_empty() && !version.text().trim().is_empty());
    buttons.append(&cancel);
    buttons.append(&add);
    layout.append(&buttons);
    window.set_child(Some(&layout));

    let imported = Rc::new(Cell::new(false));
    let cancel_manager = manager.clone();
    let cancel_review_id = review
        .get("review_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let imported_for_close = Rc::clone(&imported);
    window.connect_close_request(move |_| {
        if !imported_for_close.get() {
            discard_local_package_review(&cancel_manager, &cancel_review_id);
        }
        gtk::glib::Propagation::Proceed
    });

    let add_for_changed = add.clone();
    let version_for_id = version.clone();
    id.connect_changed(move |entry| {
        add_for_changed.set_sensitive(
            !entry.text().trim().is_empty() && !version_for_id.text().trim().is_empty(),
        );
    });
    let add_for_version = add.clone();
    let id_for_version = id.clone();
    version.connect_changed(move |entry| {
        add_for_version.set_sensitive(
            !entry.text().trim().is_empty() && !id_for_version.text().trim().is_empty(),
        );
    });
    let window_for_cancel = window.clone();
    cancel.connect_clicked(move |_| window_for_cancel.close());

    let manager = manager.clone();
    let profile = profile.clone();
    let review_id = review
        .get("review_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let expected_sha256 = digest.to_owned();
    let id_value = id.clone();
    let version_value = version.clone();
    let window_for_add = window.clone();
    let status = status.clone();
    let active_profile = active_profile.clone();
    let profile_label = profile_label.clone();
    let rows = rows.clone();
    let import_button = import_button.clone();
    let refresh = refresh.clone();
    let updates = updates.clone();
    let imported_for_add = Rc::clone(&imported);
    add.connect_clicked(move |button| {
        let package_id = id_value.text().trim().to_owned();
        let package_version = version_value.text().trim().to_owned();
        if package_id.is_empty() || package_version.is_empty() { return; }
        button.set_sensitive(false);
        let details = interpolate(
            gettext("Import {package_id} version {version} into profile {profile}? It will remain disabled."),
            &[("package_id", &package_id), ("version", &package_version), ("profile", &profile.name)],
        );
        let manager_for_confirm = manager.clone();
        let manager_for_reload = manager.clone();
        let profile_for_confirm = profile.clone();
        let review_for_confirm = review_id.clone();
        let package_for_confirm = package_id.clone();
        let version_for_confirm = package_version.clone();
        let expected_for_confirm = expected_sha256.clone();
        let window_for_confirm = window_for_add.clone();
        let status_for_confirm = status.clone();
        let active_for_confirm = active_profile.clone();
        let label_for_confirm = profile_label.clone();
        let rows_for_confirm = rows.clone();
        let import_for_confirm = import_button.clone();
        let refresh_for_confirm = refresh.clone();
        let updates_for_confirm = updates.clone();
        let imported_for_confirm = Rc::clone(&imported_for_add);
        let add_for_confirm = button.clone();
        let add_for_cancel = button.clone();
        confirm_action_with_cancel(&window_for_add, &gettext("Confirm local package import"), &details, &gettext("Import package"), move || {
            let command = json!({"type":"import-local-package","review_id":review_for_confirm,"profile_id":profile_for_confirm.id,"expected_revision":profile_for_confirm.revision,"package_id":package_for_confirm,"version":version_for_confirm,"confirmed":true});
            run_request(
                manager_for_confirm,
                command,
                Some(add_for_confirm),
                status_for_confirm.clone(),
                gettext("Storing local package and updating the profile…"),
                move |response| match response {
                    Ok(result)
                        if result.get("profile_id").and_then(Value::as_str) == Some(profile_for_confirm.id.as_str())
                            && result.get("package_id").and_then(Value::as_str) == Some(package_for_confirm.as_str())
                            && result.get("version").and_then(Value::as_str) == Some(version_for_confirm.as_str())
                            && result.get("revision").and_then(Value::as_u64).is_some()
                            && result.get("enabled").and_then(Value::as_bool) == Some(false)
                            && result.get("reused_existing").and_then(Value::as_bool).is_some()
                            && result.get("cleanup_pending").and_then(Value::as_bool).is_some()
                            && result.get("source_sha256").and_then(Value::as_str).is_some_and(|actual| actual.eq_ignore_ascii_case(&expected_for_confirm)) =>
                    {
                        imported_for_confirm.set(true);
                        window_for_confirm.close();
                        let message = if result.get("cleanup_pending").and_then(Value::as_bool) == Some(true) {
                            gettext("Package stored in the profile as disabled. Temporary cleanup is pending; no game files were changed.")
                        } else {
                            gettext("Package stored in the profile as disabled. No game files were changed.")
                        };
                        load_active_profile(&manager_for_reload, &active_for_confirm, &label_for_confirm, &rows_for_confirm, &status_for_confirm, &import_for_confirm, &refresh_for_confirm, &updates_for_confirm, Some(message));
                    }
                    Ok(_) => {
                        window_for_confirm.close();
                        status_for_confirm.set_text(&gettext("Manager returned an invalid package import result. Refresh the profile before continuing."));
                        load_active_profile(&manager_for_reload, &active_for_confirm, &label_for_confirm, &rows_for_confirm, &status_for_confirm, &import_for_confirm, &refresh_for_confirm, &updates_for_confirm, Some(gettext("Manager returned an invalid package import result. Refresh the profile before continuing.")));
                    }
                    Err(error) => {
                        window_for_confirm.close();
                        status_for_confirm.set_text(&interpolate(gettext("Package import failed: {detail}. The profile will be refreshed."), &[("detail", &error)]));
                        let message = interpolate(gettext("Package import failed: {detail}. The profile was refreshed."), &[("detail", &error)]);
                        load_active_profile(&manager_for_reload, &active_for_confirm, &label_for_confirm, &rows_for_confirm, &status_for_confirm, &import_for_confirm, &refresh_for_confirm, &updates_for_confirm, Some(message));
                    }
                },
            );
        }, move || add_for_cancel.set_sensitive(true));
    });

    window.present();
    id.grab_focus();
}
