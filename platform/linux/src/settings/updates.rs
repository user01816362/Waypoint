use super::*;

#[derive(Clone, Copy)]
pub(crate) enum AppUpdateRequestKind {
    Check {
        expected_channel: &'static str,
        allow_automatic_staging: bool,
    },
    Stage,
}

pub(crate) fn update_channel_index(channel: &str) -> u32 {
    match channel {
        "nightly" => 1,
        _ => 0,
    }
}

pub(crate) fn update_channel_name(selected: u32) -> &'static str {
    match selected {
        1 => "nightly",
        _ => "stable",
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(crate) fn start_app_update_request(
    manager: &ManagerClient,
    command: Value,
    kind: AppUpdateRequestKind,
    current_update: Rc<RefCell<Option<Value>>>,
    saved_auto_download: Rc<RefCell<bool>>,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
) {
    let is_stage = matches!(kind, AppUpdateRequestKind::Stage);
    status.set_text(&if is_stage {
        gettext("Downloading and verifying the selected package…")
    } else {
        gettext("Checking the selected app update channel…")
    });
    check_button.set_sensitive(false);
    stage_button.set_sensitive(false);
    progress.set_fraction(0.0);
    progress.set_visible(true);
    if !is_stage {
        *current_update.borrow_mut() = None;
        details.buffer().set_text("");
    }

    let manager_for_worker = manager.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(manager_for_worker.request(command));
    });

    let current_update = Rc::clone(&current_update);
    let manager_for_render = manager.clone();
    let check_button = check_button.clone();
    let stage_button = stage_button.clone();
    let progress = progress.clone();
    let status = status.clone();
    let details = details.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(80), move || {
        match receiver.try_recv() {
            Ok(Ok(response)) => {
                progress.set_visible(false);
                progress.set_fraction(0.0);
                check_button.set_sensitive(true);
                match kind {
                    AppUpdateRequestKind::Check {
                        expected_channel,
                        allow_automatic_staging,
                    } => render_app_update_check(
                        &manager_for_render,
                        &response,
                        expected_channel,
                        allow_automatic_staging,
                        &current_update,
                        &saved_auto_download,
                        &check_button,
                        &stage_button,
                        &progress,
                        &status,
                        &details,
                    ),
                    AppUpdateRequestKind::Stage => render_staged_update(
                        &response,
                        &current_update,
                        &stage_button,
                        &status,
                        &details,
                    ),
                }
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                progress.set_visible(false);
                progress.set_fraction(0.0);
                check_button.set_sensitive(true);
                stage_button.set_sensitive(current_update.borrow().is_some());
                status.set_text(&interpolate(
                    if is_stage {
                        gettext("Could not stage the app update: {detail}. Check for updates or retry.")
                    } else {
                        gettext("Could not check for app updates: {detail}. Check your connection or retry.")
                    },
                    &[("detail", &error)],
                ));
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => {
                progress.pulse();
                gtk::glib::ControlFlow::Continue
            }
            Err(TryRecvError::Disconnected) => {
                progress.set_visible(false);
                progress.set_fraction(0.0);
                check_button.set_sensitive(true);
                stage_button.set_sensitive(current_update.borrow().is_some());
                status.set_text(&gettext(
                    "The app update operation stopped before returning a result.",
                ));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
fn render_app_update_check(
    manager: &ManagerClient,
    response: &Value,
    expected_channel: &str,
    allow_automatic_staging: bool,
    current_update: &Rc<RefCell<Option<Value>>>,
    saved_auto_download: &Rc<RefCell<bool>>,
    check_button: &Button,
    stage_button: &Button,
    progress: &ProgressBar,
    status: &Label,
    details: &TextView,
) {
    match response.get("status").and_then(Value::as_str) {
        Some("up-to-date") => {
            let Some(channel) = response.get("channel").and_then(Value::as_str) else {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update service returned an unrecognized response. Check again or review diagnostics.",
                ));
                return;
            };
            if channel != expected_channel {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update service returned an unrecognized response. Check again or review diagnostics.",
                ));
                return;
            }
            *current_update.borrow_mut() = None;
            stage_button.set_sensitive(false);
            details.buffer().set_text("");
            let channel_label = localized_update_channel(channel);
            status.set_text(&interpolate(
                gettext("Waypoint is up to date on the {channel} channel."),
                &[("channel", &channel_label)],
            ));
        }
        Some("update-available") => {
            let Some(update) = response.get("update") else {
                status.set_text(&gettext(
                    "The update check returned incomplete release information. Check again before staging.",
                ));
                stage_button.set_sensitive(false);
                return;
            };
            let Some(channel) = update.get("channel").and_then(Value::as_str) else {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update details are incomplete. Staging is disabled; check again or review diagnostics.",
                ));
                return;
            };
            let has_complete_asset = update_has_complete_asset(update, expected_channel);
            if channel != expected_channel || !has_complete_asset {
                *current_update.borrow_mut() = None;
                stage_button.set_sensitive(false);
                details.buffer().set_text("");
                status.set_text(&gettext(
                    "The update details are incomplete. Staging is disabled; check again or review diagnostics.",
                ));
                return;
            }
            let summary = format_available_update(update);
            *current_update.borrow_mut() = Some(update.clone());
            details.buffer().set_text(&summary);
            stage_button.set_sensitive(has_complete_asset);
            if has_complete_asset {
                if allow_automatic_staging && *saved_auto_download.borrow() {
                    let tag = update
                        .get("tag")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let expected_sha256 = update
                        .pointer("/asset/sha256")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let expected_size = update
                        .pointer("/asset/size_bytes")
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    status.set_text(&gettext(
                        "An update is available. Your saved automatic-download setting is enabled; Waypoint is staging and verifying the package.",
                    ));
                    start_app_update_request(
                        manager,
                        json!({
                            "type": "stage-app-update",
                            "expected_tag": tag,
                            "expected_sha256": expected_sha256,
                            "expected_size": expected_size,
                            "confirmed": true
                        }),
                        AppUpdateRequestKind::Stage,
                        Rc::clone(current_update),
                        Rc::clone(saved_auto_download),
                        check_button,
                        stage_button,
                        progress,
                        status,
                        details,
                    );
                } else if *saved_auto_download.borrow() {
                    status.set_text(&gettext(
                        "An update is available. Automatic staging is limited to startup checks; confirm to download from this manual check.",
                    ));
                } else {
                    status.set_text(&gettext(
                        "An update is available. Review its source, signature, and checksum before staging.",
                    ));
                }
            } else {
                status.set_text(&gettext(
                    "The update details are incomplete. Staging is disabled; check again or review diagnostics.",
                ));
            }
        }
        _ => {
            *current_update.borrow_mut() = None;
            stage_button.set_sensitive(false);
            details.buffer().set_text("");
            status.set_text(&gettext(
                "The update service returned an unrecognized response. Check again or review diagnostics.",
            ));
        }
    }
}

