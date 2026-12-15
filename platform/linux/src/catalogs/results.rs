use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "GTK callbacks pass individual widget handles and operation state"
)]
pub(super) fn append_catalog_result(
    manager: &ManagerClient,
    results: &GtkBox,
    details: &TextView,
    release_details_expander: &gtk::Expander,
    release_actions: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    row: &Value,
    search_generation: &Rc<Cell<u64>>,
    on_installed_changed: Rc<dyn Fn()>,
) {
    let Some(package) = row.get("package") else {
        return;
    };
    let name = package.get("name").and_then(Value::as_str).unwrap_or("—");
    let author = package.get("author").and_then(Value::as_str).unwrap_or("—");
    let package_id = package
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let catalog_id = row
        .get("catalog_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let catalog_name = row
        .get("catalog_name")
        .and_then(Value::as_str)
        .unwrap_or("—");
    let freshness_code = row
        .get("freshness")
        .and_then(Value::as_str)
        .unwrap_or("missing");
    let freshness = match freshness_code {
        "fresh" => gettext("Fresh"),
        "stale" => gettext("Stale"),
        "clock-skew" => gettext("Clock skew"),
        _ => gettext("No cache"),
    };
    let origin = match row
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
    {
        "included" => gettext("Included source"),
        "user-added" => gettext("User-added source"),
        _ => gettext("Unknown source origin"),
    };
    let label = Label::builder()
        .label(interpolate(
            gettext("{name} by {author} · {catalog} · {origin} · {freshness}"),
            &[
                ("name", name),
                ("author", author),
                ("catalog", catalog_name),
                ("origin", &origin),
                ("freshness", &freshness),
            ],
        ))
        .xalign(0.0)
        .wrap(true)
        .build();
    let button = Button::new();
    button.set_child(Some(&label));
    button.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Review package {name}"),
        &[("name", name)],
    ))]);
    let manager = manager.clone();
    let details = details.clone();
    let catalog_name = catalog_name.to_owned();
    let status = status.clone();
    let release_actions = release_actions.clone();
    let parent = parent.clone();
    let expected_catalog_id = catalog_id.clone();
    let expected_package_id = package_id.clone();
    let release_details_expander = release_details_expander.clone();
    let search_generation = Rc::clone(search_generation);
    button.connect_clicked(move |button| {
        let details = details.clone();
        let status = status.clone();
        let expected_catalog_id = expected_catalog_id.clone();
        let expected_package_id = expected_package_id.clone();
        let catalog_name = catalog_name.clone();
        let manager = manager.clone();
        let parent = parent.clone();
        let release_actions = release_actions.clone();
        let release_details_expander = release_details_expander.clone();
        let on_installed_changed = Rc::clone(&on_installed_changed);

        let generation = search_generation.get().wrapping_add(1);
        search_generation.set(generation);
        let generation_for_request = Rc::clone(&search_generation);
        let generation_for_response = Rc::clone(&search_generation);
        clear_box(&release_actions);
        release_details_expander.set_expanded(false);
        release_details_expander.set_visible(false);
        details.buffer().set_text(&gettext("Loading package details…"));
        start_catalog_request_if_current(
            manager.clone(),
            json!({"type":"get-catalog-package","catalog_id":catalog_id,"package_id":package_id}),
            Some(button.clone()),
            status.clone(),
            gettext("Loading package details…"),
            Some(details.clone()),
            move || generation_for_request.get() == generation,
            move |response| {
                let Some(package) = response.get("package") else {
                    details.buffer().set_text(&gettext("Manager returned invalid package details."));
                    status.set_text(&gettext("Manager returned invalid package details."));
                    return;
                };
                let Some(releases) = package.get("releases").and_then(Value::as_array) else {
                    details.buffer().set_text(&gettext("Manager returned invalid package details."));
                    status.set_text(&gettext("Manager returned invalid package details."));
                    return;
                };
                let origin_code = response.get("origin").and_then(Value::as_str).unwrap_or("unknown");
                let freshness_code = response.get("freshness").and_then(Value::as_str).unwrap_or("unknown");
                if response.get("catalog_id").and_then(Value::as_str) != Some(expected_catalog_id.as_str())
                    || response.get("catalog_name").and_then(Value::as_str).is_none()
                    || package.get("id").and_then(Value::as_str) != Some(expected_package_id.as_str())
                    || package.get("name").and_then(Value::as_str).is_none()
                    || package.get("author").and_then(Value::as_str).is_none()
                    || package.get("description").and_then(Value::as_str).is_none()
                    || releases.is_empty()
                    || !matches!(origin_code, "included" | "user-added")
                    || !matches!(freshness_code, "fresh" | "stale" | "clock-skew" | "missing")
                {
                    details.buffer().set_text(&gettext("Manager returned invalid package details."));
                    status.set_text(&gettext("Manager returned invalid package details."));
                    return;
                }
                let origin = match response.get("origin").and_then(Value::as_str).unwrap_or("unknown") {
                    "included" => gettext("Included source"),
                    "user-added" => gettext("User-added source; review its owner and metadata"),
                    _ => gettext("Unknown source origin"),
                };
                let freshness = match response.get("freshness").and_then(Value::as_str).unwrap_or("missing") {
                    "fresh" => gettext("Fresh cache"),
                    "stale" => gettext("Stale cache"),
                    "clock-skew" => gettext("System clock differs from cache timestamp"),
                    _ => gettext("No cached metadata"),
                };
                let package_name = package.get("name").and_then(Value::as_str).unwrap_or("—");
                let package_author = package.get("author").and_then(Value::as_str).unwrap_or("—");
                let package_description = package.get("description").and_then(Value::as_str).unwrap_or("");
                let catalog_name = response.get("catalog_name").and_then(Value::as_str).unwrap_or(&catalog_name);
                let package_name_for_actions = package_name.to_owned();
                let mut overview = interpolate(
                    gettext("{name}\nID: {id}\nBy {author}\nSource: {catalog}\n{origin} · {freshness}\n\n{description}"),
                    &[("name", package_name), ("id", &expected_package_id), ("author", package_author), ("catalog", catalog_name), ("origin", &origin), ("freshness", &freshness), ("description", package_description)],
                );
                let unknown = gettext("Unknown");
                for release in releases {
                    let version = release
                        .get("version")
                        .and_then(Value::as_str)
                        .unwrap_or(&unknown);
                    let release_card = GtkBox::new(Orientation::Vertical, 8);
                    release_card.add_css_class("card");
                    release_card.add_css_class("waypoint-card");
                    let version_heading = Label::builder()
                        .label(interpolate(gettext("Version {version}"), &[("version", version)]))
                        .xalign(0.0)
                        .wrap(true)
                        .build();
                    version_heading.add_css_class("heading");
                    release_card.append(&version_heading);
                    let has_download = append_catalog_release_action(
                        &manager,
                        &parent,
                        &release_card,
                        &status,
                        &expected_catalog_id,
                        &expected_package_id,
                        &package_name_for_actions,
                        release,
                        Rc::clone(&generation_for_response),
                        generation,
                        Rc::clone(&on_installed_changed),
                    );
                    if !has_download {
                        release_card.append(
                            &Label::builder()
                                .label(gettext("No downloadable release artifact is available for this Linux system."))
                                .wrap(true)
                                .xalign(0.0)
                                .build(),
                        );
                    }
                    let mut technical_details = String::new();
                    if let Some(notes) = release.get("release_notes").and_then(Value::as_str).filter(|notes| !notes.is_empty()) {
                        technical_details.push('\n');
                        technical_details.push_str(notes);
                    }
                    if let Some(preview) = release.get("resolution_preview") {
                        let status = match preview.get("status").and_then(Value::as_str).unwrap_or("not-evaluated") {
                            "ready" => gettext("Dependency plan is ready"),
                            "blocked" => gettext("Dependency plan is blocked"),
                            _ => gettext("Dependency plan was not evaluated"),
                        };
                        technical_details.push('\n');
                        technical_details.push_str(&format!("{}: {status}", gettext("Dependency plan preview")));
                        if let Some(packages) = preview.get("packages").and_then(Value::as_array) {
                            for package in packages {
                                let package_id = package.get("package_id").and_then(Value::as_str).unwrap_or("");
                                let version = package.get("version").and_then(Value::as_str).unwrap_or("");
                                let catalog_id = package.get("catalog_id").and_then(Value::as_str).unwrap_or("");
                                let freshness = match package.get("catalog_freshness").and_then(Value::as_str).unwrap_or("unknown") {
                                    "fresh" => gettext("Fresh"),
                                    "stale" => gettext("Stale"),
                                    "clock-skew" => gettext("Clock skew"),
                                    "missing" => gettext("Unavailable"),
                                    _ => gettext("Unknown"),
                                };
                                technical_details.push_str(&format!(
                                    "\n• {package_id} · {version} · {catalog_id} · {} {freshness}",
                                    gettext("Cache state:")
                                ));
                            }
                        }
                        let error_code = preview.get("error_code").and_then(Value::as_str).unwrap_or("");
                        let package_id = preview.get("package_id").and_then(Value::as_str).unwrap_or("");
                        let conflicting_package_id = preview.get("conflicting_package_id").and_then(Value::as_str).unwrap_or("");
                        let error_line = match error_code {
                            "catalog-invalid" => Some(gettext("Catalog metadata could not be validated.")),
                            "catalog-unavailable" => Some(gettext("The selected catalog is disabled or unavailable.")),
                            "package-not-found" | "version-not-found" => Some(gettext("The selected package version is no longer available.")),
                            "dependency-missing" => Some(format!("{} {package_id}", gettext("Required package is missing from enabled catalog sources:"))),
                            "dependency-version-unavailable" => Some(format!("{} {package_id}", gettext("No compatible release is available for:"))),
                            "dependency-source-ambiguous" => Some(format!("{} {package_id}", gettext("Multiple enabled catalog sources provide this package. Disable the unwanted source under Catalog Sources, then refresh this preview:"))),
                            "package-conflict" => Some(format!("{} {package_id} · {conflicting_package_id}", gettext("The planned packages conflict:"))),
                            "dependency-cycle" => Some(format!("{} {package_id}", gettext("Dependency cycle detected at:"))),
                            "search-limit" => Some(gettext("The dependency plan is too large to preview safely.")),
                            "preview-limit" => Some(gettext("The preview limit has been reached.")),
                            _ => None,
                        };
                        if let Some(error_line) = error_line {
                            technical_details.push('\n');
                            technical_details.push_str(&error_line);
                        }
                        technical_details.push('\n');
                        technical_details.push_str(&gettext(
                            "This preview resolves cached dependency metadata only; it does not verify platform artifacts, active-profile conflicts, or game compatibility.",
                        ));
                    }
                    if let Some(dependencies) = release.get("dependencies").and_then(Value::as_array).filter(|items| !items.is_empty()) {
                        technical_details.push('\n');
                        technical_details.push_str(&format!("{}: ", gettext("Dependencies")));
                        technical_details.push_str(&dependencies.iter().filter_map(|item| {
                            let package_id = item.get("package_id").and_then(Value::as_str)?;
                            let version_requirement = item.get("version_requirement").and_then(Value::as_str)?;
                            Some(format!("{package_id} ({version_requirement})"))
                        }).collect::<Vec<_>>().join(", "));
                    }
                    if let Some(conflicts) = release.get("conflicts").and_then(Value::as_array).filter(|items| !items.is_empty()) {
                        technical_details.push('\n');
                        technical_details.push_str(&format!("{}: ", gettext("Conflicts")));
                        technical_details.push_str(&conflicts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
                    }
                    if let Some(targets) = release.get("targets").and_then(Value::as_array).filter(|items| !items.is_empty()) {
                        for target in targets {
                            let Some(game) = target.get("game_id").and_then(Value::as_str) else { continue };
                            let operating_system = target.get("operating_system").and_then(Value::as_str).unwrap_or(&unknown);
                            let architecture = target.get("architecture").and_then(Value::as_str).unwrap_or(&unknown);
                            let builds = target.get("game_builds").and_then(Value::as_array)
                                .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .filter(|value| !value.is_empty()).unwrap_or_else(|| gettext("Not specified"));
                            let runtimes = target.get("runtimes").and_then(Value::as_array)
                                .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .filter(|value| !value.is_empty()).unwrap_or_else(|| gettext("Not specified"));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(
                                gettext("Source-listed target: {game} · {operating_system} · {architecture} · builds: {builds} · runtimes: {runtimes}"),
                                &[("game", game), ("operating_system", operating_system), ("architecture", architecture), ("builds", &builds), ("runtimes", &runtimes)],
                            ));
                        }
                    }
                    if let Some(artifacts) = release.get("artifacts").and_then(Value::as_array) {
                        for artifact in artifacts {
                            let filename = artifact.get("filename").and_then(Value::as_str).unwrap_or(&unknown);
                            let operating_system = artifact.get("operating_system").and_then(Value::as_str).unwrap_or(&unknown);
                            let architecture = artifact.get("architecture").and_then(Value::as_str).unwrap_or(&unknown);
                            let size = artifact.get("size_bytes").and_then(Value::as_u64).unwrap_or_default().to_string();
                            let sha256 = artifact.get("sha256").and_then(Value::as_str).unwrap_or(&unknown);
                            let download_url = artifact.get("download_url").and_then(Value::as_str).unwrap_or(&unknown);
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Artifact: {filename}"), &[("filename", filename)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Platform: {operating_system} · {architecture}"), &[("operating_system", operating_system), ("architecture", architecture)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Size: {size} bytes"), &[("size", &size)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("SHA-256: {sha256}"), &[("sha256", sha256)]));
                            technical_details.push('\n');
                            technical_details.push_str(&interpolate(gettext("Download URL: {url}"), &[("url", download_url)]));
                        }
                    }
                    if !technical_details.is_empty() {
                        let release_text = TextView::builder()
                            .editable(false)
                            .cursor_visible(false)
                            .wrap_mode(gtk::WrapMode::WordChar)
                            .build();
                        release_text.update_property(&[gtk::accessible::Property::Label(
                            &interpolate(gettext("Version {version} technical details"), &[("version", version)]),
                        )]);
                        release_text.buffer().set_text(&technical_details);
                        let release_scroll = ScrolledWindow::builder()
                            .min_content_height(80)
                            .max_content_height(220)
                            .child(&release_text)
                            .build();
                        let release_expander = gtk::Expander::builder()
                            .label(gettext("Release notes, dependencies, targets, and artifacts"))
                            .child(&release_scroll)
                            .build();
                        release_card.append(&release_expander);
                    }
                    release_actions.append(&release_card);
                }
                if let Some(readme_url) = package.get("readme_url").and_then(Value::as_str) {
                    overview.push_str("\n\n");
                    overview.push_str(&interpolate(gettext("Readme: {url}"), &[("url", readme_url)]));
                }
                overview.push_str("\n\n");
                overview.push_str(&gettext("Catalog metadata is supplied by the selected source. Waypoint can verify and store package archives in a profile; game installation and modded launch require a runtime-verified game integration."));
                details.buffer().set_text(&overview);
                release_details_expander.set_visible(release_actions.first_child().is_some());
                status.set_text(&gettext("Package details loaded."));
            },
        );
    });
    results.append(&button);
}
