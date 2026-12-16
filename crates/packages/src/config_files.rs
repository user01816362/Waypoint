use std::collections::VecDeque;

use super::*;
use waypoint_domain::MAX_MOD_CONFIG_BYTES;

const MAX_PACKAGE_CONFIG_FILES: usize = 64;
const MAX_CONFIG_SCAN_DEPTH: usize = 3;
const MAX_CONFIG_SCAN_ENTRIES: usize = 4_096;

pub const ALLOWED_INSTALLATION_CONFIG_DIRS: &[&str] = &["BepInEx/config", "UserData", "config"];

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
            if !fs_atomic::is_non_symlink_directory(&metadata) {
                return Err(PackageError::InvalidStorePath);
            }
        }

        let manifest = read_manifest(&directory)?;
        if manifest.package_id != *id || manifest.version != *version {
            return Err(PackageError::OwnershipManifestInvalid);
        }

        let layout = PackageLayout::detect(&manifest.files);
        let mut config_files: Vec<(String, &OwnedFile)> = manifest
            .files
            .iter()
            .filter_map(|file| {
                let path = layout.map_deploy_path(id, &file.relative_path)?;
                if is_protected_save_path(&path) || !is_cfg_or_ini_path(&path) {
                    return None;
                }
                Some((path, file))
            })
            .collect();
        config_files.sort_by(|left, right| left.0.cmp(&right.0));
        config_files.truncate(MAX_PACKAGE_CONFIG_FILES);

        let mut parsed_files = Vec::with_capacity(config_files.len());
        for (deploy_path, owned) in config_files {
            let path = safe_child(&directory, &owned.relative_path)?;
            let bytes = fs_atomic::read_bounded_regular_file(&path, MAX_MOD_CONFIG_BYTES as u64)?;
            if bytes.len() as u64 != owned.size_bytes
                || !waypoint_domain::sha256_eq(&sha256_hex(&bytes), &owned.sha256)
            {
                return Err(PackageError::IntegrityMismatch);
            }
            let text = String::from_utf8(bytes)
                .map_err(|_| PackageError::InvalidArchive("config file is not valid UTF-8"))?;
            parsed_files.push(parse_cfg_ini(&deploy_path, &text)?);
        }
        Ok(parsed_files)
    }
}

