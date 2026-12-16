use super::*;

pub(super) fn open_registry_lock(root: &Path) -> Result<File, DiscoveryError> {
    let lock_path = root.join("installations.lock");
    match fs::symlink_metadata(&lock_path) {
        Ok(metadata) if !fs_atomic::is_non_symlink_regular_file(&metadata) => {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(DiscoveryError::Io(error)),
        Ok(_) => {}
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    if !fs_atomic::is_non_symlink_regular_file(&lock.metadata()?) {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok(lock)
}

type LoadedRegistry = (
    BTreeMap<String, GameInstallation>,
    Option<String>,
    Option<[u8; 32]>,
);

pub(super) fn load_registry(path: &Path) -> Result<LoadedRegistry, DiscoveryError> {
    let Some(bytes) = read_registry_bytes(path)? else {
        return Ok((BTreeMap::new(), None, None));
    };
    let schema_version = serde_json::from_slice::<serde_json::Value>(&bytes)?
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .and_then(|version| u32::try_from(version).ok())
        .ok_or(DiscoveryError::UnsafeRegistry)?;
    let (records, selected_installation_id) = match schema_version {
        1 => migrate_v1(serde_json::from_slice::<RegistryFileV1>(&bytes)?)?,
        version @ (3 | REGISTRY_SCHEMA_VERSION) => {
            let registry: RegistryFile = serde_json::from_slice(&bytes)?;
            if registry.schema_version != version {
                return Err(DiscoveryError::UnsafeRegistry);
            }
            (registry.installations, registry.selected_installation_id)
        }
        _ => return Err(DiscoveryError::UnsafeRegistry),
    };
    let mut installations = BTreeMap::new();
    for installation in records {
        validate_record(&installation)?;
        if installations
            .insert(installation.id.clone(), installation)
            .is_some()
        {
            return Err(DiscoveryError::UnsafeRegistry);
        }
    }
    if selected_installation_id
        .as_ref()
        .is_some_and(|id| !installations.contains_key(id))
    {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok((
        installations,
        selected_installation_id,
        Some(Sha256::digest(bytes).into()),
    ))
}

fn migrate_v1(
    registry: RegistryFileV1,
) -> Result<(Vec<GameInstallation>, Option<String>), DiscoveryError> {
    if registry.schema_version != 1 {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    let old_selected_id = registry.selected_installation_id;
    let mut selected_installation_id = None;
    let mut installations = Vec::with_capacity(registry.installations.len());
    let mut legacy_ids = BTreeSet::new();
    for old in registry.installations {
        if old.id.is_empty()
            || old.id.len() > 256
            || old.id.chars().any(char::is_control)
            || !legacy_ids.insert(old.id.clone())
            || old.game_id.trim().is_empty()
            || old.game_id.len() > 80
            || old.display_name.trim().is_empty()
            || old.display_name.len() > 256
            || !old.path.is_absolute()
        {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        let new_id = installation_id(old.source.as_str(), &old.path);
        if old_selected_id.as_deref() == Some(old.id.as_str()) {
            selected_installation_id = Some(new_id.clone());
        }
        if old.identity_evidence.is_empty()
            || !old.identity_evidence.iter().all(|evidence| {
                matches!(
                    evidence,
                    IdentityEvidenceV1::SteamAppId
                        | IdentityEvidenceV1::SteamDisplayName
                        | IdentityEvidenceV1::ExpectedExecutableFilename
                        | IdentityEvidenceV1::UnityDataDirectory
                        | IdentityEvidenceV1::ExpectedMacApplicationBundleName
                        | IdentityEvidenceV1::MacBundleMetadataFile
                )
            })
        {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        let (
            display_name,
            provider_product_id,
            provider_build_id,
            identity_status,
            identity_evidence,
        ) = match old.source.as_str() {
            "steam" => {
                let Some(app_id) = old.steam_app_id.filter(|id| *id != 0) else {
                    return Err(DiscoveryError::UnsafeRegistry);
                };
                let had_app_id = old
                    .identity_evidence
                    .iter()
                    .any(|evidence| matches!(evidence, IdentityEvidenceV1::SteamAppId));
                let had_name = old
                    .identity_evidence
                    .iter()
                    .any(|evidence| matches!(evidence, IdentityEvidenceV1::SteamDisplayName));
                if !had_app_id || !had_name {
                    return Err(DiscoveryError::UnsafeRegistry);
                }
                (
                    safe_display_name(&old.display_name),
                    Some(app_id.to_string()),
                    old.game_build,
                    IdentityStatus::ProviderReported,
                    vec![
                        IdentityEvidence::ProviderProductId,
                        IdentityEvidence::ProviderDisplayName,
                    ],
                )
            }
            "manual" => {
                let has_store_evidence = old.identity_evidence.iter().any(|evidence| {
                    matches!(
                        evidence,
                        IdentityEvidenceV1::SteamAppId | IdentityEvidenceV1::SteamDisplayName
                    )
                });
                if old.steam_app_id.is_some() || old.game_build.is_some() || has_store_evidence {
                    return Err(DiscoveryError::UnsafeRegistry);
                }
                (
                    old.path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(safe_display_name)
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "Unidentified folder".to_owned()),
                    None,
                    None,
                    IdentityStatus::Unidentified,
                    vec![IdentityEvidence::UserSelectedFolder],
                )
            }
            _ => return Err(DiscoveryError::UnsafeRegistry),
        };
        installations.push(GameInstallation {
            id: new_id,
            game_id: None,
            display_name,
            path: old.path,
            source: old.source,
            provider_product_id,
            provider_build_id,
            identity_status,
            identity_evidence,
            identity_adapter: None,
            launch_options: InstallationLaunchOptions::default(),
        });
    }
    if old_selected_id.is_some() && selected_installation_id.is_none() {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    Ok((installations, selected_installation_id))
}

pub(super) fn read_registry_bytes(path: &Path) -> Result<Option<Vec<u8>>, DiscoveryError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if !fs_atomic::is_non_symlink_regular_file(&metadata) => {
            return Err(DiscoveryError::UnsafeRegistry);
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(DiscoveryError::Io(error)),
    };
    if metadata.len() > MAX_REGISTRY_BYTES {
        return Err(DiscoveryError::RegistryTooLarge {
            actual: metadata.len(),
            limit: MAX_REGISTRY_BYTES,
        });
    }
    let file = fs_atomic::open_regular_file_nofollow(path).map_err(|error| {
        if error.kind() == io::ErrorKind::InvalidInput {
            DiscoveryError::UnsafeRegistry
        } else {
            DiscoveryError::Io(error)
        }
    })?;
    let opened_metadata = file.metadata()?;
    if !fs_atomic::is_non_symlink_regular_file(&opened_metadata) {
        return Err(DiscoveryError::UnsafeRegistry);
    }
    if opened_metadata.len() > MAX_REGISTRY_BYTES {
        return Err(DiscoveryError::RegistryTooLarge {
            actual: opened_metadata.len(),
            limit: MAX_REGISTRY_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(opened_metadata.len() as usize);
    file.take(MAX_REGISTRY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(DiscoveryError::RegistryTooLarge {
            actual: bytes.len() as u64,
            limit: MAX_REGISTRY_BYTES,
        });
    }
    Ok(Some(bytes))
}
