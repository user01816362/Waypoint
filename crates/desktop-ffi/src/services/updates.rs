use super::*;

pub(crate) fn dispatch_app_update(
    core: &CoreHandle,
    request_id: String,
    command: Command,
) -> Vec<u8> {
    let (settings, data_root) = match core.state.lock() {
        Ok(state) => match state.settings.load() {
            Ok(settings) => (settings, state.root.clone()),
            Err(error) => {
                return encode_update_error(request_id, error.to_string());
            }
        },
        Err(_) => {
            return encode_update_error(request_id, "Waypoint manager state is unavailable".into());
        }
    };

    let outcome = match command {
        Command::CheckAppUpdate => check_app_update(&settings),
        Command::StageAppUpdate {
            expected_tag,
            expected_sha256,
            expected_size,
            confirmed,
        } => stage_app_update(
            &core.transfers,
            &settings,
            &data_root,
            &expected_tag,
            &expected_sha256,
            expected_size,
            confirmed,
        ),
        _ => Err("unsupported app update request".to_owned()),
    };

    match outcome {
        Ok((result, event_code, fields)) => {
            record_update_event(core, LogLevel::Info, event_code, fields);
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            record_update_event(
                core,
                LogLevel::Error,
                "app_update_operation_failed",
                BTreeMap::new(),
            );
            encode_update_error(request_id, message)
        }
    }
}

fn check_app_update(
    settings: &UserSettings,
) -> Result<(Value, &'static str, BTreeMap<String, String>), String> {
    let platform_target = current_update_platform_target()?;
    let nightly_run = current_nightly_run();
    if settings.update_channel == waypoint_settings::UpdateChannel::Nightly && nightly_run.is_none()
    {
        return Err("this build has no nightly sequence number for update comparison".to_owned());
    }
    let checker = UpdateChecker::new().map_err(|error| error.to_string())?;
    let update = checker
        .check(
            settings.update_channel,
            env!("CARGO_PKG_VERSION"),
            nightly_run,
            platform_target,
        )
        .map_err(|error| error.to_string())?;
    let fields = update
        .as_ref()
        .map(|update| BTreeMap::from([("tag".to_owned(), update.tag.clone())]))
        .unwrap_or_default();
    let result = match update {
        Some(update) => json!({
            "status": "update-available",
            "update": available_update_json(&update)
        }),
        None => json!({
            "status": "up-to-date",
            "channel": settings.update_channel
        }),
    };
    Ok((result, "app_update_checked", fields))
}

fn stage_app_update(
    transfers: &transfers::Transfers,
    settings: &UserSettings,
    data_root: &Path,
    expected_tag: &str,
    expected_sha256: &str,
    expected_size: u64,
    confirmed: bool,
) -> Result<(Value, &'static str, BTreeMap<String, String>), String> {
    if !confirmed {
        return Err("confirm downloading the selected Waypoint update".to_owned());
    }
    if expected_tag.trim().is_empty() || expected_tag.len() > 64 {
        return Err("selected update tag is invalid; check for updates again".to_owned());
    }
    waypoint_domain::validate_sha256(expected_sha256)
        .map_err(|_| "selected update checksum is invalid; check for updates again".to_owned())?;
    if expected_size == 0 || expected_size > waypoint_updates::MAX_UPDATE_ASSET_BYTES {
        return Err("selected update size is invalid; check for updates again".to_owned());
    }
    let platform_target = current_update_platform_target()?;
    let nightly_run = current_nightly_run();
    if settings.update_channel == waypoint_settings::UpdateChannel::Nightly && nightly_run.is_none()
    {
        return Err("this build has no nightly sequence number for update comparison".to_owned());
    }
    let checker = UpdateChecker::new().map_err(|error| error.to_string())?;
    let update = checker
        .check(
            settings.update_channel,
            env!("CARGO_PKG_VERSION"),
            nightly_run,
            platform_target,
        )
        .map_err(|error| error.to_string())?
        .filter(|update| update.tag == expected_tag)
        .ok_or_else(|| "selected update is no longer the latest; check again".to_owned())?;
    if update.asset.sha256 != expected_sha256 || update.asset.size_bytes != expected_size {
        return Err(
            "the selected update asset changed after the check; check for updates again".to_owned(),
        );
    }
    let transfer = transfers.begin("manager", expected_size)?;
    let staged = checker
        .stage_download_with_progress(
            &update,
            data_root.join("updates"),
            platform_target,
            |bytes| transfer.advance(bytes),
            || transfer.finish(),
        )
        .map_err(|error| error.to_string())?;
    let mut fields = BTreeMap::new();
    fields.insert("tag".to_owned(), staged.tag.clone());
    fields.insert("sha256".to_owned(), staged.sha256.clone());
    Ok((staged_update_json(&staged), "app_update_staged", fields))
}

fn available_update_json(update: &AvailableUpdate) -> Value {
    json!({
        "tag": update.tag,
        "version": update.version.as_ref().map(ToString::to_string),
        "channel": update.channel,
        "release_notes": update.release_notes,
        "published_at": update.published_at,
        "source": "GitHub Releases",
        "asset": {
            "name": update.asset.name,
            "download_url": update.asset.download_url.as_str(),
            "size_bytes": update.asset.size_bytes,
            "sha256": update.asset.sha256,
            "signature_status": "unsigned"
        }
    })
}

pub(crate) fn staged_update_json(update: &StagedUpdate) -> Value {
    json!({
        "tag": update.tag,
        "platform_target": update.platform_target,
        "path": update.path.to_string_lossy(),
        "size_bytes": update.size_bytes,
        "sha256": update.sha256,
        "integrity_status": "sha256-verified",
        "signature_status": "unsigned"
    })
}

fn record_update_event(
    core: &CoreHandle,
    level: LogLevel,
    code: &str,
    fields: BTreeMap<String, String>,
) {
    if let Ok(mut state) = core.state.lock() {
        let _ = state.diagnostics.record(
            level,
            LogComponent::Update,
            code,
            "Waypoint app update operation completed.",
            fields,
        );
    }
}

fn encode_update_error(request_id: String, message: String) -> Vec<u8> {
    encode_response(Response {
        schema_version: ABI_VERSION,
        request_id,
        success: false,
        result: None,
        error: Some(FfiError {
            code: "operation_failed",
            message,
        }),
    })
}

pub(crate) fn current_update_platform_target() -> Result<&'static str, String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return Ok("windows-x86_64");
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return Ok("macos-arm64");
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        return Ok("linux-x86_64");
    }
    #[allow(unreachable_code)]
    Err("app updates are not published for this platform and architecture".to_owned())
}

fn current_nightly_run() -> Option<u64> {
    option_env!("WAYPOINT_BUILD_RUN_NUMBER")
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse().ok())
}