/// Discover and parse `.cfg` and `.ini` files under the specified subdirectories
/// of a game installation without following symbolic links or reparse points.
///
/// Missing subdirectories, non-UTF-8 files, and files exceeding 1 MiB are
/// skipped gracefully.
pub fn list_directory_config_files(
    installation_root: &Path,
    subdirs: &[&str],
    limit: usize,
) -> Result<Vec<ParsedConfigFile>, PackageError> {
    let root_meta = fs::symlink_metadata(installation_root)?;
    if !fs_atomic::is_non_symlink_directory(&root_meta) {
        return Err(PackageError::InvalidStorePath);
    }
    if limit == 0 {
        return Ok(Vec::new());
    }

    let mut seen_paths = BTreeSet::new();
    let mut discovered = Vec::new();
    let mut visited_entries = 0_usize;

    for subdir in subdirs {
        let normalized_subdir = validate_archive_path(subdir, true)?;
        if is_protected_save_path(&normalized_subdir) {
            continue;
        }
        let Some(subdir_path) = resolve_non_symlink_subdir(installation_root, &normalized_subdir)?
        else {
            continue;
        };

        let mut queue = VecDeque::from([(subdir_path, normalized_subdir, 0_usize)]);
        'scan: while let Some((dir_path, rel_dir, depth)) = queue.pop_front() {
            let Ok(read_dir) = fs::read_dir(&dir_path) else {
                continue;
            };
            let mut entries: Vec<_> = read_dir.flatten().collect();
            entries.sort_by_key(|entry| entry.file_name());

            for entry in entries {
                if visited_entries >= MAX_CONFIG_SCAN_ENTRIES {
                    break 'scan;
                }
                visited_entries += 1;

                let path = entry.path();
                let Ok(metadata) = fs::symlink_metadata(&path) else {
                    continue;
                };
                let is_dir = fs_atomic::is_non_symlink_directory(&metadata);
                let is_file = fs_atomic::is_non_symlink_regular_file(&metadata);
                if !is_dir && !is_file {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if name.is_empty() || name == "." || name == ".." {
                    continue;
                }
                let relative_path = format!("{rel_dir}/{name}");
                if is_protected_save_path(&relative_path) {
                    continue;
                }
                if is_dir {
                    if depth < MAX_CONFIG_SCAN_DEPTH {
                        queue.push_back((path, relative_path, depth + 1));
                    }
                } else if is_file
                    && is_cfg_or_ini_path(&relative_path)
                    && seen_paths.insert(relative_path.to_lowercase())
                {
                    discovered.push((relative_path, path));
                }
            }
        }
    }

    discovered.sort_by(|left, right| left.0.cmp(&right.0));
    let mut parsed_files = Vec::new();
    for (relative_path, path) in discovered {
        if parsed_files.len() >= limit {
            break;
        }
        let Ok(file) = fs_atomic::open_regular_file_nofollow(&path) else {
            continue;
        };
        let Ok(metadata) = file.metadata() else {
            continue;
        };
        if metadata.len() > MAX_MOD_CONFIG_BYTES as u64 {
            continue;
        }
        let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
        if file
            .take(MAX_MOD_CONFIG_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            continue;
        }
        if bytes.len() > MAX_MOD_CONFIG_BYTES {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if let Ok(parsed) = parse_cfg_ini(&relative_path, &text) {
            parsed_files.push(parsed);
        }
    }
    Ok(parsed_files)
}

/// Validate and atomically write a `.cfg` or `.ini` configuration file inside
/// one of `ALLOWED_INSTALLATION_CONFIG_DIRS` under `installation_root`.
pub fn write_installation_config_file(
    installation_root: &Path,
    relative_path: &str,
    text: &str,
) -> Result<(), PackageError> {
    let root_meta = fs::symlink_metadata(installation_root)?;
    if !fs_atomic::is_non_symlink_directory(&root_meta) {
        return Err(PackageError::InvalidStorePath);
    }
    let normalized = validate_archive_path(relative_path, false)?;
    if normalized != relative_path {
        return Err(PackageError::InvalidStorePath);
    }
    validate_relative_path(relative_path)?;
    if !is_cfg_or_ini_path(relative_path) {
        return Err(PackageError::InvalidStorePath);
    }
    let under_allowed = ALLOWED_INSTALLATION_CONFIG_DIRS.iter().any(|dir| {
        relative_path
            .get(..dir.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(dir))
            && relative_path.as_bytes().get(dir.len()) == Some(&b'/')
    });
    if !under_allowed || is_protected_save_path(relative_path) {
        return Err(PackageError::InvalidStorePath);
    }

    parse_cfg_ini(relative_path, text)?;

    let components: Vec<_> = Path::new(relative_path).components().collect();
    if components.len() < 2 {
        return Err(PackageError::InvalidStorePath);
    }
    let mut current = installation_root.to_path_buf();
    for component in &components[..components.len() - 1] {
        let Component::Normal(name) = component else {
            return Err(PackageError::InvalidStorePath);
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => {}
            Ok(_) => return Err(PackageError::InvalidStorePath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    let Component::Normal(file_name) = components[components.len() - 1] else {
        return Err(PackageError::InvalidStorePath);
    };
    let destination = current.join(file_name);
    match fs::symlink_metadata(&destination) {
        Ok(metadata) if fs_atomic::is_non_symlink_regular_file(&metadata) => {}
        Ok(_) => return Err(PackageError::InvalidStorePath),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    fs_atomic::write_atomic(&destination, text.as_bytes())?;
    Ok(())
}

fn resolve_non_symlink_subdir(
    root: &Path,
    relative_dir: &str,
) -> Result<Option<PathBuf>, PackageError> {
    let mut current = root.to_path_buf();
    for component in Path::new(relative_dir).components() {
        let Component::Normal(name) = component else {
            return Err(PackageError::InvalidStorePath);
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => {}
            Ok(metadata) if fs_atomic::is_non_symlink_regular_file(&metadata) => return Ok(None),
            Ok(_) => return Err(PackageError::InvalidStorePath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(Some(current))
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
