use super::*;
use waypoint_domain::{MAX_MOD_CONFIG_BYTES, fs_atomic};

const MAX_PACKAGE_CONFIG_FILES: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfigValueKind {
    Boolean,
    Integer,
    Float,
    Enum,
    String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFileEntry {
    pub section: String,
    pub key: String,
    pub value: String,
    pub default_value: Option<String>,
    pub description: String,
    pub value_kind: ConfigValueKind,
    pub acceptable_values: Vec<String>,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParsedConfigFile {
    pub relative_path: String,
    pub format: String,
    pub raw_text: String,
    pub entries: Vec<ConfigFileEntry>,
}

#[derive(Default)]
struct PendingMetadata {
    description_lines: Vec<String>,
    setting_type: Option<String>,
    default_value: Option<String>,
    acceptable_values: Vec<String>,
    min_value: Option<f64>,
    max_value: Option<f64>,
}

impl PendingMetadata {
    fn clear(&mut self) {
        self.description_lines.clear();
        self.setting_type = None;
        self.default_value = None;
        self.acceptable_values.clear();
        self.min_value = None;
        self.max_value = None;
    }
}

pub fn parse_cfg_ini(relative_path: &str, text: &str) -> Result<ParsedConfigFile, PackageError> {
    validate_relative_path(relative_path)?;
    if text.len() > MAX_MOD_CONFIG_BYTES {
        return Err(PackageError::InvalidArchive(
            "config file exceeds the 1 MiB limit",
        ));
    }
    if text.contains('\0') {
        return Err(PackageError::InvalidArchive(
            "config file contains a null byte",
        ));
    }

    let format = config_format_for_path(relative_path);
    let mut current_section = String::new();
    let mut pending = PendingMetadata::default();
    let mut entries = Vec::new();

    for (index, (raw_line, _)) in iter_lines_with_endings(text).enumerate() {
        let line = if index == 0 {
            raw_line.strip_prefix('\u{feff}').unwrap_or(raw_line)
        } else {
            raw_line
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            pending.clear();
            continue;
        }
        if let Some(section) = parse_section_header(trimmed) {
            current_section = section.to_owned();
            pending.clear();
            continue;
        }
        if let Some(description) = trimmed.strip_prefix("##") {
            let text_line = description.trim();
            if !text_line.is_empty() {
                pending.description_lines.push(text_line.to_owned());
            }
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix('#') {
            parse_hash_metadata(comment.trim(), &mut pending);
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix(';') {
            let text_line = comment.trim();
            if !text_line.is_empty() {
                pending.description_lines.push(text_line.to_owned());
            }
            continue;
        }
        if let Some((left, right)) = line.split_once('=') {
            let key = left.trim();
            if !key.is_empty() {
                let value = right.trim().to_owned();
                let value_kind = infer_value_kind(
                    pending.setting_type.as_deref(),
                    &pending.acceptable_values,
                    pending.min_value,
                    pending.max_value,
                    &value,
                    pending.default_value.as_deref(),
                );
                entries.push(ConfigFileEntry {
                    section: current_section.clone(),
                    key: key.to_owned(),
                    value,
                    default_value: pending.default_value.take(),
                    description: pending.description_lines.join("\n"),
                    value_kind,
                    acceptable_values: std::mem::take(&mut pending.acceptable_values),
                    min_value: pending.min_value.take(),
                    max_value: pending.max_value.take(),
                });
                pending.clear();
            }
        }
    }

    Ok(ParsedConfigFile {
        relative_path: relative_path.to_owned(),
        format: format.to_owned(),
        raw_text: normalize_bare_cr(text),
        entries,
    })
}

pub fn apply_cfg_ini_edits(
    original_text: &str,
    edits: &BTreeMap<String, String>,
) -> Result<String, PackageError> {
    if original_text.len() > MAX_MOD_CONFIG_BYTES {
        return Err(PackageError::InvalidArchive(
            "config file exceeds the 1 MiB limit",
        ));
    }
    let parsed = parse_cfg_ini("config.cfg", original_text)?;
    let entry_map: BTreeMap<String, &ConfigFileEntry> = parsed
        .entries
        .iter()
        .map(|entry| (composite_key(&entry.section, &entry.key), entry))
        .collect();

    for (edit_key, new_value) in edits {
        if new_value.contains(['\r', '\n', '\0']) {
            return Err(PackageError::InvalidArchive(
                "config value contains unsafe line breaks or null bytes",
            ));
        }
        let Some(entry) = entry_map.get(edit_key) else {
            return Err(PackageError::InvalidArchive(
                "config key does not exist in the target file",
            ));
        };
        validate_entry_value(entry, new_value)?;
    }

    if edits.is_empty() {
        return Ok(parsed.raw_text);
    }

    let mut output = String::with_capacity(original_text.len());
    let mut current_section = String::new();
    for (index, (content, line_ending)) in iter_lines_with_endings(original_text).enumerate() {
        let out_ending = if line_ending == "\r" {
            "\n"
        } else {
            line_ending
        };
        let normalized_content = if index == 0 {
            content.strip_prefix('\u{feff}').unwrap_or(content)
        } else {
            content
        };
        let trimmed = normalized_content.trim();
        if let Some(section) = parse_section_header(trimmed) {
            current_section = section.to_owned();
            output.push_str(content);
            output.push_str(out_ending);
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            output.push_str(content);
            output.push_str(out_ending);
            continue;
        }
        if let Some((left, right)) = content.split_once('=') {
            let key = if index == 0 {
                left.strip_prefix('\u{feff}').unwrap_or(left).trim()
            } else {
                left.trim()
            };
            let lookup_key = composite_key(&current_section, key);
            if let Some(new_value) = edits.get(&lookup_key) {
                let leading_ws_len = right.len() - right.trim_start().len();
                let sep_ws = if right.is_empty() && left.ends_with(' ') {
                    " "
                } else {
                    &right[..leading_ws_len]
                };
                output.push_str(left);
                output.push('=');
                output.push_str(sep_ws);
                output.push_str(new_value);
                output.push_str(out_ending);
                continue;
            }
        }
        output.push_str(content);
        output.push_str(out_ending);
    }

    if output.len() > MAX_MOD_CONFIG_BYTES {
        return Err(PackageError::InvalidArchive(
            "config file exceeds the 1 MiB limit",
        ));
    }
    Ok(output)
}

impl PackageStore {
    /// List and parse owned `.cfg` and `.ini` configuration files from an
    /// installed package version (capped at 64 files).
    pub fn list_package_config_files(
        &self,
        id: &PackageId,
        version: &Version,
    ) -> Result<Vec<ParsedConfigFile>, PackageError> {
        let parent = self.root.join(id.as_str());
        let directory = parent.join(version_key(version.as_str()));
        for component in [&parent, &directory] {
            let metadata = match fs::symlink_metadata(component) {
                Ok(value) => value,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(error) => return Err(error.into()),
            };
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(PackageError::InvalidStorePath);
            }
        }

        let manifest = read_manifest(&directory)?;
        if manifest.package_id != *id || manifest.version != *version {
            return Err(PackageError::OwnershipManifestInvalid);
        }

        let mut config_files: Vec<&OwnedFile> = manifest
            .files
            .iter()
            .filter(|file| {
                !file.relative_path.eq_ignore_ascii_case(OWNERSHIP_FILE)
                    && is_cfg_or_ini_path(&file.relative_path)
            })
            .collect();
        config_files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
        config_files.truncate(MAX_PACKAGE_CONFIG_FILES);

        let mut parsed_files = Vec::with_capacity(config_files.len());
        for owned in config_files {
            let path = safe_child(&directory, &owned.relative_path)?;
            let bytes = fs_atomic::read_bounded_regular_file(&path, MAX_MOD_CONFIG_BYTES as u64)?;
            if bytes.len() as u64 != owned.size_bytes
                || !waypoint_domain::sha256_eq(&sha256_hex(&bytes), &owned.sha256)
            {
                return Err(PackageError::IntegrityMismatch);
            }
            let text = String::from_utf8(bytes)
                .map_err(|_| PackageError::InvalidArchive("config file is not valid UTF-8"))?;
            parsed_files.push(parse_cfg_ini(&owned.relative_path, &text)?);
        }
        Ok(parsed_files)
    }
}

fn is_cfg_or_ini_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cfg") || ext.eq_ignore_ascii_case("ini"))
}

fn config_format_for_path(path: &str) -> &'static str {
    if Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
    {
        "ini"
    } else {
        "cfg"
    }
}

fn composite_key(section: &str, key: &str) -> String {
    if section.is_empty() {
        key.to_owned()
    } else {
        format!("{section}::{key}")
    }
}

fn iter_lines_with_endings(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let current = rest;
        let bytes = current.as_bytes();
        for (index, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' {
                rest = &current[index + 1..];
                return Some((&current[..index], "\n"));
            }
            if byte == b'\r' {
                if bytes.get(index + 1) == Some(&b'\n') {
                    rest = &current[index + 2..];
                    return Some((&current[..index], "\r\n"));
                }
                rest = &current[index + 1..];
                return Some((&current[..index], "\r"));
            }
        }
        rest = "";
        Some((current, ""))
    })
}

