use super::*;

use super::release::{
    artifact_checksum_display, find_compatible_artifact, install_catalog_release,
};

pub(super) fn append_catalog_result(
    manager: &ManagerClient,
    results: &GtkBox,
    status: &Label,
    parent: &ApplicationWindow,
    row: &Value,
    downloads: &crate::DownloadNotifier,
    on_installed_changed: Rc<dyn Fn()>,
) {
    let Some(package) = row.get("package") else {
        return;
    };
    let name = package.get("name").and_then(Value::as_str).unwrap_or("—");
    let author = package.get("author").and_then(Value::as_str).unwrap_or("—");
    let description = package
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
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
    let format = row
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("waypoint-v1");
    let freshness = match row
        .get("freshness")
        .and_then(Value::as_str)
        .unwrap_or("missing")
    {
        "fresh" => gettext("Fresh"),
        "stale" => gettext("Stale"),
        "clock-skew" => gettext("Clock skew"),
        _ => gettext("No cache"),
    };
    let latest_version = package.get("latest_version").and_then(Value::as_str);
    let is_deprecated = package
        .get("is_deprecated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let download_count = package.get("downloads").and_then(Value::as_u64);
    let rating_score = package.get("rating_score").and_then(Value::as_u64);
    let categories: Vec<&str> = package
        .get("categories")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).take(3).collect())
        .unwrap_or_default();

    let card = GtkBox::new(Orientation::Horizontal, 12);
    card.add_css_class("card");
    card.add_css_class("waypoint-card");

    let info = GtkBox::new(Orientation::Vertical, 4);
    info.set_hexpand(true);

    let title_row = GtkBox::new(Orientation::Horizontal, 6);
    let title_label = Label::builder()
        .label(name)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["heading"])
        .build();
    title_row.append(&title_label);

    if let Some(version) = latest_version.filter(|ver| !ver.is_empty()) {
        let ver_pill = Label::new(Some(version));
        ver_pill.add_css_class("waypoint-pill");
        ver_pill.add_css_class("dimmed");
        ver_pill.set_valign(gtk::Align::Center);
        title_row.append(&ver_pill);
    }

    let format_pill = Label::new(Some(&if format == "thunderstore-v1" {
        gettext("Thunderstore")
    } else {
        gettext("Waypoint")
    }));
    format_pill.add_css_class("waypoint-pill");
    format_pill.add_css_class(if format == "thunderstore-v1" {
        "accent"
    } else {
        "dimmed"
    });
    format_pill.set_valign(gtk::Align::Center);
    title_row.append(&format_pill);

    if is_deprecated {
        let dep_pill = Label::new(Some(&gettext("Deprecated")));
        dep_pill.add_css_class("waypoint-pill");
        dep_pill.add_css_class("warning");
        dep_pill.set_valign(gtk::Align::Center);
        title_row.append(&dep_pill);
    }
    info.append(&title_row);

    let mut meta_parts = vec![
        interpolate(gettext("by {author}"), &[("author", author)]),
        catalog_name.to_owned(),
        freshness,
    ];
    if let Some(stats) = format_package_stats(download_count, rating_score) {
        meta_parts.push(stats);
    }
    let meta_label = Label::builder()
        .label(meta_parts.join(" · "))
        .xalign(0.0)
        .wrap(true)
        .css_classes(["dimmed", "caption"])
        .build();
    info.append(&meta_label);

    if !description.is_empty() {
        let desc_label = Label::builder()
            .label(description)
            .xalign(0.0)
            .wrap(true)
            .lines(2)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        info.append(&desc_label);
    }

    if !categories.is_empty() {
        let cat_row = crate::responsive_row();
        for cat in categories {
            let pill = Label::new(Some(cat));
            pill.add_css_class("waypoint-pill");
            pill.add_css_class("dimmed");
            cat_row.append(&pill);
        }
        info.append(&cat_row);
    }

    card.append(&info);

    let inspect_btn = Button::with_label(&gettext("Inspect…"));
    inspect_btn.set_valign(gtk::Align::Center);
    inspect_btn.update_property(&[gtk::accessible::Property::Label(&interpolate(
        gettext("Inspect package {name}"),
        &[("name", name)],
    ))]);
    let manager = manager.clone();
    let parent = parent.clone();
    let status = status.clone();
    let catalog_name = catalog_name.to_owned();
    let package_name = name.to_owned();
    let downloads = downloads.clone();
    inspect_btn.connect_clicked(move |_| {
        open_package_detail_dialog(
            &manager,
            &parent,
            &status,
            &catalog_id,
            &catalog_name,
            &package_id,
            &package_name,
            downloads.clone(),
            Rc::clone(&on_installed_changed),
        );
    });
    card.append(&inspect_btn);
    results.append(&card);
}

