use super::*;

pub(crate) fn dispatch_package_recovery(
    core: &CoreHandle,
    request_id: String,
    command: Command,
) -> Vec<u8> {
    let _operation_guard = core.begin_package_import();

    let result = match command {
        Command::ListPackageRecovery => list_pending_recovery_summaries(core),
        Command::PreviewPackageRecovery { operation_id } => {
            preview_package_recovery(core, &operation_id)
        }
        Command::DiscardPackageRecovery {
            operation_id,
            confirmed,
        } => {
            if core.is_active_staging(&operation_id) {
                Err("package operation is still in progress".to_owned())
            } else if !confirmed {
                Err(
                    "review and confirm removal of the selected incomplete staging operation"
                        .to_owned(),
                )
            } else {
                match core.packages.preview_pending_operation(&operation_id) {
                    Ok(preview) if preview.kind == "interrupted-uninstall" => Err(
                        "an interrupted uninstall is preserved for restore and cannot be discarded here"
                            .to_owned(),
                    ),
                    Ok(preview) => core
                        .packages
                        .discard_pending_operation(&operation_id)
                        .map(|()| {
                            json!({
                                "operation_id": operation_id,
                                "discarded": true,
                                "preview": preview
                            })
                        })
                        .map_err(|error| error.to_string()),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        Command::RestorePackageRecovery {
            operation_id,
            confirmed,
        } => {
            if core.is_active_staging(&operation_id) {
                Err("package operation is still in progress".to_owned())
            } else if !confirmed {
                Err("review and confirm restoration of the selected package operation".to_owned())
            } else {
                match core.packages.preview_pending_operation(&operation_id) {
                    Ok(preview)
                        if preview.kind == "interrupted-uninstall" && preview.can_restore =>
                    {
                        core.packages
                            .restore_pending_uninstall(&operation_id)
                            .map(|()| {
                                json!({
                                    "operation_id": operation_id,
                                    "restored": true,
                                    "preview": preview
                                })
                            })
                            .map_err(|error| error.to_string())
                    }
                    Ok(_) => Err(
                        "the selected operation is not a verified, restorable uninstall".to_owned(),
                    ),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        _ => Err("unsupported package recovery request".to_owned()),
    };

    match result {
        Ok(result) => {
            let mut state = core.lock_state();
            let activity = match &result {
                Value::Array(_) => None,
                Value::Object(object)
                    if object.get("restored").and_then(Value::as_bool) == Some(true) =>
                {
                    Some((
                        "package_uninstall_restored",
                        "An interrupted package removal was restored.",
                    ))
                }
                Value::Object(object)
                    if object.get("discarded").and_then(Value::as_bool) == Some(true) =>
                {
                    Some((
                        "package_staging_discarded",
                        "Reviewed incomplete package staging was discarded.",
                    ))
                }
                _ => None,
            };
            if let Some((code, message)) = activity {
                let _ = state.diagnostics.record(
                    LogLevel::Info,
                    LogComponent::Recovery,
                    code,
                    message,
                    Default::default(),
                );
            }
            drop(state);
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            let mut state = core.lock_state();
            let _ = state.diagnostics.record(
                LogLevel::Error,
                LogComponent::Recovery,
                "package_recovery_failed",
                "A package-store recovery operation failed.",
                Default::default(),
            );
            drop(state);
            encode_operation_error(request_id, message)
        }
    }
}

fn list_pending_recovery_summaries(core: &CoreHandle) -> Result<Value, String> {
    let active_before = core.active_staging_snapshot();
    let operation_ids = core
        .packages
        .pending_operations()
        .map_err(|error| error.to_string())?;
    let active_after = core.active_staging_snapshot();
    let mut summaries = Vec::new();
    for operation_id in operation_ids {
        if active_before.contains(&operation_id) || active_after.contains(&operation_id) {
            continue;
        }
        let summary = core
            .packages
            .pending_operation_summary(&operation_id)
            .map_err(|error| error.to_string())?;
        if let Some(summary) = summary.filter(|_| !core.is_active_staging(&operation_id)) {
            summaries.push(summary);
        }
    }
    serde_json::to_value(summaries).map_err(|error| error.to_string())
}

fn preview_package_recovery(core: &CoreHandle, operation_id: &str) -> Result<Value, String> {
    if core.is_active_staging(operation_id) {
        return Err("package operation is still in progress".to_owned());
    }
    let preview = core
        .packages
        .preview_pending_operation(operation_id)
        .map_err(|error| error.to_string())?;
    serde_json::to_value(preview).map_err(|error| error.to_string())
}
