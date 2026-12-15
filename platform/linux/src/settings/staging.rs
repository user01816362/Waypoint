use super::*;

pub(crate) fn render_staged_update(
    response: &Value,
    current_update: &Rc<RefCell<Option<Value>>>,
    stage_button: &Button,
    status: &Label,
    details: &TextView,
    on_staged: &Rc<dyn Fn()>,
) {
    stage_button.set_sensitive(false);
    let path = response.get("path").and_then(Value::as_str);
    let tag = response.get("tag").and_then(Value::as_str);
    let size_bytes = response.get("size_bytes").and_then(Value::as_u64);
    let size = size_bytes.map(async_bridge::format_bytes);
    let sha256 = response.get("sha256").and_then(Value::as_str);
    let unknown = gettext("Unknown");
    let integrity = response
        .get("integrity_status")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let signature = response
        .get("signature_status")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let platform_target = response
        .get("platform_target")
        .and_then(Value::as_str)
        .unwrap_or(&unknown);
    let (Some(path), Some(tag), Some(size_bytes), Some(size), Some(sha256)) =
        (path, tag, size_bytes, size, sha256)
    else {
        status.set_text(&gettext(
            "The package was staged but the manager returned incomplete verification details. Do not open it; check again or review diagnostics.",
        ));
        return;
    };
    let expected_update = current_update.borrow().clone();
    let expected_tag = expected_update
        .as_ref()
        .and_then(|update| update.get("tag"))
        .and_then(Value::as_str);
    let expected_size = expected_update
        .as_ref()
        .and_then(|update| update.pointer("/asset/size_bytes"))
        .and_then(Value::as_u64);
    let expected_sha256 = expected_update
        .as_ref()
        .and_then(|update| update.pointer("/asset/sha256"))
        .and_then(Value::as_str);
    if path.trim().is_empty()
        || tag != expected_tag.unwrap_or_default()
        || size_bytes != expected_size.unwrap_or_default()
        || sha256 != expected_sha256.unwrap_or_default()
        || platform_target != current_update_platform_target()
        || signature != "unsigned"
    {
        status.set_text(&gettext(
            "The staged package details do not match the checked release or unsigned Linux target. Do not open it; check again or review diagnostics.",
        ));
        return;
    }
    if integrity != "sha256-verified" || sha256.trim().is_empty() {
        status.set_text(&gettext(
            "The staged package did not report verified SHA-256 integrity. Do not open it; check again or review diagnostics.",
        ));
        return;
    }

    let integrity_label = gettext("SHA-256 verified");
    let signature_label = gettext("Unsigned");
    let staged_details = interpolate(
        gettext(
            "Staged package: {path}\nRelease tag: {tag}\nPlatform target: {platform_target}\nPackage size: {size}\nVerified SHA-256: {sha256}\nIntegrity: {integrity}\nPublisher signature: {signature}\n\nWaypoint has not installed this update. Close Waypoint, then open the staged package manually.",
        ),
        &[
            ("path", path),
            ("tag", tag),
            ("platform_target", platform_target),
            ("size", &size),
            ("sha256", sha256),
            ("integrity", &integrity_label),
            ("signature", &signature_label),
        ],
    );
    let update_summary = current_update
        .borrow()
        .as_ref()
        .map(format_available_update)
        .unwrap_or_default();
    let complete_details = if update_summary.is_empty() {
        staged_details
    } else {
        format!("{update_summary}\n\n{staged_details}")
    };
    details.buffer().set_text(&complete_details);
    *current_update.borrow_mut() = None;
    status.set_text(&gettext(
        "Update package staged and SHA-256 verified. The running app was not changed.",
    ));
    on_staged();
}

