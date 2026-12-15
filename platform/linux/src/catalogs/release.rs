use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn append_catalog_release_action(
    manager: &ManagerClient,
    parent: &ApplicationWindow,
    actions: &GtkBox,
    status: &Label,
    catalog_id: &str,
    package_id: &str,
    package_name: &str,
    release: &Value,
    generation_state: Rc<Cell<u64>>,
    expected_generation: u64,
    on_installed_changed: Rc<dyn Fn()>,
) -> bool {
    let Some(version) = release.get("version").and_then(Value::as_str) else {
        return false;
    };
    let Some(artifact) = release
        .get("artifacts")
        .and_then(Value::as_array)
        .and_then(|artifacts| {
            artifacts.iter().find(|artifact| {
                artifact.get("operating_system").and_then(Value::as_str) == Some("linux")
                    && artifact.get("architecture").and_then(Value::as_str)
                        == Some(crate::current_platform_arch())
            })
        })
    else {
        return false;
    };
    let Some(_size_bytes) = artifact
        .get("size_bytes")
        .and_then(Value::as_u64)
        .filter(|size| *size > 0)
    else {
        return false;
    };
    let Some(_sha256) = artifact
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|digest| {
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
    else {
        return false;
    };

    let button = Button::with_label(&interpolate(
        gettext("Download {name} {version} to profile"),
        &[("name", package_name), ("version", version)],
    ));
    button.set_halign(gtk::Align::Start);
    button.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Download {name} {version} and add it to a profile"),
        &[("name", package_name), ("version", version)],
    ))]);
    actions.append(&button);

    let manager = manager.clone();
    let parent = parent.clone();
    let status = status.clone();
    let catalog_id = catalog_id.to_owned();
    let package_id = package_id.to_owned();
    let version = version.to_owned();
    button.connect_clicked(move |button| {
        if generation_state.get() != expected_generation {
            return;
        }
        let status = status.clone();
        let manager = manager.clone();
        let catalog_id = catalog_id.clone();
        let package_id = package_id.clone();
        let version = version.clone();
        let parent = parent.clone();
        let download_button = button.clone();
        let generation_for_profile_request = Rc::clone(&generation_state);
        let generation_for_profile_result = Rc::clone(&generation_state);
        let on_installed_changed = Rc::clone(&on_installed_changed);
        start_catalog_request_if_current(
            manager.clone(),
            json!({"type":"list-profiles"}),
            Some(download_button.clone()),
            status.clone(),
            gettext("Checking the active profile…"),
            None,
            move || generation_for_profile_request.get() == expected_generation,
            move |profile_list| {
                let Some(profiles) = profile_list.as_array() else {
                    status.set_text(&gettext("Manager returned an invalid profile list."));
                    return;
                };
                let Some(profile) = profiles.iter().find(|profile| {
                    profile.get("is_current").and_then(Value::as_bool) == Some(true)
                }) else {
                    status.set_text(&gettext("Create or select a profile before adding catalog packages."));
                    return;
                };
                let (Some(profile_id), Some(profile_name), Some(profile_revision)) = (
                    profile.get("id").and_then(Value::as_str),
                    profile.get("name").and_then(Value::as_str),
                    profile.get("revision").and_then(Value::as_u64),
                ) else {
                    status.set_text(&gettext("Manager returned an invalid active profile."));
                    return;
                };
                if profile_id.is_empty() || profile_name.is_empty() {
                    status.set_text(&gettext("Manager returned an invalid active profile."));
                    return;
                }
                let profile_id = profile_id.to_owned();
                let profile_name = profile_name.to_owned();
                let manager_for_preview = manager.clone();
                let status_for_preview = status.clone();
                let button_for_preview = download_button.clone();
                let generation_for_preview_request = Rc::clone(&generation_for_profile_result);
                let generation_for_preview_result = Rc::clone(&generation_for_profile_result);
                start_catalog_request_if_current(
                    manager_for_preview,
                    json!({
                        "type":"preview-catalog-package-install",
                        "catalog_id":catalog_id.clone(),
                        "package_id":package_id.clone(),
                        "version":version.clone(),
                        "profile_id":profile_id.clone(),
                        "expected_revision":profile_revision
                    }),
                    Some(button_for_preview),
                    status_for_preview.clone(),
                    gettext("Resolving the exact dependency plan for this profile…"),
                    None,
                    move || generation_for_preview_request.get() == expected_generation,
                    move |preview| {
                        let Some(plan_sha256) = preview.get("plan_sha256").and_then(Value::as_str) else {
                            status_for_preview.set_text(&gettext("The manager returned an invalid package plan."));
                            return;
                        };
                        let Some(plan_packages) = preview.get("plan_packages").and_then(Value::as_array) else {
                            status_for_preview.set_text(&gettext("The manager returned an invalid package plan."));
                            return;
                        };
                        let valid_plan = preview.get("catalog_id").and_then(Value::as_str) == Some(catalog_id.as_str())
                            && preview.get("package_id").and_then(Value::as_str) == Some(package_id.as_str())
                            && preview.get("version").and_then(Value::as_str) == Some(version.as_str())
                            && preview.get("profile_id").and_then(Value::as_str) == Some(profile_id.as_str())
                            && preview.get("revision").and_then(Value::as_u64) == Some(profile_revision)
                            && preview.get("game_files_modified").and_then(Value::as_bool) == Some(false)
                            && plan_sha256.len() == 64
                            && plan_sha256.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                            && !plan_packages.is_empty()
                            && plan_packages.len() <= 256
                            && plan_packages.iter().all(|package| {
                                package.get("package_id").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.get("version").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.get("catalog_id").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.get("action").and_then(Value::as_str).is_some_and(|value| matches!(value, "add" | "update" | "keep"))
                                    && package.get("enabled").and_then(Value::as_bool).is_some()
                                    && package.pointer("/artifact/filename").and_then(Value::as_str).is_some_and(|value| !value.is_empty())
                                    && package.pointer("/artifact/size_bytes").and_then(Value::as_u64).is_some_and(|value| value > 0)
                                    && package.pointer("/artifact/sha256").and_then(Value::as_str).is_some_and(|value| {
                                        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                                    })
                            });
                        if !valid_plan {
                            status_for_preview.set_text(&gettext("The exact package plan is invalid or too large to review."));
                            return;
                        }
                        let mut root_artifact = None;
                        let packages_summary = plan_packages.iter().map(|package| {
                            let id = package.get("package_id").and_then(Value::as_str).unwrap_or("");
                            let version = package.get("version").and_then(Value::as_str).unwrap_or("");
                            let action = match package.get("action").and_then(Value::as_str).unwrap_or("") {
                                "add" => gettext("Add"),
                                "update" => gettext("Update"),
                                "keep" => gettext("Keep"),
                                _ => gettext("Unknown action"),
                            };
                            let previous = package.get("previous_version").and_then(Value::as_str).unwrap_or("");
                            let dependencies = package.get("dependencies").and_then(Value::as_array)
                                .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .unwrap_or_default();
                            let filename = package.pointer("/artifact/filename").and_then(Value::as_str).unwrap_or("");
                            let size = package.pointer("/artifact/size_bytes").and_then(Value::as_u64).unwrap_or_default();
                            let sha = package.pointer("/artifact/sha256").and_then(Value::as_str).unwrap_or("");
                            if id == package_id {
                                root_artifact = Some((version.to_owned(), filename.to_owned(), size, sha.to_owned()));
                            }
                            interpolate(
                                gettext("• {package} {version} · {action} · previous: {previous} · enabled after install: {enabled}\n  Dependencies: {dependencies}\n  Artifact: {filename} · {size} bytes · SHA-256: {sha}"),
                                &[
                                    ("package", id),
                                    ("version", version),
                                    ("action", &action),
                                    ("previous", if previous.is_empty() { "—" } else { previous }),
                                    ("enabled", &if package.get("enabled").and_then(Value::as_bool) == Some(true) { gettext("Yes") } else { gettext("No") }),
                                    ("dependencies", &dependencies),
                                    ("filename", filename),
                                    ("size", &size.to_string()),
                                    ("sha", sha),
                                ],
                            )
                        }).collect::<Vec<_>>().join("\n");
                        let Some((_, root_filename, root_size, root_sha256)) = root_artifact
                            .filter(|(root_version, _, _, _)| root_version == &version)
                        else {
                            status_for_preview.set_text(&gettext("The exact package plan is invalid or too large to review."));
                            return;
                        };
                        let detail = interpolate(
                            gettext("Catalog: {catalog}\nProfile: {profile} · revision {revision}\nExact dependency plan:\n{packages}\nSelected release artifact: {filename} · {size} bytes · SHA-256 {sha256}\nReviewed plan SHA-256: {plan_sha256}\n\nWaypoint verifies each archive and keeps it in its private package store. No game files are changed; modded launch remains unavailable."),
                            &[
                                ("catalog", &catalog_id),
                                ("profile", &profile_name),
                                ("revision", &profile_revision.to_string()),
                                ("packages", &packages_summary),
                                ("filename", &root_filename),
                                ("size", &root_size.to_string()),
                                ("sha256", &root_sha256),
                                ("plan_sha256", plan_sha256),
                            ],
                        );
                        let manager_for_download = manager.clone();
                        let status_for_download = status_for_preview.clone();
                        let button_for_download = download_button.clone();
                        let parent_for_confirmation = parent.clone();
                        let expected_plan_sha256 = plan_sha256.to_owned();
                        let generation_for_confirmation = Rc::clone(&generation_for_preview_result);
                        let on_installed_changed = Rc::clone(&on_installed_changed);
                        confirm_action(
                            &parent_for_confirmation,
                            &gettext("Review catalog package download"),
                            &detail,
                            &gettext("Download and add to profile"),
                            move || {
                                if generation_for_confirmation.get() != expected_generation {
                                    return;
                                }
                                let manager_for_refresh = manager_for_download.clone();
                                let status_for_refresh = status_for_download.clone();
                                let profile_for_refresh = profile_id.clone();
                                let on_installed_changed = Rc::clone(&on_installed_changed);
                                start_catalog_request(
                                    manager_for_download,
                                    json!({
                                        "type":"download-catalog-package",
                                        "catalog_id":catalog_id.clone(),
                                        "package_id":package_id.clone(),
                                        "version":version.clone(),
                                        "profile_id":profile_id.clone(),
                                        "expected_revision":profile_revision,
                                        "expected_plan_sha256":expected_plan_sha256,
                                        "confirmed":true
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
                                    || result.get("package_count").and_then(Value::as_u64).is_none()
                                    || result.get("downloaded_count").and_then(Value::as_u64).is_none()
                                    || result.get("reused_count").and_then(Value::as_u64).is_none()
                                    || result.get("game_files_modified").and_then(Value::as_bool)
                                        != Some(false)
                                    || result.get("modded_launch_available").and_then(Value::as_bool)
                                        != Some(false)
                                {
                                    status_for_refresh.set_text(&gettext("Manager returned an invalid catalog download result."));
                                    return;
                                }
                                let package_count = result.get("package_count").and_then(Value::as_u64).unwrap_or_default();
                                let downloaded_count = result.get("downloaded_count").and_then(Value::as_u64).unwrap_or_default();
                                let reused_count = result.get("reused_count").and_then(Value::as_u64).unwrap_or_default();
                                let revision = result.get("revision").and_then(Value::as_u64).unwrap_or_default();
                                start_catalog_request(
                                    manager_for_refresh,
                                    json!({"type":"list-profile-mods","profile_id":profile_for_refresh.clone()}),
                                    None,
                                    status_for_refresh.clone(),
                                    gettext("Refreshing profile package state…"),
                                    move |profile_state| {
                                        let valid = profile_state.get("profile_id").and_then(Value::as_str)
                                            == Some(profile_for_refresh.as_str())
                                            && profile_state.get("revision").and_then(Value::as_u64) == Some(revision)
                                            && profile_state.get("mods").and_then(Value::as_array)
                                                .is_some_and(|mods| mods.len() <= 50_000);
                                        if !valid {
                                            status_for_refresh.set_text(&gettext("Packages were staged, but the refreshed profile response was invalid."));
                                            return;
                                        }
                                        on_installed_changed();
                                        status_for_refresh.set_text(&interpolate(
                                            gettext("Verified {packages} package entries ({downloaded} downloaded, {reused} reused) in profile revision {revision}. No game files were changed."),
                                            &[
                                                ("packages", &package_count.to_string()),
                                                ("downloaded", &downloaded_count.to_string()),
                                                ("reused", &reused_count.to_string()),
                                                ("revision", &revision.to_string()),
                                            ],
                                        ));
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
    });
    true
}
