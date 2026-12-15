use super::*;

pub(super) fn find_compatible_artifact(release: &Value) -> Option<&Value> {
    let artifacts = release.get("artifacts")?.as_array()?;
    let arch = crate::current_platform_arch();
    artifacts
        .iter()
        .find(|artifact| {
            artifact.get("operating_system").and_then(Value::as_str) == Some("linux")
                && artifact.get("architecture").and_then(Value::as_str) == Some(arch)
                && artifact_is_usable(artifact)
        })
        .or_else(|| {
            artifacts.iter().find(|artifact| {
                let os = artifact.get("operating_system").and_then(Value::as_str);
                let art_arch = artifact.get("architecture").and_then(Value::as_str);
                matches!(os, Some("linux" | "any"))
                    && (art_arch == Some("any") || art_arch == Some(arch))
                    && artifact_is_usable(artifact)
            })
        })
}

pub(super) fn artifact_is_usable(artifact: &Value) -> bool {
    let checksum_status = artifact
        .get("checksum_status")
        .and_then(Value::as_str)
        .unwrap_or("declared");
    let size_ok = artifact
        .get("size_bytes")
        .and_then(Value::as_u64)
        .is_some_and(|size| size > 0 || checksum_status == "computed-on-download");
    let sha_ok = match artifact.get("sha256") {
        Some(Value::String(digest)) => is_lowercase_sha256(digest),
        Some(Value::Null) | None => checksum_status == "computed-on-download",
        _ => false,
    };
    size_ok && sha_ok
}

