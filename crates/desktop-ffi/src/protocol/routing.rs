use super::*;

pub(crate) fn dispatch_core(core: &CoreHandle, bytes: &[u8]) -> Vec<u8> {
    let parsed = serde_json::from_slice::<Request>(bytes);
    let request = match parsed {
        Ok(request) => request,
        Err(_) => return error_json("invalid_request", "request JSON is invalid"),
    };
    if request.schema_version != ABI_VERSION
        || request.request_id.is_empty()
        || request.request_id.len() > 128
        || request.request_id.chars().any(char::is_control)
    {
        return encode_response(Response {
            schema_version: ABI_VERSION,
            request_id: request.request_id,
            success: false,
            result: None,
            error: Some(FfiError {
                code: "unsupported_request",
                message: "request version or ID is not supported".to_owned(),
            }),
        });
    }
    let Request {
        request_id,
        command,
        ..
    } = request;
    if matches!(
        &command,
        Command::ListDownloads
            | Command::CancelDownload { .. }
            | Command::ExportProfileBundle { .. }
            | Command::PreviewProfileBundle { .. }
            | Command::ImportProfileBundle { .. }
            | Command::ListStagedUpdates
            | Command::RecoverStagedUpdate { .. }
    ) {
        return match portable::run(core, command) {
            Ok(result) => encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            }),
            Err(message) => encode_operation_error(request_id, message),
        };
    }
    if let Command::GetCatalogPackage {
        catalog_id,
        package_id,
    } = &command
    {
        let snapshot = match core.state.lock() {
            Ok(state) => {
                state
                    .catalogs
                    .package_detail_snapshot(catalog_id, package_id, now_unix_seconds())
            }
            Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
        };
        let result = snapshot.and_then(CatalogPackageDetailSnapshot::finish);
        let response = match result {
            Ok(result) => Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            },
            Err(message) => Response {
                schema_version: ABI_VERSION,
                request_id,
                success: false,
                result: None,
                error: Some(FfiError {
                    code: "operation_failed",
                    message,
                }),
            },
        };
        return encode_response(response);
    }
    if matches!(
        &command,
        Command::CheckAppUpdate | Command::StageAppUpdate { .. }
    ) {
        return dispatch_app_update(core, request_id, command);
    }
    if matches!(
        &command,
        Command::ListPackageRecovery
            | Command::PreviewPackageRecovery { .. }
            | Command::DiscardPackageRecovery { .. }
            | Command::RestorePackageRecovery { .. }
    ) {
        return dispatch_package_recovery(core, request_id, command);
    }
    if let Command::RefreshCatalog { id } = &command {
        return dispatch_catalog_refresh(core, request_id, id.clone());
    }
    if let Command::DownloadCatalogPackage {
        catalog_id,
        package_id,
        version,
        profile_id,
        expected_revision,
        expected_plan_sha256,
        confirmed,
    } = &command
    {
        return dispatch_catalog_package_download(
            core,
            request_id,
            catalog_id.clone(),
            PackageTarget {
                package_id: package_id.clone(),
                version: version.clone(),
                profile_id: profile_id.clone(),
                expected_revision: *expected_revision,
            },
            expected_plan_sha256.clone(),
            *confirmed,
        );
    }
    if let Command::ReviewLocalPackage { archive_path } = &command {
        return dispatch_local_package_review(core, request_id, archive_path.clone());
    }
    let command = match command {
        Command::ImportLocalPackage {
            review_id,
            profile_id,
            expected_revision,
            package_id,
            version,
            confirmed,
        } => {
            return dispatch_local_package_import(
                core,
                request_id,
                review_id,
                PackageTarget {
                    profile_id,
                    expected_revision,
                    package_id,
                    version,
                },
                confirmed,
            );
        }
        command => command,
    };

    let activity = command.activity_metadata();
    let response = match core.state.lock() {
        Ok(mut state) => match state.dispatch(command) {
            Ok(result) => {
                if let Some((component, code, message)) = activity {
                    let _ = state.diagnostics.record(
                        LogLevel::Info,
                        component,
                        code,
                        message,
                        Default::default(),
                    );
                }
                Response {
                    schema_version: ABI_VERSION,
                    request_id,
                    success: true,
                    result: Some(result),
                    error: None,
                }
            }
            Err(message) => {
                let _ = state.diagnostics.record(
                    LogLevel::Error,
                    LogComponent::Manager,
                    "manager_request_failed",
                    "The manager operation failed.",
                    Default::default(),
                );
                Response {
                    schema_version: ABI_VERSION,
                    request_id,
                    success: false,
                    result: None,
                    error: Some(FfiError {
                        code: "operation_failed",
                        message,
                    }),
                }
            }
        },
        Err(_) => Response {
            schema_version: ABI_VERSION,
            request_id,
            success: false,
            result: None,
            error: Some(FfiError {
                code: "manager_busy",
                message: "Waypoint manager state is unavailable".to_owned(),
            }),
        },
    };
    encode_response(response)
}
