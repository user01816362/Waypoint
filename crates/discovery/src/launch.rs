//! Validated launch options, Proton/Wine DLL override helpers, and read-only launch plans.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{DiscoveryError, GameInstallation, GameRuntimeInspection};

pub const MAX_LAUNCH_ARGS_BYTES: usize = 2048;
const MAX_LAUNCH_TOKENS: usize = 64;
const MAX_DLL_OVERRIDE_BYTES: usize = 64;
const MAX_ENV_KEY_BYTES: usize = 64;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InstallationLaunchOptions {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub custom_args: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proton_dll_override: Option<String>,
}

impl InstallationLaunchOptions {
    pub fn is_default(&self) -> bool {
        self.custom_args.is_empty() && self.proton_dll_override.is_none()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ParsedLaunchArgs {
    pub env_vars: BTreeMap<String, String>,
    pub wrapper_prefix: Vec<String>,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchPlan {
    pub installation_id: String,
    pub host_os: String,
    pub execution_environment: String,
    pub uses_proton_or_wine: bool,
    pub suggested_dll_override: Option<String>,
    pub effective_dll_override: Option<String>,
    pub env_vars: BTreeMap<String, String>,
    pub wrapper_prefix: Vec<String>,
    pub args: Vec<String>,
    pub steam_launch_options_preview: Option<String>,
    pub notes: Vec<String>,
}

/// Validate and normalize a Proton/Wine proxy DLL override name (such as
/// `"winhttp"` or `"version"`), stripping an optional `.dll` suffix and
/// rejecting path separators, control characters, and shell/override delimiters.
pub fn validate_dll_override(dll: &str) -> Result<String, DiscoveryError> {
    if dll.chars().any(char::is_control) {
        return Err(DiscoveryError::InvalidLaunchOptions(
            "DLL override name cannot contain control characters".to_owned(),
        ));
    }
    let trimmed = dll.trim();
    let base = strip_dll_suffix(trimmed);
    let normalized = base.to_ascii_lowercase();
    let Some(first) = normalized.as_bytes().first() else {
        return Err(DiscoveryError::InvalidLaunchOptions(
            "DLL override name cannot be empty".to_owned(),
        ));
    };
    let valid = normalized.len() <= MAX_DLL_OVERRIDE_BYTES
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && normalized.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        });
    if !valid {
        return Err(DiscoveryError::InvalidLaunchOptions(
            "DLL override name contains unsupported characters".to_owned(),
        ));
    }
    Ok(normalized)
}

/// Parse and validate custom launch arguments into environment assignments,
/// optional wrapper commands before `%command%`, and game arguments.
pub fn parse_launch_args(raw: &str) -> Result<ParsedLaunchArgs, DiscoveryError> {
    if raw.len() > MAX_LAUNCH_ARGS_BYTES {
        return Err(DiscoveryError::InvalidLaunchOptions(format!(
            "launch arguments exceed {MAX_LAUNCH_ARGS_BYTES} bytes"
        )));
    }
    if raw.chars().any(char::is_control) {
        return Err(DiscoveryError::InvalidLaunchOptions(
            "launch arguments cannot contain control characters".to_owned(),
        ));
    }

    let tokens = lex_launch_args(raw)?;
    if tokens.len() > MAX_LAUNCH_TOKENS {
        return Err(DiscoveryError::InvalidLaunchOptions(format!(
            "launch arguments exceed {MAX_LAUNCH_TOKENS} tokens"
        )));
    }

    let mut command_index = None;
    for (index, token) in tokens.iter().enumerate() {
        if !token.quoted_prefix && token.text == "%command%" {
            if command_index.is_some() {
                return Err(DiscoveryError::InvalidLaunchOptions(
                    "multiple %command% placeholders are not allowed".to_owned(),
                ));
            }
            command_index = Some(index);
        }
    }

    let mut env_vars = BTreeMap::new();
    let mut wrapper_prefix = Vec::new();
    let mut args = Vec::new();

    if let Some(cmd_idx) = command_index {
        let mut in_wrapper = false;
        for token in &tokens[..cmd_idx] {
            let env_pair = (!in_wrapper && !token.quoted_prefix)
                .then(|| split_env_assignment(&token.text))
                .flatten();
            if let Some((key, value)) = env_pair {
                env_vars.insert(key, value);
                continue;
            }
            in_wrapper = true;
            wrapper_prefix.push(token.text.clone());
        }
        for token in &tokens[cmd_idx + 1..] {
            args.push(token.text.clone());
        }
    } else {
        let mut in_args = false;
        for token in &tokens {
            let env_pair = (!in_args && !token.quoted_prefix)
                .then(|| split_env_assignment(&token.text))
                .flatten();
            if let Some((key, value)) = env_pair {
                env_vars.insert(key, value);
                continue;
            }
            in_args = true;
            args.push(token.text.clone());
        }
    }

    Ok(ParsedLaunchArgs {
        env_vars,
        wrapper_prefix,
        args,
    })
}

/// Build a read-only launch plan and Steam launch-options preview from a saved
/// installation, optional runtime inspection, and target host OS.
pub fn build_launch_plan(
    installation: &GameInstallation,
    inspection: Option<&GameRuntimeInspection>,
    host_os: &str,
) -> Result<LaunchPlan, DiscoveryError> {
    let parsed = parse_launch_args(&installation.launch_options.custom_args)?;
    let configured_dll = installation
        .launch_options
        .proton_dll_override
        .as_deref()
        .map(validate_dll_override)
        .transpose()?;

    let execution_environment = inspection
        .map_or("unknown", |info| info.execution_environment.as_str())
        .to_owned();
    let is_windows_binary = inspection
        .and_then(|info| info.executable_format.as_deref())
        .is_some_and(|format| matches!(format, "pe64" | "pe32"));
    let env_lower = execution_environment.to_ascii_lowercase();
    let uses_proton_or_wine = env_lower == "steam-proton"
        || env_lower.contains("proton")
        || env_lower.contains("wine")
        || (host_os != "windows" && is_windows_binary);

    let suggested_dll_override = if uses_proton_or_wine {
        inspection.and_then(|info| suggest_proxy_dll(&info.detected_loaders))
    } else {
        None
    };

    let mut notes = Vec::new();
    let effective_dll_override = if host_os == "windows" && !uses_proton_or_wine {
        if configured_dll.is_some() {
            notes.push("proton DLL override ignored on native Windows".to_owned());
        }
        None
    } else {
        configured_dll.or_else(|| suggested_dll_override.clone())
    };

    let mut env_vars = parsed.env_vars;
    if let Some(dll) = &effective_dll_override {
        merge_wine_dll_override(&mut env_vars, dll);
        let note = format!("Proton/Wine override prepared for {dll}.dll");
        notes.push(note);
    }

    let steam_launch_options_preview =
        format_steam_launch_options_preview(&env_vars, &parsed.wrapper_prefix, &parsed.args);

    Ok(LaunchPlan {
        installation_id: installation.id.clone(),
        host_os: host_os.to_owned(),
        execution_environment,
        uses_proton_or_wine,
        suggested_dll_override,
        effective_dll_override,
        env_vars,
        wrapper_prefix: parsed.wrapper_prefix,
        args: parsed.args,
        steam_launch_options_preview,
        notes,
    })
}

struct LexToken {
    text: String,
    quoted_prefix: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum QuoteState {
    Unquoted,
    Single,
    Double,
}

fn lex_launch_args(raw: &str) -> Result<Vec<LexToken>, DiscoveryError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quoted_prefix = false;
    let mut seen_equals = false;
    let mut state = QuoteState::Unquoted;
    let mut chars = raw.chars();

