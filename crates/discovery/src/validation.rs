use super::*;

pub(super) fn validate_record(installation: &GameInstallation) -> Result<(), DiscoveryError> {
    let unique_evidence = installation
        .identity_evidence
        .iter()
        .collect::<BTreeSet<_>>();
    let source = installation.source.as_str();
    let valid_source_id = is_valid_source_id(source);
    let valid_source_record = if source == "manual" {
        installation.provider_product_id.is_none() && installation.provider_build_id.is_none()
    } else {
        installation
            .provider_product_id
            .as_deref()
            .is_some_and(|id| is_valid_product_id(id, source))
            && installation
                .provider_build_id
                .as_deref()
                .is_none_or(|build| {
                    !build.is_empty() && build.len() <= 256 && !build.chars().any(char::is_control)
                })
    };
    let has_adapter_match = installation
        .identity_evidence
        .contains(&IdentityEvidence::GameAdapterMatch);
    let has_provider_evidence = installation
        .identity_evidence
        .contains(&IdentityEvidence::ProviderProductId)
        && installation
            .identity_evidence
            .contains(&IdentityEvidence::ProviderDisplayName);
    let has_user_evidence = installation
        .identity_evidence
        .contains(&IdentityEvidence::UserSelectedFolder);
    let valid_identity = match installation.identity_status {
        IdentityStatus::Unidentified => {
            source == "manual"
                && installation.game_id.is_none()
                && installation.identity_adapter.is_none()
                && !has_adapter_match
                && !has_provider_evidence
                && has_user_evidence
                && installation.identity_evidence == [IdentityEvidence::UserSelectedFolder]
        }
        IdentityStatus::ProviderReported => {
            source != "manual"
                && installation.game_id.is_none()
                && installation.identity_adapter.is_none()
                && !has_adapter_match
                && has_provider_evidence
                && !has_user_evidence
        }
        IdentityStatus::GameValidated => {
            let valid_game_id = installation
                .game_id
                .as_deref()
                .is_some_and(|game_id| GameId::new(game_id).is_ok());
            let valid_adapter = installation
                .identity_adapter
                .as_ref()
                .is_some_and(|adapter| {
                    validate_adapter_metadata(&adapter.adapter_id, &adapter.adapter_version).is_ok()
                });
            let source_evidence = if source == "manual" {
                has_user_evidence && !has_provider_evidence
            } else {
                has_provider_evidence && !has_user_evidence
            };
            valid_game_id && valid_adapter && has_adapter_match && source_evidence
        }
    };
    if !valid_source_id
        || installation.display_name.trim().is_empty()
        || installation.display_name.len() > 256
        || installation.display_name.chars().any(char::is_control)
        || installation.id != installation_id(source, &installation.path)
        || installation.path.as_os_str().is_empty()
        || !installation.path.is_absolute()
        || installation.path.to_string_lossy().len() > 32 * 1024
        || installation.identity_evidence.is_empty()
        || unique_evidence.len() != installation.identity_evidence.len()
        || !valid_source_record
        || !valid_identity
        || (!installation.launch_options.custom_args.is_empty()
            && parse_launch_args(&installation.launch_options.custom_args).is_err())
        || installation
            .launch_options
            .proton_dll_override
            .as_deref()
            .is_some_and(|dll| validate_dll_override(dll).is_err())
    {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok(())
}

pub(super) fn validate_adapter_metadata(
    adapter_id: &str,
    adapter_version: &str,
) -> Result<(), DiscoveryError> {
    if !is_valid_source_id(adapter_id)
        || SemanticVersion::parse(adapter_version).is_err()
        || adapter_version.len() > 64
    {
        return Err(DiscoveryError::InvalidIdentityAdapter);
    }
    Ok(())
}

pub(super) fn is_valid_source_id(value: &str) -> bool {
    let Some(first) = value.as_bytes().first() else {
        return false;
    };
    value.len() <= 64
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
        })
}

pub(super) fn is_valid_product_id(value: &str, source: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        && (source != "steam" || value.parse::<u32>().is_ok_and(|number| number != 0))
}

pub(super) fn installation_id(source: &str, path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update([0]);
    hasher.update(path.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    format!("install-{}", &hex_lower(&digest)[..24])
}

pub(super) fn canonical_provider_path(path: &Path) -> Result<PathBuf, DiscoveryError> {
    if path.as_os_str().is_empty() || path.to_string_lossy().len() > 32 * 1024 {
        return Err(DiscoveryError::InvalidProviderObservation);
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|_| DiscoveryError::InvalidProviderObservation)?;
    if !fs_atomic::is_non_symlink_directory(&metadata) {
        return Err(DiscoveryError::InvalidProviderObservation);
    }
    let canonical =
        fs::canonicalize(path).map_err(|_| DiscoveryError::InvalidProviderObservation)?;
    if !real_directory(&canonical) {
        return Err(DiscoveryError::InvalidProviderObservation);
    }
    Ok(canonical)
}

pub(super) fn safe_display_name(name: &str) -> String {
    let filtered: String = name
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let trimmed = filtered.trim();
    if trimmed.len() <= 256 {
        return trimmed.to_owned();
    }
    let mut end = 256;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].trim_end().to_owned()
}

pub(super) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(HEX[(byte >> 4) as usize]));
        result.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    result
}

pub(super) fn real_directory(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    fs_atomic::is_non_symlink_directory(&metadata)
}

pub(super) fn ensure_real_directory(path: &Path) -> Result<(), DiscoveryError> {
    let metadata = fs::symlink_metadata(path).map_err(DiscoveryError::Io)?;
    if !fs_atomic::is_non_symlink_directory(&metadata) {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok(())
}
