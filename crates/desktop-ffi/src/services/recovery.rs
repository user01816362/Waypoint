use super::*;

pub(crate) fn dispatch_package_recovery(
    core: &CoreHandle,
    request_id: String,
    command: Command,
) -> Vec<u8> {
    let _operation_guard = match core.begin_package_import() {
        Ok(guard) => guard,
        Err(message) => return encode_operation_error(request_id, message),
    };

    let result = match command {
        Command::ListPackageRecovery => core
            .packages
            .pending_operation_summaries()
            .and_then(|operations| {
                serde_json::to_value(operations).map_err(waypoint_packages::PackageError::from)
            })
            .map_err(|error| error.to_string()),
        Command::PreviewPackageRecovery { operation_id } => core
            .packages
            .preview_pending_operation(&operation_id)
            .and_then(|preview| serde_json::to_value(preview).map_err(Into::into))
            .map_err(|error: waypoint_packages::PackageError| error.to_string()),
        Command::DiscardPackageRecovery {
            operation_id,
            confirmed,
        } => {
            if !confirmed {
                Err(
                    "review and confirm removal of the selected incomplete staging operation"
                        .to_owned(),
                )
            } else {
                match core.packages.preview_pending_operation(&operation_id) {
                    Ok(preview) if preview.kind == "interrupted-uninstall" => Err(
                        "an interrupted uninstall is preserved for restore and cannot be discarded here".to_owned(),
                    ),
                    Ok(preview) => core
                        .packages
                        .discard_pending_operation(&operation_id)
                        .map(|()| json!({"operation_id": operation_id, "discarded": true, "preview": preview}))
                        .map_err(|error| error.to_string()),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        Command::RestorePackageRecovery {
            operation_id,
            confirmed,
        } => {
            if !confirmed {
                Err("review and confirm restoration of the selected package operation".to_owned())
            } else {
                match core.packages.preview_pending_operation(&operation_id) {
                    Ok(preview) if preview.kind == "interrupted-uninstall" && preview.can_restore => core
                        .packages
                        .restore_pending_uninstall(&operation_id)
                        .map(|()| json!({"operation_id": operation_id, "restored": true, "preview": preview}))
                        .map_err(|error| error.to_string()),
                    Ok(_) => Err("the selected operation is not a verified, restorable uninstall".to_owned()),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        _ => Err("unsupported package recovery request".to_owned()),
    };

    match result {
        Ok(result) => {
            if let Ok(mut state) = core.state.lock() {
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
            }
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            if let Ok(mut state) = core.state.lock() {
                let _ = state.diagnostics.record(
                    LogLevel::Error,
                    LogComponent::Recovery,
                    "package_recovery_failed",
                    "A package-store recovery operation failed.",
                    Default::default(),
                );
            }
            encode_operation_error(request_id, message)
        }
    }
}