pub(crate) fn format_available_update(update: &Value) -> String {
    let unavailable = gettext("Unavailable");
    let unknown = gettext("Unknown");
    let tag = update
        .get("tag")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let version = update.get("version").and_then(Value::as_str).unwrap_or(tag);
    let channel = update
        .get("channel")
        .and_then(Value::as_str)
        .map(localized_update_channel)
        .unwrap_or_else(|| unavailable.clone());
    let published_at = update
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let source = update
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let asset = update.get("asset");
    let asset_name = asset
        .and_then(|asset| asset.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let download_url = asset
        .and_then(|asset| asset.get("download_url"))
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let size = asset
        .and_then(|asset| asset.get("size_bytes"))
        .and_then(Value::as_u64)
        .map(|size| format!("{size} B"))
        .unwrap_or_else(|| gettext("Unavailable"));
    let expected_sha256 = asset
        .and_then(|asset| asset.get("sha256"))
        .and_then(Value::as_str)
        .unwrap_or(&unavailable);
    let signature = asset
        .and_then(|asset| asset.get("signature_status"))
        .and_then(Value::as_str)
        .map(|status| match status {
            "unsigned" => gettext("Unsigned"),
            other => other.to_owned(),
        })
        .unwrap_or_else(|| unknown.clone());
    let release_notes = update
        .get("release_notes")
        .and_then(Value::as_str)
        .filter(|notes| !notes.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| gettext("No release notes were provided."));

    interpolate(
        gettext(
            "Version: {version}\nRelease tag: {tag}\nChannel: {channel}\nPublished: {published_at}\nSource: {source}\nPackage: {asset_name}\nDownload URL: {download_url}\nPackage size: {size}\nExpected SHA-256: {sha256}\nPublisher signature: {signature}\n\nRelease notes\n{release_notes}",
        ),
        &[
            ("version", version),
            ("tag", tag),
            ("channel", &channel),
            ("published_at", published_at),
            ("source", source),
            ("asset_name", asset_name),
            ("download_url", download_url),
            ("size", &size),
            ("sha256", expected_sha256),
            ("signature", &signature),
            ("release_notes", &release_notes),
        ],
    )
}

fn localized_update_channel(channel: &str) -> String {
    match channel {
        "stable" => gettext("Stable"),
        "nightly" => gettext("Nightly"),
        other => other.to_owned(),
    }
}

fn trusted_github_release_url(value: &str) -> bool {
    let Some(authority_and_path) = value.strip_prefix("https://") else {
        return false;
    };
    let Some((authority, path)) = authority_and_path.split_once('/') else {
        return false;
    };
    authority == "github.com"
        && !path.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_graphic() && !matches!(character, '\\' | '#'))
}

