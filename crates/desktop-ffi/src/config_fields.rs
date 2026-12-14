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
    if !document.is_object() && !document.is_array() {
        return Err(UNSUPPORTED.into());
    }
    let mut fields = Vec::new();
    let mut inputs = values.map(Vec::into_iter);
    let mut changed = false;
    let mut leaves = Vec::new();
    collect(&mut document, String::new(), 0, &mut leaves)?;
    for (key, value) in leaves {
        let (kind, text) = match &*value {
            Value::Bool(flag) => ("boolean", flag.to_string()),
            Value::Number(number) => ("number", number.to_string()),
            Value::String(string) => ("string", string.clone()),
            _ => continue,
        };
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

// Use escaped object keys and array indices so distinct paths never share a label.
fn collect<'a>(
    value: &'a mut Value,
    path: String,
    depth: usize,
    leaves: &mut Vec<(String, &'a mut Value)>,
) -> Result<(), String> {
    if depth > 8 || path.len() > 256 {
        return Ok(());
    }
    match value {
        Value::Object(object) => {
            for (name, child) in object {
                if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
                    continue;
                }
                let segment = name.replace('~', "~0").replace('/', "~1");
                let label = if depth == 0 {
                    segment
                } else {
                    format!("{path}/{segment}")
                };
                collect(child, label, depth + 1, leaves)?;
            }
        }
        Value::Array(array) => {
            for (index, child) in array.iter_mut().enumerate() {
                collect(child, format!("{path}/{index}"), depth + 1, leaves)?;
            }
        }
        Value::Null => {}
        Value::String(text) if text.len() > 2048 || text.chars().any(char::is_control) => {}
        _ => {
            if leaves.len() >= 64 {
                return Err(UNSUPPORTED.into());
            }
            leaves.push((path, value));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_nested_fields_without_changing_unknown_values() {
        let draft = r#"{"video":{"scale":2,"groups":[true,null]},"video/scale":"auto"}"#;
        let result = edit(draft, None).unwrap();
        let inputs = result["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| {
                match field["name"].as_str().unwrap() {
                    "video/scale" => "3",
                    "video/groups/0" => "false",
                    "video~1scale" => "auto",
                    _ => panic!(),
                }
                .to_owned()
            })
            .collect();
        let result = edit(draft, Some(inputs)).unwrap();
        let saved: Value = serde_json::from_str(result["config_json"].as_str().unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({"video":{"scale":3,"groups":[false,null]},"video/scale":"auto"})
        );
        assert!(edit("[true]", Some(vec!["2".into()])).is_err());
        assert!(edit(&json!(vec![0; 65]).to_string(), None).is_err());
    }
}
