use super::*;

pub(crate) const INVALID_SCHEMA: &str = "Package configuration schema is invalid or changed.";
pub(crate) const INVALID_VALUE: &str = "Configuration does not match the package schema.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schema {
    schema_version: u32,
    fields: BTreeMap<String, Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    default: Value,
    minimum: Option<f64>,
    maximum: Option<f64>,
    choices: Option<Vec<String>>,
}

impl Field {
    fn accepts(&self, value: &Value) -> bool {
        match (&self.default, value) {
            (Value::Number(_), Value::Number(number)) => {
                self.choices.is_none()
                    && number.as_f64().is_some_and(|n| {
                        self.minimum.is_none_or(|min| n >= min)
                            && self.maximum.is_none_or(|max| n <= max)
                    })
            }
            (Value::String(_), Value::String(text)) => {
                self.minimum.is_none()
                    && self.maximum.is_none()
                    && self
                        .choices
                        .as_ref()
                        .is_none_or(|choices| choices.contains(text))
            }
            (Value::Bool(_), Value::Bool(_)) => {
                self.minimum.is_none() && self.maximum.is_none() && self.choices.is_none()
            }
            _ => false,
        }
    }
}

impl Schema {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let schema: Self = serde_json::from_slice(bytes).map_err(|_| INVALID_SCHEMA)?;
        if schema.schema_version != 1
            || schema.fields.is_empty()
            || schema.fields.len() > 64
            || schema.fields.iter().any(|(key, field)| {
                key.is_empty()
                    || key.len() > 128
                    || key.chars().any(char::is_control)
                    || !field.accepts(&field.default)
            })
        {
            return Err(INVALID_SCHEMA.into());
        }
        Ok(schema)
    }

    pub(super) fn defaults(self) -> Value {
        Value::Object(
            self.fields
                .into_iter()
                .map(|(key, field)| (key, field.default))
                .collect(),
        )
    }

    pub(super) fn validate(&self, config: &Value) -> Result<(), String> {
        let object = config.as_object().ok_or(INVALID_VALUE)?;
        if self
            .fields
            .iter()
            .any(|(name, field)| object.get(name).is_none_or(|value| !field.accepts(value)))
        {
            return Err(INVALID_VALUE.into());
        }
        Ok(())
    }
}

impl CoreState {
    pub(super) fn package_schema(
        &self,
        id: &PackageId,
        version: &Version,
    ) -> Result<Option<Schema>, String> {
        self.packages
            .configuration_schema(id, version)
            .map_err(|_| INVALID_SCHEMA)?
            .as_deref()
            .map(Schema::parse)
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_declared_fields_and_keep_extensions() {
        let bytes = br#"{"schema_version":1,"fields":{"level":{"default":2,"minimum":1,"maximum":3},"mode":{"default":"quiet","choices":["quiet","full"]},"show":{"default":true}}}"#;
        let schema = Schema::parse(bytes).unwrap();
        let mut draft = Schema::parse(bytes).unwrap().defaults();
        draft["extra"] = json!([1, 2]);
        schema.validate(&draft).unwrap();
        for (key, invalid) in [
            ("level", json!(4)),
            ("mode", json!("other")),
            ("show", json!("true")),
        ] {
            let mut bad = draft.clone();
            bad[key] = invalid;
            assert!(schema.validate(&bad).is_err());
        }
        assert!(
            Schema::parse(br#"{"schema_version":1,"fields":{"x":{"default":2,"minimum":3}}}"#)
                .is_err()
        );
    }
}