    while let Some(ch) = chars.next() {
        match state {
            QuoteState::Unquoted => {
                if ch.is_whitespace() {
                    if in_token {
                        tokens.push(LexToken {
                            text: std::mem::take(&mut current),
                            quoted_prefix,
                        });
                        in_token = false;
                        quoted_prefix = false;
                        seen_equals = false;
                    }
                    continue;
                }
                if is_forbidden_unquoted_char(ch) {
                    return Err(DiscoveryError::InvalidLaunchOptions(format!(
                        "unsupported shell character '{ch}' in launch arguments"
                    )));
                }
                match ch {
                    '\'' => {
                        in_token = true;
                        if !seen_equals {
                            quoted_prefix = true;
                        }
                        state = QuoteState::Single;
                    }
                    '"' => {
                        in_token = true;
                        if !seen_equals {
                            quoted_prefix = true;
                        }
                        state = QuoteState::Double;
                    }
                    '\\' => {
                        let Some(next) = chars.next() else {
                            return Err(DiscoveryError::InvalidLaunchOptions(
                                "unterminated escape sequence in launch arguments".to_owned(),
                            ));
                        };
                        if is_forbidden_unquoted_char(next) {
                            return Err(DiscoveryError::InvalidLaunchOptions(format!(
                                "unsupported shell character '{next}' in launch arguments"
                            )));
                        }
                        in_token = true;
                        if matches!(next, ' ' | '"' | '\'' | '\\') {
                            current.push(next);
                        } else {
                            current.push('\\');
                            current.push(next);
                        }
                    }
                    _ => {
                        in_token = true;
                        if ch == '=' {
                            seen_equals = true;
                        }
                        current.push(ch);
                    }
                }
            }
            QuoteState::Single => {
                if matches!(ch, '`' | '$') {
                    return Err(DiscoveryError::InvalidLaunchOptions(format!(
                        "unsupported shell expansion character '{ch}' in launch arguments"
                    )));
                }
                if ch == '\'' {
                    state = QuoteState::Unquoted;
                } else {
                    current.push(ch);
                }
            }
            QuoteState::Double => {
                if matches!(ch, '`' | '$') {
                    return Err(DiscoveryError::InvalidLaunchOptions(format!(
                        "unsupported shell expansion character '{ch}' in launch arguments"
                    )));
                }
                match ch {
                    '"' => state = QuoteState::Unquoted,
                    '\\' => {
                        let Some(next) = chars.next() else {
                            return Err(DiscoveryError::InvalidLaunchOptions(
                                "unterminated quote in launch arguments".to_owned(),
                            ));
                        };
                        if matches!(next, '`' | '$') {
                            return Err(DiscoveryError::InvalidLaunchOptions(format!(
                                "unsupported shell expansion character '{next}' in launch arguments"
                            )));
                        }
                        if matches!(next, '"' | '\\') {
                            current.push(next);
                        } else {
                            current.push('\\');
                            current.push(next);
                        }
                    }
                    _ => current.push(ch),
                }
            }
        }
    }

