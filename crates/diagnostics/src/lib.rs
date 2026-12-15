//! Bounded, structured diagnostics with previewable privacy redaction.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use fs4::FileExt;
use serde::{Deserialize, Serialize};
use url::Url;

pub const DIAGNOSTIC_SCHEMA_VERSION: u32 = 1;
pub const MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_BUNDLE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_EVENTS: usize = 20_000;
pub const MAX_MEMORY_EVENTS: usize = 5_000;
const MAX_FIELD_BYTES: usize = 4_096;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogComponent {
    Manager,
    Catalog,
    Package,
    Profile,
    Loader,
    Payload,
    Update,
    Recovery,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticEvent {
    pub timestamp_unix_millis: u64,
    pub level: LogLevel,
    pub component: LogComponent,
    pub code: String,
    pub message: String,
    pub fields: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct RedactionRules {
    private_values: Vec<String>,
}

impl RedactionRules {
    /// Build baseline redaction rules from the current user's home directories.
    pub fn for_current_user() -> Self {
        let mut values = ["HOME", "USERPROFILE"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(|value| value.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        if let (Some(drive), Some(path)) =
            (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
        {
            values.push(format!(
                "{}{}",
                drive.to_string_lossy(),
                path.to_string_lossy()
            ));
        }
        Self::new(values)
    }

    /// Register OS-provided home/user values for replacement in free-text logs.
    pub fn new(private_values: impl IntoIterator<Item = String>) -> Self {
        Self {
            private_values: private_values
                .into_iter()
                .filter(|value| !value.is_empty())
                .collect(),
        }
    }

    fn redact(&self, value: &str) -> String {
        let mut output = value.to_owned();
        for private_value in &self.private_values {
            output = replace_case_insensitive(&output, private_value, "<redacted>");
        }
        redact_emails(&redact_urls(&output))
    }
}

#[derive(Debug)]
pub enum DiagnosticError {
    Io(io::Error),
    Json(serde_json::Error),
    InvalidCode,
    TooManyEvents,
    BundleTooLarge { actual: usize, limit: usize },
    UnsafeLogPath,
}

impl fmt::Display for DiagnosticError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "diagnostic log write failed: {error}"),
            Self::Json(error) => {
                write!(formatter, "diagnostic bundle serialization failed: {error}")
            }
            Self::InvalidCode => formatter.write_str("diagnostic error code is invalid"),
            Self::TooManyEvents => {
                formatter.write_str("diagnostic bundle contains too many events")
            }
            Self::BundleTooLarge { actual, limit } => {
                write!(
                    formatter,
                    "diagnostic bundle is {actual} bytes; limit is {limit}"
                )
            }
            Self::UnsafeLogPath => formatter.write_str("diagnostic log path is not a regular file"),
        }
    }
}

impl std::error::Error for DiagnosticError {}

impl From<io::Error> for DiagnosticError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for DiagnosticError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// A process-local event view backed by an append-only, size-bounded JSONL log.
pub struct DiagnosticLog {
    path: PathBuf,
    rules: RedactionRules,
    events: VecDeque<DiagnosticEvent>,
}

impl DiagnosticLog {
    pub fn open(
        data_directory: impl AsRef<Path>,
        rules: RedactionRules,
    ) -> Result<Self, DiagnosticError> {
        fs::create_dir_all(data_directory.as_ref())?;
        let root = fs::canonicalize(data_directory.as_ref())?;
        let metadata = fs::symlink_metadata(&root)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(DiagnosticError::UnsafeLogPath);
        }
        let path = root.join("waypoint.jsonl");
        validate_regular_file_if_present(&path)?;
        let mut log = Self {
            path,
            rules,
            events: VecDeque::with_capacity(MAX_MEMORY_EVENTS),
        };
        log.load_recent()?;
        Ok(log)
    }

    pub fn record(
        &mut self,
        level: LogLevel,
        component: LogComponent,
        code: &str,
        message: &str,
        fields: BTreeMap<String, String>,
    ) -> Result<DiagnosticEvent, DiagnosticError> {
        if !valid_code(code) {
            return Err(DiagnosticError::InvalidCode);
        }
        let event = DiagnosticEvent {
            timestamp_unix_millis: now_unix_millis(),
            level,
            component,
            code: code.to_owned(),
            message: truncate(self.rules.redact(message), MAX_FIELD_BYTES),
            fields: fields
                .into_iter()
                .map(|(key, value)| {
                    let value = if is_sensitive_key(&key) {
                        "<redacted>".to_owned()
                    } else {
                        truncate(self.rules.redact(&value), MAX_FIELD_BYTES)
                    };
                    (truncate(key, 128), value)
                })
                .collect(),
        };
        self.append_event(&event)?;
        self.events.push_back(event.clone());
        while self.events.len() > MAX_MEMORY_EVENTS {
            self.events.pop_front();
        }
        Ok(event)
    }

    pub fn recent(&self, limit: usize) -> impl Iterator<Item = &DiagnosticEvent> {
        self.events.iter().rev().take(limit.min(MAX_MEMORY_EVENTS))
    }

    pub fn preview_bundle(&self) -> Result<DiagnosticBundlePreview, DiagnosticError> {
        let mut events: Vec<_> = self.events.iter().cloned().collect();
        if events.len() > MAX_EVENTS {
            let excess = events.len() - MAX_EVENTS;
            events.drain(..excess);
        }
        let created_at_unix_millis = now_unix_millis();
        loop {
            let bundle = DiagnosticBundle {
                schema_version: DIAGNOSTIC_SCHEMA_VERSION,
                created_at_unix_millis,
                event_count: events.len(),
                events: events.clone(),
            };
            let serialized = serde_json::to_vec_pretty(&bundle)?;
            if serialized.len() <= MAX_BUNDLE_BYTES {
                return Ok(DiagnosticBundlePreview { bundle, serialized });
            }
            if events.is_empty() {
                return Err(DiagnosticError::BundleTooLarge {
                    actual: serialized.len(),
                    limit: MAX_BUNDLE_BYTES,
                });
            }
            let drop_count = (events.len() / 2).max(1);
            events.drain(..drop_count);
        }
    }

    fn append_event(&self, event: &DiagnosticEvent) -> Result<(), DiagnosticError> {
        let lock = open_log_lock(&self.path)?;
        FileExt::lock(&lock)?;
        let result = (|| {
            validate_regular_file_if_present(&self.path)?;
            let bytes = serde_json::to_vec(event)?;
            if bytes.len() as u64 + 1 > MAX_LOG_BYTES {
                return Err(DiagnosticError::BundleTooLarge {
                    actual: bytes.len() + 1,
                    limit: MAX_LOG_BYTES as usize,
                });
            }
            if fs::metadata(&self.path)
                .map(|metadata| metadata.len() + bytes.len() as u64 + 1 > MAX_LOG_BYTES)
                .unwrap_or(false)
            {
                rotate_log(&self.path)?;
            }
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            file.write_all(&bytes)?;
            file.write_all(b"\n")?;
            file.sync_data()?;
            Ok(())
        })();
        let _ = FileExt::unlock(&lock);
        result
    }

    fn load_recent(&mut self) -> Result<(), DiagnosticError> {
        let lock = open_log_lock(&self.path)?;
        FileExt::lock_shared(&lock)?;
        let result = self.load_recent_locked();
        let _ = FileExt::unlock(&lock);
        result
    }

    fn load_recent_locked(&mut self) -> Result<(), DiagnosticError> {
        if !self.path.exists() {
            return Ok(());
        }
        validate_regular_file_if_present(&self.path)?;
        let file = File::open(&self.path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(DiagnosticError::UnsafeLogPath);
        }
        if metadata.len() > MAX_LOG_BYTES {
            return Err(DiagnosticError::BundleTooLarge {
                actual: usize::try_from(metadata.len()).unwrap_or(usize::MAX),
                limit: MAX_LOG_BYTES as usize,
            });
        }
        let mut contents = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
        file.take(MAX_LOG_BYTES + 1).read_to_end(&mut contents)?;
        if contents.len() as u64 > MAX_LOG_BYTES {
            return Err(DiagnosticError::BundleTooLarge {
                actual: contents.len(),
                limit: MAX_LOG_BYTES as usize,
            });
        }
        let mut skipped_lines = 0_usize;
        for line in contents.split(|byte| *byte == b'\n') {
            if line.is_empty() {
                continue;
            }
            let Ok(mut event) = serde_json::from_slice::<DiagnosticEvent>(line) else {
                skipped_lines += 1;
                continue;
            };
            if !valid_code(&event.code) {
                skipped_lines += 1;
                continue;
            }
            event.message = self.rules.redact(&event.message);
            event.fields = std::mem::take(&mut event.fields)
                .into_iter()
                .map(|(key, value)| {
                    let value = if is_sensitive_key(&key) {
                        "<redacted>".to_owned()
                    } else {
                        self.rules.redact(&value)
                    };
                    (key, value)
                })
                .collect();
            if self.events.len() == MAX_MEMORY_EVENTS {
                self.events.pop_front();
            }
            self.events.push_back(event);
        }
        if skipped_lines > 0 {
            if self.events.len() == MAX_MEMORY_EVENTS {
                self.events.pop_front();
            }
            self.events.push_back(DiagnosticEvent {
                timestamp_unix_millis: now_unix_millis(),
                level: LogLevel::Warning,
                component: LogComponent::Manager,
                code: "diagnostic_log_lines_skipped".to_owned(),
                message: "Skipped malformed diagnostic log entries while loading recent history."
                    .to_owned(),
                fields: BTreeMap::from([("skipped_count".to_owned(), skipped_lines.to_string())]),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticBundle {
    pub schema_version: u32,
    pub created_at_unix_millis: u64,
    pub event_count: usize,
    pub events: Vec<DiagnosticEvent>,
}

#[derive(Clone, Debug)]
pub struct DiagnosticBundlePreview {
    bundle: DiagnosticBundle,
    serialized: Vec<u8>,
}

impl DiagnosticBundlePreview {
    pub fn bundle(&self) -> &DiagnosticBundle {
        &self.bundle
    }

    /// The caller displays the preview before offering these bytes to a Save dialog.
    pub fn save_bytes(&self) -> &[u8] {
        &self.serialized
    }
}

fn open_log_lock(log_path: &Path) -> Result<File, DiagnosticError> {
    let lock_path = log_path.with_extension("jsonl.lock");
    validate_regular_file_if_present(&lock_path)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    if !lock.metadata()?.is_file() {
        return Err(DiagnosticError::UnsafeLogPath);
    }
    Ok(lock)
}

fn rotate_log(path: &Path) -> Result<(), DiagnosticError> {
    let backup = path.with_extension("jsonl.1");
    validate_regular_file_if_present(&backup)?;
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    if path.exists() {
        fs::rename(path, backup)?;
    }
    Ok(())
}

fn validate_regular_file_if_present(path: &Path) -> Result<(), DiagnosticError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(DiagnosticError::UnsafeLogPath)
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(DiagnosticError::Io(error)),
    }
}

fn valid_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "authorization",
        "cookie",
        "credential",
        "email",
        "username",
        "home",
        "path",
        "directory",
    ]
    .iter()
    .any(|needle| key.contains(needle))
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_owned();
    }
    if needle.is_ascii() {
        let mut output = String::with_capacity(haystack.len());
        let haystack_bytes = haystack.as_bytes();
        let needle_bytes = needle.as_bytes();
        let mut index = 0;
        while index < haystack.len() {
            let end = index + needle_bytes.len();
            if end <= haystack.len()
                && haystack.is_char_boundary(end)
                && haystack_bytes[index..end].eq_ignore_ascii_case(needle_bytes)
            {
                output.push_str(replacement);
                index = end;
            } else if let Some(character) = haystack[index..].chars().next() {
                output.push(character);
                index += character.len_utf8();
            } else {
                break;
            }
        }
        return output;
    }
    let needle_lower: Vec<String> = needle
        .chars()
        .map(|character| character.to_lowercase().to_string())
        .collect();
    let chars: Vec<char> = haystack.chars().collect();
    let mut output = String::with_capacity(haystack.len());
    let mut index = 0;
    while index < chars.len() {
        let end = index + needle_lower.len();
        if end <= chars.len()
            && chars[index..end]
                .iter()
                .zip(&needle_lower)
                .all(|(ch, target)| ch.to_lowercase().to_string() == *target)
        {
            output.push_str(replacement);
            index = end;
        } else {
            output.push(chars[index]);
            index += 1;
        }
    }
    output
}