fn normalize_bare_cr(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    for (content, ending) in iter_lines_with_endings(text) {
        normalized.push_str(content);
        if ending == "\r" {
            normalized.push('\n');
        } else {
            normalized.push_str(ending);
        }
    }
    normalized
}

fn parse_section_header(trimmed: &str) -> Option<&str> {
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains(['[', ']']) {
        return None;
    }
    let name = inner.trim();
    (!name.is_empty()).then_some(name)
}

fn strip_ascii_prefix_ignore_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

fn parse_range_bounds(spec: &str) -> Option<(f64, f64)> {
    let tokens: Vec<&str> = spec.split_whitespace().collect();
    if tokens.len() != 3 || !tokens[1].eq_ignore_ascii_case("to") {
        return None;
    }
    let min = tokens[0].parse::<f64>().ok().filter(|v| v.is_finite())?;
    let max = tokens[2].parse::<f64>().ok().filter(|v| v.is_finite())?;
    (min <= max).then_some((min, max))
}

fn parse_hash_metadata(comment: &str, pending: &mut PendingMetadata) {
    if let Some(rest) = strip_ascii_prefix_ignore_case(comment, "setting type:") {
        let trimmed = rest.trim();
        if !trimmed.is_empty() {
            pending.setting_type = Some(trimmed.to_owned());
        }
        return;
    }
    if let Some(rest) = strip_ascii_prefix_ignore_case(comment, "default value:") {
        pending.default_value = Some(rest.trim().to_owned());
        return;
    }
    if let Some(rest) = strip_ascii_prefix_ignore_case(comment, "acceptable value range:") {
        let trimmed = rest.trim();
        let bounds = strip_ascii_prefix_ignore_case(trimmed, "range from ")
            .or_else(|| strip_ascii_prefix_ignore_case(trimmed, "from "))
            .and_then(parse_range_bounds);
        if let Some((min, max)) = bounds {
            pending.min_value = Some(min);
            pending.max_value = Some(max);
        }
        return;
    }
    if let Some(rest) = strip_ascii_prefix_ignore_case(comment, "acceptable values:") {
        let trimmed = rest.trim();
        let bounds = strip_ascii_prefix_ignore_case(trimmed, "range from ")
            .or_else(|| strip_ascii_prefix_ignore_case(trimmed, "from "))
            .and_then(parse_range_bounds);
        if let Some((min, max)) = bounds {
            pending.min_value = Some(min);
            pending.max_value = Some(max);
        } else {
            pending.acceptable_values = trimmed
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }
}

fn infer_value_kind(
    setting_type: Option<&str>,
    acceptable_values: &[String],
    min_value: Option<f64>,
    max_value: Option<f64>,
    value: &str,
    default_value: Option<&str>,
) -> ConfigValueKind {
    if let Some(kind) = setting_type {
        let lower = kind.trim().to_ascii_lowercase();
        return match lower.as_str() {
            "boolean" | "bool" => ConfigValueKind::Boolean,
            "int" | "int8" | "int16" | "int32" | "int64" | "uint" | "uint8" | "uint16"
            | "uint32" | "uint64" | "sbyte" | "byte" | "short" | "ushort" | "long" | "ulong"
            | "integer" => ConfigValueKind::Integer,
            "single" | "float" | "double" | "decimal" => ConfigValueKind::Float,
            _ if !acceptable_values.is_empty() => ConfigValueKind::Enum,
            _ => ConfigValueKind::String,
        };
    }
    if !acceptable_values.is_empty() {
        return ConfigValueKind::Enum;
    }
    if min_value.is_some() || max_value.is_some() {
        let sample = default_value.unwrap_or(value).trim();
        let bounds_are_int = min_value.is_none_or(|v| v.fract() == 0.0)
            && max_value.is_none_or(|v| v.fract() == 0.0);
        if bounds_are_int && sample.parse::<i64>().is_ok() {
            return ConfigValueKind::Integer;
        }
        return ConfigValueKind::Float;
    }
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("true") || trimmed.eq_ignore_ascii_case("false") {
        ConfigValueKind::Boolean
    } else if trimmed.parse::<i64>().is_ok() {
        ConfigValueKind::Integer
    } else if trimmed
        .parse::<f64>()
        .is_ok_and(|number| number.is_finite())
    {
        ConfigValueKind::Float
    } else {
        ConfigValueKind::String
    }
}

fn validate_entry_value(entry: &ConfigFileEntry, value: &str) -> Result<(), PackageError> {
    match entry.value_kind {
        ConfigValueKind::Boolean => {
            if !value.eq_ignore_ascii_case("true") && !value.eq_ignore_ascii_case("false") {
                return Err(PackageError::InvalidArchive(
                    "boolean config value must be true or false",
                ));
            }
        }
        ConfigValueKind::Integer => {
            let parsed = value
                .parse::<i64>()
                .map_err(|_| PackageError::InvalidArchive("invalid integer value"))?;
            let as_float = parsed as f64;
            if entry.min_value.is_some_and(|min| as_float < min)
                || entry.max_value.is_some_and(|max| as_float > max)
            {
                return Err(PackageError::InvalidArchive(
                    "integer config value is outside the allowed range",
                ));
            }
        }
        ConfigValueKind::Float => {
            let parsed = value
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .ok_or(PackageError::InvalidArchive(
                    "float config value is invalid",
                ))?;
            if entry.min_value.is_some_and(|min| parsed < min)
                || entry.max_value.is_some_and(|max| parsed > max)
            {
                return Err(PackageError::InvalidArchive(
                    "float config value is outside the allowed range",
                ));
            }
        }
        ConfigValueKind::Enum | ConfigValueKind::String => {}
    }
    if (entry.value_kind == ConfigValueKind::Enum || !entry.acceptable_values.is_empty())
        && !entry
            .acceptable_values
            .iter()
            .any(|allowed| allowed == value)
    {
        return Err(PackageError::InvalidArchive(
            "config value is not in acceptable values",
        ));
    }
    Ok(())
}