    if state != QuoteState::Unquoted {
        return Err(DiscoveryError::InvalidLaunchOptions(
            "unterminated quote in launch arguments".to_owned(),
        ));
    }
    if in_token {
        tokens.push(LexToken {
            text: current,
            quoted_prefix,
        });
    }
    Ok(tokens)
}

fn is_forbidden_unquoted_char(ch: char) -> bool {
    matches!(ch, ';' | '|' | '&' | '<' | '>' | '`' | '$' | '(' | ')')
}

fn split_env_assignment(token: &str) -> Option<(String, String)> {
    let (key, value) = token.split_once('=')?;
    if !is_valid_env_key(key) {
        return None;
    }
    Some((key.to_owned(), value.to_owned()))
}

fn is_valid_env_key(key: &str) -> bool {
    let Some(&first) = key.as_bytes().first() else {
        return false;
    };
    key.len() <= MAX_ENV_KEY_BYTES
        && (first.is_ascii_alphabetic() || first == b'_')
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn strip_dll_suffix(name: &str) -> &str {
    let Some(split_at) = name.len().checked_sub(4).filter(|&index| index > 0) else {
        return name;
    };
    if name
        .get(split_at..)
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".dll"))
    {
        &name[..split_at]
    } else {
        name
    }
}

fn suggest_proxy_dll(detected_loaders: &[String]) -> Option<String> {
    if detected_loaders
        .iter()
        .any(|loader| matches!(loader.as_str(), "bepinex" | "unity-doorstop"))
    {
        return Some("winhttp".to_owned());
    }
    if detected_loaders
        .iter()
        .any(|loader| matches!(loader.as_str(), "lovely" | "melonloader"))
    {
        return Some("version".to_owned());
    }
    None
}

fn merge_wine_dll_override(env_vars: &mut BTreeMap<String, String>, dll: &str) {
    let entry = env_vars.entry("WINEDLLOVERRIDES".to_owned()).or_default();
    let already_present = entry.split(';').any(|segment| {
        let name = segment.split('=').next().unwrap_or("").trim();
        strip_dll_suffix(name).eq_ignore_ascii_case(dll)
    });
    if !already_present {
        if !entry.is_empty() && !entry.ends_with(';') {
            entry.push(';');
        }
        entry.push_str(dll);
        entry.push_str("=n,b");
    }
}

fn is_safe_bare_token(token: &str) -> bool {
    !token.is_empty()
        && token != "%command%"
        && token.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':' | b'+' | b'@')
        })
}

fn format_steam_launch_options_preview(
    env_vars: &BTreeMap<String, String>,
    wrapper_prefix: &[String],
    args: &[String],
) -> Option<String> {
    if env_vars.is_empty() && wrapper_prefix.is_empty() && args.is_empty() {
        return None;
    }

    let mut parts = Vec::new();
    for (key, value) in env_vars {
        if is_safe_bare_token(value) {
            parts.push(format!("{key}={value}"));
        } else {
            parts.push(format!("{key}=\"{}\"", escape_double_quoted(value)));
        }
    }
    for token in wrapper_prefix {
        parts.push(format_arg_token(token));
    }
    if !env_vars.is_empty() || !wrapper_prefix.is_empty() {
        parts.push("%command%".to_owned());
    }
    for token in args {
        parts.push(format_arg_token(token));
    }
    Some(parts.join(" "))
}

fn format_arg_token(token: &str) -> String {
    if is_safe_bare_token(token) {
        token.to_owned()
    } else {
        format!("\"{}\"", escape_double_quoted(token))
    }
}

fn escape_double_quoted(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '"' | '\\' | '$' | '`') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}
