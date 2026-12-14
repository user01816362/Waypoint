use super::*;

pub(crate) fn dispatch_local_package_review(
    core: &CoreHandle,
    request_id: String,
    archive_path: String,
) -> Vec<u8> {
    let (archive_path, file_name) = match validate_local_archive_path(&archive_path) {
        Ok(selection) => selection,
        Err(message) => return encode_operation_error(request_id, message),
    };
    let (profile_id, revision) = match core.state.lock() {
        Ok(state) => match state.current_mod_profile() {
            Ok((profile, revision)) => (profile.id, revision),
            Err(message) => return encode_operation_error(request_id, message),
        },
        Err(_) => {
            return encode_operation_error(
                request_id,
                "Waypoint manager state is unavailable".to_owned(),
            );
        }
    };
    let preview = match PackageStore::review_archive(&archive_path) {
        Ok(preview) => preview,
        Err(error) => return encode_operation_error(request_id, error.to_string()),
    };
    let now = now_unix_seconds();
    let review_id = format!(
        "review-{:x}-{:x}",
        now,
        NEXT_PACKAGE_REVIEW_ID.fetch_add(1, Ordering::Relaxed)
    );
    let suggestions = waypoint_packages::local_suggestions(&archive_path, &preview);
    let entries = match serde_json::to_value(&preview.entries) {
        Ok(entries) => entries,
        Err(_) => {
            return encode_operation_error(
                request_id,
                "package archive preview could not be encoded".to_owned(),
            );
        }
    };
    let result = match core.state.lock() {
        Ok(mut state) => {
            state
                .pending_package_reviews
                .retain(|_, review| review.expires_at_unix_seconds > now);
            if state.pending_package_reviews.len() >= MAX_PENDING_PACKAGE_REVIEWS {
                Err(
                    "too many package reviews are open; import one or review again later"
                        .to_owned(),
                )
            } else {
                state.pending_package_reviews.insert(
                    review_id.clone(),
                    PendingPackageReview {
                        profile_id: profile_id.clone(),
                        revision,
                        archive_path,
                        file_name: file_name.clone(),
                        archive_sha256: preview.archive_sha256.clone(),
                        archive_bytes: preview.archive_bytes,
                        uncompressed_bytes: preview.uncompressed_bytes,
                        expires_at_unix_seconds: now.saturating_add(PACKAGE_REVIEW_TTL_SECONDS),
                    },
                );
                Ok(json!({
                    "review_id": review_id,
                    "profile_id": profile_id,
                    "revision": revision,
                    "suggestions": suggestions,
                    "file_name": file_name,
                    "archive_sha256": preview.archive_sha256,
                    "archive_bytes": preview.archive_bytes,
                    "uncompressed_bytes": preview.uncompressed_bytes,
                    "entries": entries
                }))
            }
        }
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => encode_operation_error(request_id, message),
    }
}