pub(super) fn format_recovered_staged_update(response: &Value) -> Option<(String, String)> {
    let path = response.get("path").and_then(Value::as_str)?;
    let tag = response.get("tag").and_then(Value::as_str)?;
    let size_bytes = response.get("size_bytes").and_then(Value::as_u64)?;
    let sha256 = response.get("sha256").and_then(Value::as_str)?;
    let platform_target = response.get("platform_target").and_then(Value::as_str)?;
    let integrity = response.get("integrity_status").and_then(Value::as_str)?;
    let signature = response.get("signature_status").and_then(Value::as_str)?;
    if path.trim().is_empty()
        || integrity != "sha256-verified"
        || signature != "unsigned"
        || sha256.trim().is_empty()
    {
        return None;
    }
    let size = async_bridge::format_bytes(size_bytes);
    let integrity_label = gettext("SHA-256 verified");
    let signature_label = gettext("Unsigned");
    let details = interpolate(
        gettext(
            "Recovered staged package: {path}\nRelease tag: {tag}\nPlatform target: {platform_target}\nPackage size: {size}\nVerified SHA-256: {sha256}\nIntegrity: {integrity}\nPublisher signature: {signature}\n\nWaypoint verified this previously staged package offline without installing it.",
        ),
        &[
            ("path", path),
            ("tag", tag),
            ("platform_target", platform_target),
            ("size", &size),
            ("sha256", sha256),
            ("integrity", &integrity_label),
            ("signature", &signature_label),
        ],
    );
    Some((path.to_owned(), details))
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn request_app_update_check(
    manager: &ManagerClient,
    update_channel: &DropDown,
    saved_channel: &Rc<RefCell<String>>,
    automatic_download_switch: &Switch,
    saved_auto_download: &Rc<RefCell<bool>>,
    current_update: Rc<RefCell<Option<Value>>>,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
    downloads: DownloadNotifier,
    on_staged: Rc<dyn Fn()>,
    allow_automatic_staging: bool,
) {
    let selected_channel = update_channel_name(update_channel.selected());
    if selected_channel != saved_channel.borrow().as_str() {
        status.set_text(&gettext(
            "Save the selected update channel before checking for updates.",
        ));
        return;
    }
    if automatic_download_switch.is_active() != *saved_auto_download.borrow() {
        status.set_text(&gettext(
            "Save the automatic download preference before checking for updates.",
        ));
        return;
    }
    start_app_update_request(
        manager,
        json!({"type": "check-app-update"}),
        AppUpdateRequestKind::Check {
            expected_channel: selected_channel,
            allow_automatic_staging,
        },
        current_update,
        Rc::clone(saved_auto_download),
        check_button,
        stage_button,
        progress,
        status,
        details,
        downloads,
        on_staged,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn confirm_app_update_stage(
    manager: &ManagerClient,
    update_channel: &DropDown,
    saved_channel: &Rc<RefCell<String>>,
    current_update: &Rc<RefCell<Option<Value>>>,
    saved_auto_download: &Rc<RefCell<bool>>,
    parent: &ApplicationWindow,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
    downloads: DownloadNotifier,
    on_staged: Rc<dyn Fn()>,
) {
    let selected_channel = update_channel_name(update_channel.selected());
    if selected_channel != saved_channel.borrow().as_str() {
        status.set_text(&gettext(
            "Save the selected update channel before staging an update.",
        ));
        return;
    }
    let Some(update) = current_update.borrow().clone() else {
        status.set_text(&gettext("Check for app updates before staging a package."));
        return;
    };
    let Some(tag) = update.get("tag").and_then(Value::as_str).map(str::to_owned) else {
        status.set_text(&gettext(
            "The selected update has no release tag. Check again.",
        ));
        return;
    };
    let Some(expected_sha256) = update
        .pointer("/asset/sha256")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        status.set_text(&gettext(
            "The selected update has no SHA-256 checksum. Check again.",
        ));
        return;
    };
    let Some(expected_size) = update.pointer("/asset/size_bytes").and_then(Value::as_u64) else {
        status.set_text(&gettext(
            "The selected update has no valid size. Check again.",
        ));
        return;
    };
    if !update_has_complete_asset(&update, selected_channel) {
        stage_button.set_sensitive(false);
        status.set_text(&gettext(
            "The selected update details are incomplete or not marked unsigned. Check again before staging.",
        ));
        return;
    }
    let summary = format_available_update(&update);
    let confirmation = interpolate(
        gettext(
            "Download and verify this Waypoint package?\n\n{summary}\n\nWaypoint will stage this package only; it will not install it. The release is unsigned, so the operating system may show a trust warning. A matching SHA-256 confirms package bytes match release metadata but does not verify publisher identity.",
        ),
        &[("summary", &summary)],
    );
    let buttons = [gettext("Cancel"), gettext("Download and stage")];
    let dialog = build_alert_dialog(
        &gettext("Stage Waypoint update?"),
        &confirmation,
        &buttons,
        0,
    );
    let manager = manager.clone();
    let update = Rc::clone(current_update);
    let check_button = check_button.clone();
    let stage_button = stage_button.clone();
    let progress = progress.clone();
    let status = status.clone();
    let details = details.clone();
    let tag_for_request = tag.clone();
    let auto_download_for_request = Rc::clone(saved_auto_download);
    let channel_for_confirmation = update_channel.clone();
    let saved_channel_for_confirmation = Rc::clone(saved_channel);
    check_button.set_sensitive(false);
    stage_button.set_sensitive(false);
    choose_alert(parent, dialog, move |choice| {
        let selected_channel = update_channel_name(channel_for_confirmation.selected());
        if choice != Some(1) {
            check_button.set_sensitive(true);
            stage_button.set_sensitive(
                update
                    .borrow()
                    .as_ref()
                    .is_some_and(|update| update_has_complete_asset(update, selected_channel)),
            );
            status.set_text(&gettext(
                "App update staging canceled. No package was downloaded.",
            ));
            return;
        }
        let saved_channel = saved_channel_for_confirmation.borrow();
        let selected_tag = update
            .borrow()
            .as_ref()
            .and_then(|update| update.get("tag"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if selected_channel != saved_channel.as_str()
            || selected_tag.as_deref() != Some(tag_for_request.as_str())
        {
            check_button.set_sensitive(true);
            stage_button.set_sensitive(
                update
                    .borrow()
                    .as_ref()
                    .is_some_and(|update| update_has_complete_asset(update, selected_channel)),
            );
            status.set_text(&gettext(
                "The release selection changed while confirmation was open. Check again before staging.",
            ));
            return;
        }
        drop(saved_channel);
        start_app_update_request(
            &manager,
            json!({
                "type": "stage-app-update",
                "expected_tag": tag_for_request,
                "expected_sha256": expected_sha256,
                "expected_size": expected_size,
                "confirmed": true
            }),
            AppUpdateRequestKind::Stage,
            update,
            auto_download_for_request,
            &check_button,
            &stage_button,
            &progress,
            &status,
            &details,
            downloads,
            on_staged,
        );
    });
}