#[expect(
    clippy::too_many_arguments,
    reason = "GTK dialog constructor passes package metadata and parent handles"
)]
fn open_package_detail_dialog(
    manager: &ManagerClient,
    parent: &ApplicationWindow,
    browse_status: &Label,
    catalog_id: &str,
    catalog_name: &str,
    package_id: &str,
    package_name: &str,
    downloads: crate::DownloadNotifier,
    on_installed_changed: Rc<dyn Fn()>,
) {
    let dialog = adw::Dialog::builder()
        .title(package_name)
        .content_width(620)
        .content_height(600)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);

    let body = GtkBox::new(Orientation::Vertical, 14);
    body.set_margin_top(16);
    body.set_margin_bottom(20);
    body.set_margin_start(20);
    body.set_margin_end(20);

    let loading = Label::builder()
        .label(gettext("Loading package details…"))
        .xalign(0.0)
        .css_classes(["dimmed"])
        .build();
    body.append(&loading);

    let scrolled = ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&body)
        .build();
    toolbar.set_content(Some(&scrolled));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));

    let manager_for_result = manager.clone();
    let parent_for_result = parent.clone();
    let browse_status_for_result = browse_status.clone();
    let expected_catalog_id = catalog_id.to_owned();
    let expected_package_id = package_id.to_owned();
    let fallback_catalog_name = catalog_name.to_owned();
    let body_for_result = body.clone();
    request_async(
        manager,
        json!({
            "type": "get-catalog-package",
            "catalog_id": catalog_id,
            "package_id": package_id
        }),
        move |result| {
            clear_box(&body_for_result);
            let response = match result {
                Ok(value) => value,
                Err(error) => {
                    let err_label = Label::builder()
                        .label(interpolate(
                            gettext("Could not load package details: {detail}"),
                            &[("detail", &error)],
                        ))
                        .wrap(true)
                        .xalign(0.0)
                        .css_classes(["dimmed"])
                        .build();
                    body_for_result.append(&err_label);
                    return;
                }
            };
            render_package_detail_body(
                &body_for_result,
                &manager_for_result,
                &parent_for_result,
                &browse_status_for_result,
                &expected_catalog_id,
                &fallback_catalog_name,
                &expected_package_id,
                &response,
                downloads,
                on_installed_changed,
            );
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "Renders complete package detail dialog from validated manager response"
)]
fn render_package_detail_body(
    body: &GtkBox,
    manager: &ManagerClient,
    parent: &ApplicationWindow,
    browse_status: &Label,
    expected_catalog_id: &str,
    fallback_catalog_name: &str,
    expected_package_id: &str,
    response: &Value,
    downloads: crate::DownloadNotifier,
    on_installed_changed: Rc<dyn Fn()>,
) {
    let Some(package) = response.get("package") else {
        body.append(&invalid_detail_label());
        return;
    };
    let Some(releases) = package.get("releases").and_then(Value::as_array) else {
        body.append(&invalid_detail_label());
        return;
    };
    let origin_code = response
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let freshness_code = response
        .get("freshness")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    if response.get("catalog_id").and_then(Value::as_str) != Some(expected_catalog_id)
        || response
            .get("catalog_name")
            .and_then(Value::as_str)
            .is_none()
        || package.get("id").and_then(Value::as_str) != Some(expected_package_id)
        || package.get("name").and_then(Value::as_str).is_none()
        || package.get("author").and_then(Value::as_str).is_none()
        || package.get("description").and_then(Value::as_str).is_none()
        || releases.is_empty()
        || !matches!(origin_code, "included" | "user-added")
        || !matches!(freshness_code, "fresh" | "stale" | "clock-skew" | "missing")
    {
        body.append(&invalid_detail_label());
        return;
    }

    let pkg_name = package.get("name").and_then(Value::as_str).unwrap_or("—");
    let pkg_author = package.get("author").and_then(Value::as_str).unwrap_or("—");
    let pkg_desc = package
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let catalog_name = response
        .get("catalog_name")
        .and_then(Value::as_str)
        .unwrap_or(fallback_catalog_name);
    let is_deprecated = package
        .get("is_deprecated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let download_count = package.get("downloads").and_then(Value::as_u64);
    let rating_score = package.get("rating_score").and_then(Value::as_u64);

    let origin_label = match origin_code {
        "included" => gettext("Included source"),
        "user-added" => gettext("Custom source"),
        _ => gettext("Unknown source"),
    };
    let freshness_label = match freshness_code {
        "fresh" => gettext("Fresh cache"),
        "stale" => gettext("Stale cache"),
        "clock-skew" => gettext("Clock skew"),
        _ => gettext("No cached metadata"),
    };

    let heading = Label::builder()
        .label(pkg_name)
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .css_classes(["title-2"])
        .build();
    body.append(&heading);

    let mut meta_parts = vec![
        interpolate(gettext("By {author}"), &[("author", pkg_author)]),
        expected_package_id.to_owned(),
        catalog_name.to_owned(),
    ];
    if let Some(stats) = format_package_stats(download_count, rating_score) {
        meta_parts.push(stats);
    }
    let meta = Label::builder()
        .label(meta_parts.join(" · "))
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .css_classes(["dimmed", "caption"])
        .build();
    body.append(&meta);

    let badges = crate::responsive_row();
    let origin_pill = Label::new(Some(&origin_label));
    origin_pill.add_css_class("waypoint-pill");
    origin_pill.add_css_class("dimmed");
    badges.append(&origin_pill);

    let fresh_pill = Label::new(Some(&freshness_label));
    fresh_pill.add_css_class("waypoint-pill");
    fresh_pill.add_css_class("dimmed");
    badges.append(&fresh_pill);

    if is_deprecated {
        let dep_pill = Label::new(Some(&gettext("Deprecated")));
        dep_pill.add_css_class("waypoint-pill");
        dep_pill.add_css_class("warning");
        badges.append(&dep_pill);
    }
    if let Some(categories) = package.get("categories").and_then(Value::as_array) {
        for category in categories.iter().filter_map(Value::as_str).take(6) {
            let pill = Label::new(Some(category));
            pill.add_css_class("waypoint-pill");
            pill.add_css_class("accent");
            badges.append(&pill);
        }
    }
    body.append(&badges);

    if !pkg_desc.is_empty() {
        let description = Label::builder()
            .label(pkg_desc)
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .build();
        body.append(&description);
    }

    if let Some(url) = package
        .get("package_url")
        .or_else(|| package.get("readme_url"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        let link = Label::builder()
            .label(interpolate(gettext("Package page: {url}"), &[("url", url)]))
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .css_classes(["dimmed", "caption"])
            .build();
        body.append(&link);
    }

    // Install & version selector card
    let install_card = GtkBox::new(Orientation::Vertical, 10);
    install_card.add_css_class("card");
    install_card.add_css_class("waypoint-card");

    let unknown = gettext("Unknown");
    let version_labels: Vec<String> = releases
        .iter()
        .map(|release| {
            release
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or(&unknown)
                .to_owned()
        })
        .collect();
    let version_refs: Vec<&str> = version_labels.iter().map(String::as_str).collect();
    let version_dropdown = DropDown::from_strings(&version_refs);
    version_dropdown.set_hexpand(true);
    version_dropdown.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Package version",
    ))]);

    let install_btn = Button::with_label(&gettext("Install"));
    install_btn.add_css_class("suggested-action");

    let install_row = GtkBox::new(Orientation::Horizontal, 10);
    install_row.append(&version_dropdown);
    install_row.append(&install_btn);
    install_card.append(&install_row);

    let release_summary = Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["dimmed", "caption"])
        .build();
    install_card.append(&release_summary);

    let dialog_status = Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["dimmed", "caption"])
        .build();
    install_card.append(&dialog_status);
    body.append(&install_card);

    // Collapsed technical details container
    let tech_host = GtkBox::new(Orientation::Vertical, 8);
    body.append(&tech_host);

    let releases_owned = Rc::new(releases.clone());
    let render_selected_release: Rc<dyn Fn(u32)> = {
        let releases = Rc::clone(&releases_owned);
        let install_btn = install_btn.clone();
        let release_summary = release_summary.clone();
        let tech_host = tech_host.clone();
        Rc::new(move |selected_idx| {
            let Some(release) = releases.get(selected_idx as usize) else {
                return;
            };
            let compatible = find_compatible_artifact(release);
            install_btn.set_sensitive(compatible.is_some());
            if let Some(artifact) = compatible {
                let filename = artifact
                    .get("filename")
                    .and_then(Value::as_str)
                    .unwrap_or("—");
                let size_bytes = artifact
                    .get("size_bytes")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let size_label = format_bytes(size_bytes);
                let mut summary = interpolate(
                    gettext("Download size: {size} · File: {filename}"),
                    &[("size", &size_label), ("filename", filename)],
                );
                if let Some(notes) = release
                    .get("release_notes")
                    .and_then(Value::as_str)
                    .filter(|notes| !notes.is_empty())
                {
                    summary.push('\n');
                    summary.push_str(notes);
                }
                release_summary.set_text(&summary);
            } else {
                release_summary.set_text(&gettext(
                    "No downloadable release artifact is available for this Linux system.",
                ));
            }
            rebuild_technical_details(&tech_host, release);
        })
    };

    render_selected_release(0);
    let render_on_change = Rc::clone(&render_selected_release);
    version_dropdown.connect_selected_notify(move |dropdown| {
        render_on_change(dropdown.selected());
    });

    let manager_for_install = manager.clone();
    let parent_for_install = parent.clone();
    let status_for_install = dialog_status;
    let browse_status_for_install = browse_status.clone();
    let catalog_id_for_install = expected_catalog_id.to_owned();
    let package_id_for_install = expected_package_id.to_owned();
    let releases_for_install = Rc::clone(&releases_owned);
    install_btn.connect_clicked(move |button| {
        let idx = version_dropdown.selected() as usize;
        let Some(version) = releases_for_install
            .get(idx)
            .and_then(|release| release.get("version"))
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        install_catalog_release(
            manager_for_install.clone(),
            parent_for_install.clone(),
            button.clone(),
            status_for_install.clone(),
            browse_status_for_install.clone(),
            catalog_id_for_install.clone(),
            package_id_for_install.clone(),
            version,
            downloads.clone(),
            Rc::clone(&on_installed_changed),
        );
    });
}

