use super::*;

pub(crate) fn choose_profile_sync_folder(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    button: &Button,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
) {
    let dialog = FileDialog::builder()
        .title(gettext("Select a preset sync folder"))
        .build();
    let parent_for_dialog = parent.clone();
    let manager = manager.clone();
    let profile_id = profile_id.to_owned();
    let button = button.clone();
    let list = list.clone();
    let status = status.clone();
    let window = parent.clone();
    let workspace = workspace.clone();
    dialog.select_folder(
        Some(&parent_for_dialog),
        None::<&gtk::gio::Cancellable>,
        move |result| {
            let folder_path = match result {
                Ok(folder) => match folder.path() {
                    Some(path) => path,
                    None => {
                        status.set_text(&gettext(
                            "The selected sync location is not a local folder.",
                        ));
                        return;
                    }
                },
                Err(error) => {
                    status.set_text(&interpolate(
                        gettext("Preset sync folder selection canceled or failed: {detail}"),
                        &[("detail", &error.to_string())],
                    ));
                    return;
                }
            };
            let command = json!({
                "type": "sync-profile-folder",
                "profile_id": profile_id.clone(),
                "folder_path": folder_path.to_string_lossy()
            });
            start_profile_sync_request(
                &manager,
                command,
                profile_id,
                folder_path,
                false,
                &button,
                &list,
                &status,
                &window,
                &workspace,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn start_profile_sync_request(
    manager: &ManagerClient,
    command: Value,
    profile_id: String,
    folder_path: PathBuf,
    resolving_conflict: bool,
    button: &Button,
    list: &ProfilesList,
    status: &Label,
    window: &ApplicationWindow,
    workspace: &WorkspaceContext,
) {
    set_profiles_page_busy(list, true);
    status.set_text(&if resolving_conflict {
        gettext("Applying the selected preset copy…")
    } else {
        gettext("Synchronizing preset with the selected folder…")
    });
    button.set_sensitive(false);

    let manager_for_done = manager.clone();
    let button = button.clone();
    let list = list.clone();
    let status = status.clone();
    let window = window.clone();
    let workspace = workspace.clone();
    async_bridge::request_async(manager, command, move |result| {
        set_profiles_page_busy(&list, false);
        button.set_sensitive(true);
        match result {
            Ok(response) => {
                show_profile_sync_result(
                    &manager_for_done,
                    &response,
                    profile_id,
                    folder_path,
                    &button,
                    &list,
                    &status,
                    &window,
                    &workspace,
                );
            }
            Err(error) => {
                status.set_text(&interpolate(
                    gettext("Preset sync failed: {detail}"),
                    &[("detail", &error)],
                ));
            }
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn show_profile_sync_result(
    manager: &ManagerClient,
    response: &Value,
    profile_id: String,
    folder_path: PathBuf,
    button: &Button,
    list: &ProfilesList,
    status: &Label,
    window: &ApplicationWindow,
    workspace: &WorkspaceContext,
) {
    let Some(sync) = response.get("sync") else {
        status.set_text(&gettext("Manager returned an invalid preset sync result."));
        return;
    };
    let Some(sync_status) = sync.get("status").and_then(Value::as_str) else {
        status.set_text(&gettext("Manager returned an invalid preset sync result."));
        return;
    };

    if sync_status == "conflict" {
        show_profile_sync_conflict(
            manager,
            sync,
            profile_id,
            folder_path,
            button,
            list,
            status,
            window,
            workspace,
        );
        return;
    }

    let revision = sync
        .get("shared_revision")
        .and_then(Value::as_u64)
        .map(|value| value.to_string())
        .unwrap_or_else(|| gettext("Unavailable"));
    let folder = folder_path.to_string_lossy().into_owned();
    let message = match sync_status {
        "published" => interpolate(
            gettext("Preset sent to {folder} at revision {revision}."),
            &[("folder", &folder), ("revision", &revision)],
        ),
        "pulled" => {
            let local_revision = sync
                .get("local_revision")
                .and_then(Value::as_u64)
                .map(|value| value.to_string())
                .unwrap_or_else(|| gettext("Unavailable"));
            interpolate(
                gettext(
                    "Preset updated from {folder} revision {revision}; local revision is {local_revision}.",
                ),
                &[
                    ("folder", &folder),
                    ("revision", &revision),
                    ("local_revision", &local_revision),
                ],
            )
        }
        "unchanged" => interpolate(
            gettext("Preset and {folder} already match at revision {revision}."),
            &[("folder", &folder), ("revision", &revision)],
        ),
        unknown => interpolate(
            gettext("Preset sync returned an unknown status: {status}"),
            &[("status", unknown)],
        ),
    };
    refresh_profiles(manager, list, status, window, workspace, Some(message));
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn show_profile_sync_conflict(
    manager: &ManagerClient,
    sync: &Value,
    profile_id: String,
    folder_path: PathBuf,
    button: &Button,
    list: &ProfilesList,
    status: &Label,
    window: &ApplicationWindow,
    workspace: &WorkspaceContext,
) {
    let shared_revision_value = sync.get("shared_revision").and_then(Value::as_u64);
    let shared_revision = shared_revision_value
        .map(|value| value.to_string())
        .unwrap_or_else(|| gettext("Unavailable"));
    let local_copy = sync
        .get("local_copy")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unavailable"));
    let shared_copy_value = sync
        .get("shared_copy")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty());
    let has_shared_copy = shared_revision_value.is_some() && shared_copy_value.is_some();
    let shared_copy = shared_copy_value
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("Unavailable"));
    let folder = folder_path.to_string_lossy().into_owned();
    let detail = interpolate(
        gettext(
            "The device preset and selected sync-folder copy at {folder} have diverged at shared revision {revision}. Waypoint saved both choices before resolving the conflict.\nDevice copy: {local_copy}\nSync-folder copy: {shared_copy}\nChoose which preset contents to keep. The device retains its own installation scope; installation IDs are not transferred between devices.",
        ),
        &[
            ("folder", &folder),
            ("revision", &shared_revision),
            ("local_copy", &local_copy),
            ("shared_copy", &shared_copy),
        ],
    );
    let mut buttons = vec![gettext("Cancel"), gettext("Use this device's preset")];
    if has_shared_copy {
        buttons.push(gettext("Use the sync-folder preset"));
    }
    let dialog = build_alert_dialog(&gettext("Preset sync conflict"), &detail, &buttons, 0);
    let manager = manager.clone();
    let button = button.clone();
    let list = list.clone();
    let status = status.clone();
    let window_for_dialog = window.clone();
    let window = window.clone();
    let workspace = workspace.clone();
    let folder_path_for_resolution = folder_path.clone();
    choose_alert(&window_for_dialog, dialog, move |choice| match choice {
        Some(1) => {
            let command = json!({
                "type": "resolve-profile-folder-sync",
                "profile_id": profile_id.clone(),
                "folder_path": folder_path_for_resolution.to_string_lossy(),
                "resolution": {"type": "use-local"}
            });
            start_profile_sync_request(
                &manager,
                command,
                profile_id,
                folder_path_for_resolution,
                true,
                &button,
                &list,
                &status,
                &window,
                &workspace,
            );
        }
        Some(2) if has_shared_copy => {
            let command = json!({
                "type": "resolve-profile-folder-sync",
                "profile_id": profile_id.clone(),
                "folder_path": folder_path_for_resolution.to_string_lossy(),
                "resolution": {"type": "use-shared"}
            });
            start_profile_sync_request(
                &manager,
                command,
                profile_id,
                folder_path_for_resolution,
                true,
                &button,
                &list,
                &status,
                &window,
                &workspace,
            );
        }
        _ => status.set_text(&gettext(
            "Conflict left unresolved. Both preset copies remain saved.",
        )),
    });
}
