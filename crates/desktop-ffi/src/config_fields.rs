//! Inspect or edit one bounded JSON draft without mutating saved profile data.
use serde_json::{Value, json};
use waypoint_domain::MAX_MOD_CONFIG_BYTES;

const INVALID: &str = "Enter a valid configuration value of the original type.";
const UNSUPPORTED: &str = "Use the JSON editor for this configuration.";

pub(super) fn edit(draft: &str, values: Option<Vec<String>>) -> Result<Value, String> {
    if draft.len() > MAX_MOD_CONFIG_BYTES {
        return Err(UNSUPPORTED.into());
    }
    if values.as_ref().is_some_and(|inputs| inputs.len() > 64) {
        return Err(INVALID.into());
    }
    let mut document: Value = serde_json::from_str(draft).map_err(|_| INVALID)?;
    let object = document.as_object_mut().ok_or(UNSUPPORTED)?;
    let mut fields = Vec::new();
    let mut inputs = values.map(Vec::into_iter);
    let mut changed = false;
    for (key, value) in object {
        if key.is_empty() || key.len() > 128 || key.chars().any(char::is_control) {
            continue;
        }
        let (kind, text) = match &*value {
            Value::Bool(flag) => ("boolean", flag.to_string()),
            Value::Number(number) => ("number", number.to_string()),
            Value::String(string)
                if string.len() <= 2048 && !string.chars().any(char::is_control) =>
            {
                ("string", string.clone())
            }
            _ => continue,
        };
        if fields.len() >= 64 {
            return Err(UNSUPPORTED.into());
        }
        fields.push(json!({"name": key, "kind": kind, "value": text}));
        if let Some(inputs) = &mut inputs {
            let input = inputs.next().ok_or(INVALID)?;
            if input == text {
                continue;
            }
            *value = match kind {
                "boolean" => Value::Bool(input.parse().map_err(|_| INVALID)?),
                "number" => Value::Number(input.parse().map_err(|_| INVALID)?),
                _ if input.len() <= 2048 && !input.chars().any(char::is_control) => {
                    Value::String(input)
                }
                _ => return Err(INVALID.into()),
            };
            changed = true;
        }
    }
    if fields.is_empty() {
        return Err(UNSUPPORTED.into());
    }
    let Some(mut inputs) = inputs else {
        return Ok(json!({"fields": fields}));
    };
    if inputs.next().is_some() {
        return Err(INVALID.into());
    }
    let updated = if changed {
        document.to_string()
    } else {
        draft.to_owned()
    };
    if updated.len() > MAX_MOD_CONFIG_BYTES {
        return Err(INVALID.into());
    }
    Ok(json!({"config_json": updated}))
}
