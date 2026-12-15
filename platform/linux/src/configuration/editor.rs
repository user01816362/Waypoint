use super::*;

#[derive(Clone)]
pub(super) struct CfgEntry {
    pub(super) section: String,
    pub(super) key: String,
    pub(super) value: String,
    pub(super) default_value: Option<String>,
    pub(super) description: String,
    pub(super) value_kind: String,
    pub(super) acceptable_values: Vec<String>,
    pub(super) min_value: Option<f64>,
    pub(super) max_value: Option<f64>,
}

#[derive(Clone)]
pub(super) struct CfgFile {
    pub(super) relative_path: String,
    pub(super) raw_text: String,
    pub(super) has_override: bool,
    pub(super) config_source: String,
    pub(super) synced_with_installation: Option<bool>,
    pub(super) entries: Vec<CfgEntry>,
}

#[derive(Clone)]
pub(super) struct CfgEditorData {
    pub(super) files: Vec<CfgFile>,
    pub(super) has_config_folders: bool,
}

pub(super) fn load_package_editor(
    ws: &ConfigWorkspace,
    profile_id: String,
    profile_name: String,
    revision: Rc<Cell<u64>>,
    pkg: ConfigPackageSummary,
) {
    ws.dirty.clear();
    let generation = ws.editor_generation.get().wrapping_add(1);
    ws.editor_generation.set(generation);
    clear_box(&ws.editor_host);

    let loading = Label::builder()
        .label(gettext("Loading configuration files…"))
        .xalign(0.0)
        .css_classes(["dimmed"])
        .build();
    ws.editor_host.append(&loading);

    let ws_for_result = ws.clone();
    let req_profile = profile_id.clone();
    let req_package = pkg.package_id.clone();
    request_async(
        &ws.manager,
        json!({
            "type": "list-profile-config-files",
            "profile_id": req_profile,
            "package_id": req_package,
            "include_installation_configs": true,
        }),
        move |result| {
            if ws_for_result.editor_generation.get() != generation {
                return;
            }
            clear_box(&ws_for_result.editor_host);
            match result {
                Ok(response) => {
                    if let Some(latest_rev) = response.get("revision").and_then(Value::as_u64) {
                        revision.set(latest_rev);
                    }
                    let files = parse_cfg_files(&response);
                    let has_config_folders = response
                        .get("config_folders")
                        .and_then(Value::as_array)
                        .is_some_and(|folders| !folders.is_empty());
                    if files.is_empty() {
                        json_editor::render_inline_json_editor(
                            &ws_for_result,
                            profile_id,
                            profile_name,
                            revision,
                            pkg,
                            None,
                        );
                    } else {
                        cfg_form::render_cfg_ini_editor(
                            &ws_for_result,
                            profile_id,
                            profile_name,
                            revision,
                            pkg,
                            CfgEditorData {
                                files,
                                has_config_folders,
                            },
                        );
                    }
                }
                Err(_) => {
                    json_editor::render_inline_json_editor(
                        &ws_for_result,
                        profile_id,
                        profile_name,
                        revision,
                        pkg,
                        None,
                    );
                }
            }
        },
    );
}

pub(super) fn open_active_config_folder(ws: &ConfigWorkspace, status: &Label) {
    let Some(installation_id) = ws.workspace.active_installation_id() else {
        status.set_text(&gettext(
            "Select a game in Library to open its configuration folder.",
        ));
        return;
    };
    status.set_text(&gettext("Opening configuration folder…"));
    let parent = ws.parent.clone();
    let status = status.clone();
    request_async(
        &ws.manager,
        json!({
            "type": "open-config-folder",
            "installation_id": installation_id,
        }),
        move |result| match result {
            Ok(response) => {
                let Some(path) = response
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                else {
                    status.set_text(&gettext(
                        "The manager returned an invalid configuration folder path.",
                    ));
                    return;
                };
                let status_for_open = status.clone();
                open_local_folder(&parent, path, move |open_result| match open_result {
                    Ok(()) => status_for_open.set_text(""),
                    Err(error) => status_for_open.set_text(&interpolate_error(
                        &gettext("Could not open configuration folder"),
                        &error,
                    )),
                });
            }
            Err(error) => status.set_text(&interpolate_error(
                &gettext("Could not open configuration folder"),
                &error,
            )),
        },
    );
}

pub(super) fn parse_cfg_files(response: &Value) -> Vec<CfgFile> {
    let Some(files) = response.get("files").and_then(Value::as_array) else {
        return Vec::new();
    };
    files.iter().filter_map(parse_single_cfg_file).collect()
}

pub(super) fn parse_single_cfg_file(value: &Value) -> Option<CfgFile> {
    let relative_path = value.get("relative_path")?.as_str()?.to_owned();
    let raw_text = value.get("raw_text")?.as_str()?.to_owned();
    let has_override = value
        .get("has_override")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let config_source = value
        .get("config_source")
        .and_then(Value::as_str)
        .unwrap_or("package")
        .to_owned();
    let synced_with_installation = value
        .get("synced_with_installation")
        .and_then(Value::as_bool);
    let entries = value
        .get("entries")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|entry| {
                    Some(CfgEntry {
                        section: entry
                            .get("section")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        key: entry.get("key")?.as_str()?.to_owned(),
                        value: entry
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        default_value: entry
                            .get("default_value")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        description: entry
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        value_kind: entry
                            .get("value_kind")
                            .and_then(Value::as_str)
                            .unwrap_or("string")
                            .to_owned(),
                        acceptable_values: entry
                            .get("acceptable_values")
                            .and_then(Value::as_array)
                            .map(|vals| {
                                vals.iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default(),
                        min_value: entry.get("min_value").and_then(Value::as_f64),
                        max_value: entry.get("max_value").and_then(Value::as_f64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(CfgFile {
        relative_path,
        raw_text,
        has_override,
        config_source,
        synced_with_installation,
        entries,
    })
}
