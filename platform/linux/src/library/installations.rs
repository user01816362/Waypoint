use super::*;

pub(super) fn parse_installations(response: &Value) -> Result<Vec<InstallationRow>, ()> {
    let values = response
        .get("installations")
        .and_then(Value::as_array)
        .ok_or(())?;
    let mut rows = Vec::with_capacity(values.len());
    let mut ids = BTreeSet::new();
    let mut selected_count = 0_usize;
    for value in values {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or(())?;
        let game_id_value = value.get("game_id").ok_or(())?;
        let game_id: Option<String> = match game_id_value {
            Value::Null => None,
            Value::String(game_id) if valid_game_id(game_id) => Some(game_id.clone()),
            _ => return Err(()),
        };
        let display_name = value
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or(())?;
        let path = value
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| std::path::Path::new(path).is_absolute())
            .ok_or(())?;
        let source = value.get("source").and_then(Value::as_str).ok_or(())?;
        let product_value = value.get("provider_product_id").ok_or(())?;
        let provider_product_id = if product_value.is_null() {
            None
        } else {
            Some(
                product_value
                    .as_str()
                    .filter(|product_id| {
                        !product_id.is_empty()
                            && product_id.len() <= 256
                            && product_id.chars().all(|character| {
                                character.is_ascii_alphanumeric()
                                    || matches!(character, '-' | '_' | '.')
                            })
                    })
                    .ok_or(())?
                    .to_owned(),
            )
        };
        let build_value = value.get("provider_build_id").ok_or(())?;
        let provider_build_id = if build_value.is_null() {
            None
        } else {
            Some(
                build_value
                    .as_str()
                    .filter(|build| {
                        !build.is_empty()
                            && build.len() <= 256
                            && !build.chars().any(char::is_control)
                    })
                    .ok_or(())?
                    .to_owned(),
            )
        };
        let identity_status = value
            .get("identity_status")
            .and_then(Value::as_str)
            .filter(|status| {
                matches!(
                    *status,
                    "provider-reported" | "game-validated" | "unidentified"
                )
            })
            .ok_or(())?
            .to_owned();
        let evidence = value
            .get("identity_evidence")
            .and_then(Value::as_array)
            .ok_or(())?;
        let identity_evidence = evidence
            .iter()
            .map(|entry| entry.as_str().map(str::to_owned).ok_or(()))
            .collect::<Result<Vec<_>, _>>()?;
        let is_selected = value
            .get("is_selected")
            .and_then(Value::as_bool)
            .ok_or(())?;
        let present = value.get("present").and_then(Value::as_bool).ok_or(())?;
        let standard_launch_available = value
            .get("standard_launch_available")
            .and_then(Value::as_bool)
            .ok_or(())?;
        let reason_value = value.get("standard_launch_unavailable_reason").ok_or(())?;
        let standard_launch_unavailable_reason = if reason_value.is_null() {
            None
        } else {
            Some(reason_value.as_str().ok_or(())?.to_owned())
        };
        let modded_launch_available = value
            .get("modded_launch_available")
            .and_then(Value::as_bool)
            .ok_or(())?;
        let compatibility_status = value
            .get("compatibility_status")
            .and_then(Value::as_str)
            .ok_or(())?;
        let valid_evidence = identity_evidence.iter().all(|evidence| {
            matches!(
                evidence.as_str(),
                "provider-product-id"
                    | "provider-display-name"
                    | "user-selected-folder"
                    | "game-adapter-match"
            )
        });
        let has_adapter_match = identity_evidence
            .iter()
            .any(|entry| entry == "game-adapter-match");
        let has_provider_id = identity_evidence
            .iter()
            .any(|entry| entry == "provider-product-id");
        let has_provider_name = identity_evidence
            .iter()
            .any(|entry| entry == "provider-display-name");
        let has_user_folder = identity_evidence
            .iter()
            .any(|entry| entry == "user-selected-folder");
        let numeric_product_id = provider_product_id.as_deref().is_some_and(|id| {
            !id.is_empty() && id.chars().all(|character| character.is_ascii_digit())
        });
        let provider_evidence_count = usize::from(has_provider_id) + usize::from(has_provider_name);
        let valid_provider_identity = source != "manual"
            && provider_product_id.is_some()
            && provider_evidence_count == 2
            && !has_user_folder
            && if source == "steam" {
                numeric_product_id
            } else {
                true
            };
        let valid_identity = match (source == "manual", identity_status.as_str()) {
            (false, "provider-reported") => {
                game_id.is_none()
                    && valid_provider_identity
                    && !has_adapter_match
                    && identity_evidence.len() == 2
            }
            (false, "game-validated") => {
                game_id.is_some()
                    && valid_provider_identity
                    && has_adapter_match
                    && identity_evidence.len() == 3
            }
            (true, "unidentified") => {
                game_id.is_none()
                    && provider_product_id.is_none()
                    && provider_build_id.is_none()
                    && !has_provider_id
                    && !has_provider_name
                    && has_user_folder
                    && !has_adapter_match
                    && identity_evidence.len() == 1
            }
            (true, "game-validated") => {
                game_id.is_some()
                    && provider_product_id.is_none()
                    && provider_build_id.is_none()
                    && !has_provider_id
                    && !has_provider_name
                    && has_user_folder
                    && has_adapter_match
            }
            _ => false,
        };

        if !valid_source_id(source)
            || identity_evidence.is_empty()
            || !valid_evidence
            || !valid_identity
            || identity_evidence.iter().collect::<BTreeSet<_>>().len() != identity_evidence.len()
            || !matches!(compatibility_status, "unsupported" | "runtime-verified")
            || standard_launch_available != standard_launch_unavailable_reason.is_none()
            || standard_launch_unavailable_reason
                .as_deref()
                .is_some_and(|reason| {
                    !matches!(
                        reason,
                        "installation-missing"
                            | "launcher-route-unavailable"
                            | "multiple-steam-installations"
                    )
                })
            || (!present
                && standard_launch_unavailable_reason.as_deref() != Some("installation-missing"))
            || (present
                && source != "steam"
                && standard_launch_unavailable_reason.as_deref()
                    != Some("launcher-route-unavailable"))
            || (standard_launch_available
                && (!present || source != "steam" || provider_product_id.is_none()))
            || (present
                && source == "steam"
                && !standard_launch_available
                && standard_launch_unavailable_reason.as_deref()
                    != Some("multiple-steam-installations"))
            || (is_selected && !present)
            || !ids.insert(id.to_owned())
        {
            return Err(());
        }
        selected_count += usize::from(is_selected);
        rows.push(InstallationRow {
            id: id.to_owned(),
            game_id,
            display_name: display_name.to_owned(),
            path: path.to_owned(),
            source: source.to_owned(),
            provider_product_id,
            provider_build_id,
            identity_status,
            identity_evidence,
            selected: is_selected,
            present,
            standard_launch_available,
            standard_launch_unavailable_reason,
            modded_launch_available,
        });
    }
    if selected_count > 1 {
        return Err(());
    }
    Ok(rows)
}

pub(crate) fn valid_game_id(value: &str) -> bool {
    let Some(first) = value.as_bytes().first() else {
        return false;
    };
    value.len() <= 80
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

fn valid_source_id(value: &str) -> bool {
    let Some(first) = value.as_bytes().first() else {
        return false;
    };
    value.len() <= 64
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

pub(super) fn parse_single_installation(response: &Value) -> Result<InstallationRow, ()> {
    let mut rows = parse_installations(&json!({ "installations": [response.clone()] }))?;
    if rows.len() != 1 {
        return Err(());
    }
    Ok(rows.remove(0))
}