fn map_tokens_preserving_whitespace(
    value: &str,
    mut transform: impl FnMut(&str) -> String,
) -> String {
    let mut output = String::with_capacity(value.len());
    let mut token_start = None;
    for (index, character) in value.char_indices() {
        if character.is_whitespace() {
            if let Some(start) = token_start.take() {
                output.push_str(&transform(&value[start..index]));
            }
            output.push(character);
        } else if token_start.is_none() {
            token_start = Some(index);
        }
    }
    if let Some(start) = token_start {
        output.push_str(&transform(&value[start..]));
    }
    output
}

fn redact_urls(value: &str) -> String {
    map_tokens_preserving_whitespace(value, |word| {
        let (prefix, rest) = split_leading_punctuation(word);
        let (candidate, suffix) = split_trailing_punctuation(rest);
        match Url::parse(candidate) {
            Ok(mut url) if matches!(url.scheme(), "http" | "https") => {
                let _ = url.set_username("");
                let _ = url.set_password(None);
                url.set_query(None);
                url.set_fragment(None);
                format!("{prefix}{url}{suffix}")
            }
            _ => word.to_owned(),
        }
    })
}

fn split_leading_punctuation(value: &str) -> (&str, &str) {
    let start = value
        .char_indices()
        .find(|(_, character)| !matches!(character, '(' | '[' | '{' | '<' | '"' | '\'' | '`'))
        .map_or(value.len(), |(index, _)| index);
    value.split_at(start)
}

