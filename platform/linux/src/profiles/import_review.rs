use super::*;

pub(crate) fn show_import_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
    archive: String,
) {
    let manager = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let status = status.clone();
    let status_for_render = status.clone();
    let manager_for_render = manager.clone();
    let workspace = workspace.clone();
    let archive_for_render = archive.clone();
    library::submit_command(
        &manager,
        json!({
            "type": "preview-profile-import",
            "archive_json": archive
        }),
        &status,
        gettext("Validating preset archive…"),
        move |result| match result {
            Ok(preview) => render_import_review(
                &parent,
                &manager_for_render,
                &list,
                &status_for_render,
                &workspace,
                json!({"type": "commit-profile-import", "archive_json": archive_for_render}),
                preview,
            ),
            Err(error) => {
                set_profiles_page_busy(&list, false);
                status_for_render.set_text(&error);
            }
        },
    );
}

pub(crate) fn render_share_code_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
    code: String,
    preview: Value,
) {
    let profile_id = preview
        .get("profile_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let name = preview
        .get("name")
        .or_else(|| preview.get("profile_name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unnamed preset"));
    let mod_count = preview
        .get("mod_count")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let enabled_count = preview
        .get("enabled_count")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let existing_revision = preview.get("existing_revision").and_then(Value::as_u64);
    let collision = preview
        .get("collision")
        .and_then(Value::as_bool)
        .unwrap_or(existing_revision.is_some());
    let target = preview
        .get("target")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({"kind": "unassigned"}));
    let source_target = ProfileTargetUi::from_json(preview.get("source_target"));
    let destination_target = ProfileTargetUi::from_json(Some(&target));
    let source_scope_name = preview
        .get("source_target_display_name")
        .and_then(Value::as_str);
    let destination_scope_name = preview.get("target_display_name").and_then(Value::as_str);
    let scope_changed = preview
        .get("scope_changed")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let window = gtk::Window::builder()
        .title(gettext("Review Share Code"))
        .transient_for(parent)
        .modal(true)
        .default_width(520)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);

    let title = Label::builder().label(&name).wrap(true).xalign(0.0).build();
    title.add_css_class("title-3");
    content.append(&title);

    let counts = Label::builder()
        .label(interpolate(
            ngettext(
                "{enabled} enabled of {count} mod",
                "{enabled} enabled of {count} mods",
                plural_count_u64(mod_count),
            ),
            &[
                ("enabled", &enabled_count.to_string()),
                ("count", &mod_count.to_string()),
            ],
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    content.append(&counts);

    let target_label = destination_target.label(destination_scope_name);
    let scope_text = if scope_changed {
        interpolate(
            gettext("Source scope: {source} → Destination: {target}"),
            &[
                ("source", &source_target.label(source_scope_name)),
                ("target", &target_label),
            ],
        )
    } else {
        interpolate(
            gettext("Destination scope: {target}"),
            &[("target", &target_label)],
        )
    };
    let scope_label = Label::builder()
        .label(scope_text)
        .wrap(true)
        .xalign(0.0)
        .build();
    scope_label.add_css_class("dimmed");
    content.append(&scope_label);

    if collision {
        let rev_text = existing_revision.unwrap_or_default().to_string();
        let collision_note = Label::builder()
            .label(interpolate(
                gettext(
                    "Preset ID {id} already exists (rev {revision}). Keep both or replace existing.",
                ),
                &[("id", &profile_id), ("revision", &rev_text)],
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        collision_note.add_css_class("warning");
        content.append(&collision_note);
    }

    let result_status = Label::builder().wrap(true).xalign(0.0).build();
    content.append(&result_status);

    let actions = responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    actions.append(&cancel);
    let import_action = Button::with_label(&if collision {
        gettext("Keep both")
    } else {
        gettext("Import")
    });
    import_action.add_css_class("suggested-action");
    actions.append(&import_action);
    let replace_action = existing_revision.filter(|_| collision).map(|_| {
        let button = Button::with_label(&gettext("Replace existing"));
        button.add_css_class("destructive-action");
        actions.append(&button);
        button
    });
    content.append(&actions);
    window.set_child(Some(&content));

    let base_command = json!({
        "type": "commit-profile-code",
        "code": code
    });

    {
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let parent = parent.clone();
        let workspace = workspace.clone();
        let window_for_import = window.clone();
        let actions_for_import = actions.clone();
        let result_status = result_status.clone();
        let command = base_command.clone();
        let target = target.clone();
        import_action.connect_clicked(move |_| {
            let resolution = if collision {
                let nonce = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                json!({"type": "keep-both", "new_id": format!("imported-{nonce}")})
            } else {
                json!({"type": "use-archive-id"})
            };
            commit_profile_import(
                &parent,
                &manager,
                &list,
                &status,
                &workspace,
                &window_for_import,
                &actions_for_import,
                &result_status,
                command.clone(),
                target.clone(),
                resolution,
            );
        });
    }

    if let (Some(revision), Some(replace_action)) = (existing_revision, replace_action) {
        let manager = manager.clone();
        let list = list.clone();
        let status = status.clone();
        let parent = parent.clone();
        let workspace = workspace.clone();
        let actions = actions.clone();
        let result_status = result_status.clone();
        let command = base_command;
        let profile_name = name;
        let window_for_replace = window.clone();
        replace_action.connect_clicked(move |_| {
            let manager = manager.clone();
            let list = list.clone();
            let status = status.clone();
            let command = command.clone();
            let commit_parent = parent.clone();
            let workspace = workspace.clone();
            let window_for_confirm = window_for_replace.clone();
            let actions = actions.clone();
            let result_status = result_status.clone();
            let target = target.clone();
            let revision_text = revision.to_string();
            let confirmation = interpolate(
                gettext("Replace the existing preset at revision {revision} with this share code?"),
                &[("revision", &revision_text)],
            );
            confirm_action_with_cancel(
                &window_for_replace,
                &interpolate(gettext("Replace {name}?"), &[("name", &profile_name)]),
                &confirmation,
                &gettext("Replace existing"),
                move || {
                    commit_profile_import(
                        &commit_parent,
                        &manager,
                        &list,
                        &status,
                        &workspace,
                        &window_for_confirm,
                        &actions,
                        &result_status,
                        command,
                        target,
                        json!({"type": "replace-existing", "expected_revision": revision}),
                    );
                },
                || {},
            );
        });
    }

    let window_for_cancel = window.clone();
    cancel.connect_clicked(move |_| window_for_cancel.close());
    window.present();
}

pub(crate) fn render_import_review(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
    archive: Value,
    preview: Value,
) {
    set_profiles_page_busy(list, false);
    let profile_id = preview
        .get("profile_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let name = preview
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unnamed preset"));
    let mod_count = preview
        .get("mod_count")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let existing_revision = preview.get("existing_revision").and_then(Value::as_u64);
    let target = preview
        .get("target")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({"kind": "unassigned"}));
    let source_target = ProfileTargetUi::from_json(preview.get("source_target"));
    let destination_target = ProfileTargetUi::from_json(Some(&target));
    let source_scope_name = preview
        .get("source_target_display_name")
        .and_then(Value::as_str);
    let destination_scope_name = preview.get("target_display_name").and_then(Value::as_str);
    let scope_changed = preview
        .get("scope_changed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let detail = if let Some(revision) = existing_revision {
        interpolate(
            ngettext(
                "{name} · {count} mod entry. Preset ID {id} already exists at revision {revision}. Choose whether to replace it or keep both.",
                "{name} · {count} mod entries. Preset ID {id} already exists at revision {revision}. Choose whether to replace it or keep both.",
                plural_count_u64(mod_count),
            ),
            &[
                ("name", &name),
                ("count", &mod_count.to_string()),
                ("id", &profile_id),
                ("revision", &revision.to_string()),
            ],
        )
    } else {
        interpolate(
            ngettext(
                "{name} · {count} mod entry. Review the archive contents before importing.",
                "{name} · {count} mod entries. Review the archive contents before importing.",
                plural_count_u64(mod_count),
            ),
            &[("name", &name), ("count", &mod_count.to_string())],
        )
    };
    let heading = gettext("Review preset import");
    let window = gtk::Window::builder()
        .title(heading)
        .transient_for(parent)
        .modal(true)
        .default_width(760)
        .default_height(620)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);
    content.set_vexpand(true);

    let scope_label = if scope_changed {
        interpolate(
            gettext("Archive scope: {source}. Import destination: {target}."),
            &[
                ("source", &source_target.label(source_scope_name)),
                ("target", &destination_target.label(destination_scope_name)),
            ],
        )
    } else {
        interpolate(
            gettext("Import destination scope: {target}."),
            &[("target", &destination_target.label(destination_scope_name))],
        )
    };

    let summary = Label::builder()
        .label(detail)
        .wrap(true)
        .xalign(0.0)
        .build();
    let result_status = Label::builder().wrap(true).xalign(0.0).build();
    let instructions = Label::builder()
        .label(gettext(
            "Inspect the validated archive below: package versions, enabled state, load order, configuration, and asset metadata.",
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    let archive_heading = Label::builder()
        .label(gettext("Validated preset archive"))
        .xalign(0.0)
        .build();
    archive_heading.add_css_class("heading");
    let archive_text = TextView::new();
    archive_text.set_editable(false);
    archive_text.set_monospace(true);
    archive_text.set_wrap_mode(gtk::WrapMode::WordChar);
    archive_text.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Validated preset archive contents",
    ))]);
    let raw = preview
        .get("archive_json")
        .or_else(|| archive.get("archive_json"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut formatted_archive = serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| raw.to_owned());
    if let Some(packages) = preview.get("packages") {
        let total_size = preview
            .get("total_bytes")
            .and_then(Value::as_u64)
            .map(async_bridge::format_bytes)
            .unwrap_or_else(|| gettext("Unknown"));
        let contents = json!({
            "packages": packages,
            "total_size": total_size
        });
        formatted_archive = format!(
            "{}\n{}\n{}",
            gettext("Only import packages from a source you trust."),
            serde_json::to_string_pretty(&contents).unwrap_or_default(),
            formatted_archive
        );
    }
    archive_text.buffer().set_text(&formatted_archive);
    let archive_scroll = ScrolledWindow::builder()
        .min_content_height(320)
        .hexpand(true)
        .vexpand(true)
        .child(&archive_text)
        .build();
    let actions = responsive_row();
    let cancel = Button::with_label(&gettext("Cancel"));
    actions.append(&cancel);
    let import_action = Button::with_label(&if existing_revision.is_some() {
        gettext("Keep both")
    } else {
        gettext("Import")
    });
    import_action.add_css_class("suggested-action");
    actions.append(&import_action);
    let replace_action = existing_revision.map(|_| {
        let button = Button::with_label(&gettext("Replace existing"));
        button.add_css_class("destructive-action");
        actions.append(&button);
        button
    });
    content.append(&summary);
    let scope = Label::builder()
        .label(scope_label)
        .wrap(true)
        .xalign(0.0)
        .build();
    content.append(&scope);
    content.append(&instructions);
    content.append(&archive_heading);
    content.append(&archive_scroll);
    content.append(&result_status);
    content.append(&actions);
    window.set_child(Some(&content));

    let manager = manager.clone();
    let list = list.clone();
    let status = status.clone();
    let manager_for_import = manager.clone();
    let list_for_import = list.clone();
    let status_for_import = status.clone();
    let parent_for_import = parent.clone();
    let workspace_for_import = workspace.clone();
    let window_for_import = window.clone();
    let actions_for_import = actions.clone();
    let result_status_for_import = result_status.clone();
    let archive_for_import = archive.clone();
    let target_for_import = target.clone();
    import_action.connect_clicked(move |_| {
        let resolution = if existing_revision.is_some() {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            json!({"type": "keep-both", "new_id": format!("imported-{nonce}")})
        } else {
            json!({"type": "use-archive-id"})
        };
        commit_profile_import(
            &parent_for_import,
            &manager_for_import,
            &list_for_import,
            &status_for_import,
            &workspace_for_import,
            &window_for_import,
            &actions_for_import,
            &result_status_for_import,
            archive_for_import.clone(),
            target_for_import.clone(),
            resolution,
        );
    });
    if let (Some(revision), Some(replace_action)) = (existing_revision, replace_action) {
        let manager_for_replace = manager.clone();
        let list_for_replace = list.clone();
        let status_for_replace = status.clone();
        let parent_for_replace = parent.clone();
        let workspace_for_replace = workspace.clone();
        let actions_for_replace = actions.clone();
        let result_status_for_replace = result_status.clone();
        let archive_for_replace = archive.clone();
        let target_for_replace = target.clone();
        let profile_name = name.clone();
        let window_for_replace = window.clone();
        replace_action.connect_clicked(move |_| {
            let manager = manager_for_replace.clone();
            let list = list_for_replace.clone();
            let status = status_for_replace.clone();
            let archive = archive_for_replace.clone();
            let commit_parent = parent_for_replace.clone();
            let workspace = workspace_for_replace.clone();
            let window = window_for_replace.clone();
            let window_for_confirm = window.clone();
            let actions = actions_for_replace.clone();
            let result_status = result_status_for_replace.clone();
            let revision_text = revision.to_string();
            let confirmation = interpolate(
                gettext(
                    "Replace the existing preset at revision {revision} with this inspected archive?",
                ),
                &[("revision", &revision_text)],
            );
            let target_for_replace = target_for_replace.clone();
            confirm_action_with_cancel(
                &window,
                &interpolate(gettext("Replace {name}?"), &[("name", &profile_name)]),
                &confirmation,
                &gettext("Replace existing"),
                move || {
                    commit_profile_import(
                        &commit_parent,
                        &manager,
                        &list,
                        &status,
                        &workspace,
                        &window_for_confirm,
                        &actions,
                        &result_status,
                        archive,
                        target_for_replace.clone(),
                        json!({"type": "replace-existing", "expected_revision": revision}),
                    );
                },
                || {},
            );
        });
    }
    let window_for_cancel = window.clone();
    let list_for_cancel = list.clone();
    cancel.connect_clicked(move |_| {
        set_profiles_page_busy(&list_for_cancel, false);
        window_for_cancel.close();
    });
    window.present();
}

pub(crate) fn read_profile_archive(path: &std::path::Path) -> Result<String, String> {
    let metadata =
        fs::metadata(path).map_err(|_| gettext("Could not read the selected preset file."))?;
    if !metadata.is_file() || metadata.len() > MAX_PROFILE_ARCHIVE_BYTES {
        return Err(gettext(
            "Choose a regular preset archive no larger than 8 MiB.",
        ));
    }
    let file =
        fs::File::open(path).map_err(|_| gettext("Could not read the selected preset file."))?;
    let mut bytes = Vec::with_capacity(MAX_PROFILE_ARCHIVE_BYTES as usize + 1);
    file.take(MAX_PROFILE_ARCHIVE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| gettext("Could not read the selected preset file."))?;
    if bytes.len() as u64 > MAX_PROFILE_ARCHIVE_BYTES {
        return Err(gettext(
            "Choose a regular preset archive no larger than 8 MiB.",
        ));
    }
    String::from_utf8(bytes).map_err(|_| gettext("Could not read the selected preset file."))
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn commit_profile_import(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
    review_window: &gtk::Window,
    actions: &adw::WrapBox,
    result_status: &Label,
    mut archive: Value,
    target: Value,
    resolution: Value,
) {
    set_profiles_page_busy(list, true);
    let actions = actions.clone();
    actions.set_sensitive(false);
    let manager = manager.clone();
    let manager_for_completion = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let status = status.clone();
    let status_for_completion = status.clone();
    let workspace = workspace.clone();
    let review_window = review_window.clone();
    let result_status = result_status.clone();
    archive["resolution"] = resolution;
    archive["target"] = target;
    library::submit_command(
        &manager,
        archive,
        &status,
        gettext("Importing preset…"),
        move |result| match result {
            Ok(_) => {
                let message = gettext("Preset import completed.");
                status_for_completion.set_text(&message);
                review_window.close();
                set_profiles_page_busy(&list, false);
                refresh_profiles(
                    &manager_for_completion,
                    &list,
                    &status_for_completion,
                    &parent,
                    &workspace,
                    Some(message),
                );
            }
            Err(error) => {
                set_profiles_page_busy(&list, false);
                actions.set_sensitive(true);
                let message = interpolate(
                    gettext("Preset import failed: {detail}"),
                    &[("detail", &error)],
                );
                result_status.set_text(&message);
                result_status.add_css_class("error");
                status_for_completion.set_text(&message);
            }
        },
    );
}
