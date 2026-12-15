use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn show_profile_history(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    profile_id: &str,
    profile_name: &str,
    current_revision: u64,
    status: &Label,
    workspace: &WorkspaceContext,
) {
    let manager = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let status = status.clone();
    let status_for_render = status.clone();
    let manager_for_render = manager.clone();
    let workspace = workspace.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-profile-history", "profile_id": profile_id}),
        &status,
        gettext("Loading preset history…"),
        move |result| match result {
            Ok(history) => render_profile_history(
                &parent,
                &manager_for_render,
                &list,
                &profile_id,
                &profile_name,
                current_revision,
                &status_for_render,
                &workspace,
                history,
            ),
            Err(error) => status_for_render.set_text(&error),
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn render_profile_history(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    list: &ProfilesList,
    profile_id: &str,
    profile_name: &str,
    current_revision: u64,
    status: &Label,
    workspace: &WorkspaceContext,
    history: Value,
) {
    let title = interpolate(gettext("{name} history"), &[("name", profile_name)]);
    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(520)
        .default_height(480)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);
    let rows = GtkBox::new(Orientation::Vertical, 8);
    let items = history.as_array().cloned().unwrap_or_default();
    for item in items {
        let Some(revision) = item.get("revision").and_then(Value::as_u64) else {
            continue;
        };
        let deleted = item
            .get("deleted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let row = responsive_row();
        let label = Label::builder()
            .label(if deleted {
                interpolate(
                    gettext("Revision {revision} · deleted"),
                    &[("revision", &revision.to_string())],
                )
            } else {
                interpolate(
                    gettext("Revision {revision}"),
                    &[("revision", &revision.to_string())],
                )
            })
            .hexpand(true)
            .xalign(0.0)
            .build();
        row.append(&label);
        if !deleted && revision != current_revision {
            let restore = Button::with_label(&gettext("Restore"));
            let manager = manager.clone();
            let status = status.clone();
            let profile_id = profile_id.to_owned();
            let window_for_restore = window.clone();
            let parent_for_restore = parent.clone();
            let workspace_for_restore = workspace.clone();
            let list = list.clone();
            let restore_button = restore.clone();
            restore.connect_clicked(move |_| {
                let manager = manager.clone();
                let status = status.clone();
                let id = profile_id.clone();
                let history_window = window_for_restore.clone();
                let history_window_for_confirm = history_window.clone();
                let list = list.clone();
                let restore_button = restore_button.clone();
                let parent_for_completion = parent_for_restore.clone();
                let workspace_for_completion = workspace_for_restore.clone();
                confirm_action(
                    &history_window,
                    &gettext("Restore this revision?"),
                    &gettext("Waypoint saves the restored state as a new revision."),
                    &gettext("Restore"),
                    move || {
                        restore_button.set_sensitive(false);
                        set_profiles_page_busy(&list, true);
                        let button_for_completion = restore_button.clone();
                        let window_for_completion = history_window_for_confirm.clone();
                        let list_for_completion = list.clone();
                        let status_for_completion = status.clone();
                        let manager_for_completion = manager.clone();
                        let manager_for_request = manager.clone();
                        let parent_for_refresh = parent_for_completion.clone();
                        let workspace_for_refresh = workspace_for_completion.clone();
                        library::submit_command(
                            &manager_for_request,
                            json!({
                                "type": "restore-profile",
                                "profile_id": id,
                                "source_revision": revision,
                                "expected_current_revision": current_revision,
                                "confirmed": true
                            }),
                            &status,
                            gettext("Restoring preset revision…"),
                            move |result| match result {
                                Ok(_) => {
                                    let message = gettext("Preset restored.");
                                    status_for_completion.set_text(&message);
                                    window_for_completion.close();
                                    set_profiles_page_busy(&list_for_completion, false);
                                    refresh_profiles(
                                        &manager_for_completion,
                                        &list_for_completion,
                                        &status_for_completion,
                                        &parent_for_refresh,
                                        &workspace_for_refresh,
                                        Some(message),
                                    );
                                }
                                Err(error) => {
                                    set_profiles_page_busy(&list_for_completion, false);
                                    button_for_completion.set_sensitive(true);
                                    status_for_completion.set_text(&error);
                                }
                            },
                        );
                    },
                );
            });
            row.append(&restore);
        }
        rows.append(&row);
    }
    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&rows)
        .build();
    content.append(&scrolled);
    let close = Button::with_label(&gettext("Close"));
    let window_for_close = window.clone();
    close.connect_clicked(move |_| window_for_close.close());
    content.append(&close);
    window.set_child(Some(&content));
    window.present();
}
