use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn change_profile_scope(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    revision: u64,
    current_target: &ProfileTargetUi,
    current_target_display_name: Option<&str>,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A preset request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let profile_id = profile_id.to_owned();
    let profile_name = profile_name.to_owned();
    let current_target = current_target.clone();
    let current_target_display_name = current_target_display_name.map(str::to_owned);
    let manager_for_completion = manager.clone();
    let manager = manager.clone();
    let parent = parent.clone();
    let list = list.clone();
    let status = status.clone();
    let workspace = workspace.clone();
    library::submit_command(
        &manager,
        json!({"type": "list-game-installations"}),
        &status.clone(),
        gettext("Checking the selected installation…"),
        move |result| {
            set_profiles_page_busy(&list, false);
            let response = match result {
                Ok(response) => response,
                Err(error) => {
                    status.set_text(&error);
                    return;
                }
            };
            let Some(installations) = response.get("installations").and_then(Value::as_array)
            else {
                status.set_text(&gettext("Manager returned invalid installation data."));
                return;
            };
            let mut selected = None;
            for installation in installations {
                if installation
                    .get("is_selected")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    if selected.is_some()
                        || installation.get("present").and_then(Value::as_bool) != Some(true)
                    {
                        status.set_text(&gettext(
                            "The selected installation is missing or ambiguous; choose one in Library first.",
                        ));
                        return;
                    }
                    let Some(id) = installation.get("id").and_then(Value::as_str) else {
                        status.set_text(&gettext("Manager returned invalid installation data."));
                        return;
                    };
                    let Some(name) = installation.get("display_name").and_then(Value::as_str)
                    else {
                        status.set_text(&gettext("Manager returned invalid installation data."));
                        return;
                    };
                    if !valid_installation_id(id) || name.trim().is_empty() {
                        status.set_text(&gettext("Manager returned invalid installation data."));
                        return;
                    }
                    let target = if installation.get("identity_status").and_then(Value::as_str)
                        == Some("game-validated")
                    {
                        installation
                            .get("game_id")
                            .and_then(Value::as_str)
                            .filter(|game_id| library::valid_game_id(game_id))
                            .map(|game_id| ProfileTargetUi::Game {
                                game_id: game_id.to_owned(),
                            })
                    } else {
                        None
                    }
                    .unwrap_or_else(|| ProfileTargetUi::Installation {
                        installation_id: id.to_owned(),
                    });
                    selected = Some((id.to_owned(), name.to_owned(), target));
                }
            }

            let Some((_installation_id, display_name, target)) = selected else {
                status.set_text(&gettext("Choose an installation first."));
                return;
            };
            confirm_profile_scope_change(
                &parent,
                &manager_for_completion,
                &profile_id,
                &profile_name,
                revision,
                &current_target,
                current_target_display_name.as_deref(),
                target,
                Some(&display_name),
                &list,
                &status,
                &workspace,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn confirm_profile_scope_change(
    parent: &ApplicationWindow,
    manager: &ManagerClient,
    profile_id: &str,
    profile_name: &str,
    revision: u64,
    current_target: &ProfileTargetUi,
    current_target_display_name: Option<&str>,
    target: ProfileTargetUi,
    target_display_name: Option<&str>,
    list: &ProfilesList,
    status: &Label,
    workspace: &WorkspaceContext,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A preset request is already in progress."));
        return;
    }
    if &target == current_target {
        status.set_text(&gettext("This preset already has the selected scope."));
        return;
    }

    let old_scope = current_target.label(current_target_display_name);
    let new_scope = target.label(target_display_name);
    let title = interpolate(
        gettext("Move {name} to {target}?"),
        &[("name", profile_name), ("target", &new_scope)],
    );
    let detail = interpolate(
        gettext(
            "This changes which installation owns the preset. Its data stays intact, and it is not copied. Move from {old_scope} to {new_scope}?",
        ),
        &[("old_scope", &old_scope), ("new_scope", &new_scope)],
    );
    let action = gettext("Move preset");
    let manager_for_submit = manager.clone();
    let list_for_submit = list.clone();
    let status_for_submit = status.clone();
    let parent_for_submit = parent.clone();
    let workspace_for_submit = workspace.clone();
    let profile_id = profile_id.to_owned();
    confirm_action(parent, &title, &detail, &action, move || {
        submit_profile_change(
            &manager_for_submit,
            json!({
                "type": "set-profile-target",
                "profile_id": profile_id,
                "target": target.to_json(),
                "expected_revision": revision,
                "confirmed": true
            }),
            &list_for_submit,
            &status_for_submit,
            &parent_for_submit,
            &workspace_for_submit,
            gettext("Changing preset scope…"),
            None,
        );
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn submit_profile_change(
    manager: &ManagerClient,
    command: Value,
    list: &ProfilesList,
    status: &Label,
    window: &ApplicationWindow,
    workspace: &WorkspaceContext,
    pending_message: String,
    success_message: Option<String>,
) {
    if !list.is_sensitive() {
        status.set_text(&gettext("A preset request is already in progress."));
        return;
    }
    set_profiles_page_busy(list, true);
    let manager_for_refresh = manager.clone();
    let list_for_refresh = list.clone();
    let status_for_completion = status.clone();
    let window_for_refresh = window.clone();
    let workspace_for_refresh = workspace.clone();
    library::submit_command(
        manager,
        command,
        status,
        pending_message,
        move |result| match result {
            Ok(_) => {
                set_profiles_page_busy(&list_for_refresh, false);
                refresh_profiles(
                    &manager_for_refresh,
                    &list_for_refresh,
                    &status_for_completion,
                    &window_for_refresh,
                    &workspace_for_refresh,
                    success_message,
                );
            }
            Err(error) => {
                set_profiles_page_busy(&list_for_refresh, false);
                status_for_completion.set_text(&error);
            }
        },
    );
}