fn split_trailing_punctuation(value: &str) -> (&str, &str) {
    let end = value
        .char_indices()
        .rev()
        .find(|(_, character)| {
            !matches!(
                character,
                '.' | ',' | ';' | ':' | ')' | ']' | '}' | '>' | '"' | '\'' | '`'
            )
        })
        .map_or(0, |(index, character)| index + character.len_utf8());
    value.split_at(end)
}

fn redact_emails(value: &str) -> String {
    map_tokens_preserving_whitespace(value, |word| {
        let Some(at) = word.find('@') else {
            return word.to_owned();
        };
        let start = word[..at]
            .rfind(['<', '(', '[', '{', ',', ';', '"', '\'', '`'])
            .map_or(0, |index| index + 1);
        let end = word[at + 1..]
            .find(['>', ')', ']', '}', ',', ';', '"', '\'', '`'])
            .map_or(word.len(), |index| at + 1 + index);
        let local = &word[start..at];
        let domain = word[at + 1..end].trim_end_matches('.');
        let effective_end = at + 1 + domain.len();
        let valid_local = !local.is_empty() && !local.contains(':') && !local.contains('/');
        let valid_domain = !domain.is_empty()
            && !domain.starts_with('.')
            && domain.contains('.')
            && !domain.contains(':')
            && domain
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'));
        if valid_local && valid_domain {
            format!("{}<email>{}", &word[..start], &word[effective_end..])
        } else {
            word.to_owned()
        }
    })
}