pub(crate) fn dispatch_local_package_import(
    core: &CoreHandle,
    request_id: String,
    review_id: String,
    target: PackageTarget,
    confirmed: bool,
) -> Vec<u8> {
    let PackageTarget {
        profile_id,
        expected_revision,
        package_id,
        version,
    } = target;
    if !confirmed {
        return local_package_import_error(
            core,
            request_id,
            "confirm local package import before continuing".to_owned(),
        );
    }

    let _import_permit = match core.begin_package_import() {
        Ok(permit) => permit,
        Err(message) => return local_package_import_error(core, request_id, message),
    };

    let reservation = match core.state.lock() {
        Ok(mut state) => (|| {
            let now = now_unix_seconds();
            state
                .pending_package_reviews
                .retain(|_, review| review.expires_at_unix_seconds > now);
            validate_local_package_profile(&state, &profile_id, expected_revision, &package_id)?;
            state
                .pending_package_reviews
                .remove(&review_id)
                .filter(|review| review.profile_id == profile_id && review.revision == expected_revision)
                .ok_or_else(|| {
                    "local package review expired, was used or belongs to another profile revision; review it again".to_owned()
                })
        })(),
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    let pending = match reservation {
        Ok(pending) => pending,
        Err(message) => return local_package_import_error(core, request_id, message),
    };

    // Re-read and stage the user-selected archive without holding the shared
    // manager-state mutex. The digest checks bind this work to the reviewed ZIP.
    let preview = match PackageStore::review_archive(&pending.archive_path) {
        Ok(preview) => preview,
        Err(error) => {
            return local_package_import_error(core, request_id, error.to_string());
        }
    };
    if preview.archive_sha256 != pending.archive_sha256
        || preview.archive_bytes != pending.archive_bytes
        || preview.uncompressed_bytes != pending.uncompressed_bytes
    {
        return local_package_import_error(
            core,
            request_id,
            "archive changed after review or failed its content check".to_owned(),
        );
    }

    let staged = match core.packages.stage_archive(
        &pending.archive_path,
        &preview,
        package_id.clone(),
        version.clone(),
    ) {
        Ok(staged) => staged,
        Err(error) => {
            return local_package_import_error(core, request_id, error.to_string());
        }
    };

    let precommit_check = match core.state.lock() {
        Ok(state) => {
            validate_local_package_profile(&state, &profile_id, expected_revision, &package_id)
        }
        Err(_) => Err("Waypoint manager state is unavailable".to_owned()),
    };
    if let Err(message) = precommit_check {
        let message = match core.packages.discard_staged(staged) {
            Ok(()) => message,
            Err(cleanup_error) => format!(
                "{message}; uncommitted package staging could not be removed: {cleanup_error}"
            ),
        };
        return local_package_import_error(core, request_id, message);
    }

    // Commit performs a full staged/existing-tree verification and stays outside
    // CoreState. A final revision check below protects the profile write.
    let (commit, reused_existing) = match core.packages.commit_or_reuse(staged) {
        Ok(result) => result,
        Err(error) => {
            return local_package_import_error(core, request_id, error.to_string());
        }
    };

    let result = match core.state.lock() {
        Ok(mut state) => {
            let profile = validate_local_package_profile(
                &state,
                &profile_id,
                expected_revision,
                &package_id,
            );
            match profile {
                Err(message) => Err(format!(
                    "{message}; verified package data remains in Waypoint storage for reuse"
                )),
                Ok(mut profile) => {
                    let upsert_result = profile.upsert_mod(
                        package_id.clone(),
                        ModEntry {
                            version: version.clone(),
                            enabled: false,
                            source: PackageSource::Local {
                                sha256: pending.archive_sha256.clone(),
                                original_filename: pending.file_name,
                            },
                            dependencies: Vec::new(),
                            pinned_version: None,
                            ignored_version: None,
                        },
                    );
                    match upsert_result {
                        Err(error) => Err(format!(
                            "profile update failed: {error}; verified package data remains in Waypoint storage for reuse"
                        )),
                        Ok(()) => match state.profiles.save(profile, expected_revision) {
                            Ok(revision) => {
                                let _ = state.diagnostics.record(
                                    LogLevel::Info,
                                    LogComponent::Package,
                                    "local_package_imported",
                                    "Local package was imported into a profile.",
                                    Default::default(),
                                );
                                Ok(json!({
                                    "profile_id": profile_id,
                                    "revision": revision,
                                    "package_id": package_id,
                                    "version": version,
                                    "enabled": false,
                                    "source_sha256": pending.archive_sha256,
                                    "reused_existing": reused_existing,
                                    "cleanup_pending": commit.cleanup_pending
                                }))
                            }
                            Err(error) => {
                                let _ = state.diagnostics.record(
                                    LogLevel::Warning,
                                    LogComponent::Package,
                                    "local_package_profile_save_failed",
                                    "Profile save failed after package commit; package data was preserved in Waypoint storage.",
                                    Default::default(),
                                );
                                Err(format!(
                                    "profile save failed: {error}; verified package data remains in Waypoint storage for reuse"
                                ))
                            }
                        },
                    }
                }
            }
        }
        Err(_) => Err(
            "Waypoint manager state is unavailable; verified package data remains in Waypoint storage for reuse"
                .to_owned(),
        ),
    };

    match result {
        Ok(result) => encode_response(Response {
            schema_version: ABI_VERSION,
            request_id,
            success: true,
            result: Some(result),
            error: None,
        }),
        Err(message) => local_package_import_error(core, request_id, message),
    }
}

fn validate_local_package_profile(
    state: &CoreState,
    profile_id: &ProfileId,
    expected_revision: u64,
    package_id: &PackageId,
) -> Result<Profile, String> {
    let profile = state.profile_for_update(profile_id, expected_revision)?;
    if profile.mods.contains_key(package_id) {
        return Err("this package ID is already present in the selected profile".to_owned());
    }
    Ok(profile)
}

fn local_package_import_error(core: &CoreHandle, request_id: String, message: String) -> Vec<u8> {
    if let Ok(mut state) = core.state.lock() {
        let _ = state.diagnostics.record(
            LogLevel::Error,
            LogComponent::Package,
            "local_package_import_failed",
            "Local package import failed.",
            Default::default(),
        );
    }
    encode_operation_error(request_id, message)
}