fn rebuild_technical_details(host: &GtkBox, release: &Value) {
    clear_box(host);
    let group = adw::PreferencesGroup::new();
    let expander = adw::ExpanderRow::builder()
        .title(gettext("Technical Details"))
        .subtitle(gettext("Checksum, artifact URL, dependencies, and targets"))
        .expanded(false)
        .use_markup(false)
        .build();

    let unknown = gettext("Unknown");
    if let Some(artifact) = find_compatible_artifact(release) {
        let checksum = artifact_checksum_display(artifact);
        expander.add_row(&detail_action_row(&gettext("SHA-256"), &checksum));
        let url = artifact
            .get("download_url")
            .and_then(Value::as_str)
            .unwrap_or(&unknown);
        expander.add_row(&detail_action_row(&gettext("Artifact URL"), url));
        let os = artifact
            .get("operating_system")
            .and_then(Value::as_str)
            .unwrap_or(&unknown);
        let arch = artifact
            .get("architecture")
            .and_then(Value::as_str)
            .unwrap_or(&unknown);
        expander.add_row(&detail_action_row(
            &gettext("Platform Target"),
            &format!("{os} · {arch}"),
        ));
    }

    if let Some(deps) = release
        .get("dependencies")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    {
        let dep_list = deps
            .iter()
            .filter_map(|item| {
                let id = item.get("package_id").and_then(Value::as_str)?;
                let req = item.get("version_requirement").and_then(Value::as_str)?;
                Some(format!("{id} ({req})"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        if !dep_list.is_empty() {
            expander.add_row(&detail_action_row(&gettext("Dependencies"), &dep_list));
        }
    }

    if let Some(conflicts) = release
        .get("conflicts")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    {
        let conflict_list = conflicts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        if !conflict_list.is_empty() {
            expander.add_row(&detail_action_row(&gettext("Conflicts"), &conflict_list));
        }
    }

    if let Some(targets) = release
        .get("targets")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    {
        let summary = targets
            .iter()
            .filter_map(|target| {
                let game = target.get("game_id").and_then(Value::as_str)?;
                let os = target
                    .get("operating_system")
                    .and_then(Value::as_str)
                    .unwrap_or(&unknown);
                let arch = target
                    .get("architecture")
                    .and_then(Value::as_str)
                    .unwrap_or(&unknown);
                Some(format!("{game} ({os}/{arch})"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        if !summary.is_empty() {
            expander.add_row(&detail_action_row(&gettext("Listed Targets"), &summary));
        }
    }

    if let Some(preview) = release.get("resolution_preview") {
        let preview_status = match preview
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("not-evaluated")
        {
            "ready" => gettext("Dependency plan is ready"),
            "blocked" => gettext("Dependency plan is blocked"),
            _ => gettext("Dependency plan was not evaluated"),
        };
        expander.add_row(&detail_action_row(
            &gettext("Dependency Preview"),
            &preview_status,
        ));
    }

    group.add(&expander);
    host.append(&group);
}

fn detail_action_row(title: &str, value: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .title(title)
        .subtitle(value)
        .subtitle_selectable(true)
        .use_markup(false)
        .build()
}

fn invalid_detail_label() -> Label {
    Label::builder()
        .label(gettext("Manager returned invalid package details."))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dimmed"])
        .build()
}

fn format_package_stats(downloads: Option<u64>, rating: Option<u64>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(count) = downloads {
        let formatted = if count >= 1_000_000 {
            format!("{:.1}M", count as f64 / 1_000_000.0)
        } else if count >= 1_000 {
            format!("{:.1}k", count as f64 / 1_000.0)
        } else {
            count.to_string()
        };
        parts.push(interpolate(
            gettext("{count} downloads"),
            &[("count", &formatted)],
        ));
    }
    if let Some(score) = rating {
        parts.push(format!("★ {score}"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}