pub(crate) fn update_has_complete_asset(update: &Value, expected_channel: &str) -> bool {
    let tag = update.get("tag").and_then(Value::as_str);
    let source = update.get("source").and_then(Value::as_str);
    let channel = update.get("channel").and_then(Value::as_str);
    let version = update.get("version");
    let published_at = update.get("published_at").and_then(Value::as_str);
    let release_notes = update.get("release_notes").and_then(Value::as_str);
    let asset_name = update.pointer("/asset/name").and_then(Value::as_str);
    let download_url = update
        .pointer("/asset/download_url")
        .and_then(Value::as_str);
    let size_bytes = update.pointer("/asset/size_bytes").and_then(Value::as_u64);
    let sha256 = update.pointer("/asset/sha256").and_then(Value::as_str);
    let signature_status = update
        .pointer("/asset/signature_status")
        .and_then(Value::as_str);

    let version_matches_channel = match expected_channel {
        "stable" => version.and_then(Value::as_str).is_some_and(|version| {
            !version.trim().is_empty()
                && version.len() <= 64
                && !version.chars().any(char::is_control)
        }),
        "nightly" => version.is_some_and(Value::is_null),
        _ => false,
    };
    let tag_matches_channel = tag.is_some_and(|tag| {
        tag.len() <= 64
            && !tag.is_empty()
            && !tag.chars().any(char::is_control)
            && !tag.contains('/')
            && !tag.contains('\\')
            && match expected_channel {
                "stable" => tag.starts_with('v'),
                "nightly" => tag.starts_with("nightly-"),
                _ => false,
            }
    });

    tag_matches_channel
        && channel == Some(expected_channel)
        && version_matches_channel
        && source == Some("GitHub Releases")
        && published_at.is_some_and(|value| !value.trim().is_empty() && value.len() <= 128)
        && release_notes.is_some_and(|value| value.len() <= 512 * 1024)
        && asset_name == Some(current_update_asset_name())
        && download_url.is_some_and(trusted_github_release_url)
        && size_bytes.is_some_and(|size| (1..=2 * 1024 * 1024 * 1024).contains(&size))
        && sha256.is_some_and(|digest| {
            digest.len() == 64
                && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                && digest.bytes().all(|byte| !byte.is_ascii_uppercase())
        })
        && signature_status == Some("unsigned")
}