fn truncate(mut value: String, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
    value
}

fn now_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

    fn temp_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "waypoint-diagnostics-{}-{}",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create temporary diagnostic directory");
        path
    }

    #[test]
    fn support_bundle_redacts_private_values_emails_urls_and_sensitive_fields() {
        let root = temp_dir();
        let mut log = DiagnosticLog::open(&root, RedactionRules::new(["/Users/alice".to_owned()]))
            .expect("open diagnostic log");
        let fields = BTreeMap::from([
            ("profile_path".to_owned(), "/Users/alice/Game".to_owned()),
            (
                "catalog_url".to_owned(),
                "https://mods.example/index?token=abc".to_owned(),
            ),
        ]);
        let event = log
            .record(
                LogLevel::Warning,
                LogComponent::Catalog,
                "catalog_timeout",
                "failed for alice@example.org at https://mods.example/a?token=abc",
                fields,
            )
            .expect("record structured diagnostic");
        assert!(!event.message.contains("alice@example.org"));
        assert!(!event.message.contains("token=abc"));
        assert!(!event.message.contains("/Users/alice"));
        assert_eq!(
            event.fields.get("profile_path").map(String::as_str),
            Some("<redacted>")
        );
        let bundle = log.preview_bundle().expect("preview redacted bundle");
        assert_eq!(bundle.bundle().event_count, 1);
        assert!(!String::from_utf8_lossy(bundle.save_bytes()).contains("token=abc"));
        fs::remove_dir_all(root).expect("clean diagnostic data");
    }

    #[test]
    fn structured_log_reloads_bounded_recent_events() {
        let root = temp_dir();
        {
            let mut log = DiagnosticLog::open(&root, RedactionRules::default()).expect("open log");
            log.record(
                LogLevel::Info,
                LogComponent::Manager,
                "manager_started",
                "ready",
                BTreeMap::new(),
            )
            .expect("record event");
        }
        let log = DiagnosticLog::open(&root, RedactionRules::default()).expect("reload log");
        assert_eq!(
            log.recent(1).next().map(|event| event.code.as_str()),
            Some("manager_started")
        );
        fs::remove_dir_all(root).expect("clean diagnostic data");
    }

    #[test]
    fn support_preview_redacts_paths_from_logs_written_before_rules_were_added() {
        let root = temp_dir();
        {
            let mut log = DiagnosticLog::open(&root, RedactionRules::default()).expect("open log");
            log.record(
                LogLevel::Error,
                LogComponent::Profile,
                "profile_storage_failed",
                "profile storage failed at /private/user/Waypoint/profiles",
                BTreeMap::from([("profile_path".to_owned(), "/private/user/Game".to_owned())]),
            )
            .expect("record private path");
        }
        let log = DiagnosticLog::open(&root, RedactionRules::new(["/private/user".to_owned()]))
            .expect("reload with redaction rules");
        let preview = log.preview_bundle().expect("preview redacted bundle");
        let bundle = String::from_utf8_lossy(preview.save_bytes());
        assert!(!bundle.contains("/private/user"));
        assert!(bundle.contains("<redacted>"));
        fs::remove_dir_all(root).expect("clean diagnostic data");
    }

    #[test]
    fn redaction_preserves_newlines_and_digests_while_handling_quotes_and_case() {
        let rules = RedactionRules::new(["/Users/Alice".to_owned()]);
        let input = concat!(
            "line1 (/users/alice/mods)\n",
            "line2 (https://mods.example/a?token=1) \"https://mods.example/b?secret=2\"\n",
            "line3 ubuntu:26.10@sha256:abcdef123456 and \"alice@example.org\"",
        );
        let redacted = rules.redact(input);
        assert!(redacted.contains('\n'));
        assert!(redacted.contains("(<redacted>/mods)"));
        assert!(redacted.contains("(https://mods.example/a)"));
        assert!(redacted.contains("\"https://mods.example/b\""));
        assert!(!redacted.contains("token=1"));
        assert!(!redacted.contains("secret=2"));
        assert!(redacted.contains("ubuntu:26.10@sha256:abcdef123456"));
        assert!(redacted.contains("\"<email>\""));
    }

    #[test]
    fn open_skips_malformed_jsonl_lines_instead_of_failing_startup() {
        let root = temp_dir();
        let good = DiagnosticEvent {
            timestamp_unix_millis: 1,
            level: LogLevel::Info,
            component: LogComponent::Manager,
            code: "manager_started".to_owned(),
            message: "ok".to_owned(),
            fields: BTreeMap::new(),
        };
        let line = serde_json::to_string(&good).expect("encode event");
        fs::write(
            root.join("waypoint.jsonl"),
            format!("{line}\n{{\"truncated\":\n"),
        )
        .expect("write log with corrupt line");

        let log = DiagnosticLog::open(&root, RedactionRules::default())
            .expect("open log despite corrupt line");
        let codes: Vec<_> = log.recent(10).map(|event| event.code.as_str()).collect();
        assert!(codes.contains(&"manager_started"));
        assert!(codes.contains(&"diagnostic_log_lines_skipped"));
        fs::remove_dir_all(root).expect("clean diagnostic data");
    }
}