pub(super) fn artifact_checksum_display(artifact: &Value) -> String {
    if let Some(digest) = artifact
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        return digest.to_owned();
    }
    if artifact.get("checksum_status").and_then(Value::as_str) == Some("computed-on-download") {
        gettext("Computed on download")
    } else {
        gettext("Unknown")
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn install_catalog_release(
    manager: ManagerClient,
    parent: ApplicationWindow,
    button: Button,
    status: Label,
    browse_status: Label,
    catalog_id: String,
    package_id: String,
    version: String,
    downloads: crate::DownloadNotifier,
    on_installed_changed: Rc<dyn Fn()>,
) {
    let manager_for_profiles = manager.clone();
    let status_for_profiles = status.clone();
    let button_for_profiles = button.clone();
    start_catalog_request(
        manager_for_profiles,
        json!({"type": "list-profiles"}),
        Some(button_for_profiles),
        status_for_profiles.clone(),
        gettext("Checking the active preset…"),
        move |profile_list| {
            let Some(profiles) = profile_list.as_array() else {
                status_for_profiles
                    .set_text(&gettext("Manager returned an invalid preset list."));
                return;
            };
            let Some(profile) = profiles
                .iter()
                .find(|profile| profile.get("is_current").and_then(Value::as_bool) == Some(true))
            else {
                status_for_profiles.set_text(&gettext(
                    "Create or select a preset before adding catalog packages.",
                ));
                return;
            };
            let (Some(profile_id), Some(profile_name), Some(profile_revision)) = (
                profile.get("id").and_then(Value::as_str),
                profile.get("name").and_then(Value::as_str),
                profile.get("revision").and_then(Value::as_u64),
            ) else {
                status_for_profiles
                    .set_text(&gettext("Manager returned an invalid active preset."));
                return;
            };
            if profile_id.is_empty() || profile_name.is_empty() {
                status_for_profiles
                    .set_text(&gettext("Manager returned an invalid active preset."));
                return;
            }
            let profile_id = profile_id.to_owned();
            let profile_name = profile_name.to_owned();
            let manager_for_preview = manager.clone();
            let status_for_preview = status_for_profiles.clone();
            let button_for_preview = button.clone();
            start_catalog_request(
                manager_for_preview,
                json!({
                    "type": "preview-catalog-package-install",
                    "catalog_id": catalog_id,
                    "package_id": package_id,
                    "version": version,
                    "profile_id": profile_id,
                    "expected_revision": profile_revision
                }),
                Some(button_for_preview),
                status_for_preview.clone(),
                gettext("Resolving the exact dependency plan for this preset…"),
                move |preview| {
                    let Some(plan_sha256) = preview.get("plan_sha256").and_then(Value::as_str)
                    else {
                        status_for_preview
                            .set_text(&gettext("The manager returned an invalid package plan."));
                        return;
                    };
                    let Some(plan_packages) =
                        preview.get("plan_packages").and_then(Value::as_array)
                    else {
                        status_for_preview
                            .set_text(&gettext("The manager returned an invalid package plan."));
                        return;
                    };
                    let valid_plan = preview.get("catalog_id").and_then(Value::as_str)
                        == Some(catalog_id.as_str())
                        && preview.get("package_id").and_then(Value::as_str)
                            == Some(package_id.as_str())
                        && preview.get("version").and_then(Value::as_str)
                            == Some(version.as_str())
                        && preview.get("profile_id").and_then(Value::as_str)
                            == Some(profile_id.as_str())
                        && preview.get("revision").and_then(Value::as_u64)
                            == Some(profile_revision)
                        && preview.get("game_files_modified").and_then(Value::as_bool)
                            == Some(false)
                        && is_lowercase_sha256(plan_sha256)
                        && !plan_packages.is_empty()
                        && plan_packages.len() <= 256
                        && plan_packages.iter().all(|package| {
                            package
                                .get("package_id")
                                .and_then(Value::as_str)
                                .is_some_and(|value| !value.is_empty())
                                && package
                                    .get("version")
                                    .and_then(Value::as_str)
                                    .is_some_and(|value| !value.is_empty())
                                && package
                                    .get("catalog_id")
                                    .and_then(Value::as_str)
                                    .is_some_and(|value| !value.is_empty())
                                && package
                                    .get("action")
                                    .and_then(Value::as_str)
                                    .is_some_and(|value| matches!(value, "add" | "update" | "keep"))
                                && package.get("enabled").and_then(Value::as_bool).is_some()
                                && package
                                    .pointer("/artifact/filename")
                                    .and_then(Value::as_str)
                                    .is_some_and(|value| !value.is_empty())
                                && package.get("artifact").is_some_and(artifact_is_usable)
                        });
                    if !valid_plan {
                        status_for_preview.set_text(&gettext(
                            "The exact package plan is invalid or too large to review.",
                        ));
                        return;
                    }
                    let mut root_artifact = None;
                    let packages_summary = plan_packages
                        .iter()
                        .map(|package| {
                            let id = package
                                .get("package_id")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let pkg_ver = package
                                .get("version")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let action = match package
                                .get("action")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                            {
                                "add" => gettext("Add"),
                                "update" => gettext("Update"),
                                "keep" => gettext("Keep"),
                                _ => gettext("Unknown action"),
                            };
                            let previous = package
                                .get("previous_version")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let dependencies = package
                                .get("dependencies")
                                .and_then(Value::as_array)
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                })
                                .unwrap_or_default();
                            let artifact_val = package.get("artifact");
                            let filename = artifact_val
                                .and_then(|art| art.get("filename"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let size = artifact_val
                                .and_then(|art| art.get("size_bytes"))
                                .and_then(Value::as_u64)
                                .unwrap_or_default();
                            let size_label = format_bytes(size);
                            let checksum = artifact_val
                                .map(artifact_checksum_display)
                                .unwrap_or_else(|| gettext("Unknown"));
                            if id == package_id {
                                root_artifact = Some((
                                    pkg_ver.to_owned(),
                                    filename.to_owned(),
                                    size_label.clone(),
                                    checksum.clone(),
                                ));
                            }
                            let enabled_str = if package
                                .get("enabled")
                                .and_then(Value::as_bool)
                                == Some(true)
                            {
                                gettext("Yes")
                            } else {
                                gettext("No")
                            };
                            interpolate(
                                gettext(
                                    "• {package} {version} · {action} · previous: {previous} · enabled after install: {enabled}\n  Dependencies: {dependencies}\n  Artifact: {filename} · {size} · SHA-256: {sha}",
                                ),
                                &[
                                    ("package", id),
                                    ("version", pkg_ver),
                                    ("action", &action),
                                    ("previous", if previous.is_empty() { "—" } else { previous }),
                                    ("enabled", &enabled_str),
                                    ("dependencies", &dependencies),
                                    ("filename", filename),
                                    ("size", &size_label),
                                    ("sha", &checksum),
                                ],
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let Some((_, root_filename, root_size, root_checksum)) =
                        root_artifact.filter(|(root_version, _, _, _)| root_version == &version)
                    else {
                        status_for_preview.set_text(&gettext(
                            "The exact package plan is invalid or too large to review.",
                        ));
                        return;
                    };
                    let detail = interpolate(
                        gettext(
                            "Catalog: {catalog}\nPreset: {profile} · revision {revision}\nExact dependency plan:\n{packages}\nSelected release artifact: {filename} · {size} · SHA-256 {sha256}\nReviewed plan SHA-256: {plan_sha256}\n\nWaypoint verifies each archive and keeps it in its private package store. No game files are changed until you deploy.",
                        ),
                        &[
                            ("catalog", &catalog_id),
                            ("profile", &profile_name),
                            ("revision", &profile_revision.to_string()),
                            ("packages", &packages_summary),
                            ("filename", &root_filename),
                            ("size", &root_size),
                            ("sha256", &root_checksum),
                            ("plan_sha256", plan_sha256),
                        ],
                    );
                    let manager_for_download = manager.clone();
                    let status_for_download = status_for_preview.clone();
                    let browse_status_for_done = browse_status.clone();
                    let button_for_download = button.clone();
                    let expected_plan_sha256 = plan_sha256.to_owned();
                    let on_installed_changed = Rc::clone(&on_installed_changed);
                    let downloads_for_confirm = downloads.clone();
                    confirm_action(
                        &parent,
                        &gettext("Review catalog package download"),
                        &detail,
                        &gettext("Install to preset"),
                        move || {
                            downloads_for_confirm.notify();
                            let manager_for_refresh = manager_for_download.clone();
                            let status_for_refresh = status_for_download.clone();
                            let profile_for_refresh = profile_id.clone();
                            let on_installed_changed = Rc::clone(&on_installed_changed);
                            start_catalog_request(
                                manager_for_download,
                                json!({
                                    "type": "download-catalog-package",
                                    "catalog_id": catalog_id,
                                    "package_id": package_id,
                                    "version": version,
                                    "profile_id": profile_id,
                                    "expected_revision": profile_revision,
                                    "expected_plan_sha256": expected_plan_sha256,
                                    "confirmed": true
                                }),
                                Some(button_for_download),
                                status_for_download.clone(),
                                gettext("Downloading and verifying package artifacts…"),
                                move |result| {
                                    if result.get("profile_id").and_then(Value::as_str)
                                        != Some(profile_for_refresh.as_str())
                                        || result.get("root_package_id").and_then(Value::as_str)
                                            != Some(package_id.as_str())
                                        || result.get("root_version").and_then(Value::as_str)
                                            != Some(version.as_str())
                                        || result.get("revision").and_then(Value::as_u64).is_none()
                                        || result
                                            .get("package_count")
                                            .and_then(Value::as_u64)
                                            .is_none()
                                        || result
                                            .get("downloaded_count")
                                            .and_then(Value::as_u64)
                                            .is_none()
                                        || result
                                            .get("reused_count")
                                            .and_then(Value::as_u64)
                                            .is_none()
                                        || result
                                            .get("game_files_modified")
                                            .and_then(Value::as_bool)
                                            != Some(false)
                                    {
                                        status_for_refresh.set_text(&gettext(
                                            "Manager returned an invalid catalog download result.",
                                        ));
                                        return;
                                    }
                                    let package_count = result
                                        .get("package_count")
                                        .and_then(Value::as_u64)
                                        .unwrap_or_default();
                                    let downloaded_count = result
                                        .get("downloaded_count")
                                        .and_then(Value::as_u64)
                                        .unwrap_or_default();
                                    let reused_count = result
                                        .get("reused_count")
                                        .and_then(Value::as_u64)
                                        .unwrap_or_default();
                                    let revision = result
                                        .get("revision")
                                        .and_then(Value::as_u64)
                                        .unwrap_or_default();
                                    start_catalog_request(
                                        manager_for_refresh,
                                        json!({
                                            "type": "list-profile-mods",
                                            "profile_id": profile_for_refresh
                                        }),
                                        None,
                                        status_for_refresh.clone(),
                                        gettext("Refreshing preset package state…"),
                                        move |profile_state| {
                                            let valid = profile_state
                                                .get("profile_id")
                                                .and_then(Value::as_str)
                                                == Some(profile_for_refresh.as_str())
                                                && profile_state
                                                    .get("revision")
                                                    .and_then(Value::as_u64)
                                                    == Some(revision)
                                                && profile_state
                                                    .get("mods")
                                                    .and_then(Value::as_array)
                                                    .is_some_and(|mods| mods.len() <= 50_000);
                                            if !valid {
                                                status_for_refresh.set_text(&gettext(
                                                    "Packages were staged, but the refreshed preset response was invalid.",
                                                ));
                                                return;
                                            }
                                            on_installed_changed();
                                            let msg = interpolate(
                                                gettext(
                                                    "Verified {packages} package entries ({downloaded} downloaded, {reused} reused) in preset revision {revision}.",
                                                ),
                                                &[
                                                    ("packages", &package_count.to_string()),
                                                    ("downloaded", &downloaded_count.to_string()),
                                                    ("reused", &reused_count.to_string()),
                                                    ("revision", &revision.to_string()),
                                                ],
                                            );
                                            status_for_refresh.set_text(&msg);
                                            browse_status_for_done.set_text(&msg);
                                        },
                                    );
                                },
                            );
                        },
                    );
                },
            );
        },
    );
}
