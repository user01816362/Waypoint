use std::path::Component;

use waypoint_discovery::IdentityStatus;
use waypoint_domain::fs_atomic;

use super::*;
use super::library::evaluate_installation_compatibility;
use super::mods::CFG_FILES_CONFIG_KEY;

const DEPLOYMENT_JOURNAL_SCHEMA_VERSION: u32 = 1;
const DEPLOYMENT_JOURNAL_FILE: &str = "journal.json";
const DEPLOYMENT_META_FILE: &str = "deployment-meta.json";
const DEPLOYMENT_META_SCHEMA_VERSION: u32 = 1;
const MAX_DEPLOYMENT_META_BYTES: u64 = 64 * 1024;
const MAX_DEPLOYMENT_PREVIEW_FILES: usize = 200;
const PROTECTED_DEPLOY_PREFIXES: &[&str] = &["saves", "savedata", "save", "userdata"];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DeploymentMeta {
    schema_version: u32,
    operation_id: String,
    profile_id: ProfileId,
    installation_id: String,
}

enum ComposedSource {
    PackageFile(PathBuf),
    ConfigOverride(Vec<u8>),
}

struct ComposedEntry {
    relative_path: String,
    source: ComposedSource,
    expected_sha256: String,
    size_bytes: u64,
    package_id: PackageId,
    will_backup: bool,
    has_conflict: bool,
}

struct ComposedDeployment {
    files: Vec<ComposedEntry>,
    total_bytes: u64,
    backup_count: usize,
    config_override_count: usize,
    conflict_count: usize,
}

struct InstallationSnapshot {
    installation: GameInstallation,
    data_root: PathBuf,
    modded_launch_available: bool,
}

struct DeployActionOutcome {
    result: Result<Value, String>,
    success_activity: Option<(LogComponent, &'static str, &'static str)>,
    error_activity: (LogComponent, &'static str, &'static str),
}

pub(crate) fn dispatch_deployment(
    core: &CoreHandle,
    request_id: String,
    command: Command,
) -> Vec<u8> {
    let _deploy_permit = core.begin_deployment();

    let outcome = match command {
        Command::GetDeploymentStatus { installation_id } => DeployActionOutcome {
            result: get_deployment_status(core, &installation_id),
            success_activity: None,
            error_activity: (
                LogComponent::Manager,
                "manager_request_failed",
                "The manager operation failed.",
            ),
        },
        Command::PreviewProfileDeployment {
            profile_id,
            installation_id,
            expected_revision,
        } => DeployActionOutcome {
            result: preview_profile_deployment(
                core,
                profile_id,
                &installation_id,
                expected_revision,
            ),
            success_activity: None,
            error_activity: (
                LogComponent::Manager,
                "manager_request_failed",
                "The manager operation failed.",
            ),
        },
        Command::DeployProfileToInstallation {
            profile_id,
            installation_id,
            expected_revision,
            replace_existing,
            confirmed,
        } => DeployActionOutcome {
            result: deploy_profile_to_installation(
                core,
                DeployRequest {
                    profile_id,
                    installation_id,
                    expected_revision,
                    replace_existing,
                    confirmed,
                },
            ),
            success_activity: None,
            error_activity: (
                LogComponent::Package,
                "installation_deployment_failed",
                "Deploying profile files to the game installation failed.",
            ),
        },
        Command::VerifyProfileDeployment { installation_id } => DeployActionOutcome {
            result: verify_profile_deployment(core, &installation_id),
            success_activity: None,
            error_activity: (
                LogComponent::Manager,
                "manager_request_failed",
                "The manager operation failed.",
            ),
        },
        Command::RestoreInstallationVanilla {
            installation_id,
            confirmed,
        } => DeployActionOutcome {
            result: restore_installation_vanilla(core, &installation_id, confirmed),
            success_activity: Some((
                LogComponent::Recovery,
                "installation_vanilla_restored",
                "Deployed files were removed and vanilla backups were restored.",
            )),
            error_activity: (
                LogComponent::Recovery,
                "installation_deployment_failed",
                "Restoring the game installation to vanilla failed.",
            ),
        },
        Command::RecoverInstallationDeployment {
            installation_id,
            confirmed,
        } => DeployActionOutcome {
            result: recover_installation_deployment(core, &installation_id, confirmed),
            success_activity: Some((
                LogComponent::Recovery,
                "installation_deployment_recovered",
                "Interrupted game-folder deployment was recovered.",
            )),
            error_activity: (
                LogComponent::Recovery,
                "installation_deployment_failed",
                "Recovering an interrupted game-folder deployment failed.",
            ),
        },
        _ => DeployActionOutcome {
            result: Err("unsupported deployment request".to_owned()),
            success_activity: None,
            error_activity: (
                LogComponent::Manager,
                "manager_request_failed",
                "The manager operation failed.",
            ),
        },
    };

    match outcome.result {
        Ok(result) => {
            if let Some((component, code, message)) = outcome.success_activity {
                let mut state = core.lock_state();
                let _ = state.diagnostics.record(
                    LogLevel::Info,
                    component,
                    code,
                    message,
                    Default::default(),
                );
            }
            encode_response(Response {
                schema_version: ABI_VERSION,
                request_id,
                success: true,
                result: Some(result),
                error: None,
            })
        }
        Err(message) => {
            let (component, code, summary) = outcome.error_activity;
            let mut state = core.lock_state();
            let _ = state.diagnostics.record(
                LogLevel::Error,
                component,
                code,
                summary,
                Default::default(),
            );
            drop(state);
            encode_operation_error(request_id, message)
        }
    }
}

struct DeployRequest {
    profile_id: ProfileId,
    installation_id: String,
    expected_revision: u64,
    replace_existing: bool,
    confirmed: bool,
}

fn load_installation_snapshot(
    core: &CoreHandle,
    installation_id: &str,
) -> Result<InstallationSnapshot, String> {
    if !waypoint_domain::valid_installation_id(installation_id) {
        return Err("selected installation is unavailable".to_owned());
    }
    let mut state = core.lock_state();
    state
        .installations
        .reload()
        .map_err(|error| error.to_string())?;
    let installation = state
        .installations
        .list()
        .into_iter()
        .find(|item| item.id == installation_id)
        .ok_or_else(|| "selected installation is unavailable".to_owned())?;
    let (_, modded_launch_available) =
        evaluate_installation_compatibility(&state.compatibility, &installation);
    let data_root = state.root.clone();
    Ok(InstallationSnapshot {
        installation,
        data_root,
        modded_launch_available,
    })
}

fn load_profile_for_deployment(
    core: &CoreHandle,
    profile_id: &ProfileId,
    expected_revision: u64,
) -> Result<(Profile, u64), String> {
    let state = core.lock_state();
    let (profile, current_revision) = state
        .profiles
        .get(profile_id)
        .map_err(|error| error.to_string())?;
    if current_revision != expected_revision {
        return Err(format!(
            "profile changed since it was opened (expected revision {expected_revision}, current revision {current_revision})"
        ));
    }
    Ok((profile, current_revision))
}

fn rollback_dir_path(data_root: &Path, installation_id: &str) -> Result<PathBuf, String> {
    if !waypoint_domain::valid_installation_id(installation_id) {
        return Err("selected installation is unavailable".to_owned());
    }
    let deployments_root = data_root.join("deployments");
    check_optional_real_directory(&deployments_root)?;
    let rollback_dir = deployments_root.join(installation_id);
    check_optional_real_directory(&rollback_dir)?;
    Ok(rollback_dir)
}

fn check_optional_real_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => Ok(()),
        Ok(_) => Err("deployment rollback directory is unsafe".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("cannot inspect deployment rollback directory".to_owned()),
    }
}

fn ensure_owned_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => Ok(()),
        Ok(_) => Err("deployment rollback directory is unsafe".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path)
                .map_err(|_| "cannot create deployment rollback directory".to_owned())?;
            let metadata = fs::symlink_metadata(path)
                .map_err(|_| "cannot inspect deployment rollback directory".to_owned())?;
            if fs_atomic::is_non_symlink_directory(&metadata) {
                Ok(())
            } else {
                Err("deployment rollback directory is unsafe".to_owned())
            }
        }
        Err(_) => Err("cannot inspect deployment rollback directory".to_owned()),
    }
}

fn read_deployment_journal(rollback_dir: &Path) -> Result<Option<DeploymentJournal>, String> {
    match fs::symlink_metadata(rollback_dir) {
        Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => {}
        Ok(_) => return Err("deployment rollback directory is unsafe".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("cannot inspect deployment rollback directory".to_owned()),
    }
    let journal_path = rollback_dir.join(DEPLOYMENT_JOURNAL_FILE);
    let bytes = match fs_atomic::read_bounded_regular_file(
        &journal_path,
        waypoint_packages::MAX_OWNERSHIP_BYTES as u64,
    ) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("deployment journal could not be read".to_owned()),
    };
    let journal: DeploymentJournal =
        serde_json::from_slice(&bytes).map_err(|_| "deployment journal is invalid".to_owned())?;
    if journal.schema_version != DEPLOYMENT_JOURNAL_SCHEMA_VERSION {
        return Err("deployment journal schema version is unsupported".to_owned());
    }
    Ok(Some(journal))
}

fn read_deployment_profile_id(rollback_dir: &Path, operation_id: &str) -> Option<ProfileId> {
    let meta_path = rollback_dir.join(DEPLOYMENT_META_FILE);
    let bytes = fs_atomic::read_bounded_regular_file(&meta_path, MAX_DEPLOYMENT_META_BYTES).ok()?;
    let meta: DeploymentMeta = serde_json::from_slice(&bytes).ok()?;
    (meta.schema_version == DEPLOYMENT_META_SCHEMA_VERSION && meta.operation_id == operation_id)
        .then_some(meta.profile_id)
}

fn check_optional_regular_file(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if fs_atomic::is_non_symlink_regular_file(&metadata) => Ok(()),
        Ok(_) => Err("deployment metadata path is unsafe".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("cannot inspect deployment metadata".to_owned()),
    }
}

fn encode_deployment_meta(
    operation_id: &str,
    profile_id: &ProfileId,
    installation_id: &str,
) -> Result<Vec<u8>, String> {
    let meta = DeploymentMeta {
        schema_version: DEPLOYMENT_META_SCHEMA_VERSION,
        operation_id: operation_id.to_owned(),
        profile_id: profile_id.clone(),
        installation_id: installation_id.to_owned(),
    };
    let bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|_| "deployment metadata could not be encoded".to_owned())?;
    if bytes.len() as u64 > MAX_DEPLOYMENT_META_BYTES {
        return Err("deployment metadata exceeds size limit".to_owned());
    }
    Ok(bytes)
}

fn write_deployment_meta_bytes(rollback_dir: &Path, bytes: &[u8]) -> Result<(), String> {
    fs_atomic::write_atomic(&rollback_dir.join(DEPLOYMENT_META_FILE), bytes)
        .map_err(|_| "cannot save deployment metadata".to_owned())
}

fn cleanup_staged_overrides(overrides_dir: &Path, paths: &[PathBuf]) {
    for path in paths {
        let _ = fs::remove_file(path);
    }
    if !paths.is_empty() {
        let _ = fs::remove_dir(overrides_dir);
    }
}

fn is_active_phase(phase: DeploymentPhase) -> bool {
    !matches!(
        phase,
        DeploymentPhase::Restored | DeploymentPhase::RolledBack
    )
}

fn is_interrupted_phase(phase: DeploymentPhase) -> bool {
    matches!(
        phase,
        DeploymentPhase::Staging | DeploymentPhase::BackedUp | DeploymentPhase::Deploying
    )
}

fn is_protected_path(folded_relative_path: &str) -> bool {
    PROTECTED_DEPLOY_PREFIXES.iter().any(|prefix| {
        folded_relative_path == *prefix
            || folded_relative_path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn validate_profile_targets_installation(
    profile: &Profile,
    installation: &GameInstallation,
) -> Result<(), String> {
    match &profile.target {
        ProfileTarget::Unassigned => {
            Err("profile must be assigned to a game installation before deploying".to_owned())
        }
        ProfileTarget::Installation { installation_id } => {
            if installation_id == &installation.id {
                Ok(())
            } else {
                Err("profile does not target the selected game installation".to_owned())
            }
        }
        ProfileTarget::Game { game_id } => {
            let matches = installation.identity_status == IdentityStatus::GameValidated
                && installation.identity_adapter.is_some()
                && installation.game_id.as_deref() == Some(game_id.as_str());
            if matches {
                Ok(())
            } else {
                Err("profile does not target the selected game installation".to_owned())
            }
        }
    }
}

fn validate_override_relative_path(relative_path: &str) -> Result<(), String> {
    if relative_path.is_empty()
        || relative_path.len() > 1024
        || relative_path.starts_with('/')
        || relative_path.ends_with('/')
        || relative_path.contains('\\')
        || relative_path.contains(':')
        || relative_path.chars().any(char::is_control)
    {
        return Err("package configuration file path is not portable".to_owned());
    }
    waypoint_domain::validate_relative_path(relative_path)
        .map_err(|error| format!("package configuration file path is invalid: {error}"))?;
    let segments: Vec<&str> = relative_path.split('/').collect();
    if segments.is_empty()
        || segments.len() > 32
        || segments.iter().any(|segment| {
            segment.is_empty()
                || *segment == "."
                || *segment == ".."
                || segment.len() > 255
                || segment.ends_with('.')
                || segment.ends_with(' ')
                || segment
                    .chars()
                    .any(|ch| matches!(ch, '<' | '>' | '"' | '|' | '?' | '*'))
        })
    {
        return Err("package configuration file path contains an unsafe component".to_owned());
    }
    Ok(())
}

fn check_target_file_for_backup(target_root: &Path, relative_path: &str) -> Result<bool, String> {
    let mut current = target_root.to_path_buf();
    let components: Vec<_> = Path::new(relative_path).components().collect();
    if components.is_empty() {
        return Err("deployment path is invalid".to_owned());
    }
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err("deployment path is invalid".to_owned());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err("target game path contains a symbolic link".to_owned());
                }
                let is_leaf = index + 1 == components.len();
                if is_leaf {
                    if !fs_atomic::is_non_symlink_regular_file(&metadata) {
                        return Err("target game path is not a regular file".to_owned());
                    }
                    return Ok(true);
                }
                if !fs_atomic::is_non_symlink_directory(&metadata) {
                    return Err("target game path is blocked by an existing file".to_owned());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err("cannot inspect target game path".to_owned()),
        }
    }
    Ok(false)
}

fn compose_entries(
    packages: &PackageStore,
    profile: &Profile,
) -> Result<(BTreeMap<String, ComposedEntry>, BTreeSet<String>), String> {
    let mut by_path = BTreeMap::<String, ComposedEntry>::new();
    let mut conflicting_paths = BTreeSet::<String>::new();

    for package_id in &profile.load_order {
        let Some(entry) = profile.mods.get(package_id).filter(|entry| entry.enabled) else {
            continue;
        };
        let files = packages
            .verified_deployment_entries(package_id, &entry.version)
            .map_err(|error| error.to_string())?;
        for file in files {
            let folded = file.relative_path.to_lowercase();
            if is_protected_path(&folded) {
                return Err(format!(
                    "package {package_id} targets protected game data path {}",
                    file.relative_path
                ));
            }
            if by_path.contains_key(&folded) {
                conflicting_paths.insert(folded.clone());
            }
            by_path.insert(
                folded,
                ComposedEntry {
                    relative_path: file.relative_path,
                    source: ComposedSource::PackageFile(file.source_path),
                    expected_sha256: file.expected_sha256,
                    size_bytes: file.size_bytes,
                    package_id: package_id.clone(),
                    will_backup: false,
                    has_conflict: false,
                },
            );
        }
    }

    for package_id in &profile.load_order {
        if !profile.mods.get(package_id).is_some_and(|e| e.enabled) {
            continue;
        }
        let Some(cfg_map) = profile
            .mod_config
            .get(package_id)
            .and_then(Value::as_object)
            .and_then(|object| object.get(CFG_FILES_CONFIG_KEY))
            .and_then(Value::as_object)
        else {
            continue;
        };
        for (rel_path, value) in cfg_map {
            let Some(text) = value.as_str() else {
                return Err("package configuration file storage is invalid".to_owned());
            };
            validate_override_relative_path(rel_path)?;
            let parsed = waypoint_packages::parse_cfg_ini(rel_path, text)
                .map_err(|error| format!("package configuration file is invalid: {error}"))?;
            let folded = parsed.relative_path.to_lowercase();
            if is_protected_path(&folded) {
                return Err(format!(
                    "package configuration override targets protected game data path {}",
                    parsed.relative_path
                ));
            }
            let bytes = parsed.raw_text.into_bytes();
            let size_bytes = bytes.len() as u64;
            let expected_sha256 = waypoint_packages::sha256_hex(&bytes);
            let previous = by_path.insert(
                folded.clone(),
                ComposedEntry {
                    relative_path: parsed.relative_path,
                    source: ComposedSource::ConfigOverride(bytes),
                    expected_sha256,
                    size_bytes,
                    package_id: package_id.clone(),
                    will_backup: false,
                    has_conflict: false,
                },
            );
            if previous.is_some_and(|entry| entry.package_id != *package_id) {
                conflicting_paths.insert(folded);
            }
        }
    }

    if by_path.len() > waypoint_packages::MAX_ARCHIVE_ENTRIES {
        return Err("deployment exceeds maximum file count limit".to_owned());
    }
    let mut total_bytes = 0_u64;
    for entry in by_path.values() {
        total_bytes = total_bytes
            .checked_add(entry.size_bytes)
            .ok_or_else(|| "deployment exceeds maximum size limit".to_owned())?;
    }
    if total_bytes > waypoint_packages::MAX_TOTAL_UNCOMPRESSED_BYTES {
        return Err("deployment exceeds maximum size limit".to_owned());
    }

    Ok((by_path, conflicting_paths))
}

fn compose_deployment(
    packages: &PackageStore,
    profile: &Profile,
    target_root: &Path,
) -> Result<ComposedDeployment, String> {
    let (mut by_path, conflicting_paths) = compose_entries(packages, profile)?;

    let mut total_bytes = 0_u64;
    let mut backup_count = 0_usize;
    let mut config_override_count = 0_usize;
    for (folded, entry) in &mut by_path {
        entry.has_conflict = conflicting_paths.contains(folded);
        let will_backup = check_target_file_for_backup(target_root, &entry.relative_path)?;
        entry.will_backup = will_backup;
        if will_backup {
            backup_count += 1;
        }
        if matches!(entry.source, ComposedSource::ConfigOverride(_)) {
            config_override_count += 1;
        }
        total_bytes = total_bytes
            .checked_add(entry.size_bytes)
            .ok_or_else(|| "deployment exceeds maximum size limit".to_owned())?;
    }

    let mut files: Vec<ComposedEntry> = by_path.into_values().collect();
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));

    Ok(ComposedDeployment {
        files,
        total_bytes,
        backup_count,
        config_override_count,
        conflict_count: conflicting_paths.len(),
    })
}

fn get_deployment_status(core: &CoreHandle, installation_id: &str) -> Result<Value, String> {
    let snapshot = load_installation_snapshot(core, installation_id)?;
    let rollback_dir = rollback_dir_path(&snapshot.data_root, &snapshot.installation.id)?;
    let journal = read_deployment_journal(&rollback_dir)?;
    match journal {
        None => Ok(json!({
            "installation_id": snapshot.installation.id,
            "has_deployment": false,
            "operation_id": null,
            "profile_id": null,
            "phase": null,
            "deployed_file_count": 0,
            "backup_count": 0,
            "game_files_modified": false,
            "modded_launch_available": snapshot.modded_launch_available
        })),
        Some(journal) => {
            let active = is_active_phase(journal.phase);
            let profile_id = read_deployment_profile_id(&rollback_dir, &journal.operation_id);
            Ok(json!({
                "installation_id": snapshot.installation.id,
                "has_deployment": active,
                "operation_id": journal.operation_id,
                "profile_id": profile_id,
                "phase": journal.phase,
                "deployed_file_count": if active { journal.deployed_files.len() } else { 0 },
                "backup_count": if active { journal.backups.len() } else { 0 },
                "game_files_modified": active,
                "modded_launch_available": snapshot.modded_launch_available
            }))
        }
    }
}

fn preview_profile_deployment(
    core: &CoreHandle,
    profile_id: ProfileId,
    installation_id: &str,
    expected_revision: u64,
) -> Result<Value, String> {
    let snapshot = load_installation_snapshot(core, installation_id)?;
    if !snapshot.installation.is_present() {
        return Err("selected installation is unavailable".to_owned());
    }
    let (profile, current_revision) =
        load_profile_for_deployment(core, &profile_id, expected_revision)?;
    validate_profile_targets_installation(&profile, &snapshot.installation)?;

    let rollback_dir = rollback_dir_path(&snapshot.data_root, &snapshot.installation.id)?;
    let current_deployment_phase = read_deployment_journal(&rollback_dir)?.map(|j| j.phase);
    let composed = compose_deployment(&core.packages, &profile, &snapshot.installation.path)?;
    let file_count = composed.files.len();
    let files_truncated = file_count > MAX_DEPLOYMENT_PREVIEW_FILES;
    let files = composed
        .files
        .iter()
        .take(MAX_DEPLOYMENT_PREVIEW_FILES)
        .map(|entry| {
            json!({
                "relative_path": entry.relative_path,
                "size_bytes": entry.size_bytes,
                "source_package_id": entry.package_id,
                "is_config_override": matches!(entry.source, ComposedSource::ConfigOverride(_)),
                "will_backup": entry.will_backup,
                "has_conflict": entry.has_conflict
            })
        })
        .collect::<Vec<_>>();

    Ok(json!({
        "profile_id": profile_id,
        "installation_id": snapshot.installation.id,
        "revision": current_revision,
        "current_deployment_phase": current_deployment_phase,
        "file_count": file_count,
        "total_bytes": composed.total_bytes,
        "backup_count": composed.backup_count,
        "config_override_count": composed.config_override_count,
        "conflict_count": composed.conflict_count,
        "files": files,
        "files_truncated": files_truncated,
        "modded_launch_available": snapshot.modded_launch_available
    }))
}

fn deploy_profile_to_installation(
    core: &CoreHandle,
    request: DeployRequest,
) -> Result<Value, String> {
    let DeployRequest {
        profile_id,
        installation_id,
        expected_revision,
        replace_existing,
        confirmed,
    } = request;

    if !confirmed {
        return Err(
            "confirm deploying this profile to the selected game folder before continuing"
                .to_owned(),
        );
    }

    let snapshot = load_installation_snapshot(core, &installation_id)?;
    if !snapshot.installation.is_present() {
        return Err("selected installation is unavailable".to_owned());
    }
    let (profile, current_revision) =
        load_profile_for_deployment(core, &profile_id, expected_revision)?;
    validate_profile_targets_installation(&profile, &snapshot.installation)?;

    let rollback_dir = rollback_dir_path(&snapshot.data_root, &snapshot.installation.id)?;
    let existing_journal = read_deployment_journal(&rollback_dir)?;
    if let Some(journal) = &existing_journal {
        if is_interrupted_phase(journal.phase) {
            return Err(
                "an interrupted deployment exists for this installation; recover it before deploying"
                    .to_owned(),
            );
        }
        if journal.phase == DeploymentPhase::Committed && !replace_existing {
            return Err(
                "a profile is already deployed to this installation; restore vanilla or replace it"
                    .to_owned(),
            );
        }
    }

    let target_root = &snapshot.installation.path;
    let needs_replace = replace_existing
        && existing_journal
            .as_ref()
            .is_some_and(|journal| journal.phase == DeploymentPhase::Committed);

    if needs_replace {
        // Validate the incoming profile against stored packages before touching
        // the existing deployment so a broken or empty profile never tears down
        // working files.
        let (preflight_entries, _) = compose_entries(&core.packages, &profile)?;
        if preflight_entries.is_empty() {
            return Err("profile has no enabled package files to deploy".to_owned());
        }

        // Verify the existing committed deployment before mutating any files;
        // fail closed if user modifications or missing backups are detected.
        let verification = DeploymentEngine::verify(target_root, &rollback_dir)
            .map_err(|error| error.to_string())?;
        if !verification.missing_backups.is_empty() {
            return Err(format!(
                "existing deployment is missing required vanilla backups: {}",
                verification.missing_backups.join(", ")
            ));
        }
        if !verification.modified_files.is_empty() {
            return Err(format!(
                "existing deployment has modified files; restore or resolve them first: {}",
                verification.modified_files.join(", ")
            ));
        }

        let restored = DeploymentEngine::restore_vanilla(target_root, &rollback_dir)
            .map_err(|error| error.to_string())?;
        if !restored.preserved_modified_files.is_empty() {
            return Err(format!(
                "existing deployment contains modified files that were preserved: {}",
                restored.preserved_modified_files.join(", ")
            ));
        }
    }

    let composed = compose_deployment(&core.packages, &profile, target_root)?;
    if composed.files.is_empty() {
        return Err("profile has no enabled package files to deploy".to_owned());
    }

    let deployments_root = snapshot.data_root.join("deployments");
    ensure_owned_directory(&deployments_root)?;
    ensure_owned_directory(&rollback_dir)?;
    let overrides_dir = rollback_dir.join("overrides");

    let operation_id = format!("deploy-{}", core.packages.reserve_operation_id());
    let installation_id = &snapshot.installation.id;
    let meta_bytes = encode_deployment_meta(&operation_id, &profile_id, installation_id)?;
    check_optional_regular_file(&rollback_dir.join(DEPLOYMENT_META_FILE))?;

    let mut plan_files = Vec::with_capacity(composed.files.len());
    let mut staged_override_paths = Vec::new();
    for entry in composed.files {
        let source_path = match entry.source {
            ComposedSource::PackageFile(path) => path,
            ComposedSource::ConfigOverride(bytes) => {
                if staged_override_paths.is_empty() {
                    ensure_owned_directory(&overrides_dir)?;
                }
                let path = overrides_dir.join(format!("{}.cfg", entry.expected_sha256));
                if fs_atomic::write_atomic(&path, &bytes).is_err() {
                    cleanup_staged_overrides(&overrides_dir, &staged_override_paths);
                    return Err("cannot stage configuration file override".to_owned());
                }
                staged_override_paths.push(path.clone());
                path
            }
        };
        plan_files.push(DeploymentFile {
            relative_path: entry.relative_path,
            source_path,
            expected_sha256: entry.expected_sha256,
            size_bytes: entry.size_bytes,
        });
    }

    let plan = DeploymentPlan {
        operation_id,
        target_root: snapshot.installation.path.clone(),
        rollback_dir: rollback_dir.clone(),
        protected_prefixes: PROTECTED_DEPLOY_PREFIXES
            .iter()
            .map(|prefix| (*prefix).to_owned())
            .collect(),
        files: plan_files,
    };

    let apply_result = DeploymentEngine::apply(&plan);
    cleanup_staged_overrides(&overrides_dir, &staged_override_paths);
    let journal = apply_result.map_err(|error| error.to_string())?;

    let meta_saved = write_deployment_meta_bytes(&rollback_dir, &meta_bytes).is_ok();
    {
        let mut state = core.lock_state();
        if meta_saved {
            let _ = state.diagnostics.record(
                LogLevel::Info,
                LogComponent::Package,
                "installation_deployment_committed",
                "Profile files were deployed to the selected game installation.",
                Default::default(),
            );
        } else {
            let _ = state.diagnostics.record(
                LogLevel::Warning,
                LogComponent::Package,
                "installation_deployment_committed",
                "Profile files were deployed, but deployment metadata could not be saved.",
                BTreeMap::from([("metadata_saved".to_owned(), "false".to_owned())]),
            );
        }
    }

    Ok(json!({
        "operation_id": journal.operation_id,
        "profile_id": profile_id,
        "installation_id": snapshot.installation.id,
        "revision": current_revision,
        "phase": "committed",
        "deployed_file_count": journal.deployed_files.len(),
        "backup_count": journal.backups.len(),
        "created_directory_count": journal.created_directories.len(),
        "config_override_count": composed.config_override_count,
        "game_files_modified": true,
        "modded_launch_available": snapshot.modded_launch_available
    }))
}

fn verify_profile_deployment(core: &CoreHandle, installation_id: &str) -> Result<Value, String> {
    let snapshot = load_installation_snapshot(core, installation_id)?;
    if !snapshot.installation.is_present() {
        return Err("selected installation is unavailable".to_owned());
    }
    let rollback_dir = rollback_dir_path(&snapshot.data_root, &snapshot.installation.id)?;
    if read_deployment_journal(&rollback_dir)?.is_none() {
        return Ok(json!({
            "installation_id": snapshot.installation.id,
            "has_deployment": false,
            "operation_id": null,
            "phase": null,
            "intact": true,
            "missing_files": [],
            "modified_files": [],
            "missing_backups": []
        }));
    }
    let verification = DeploymentEngine::verify(&snapshot.installation.path, &rollback_dir)
        .map_err(|error| error.to_string())?;
    Ok(json!({
        "installation_id": snapshot.installation.id,
        "has_deployment": is_active_phase(verification.phase),
        "operation_id": verification.operation_id,
        "phase": verification.phase,
        "intact": verification.intact,
        "missing_files": verification.missing_files,
        "modified_files": verification.modified_files,
        "missing_backups": verification.missing_backups
    }))
}

fn restore_installation_vanilla(
    core: &CoreHandle,
    installation_id: &str,
    confirmed: bool,
) -> Result<Value, String> {
    if !confirmed {
        return Err("confirm restoring the game folder to vanilla before continuing".to_owned());
    }
    let snapshot = load_installation_snapshot(core, installation_id)?;
    if !snapshot.installation.is_present() {
        return Err("selected installation is unavailable".to_owned());
    }
    let rollback_dir = rollback_dir_path(&snapshot.data_root, &snapshot.installation.id)?;
    if read_deployment_journal(&rollback_dir)?.is_none() {
        return Err("no deployment record was found for this installation".to_owned());
    }
    let outcome = DeploymentEngine::restore_vanilla(&snapshot.installation.path, &rollback_dir)
        .map_err(|error| error.to_string())?;
    let game_files_modified = !outcome.preserved_modified_files.is_empty();
    Ok(json!({
        "installation_id": snapshot.installation.id,
        "operation_id": outcome.operation_id,
        "removed_files": outcome.removed_files,
        "restored_backups": outcome.restored_backups,
        "preserved_modified_files": outcome.preserved_modified_files,
        "removed_directories": outcome.removed_directories,
        "game_files_modified": game_files_modified,
        "modded_launch_available": snapshot.modded_launch_available
    }))
}

fn recover_installation_deployment(
    core: &CoreHandle,
    installation_id: &str,
    confirmed: bool,
) -> Result<Value, String> {
    if !confirmed {
        return Err("confirm recovering the interrupted deployment before continuing".to_owned());
    }
    let snapshot = load_installation_snapshot(core, installation_id)?;
    if !snapshot.installation.is_present() {
        return Err("selected installation is unavailable".to_owned());
    }
    let rollback_dir = rollback_dir_path(&snapshot.data_root, &snapshot.installation.id)?;
    if read_deployment_journal(&rollback_dir)?.is_none() {
        return Err("no deployment record was found for this installation".to_owned());
    }
    let outcome = DeploymentEngine::recover_interrupted(&snapshot.installation.path, &rollback_dir)
        .map_err(|error| error.to_string())?;
    let game_files_modified = !outcome.preserved_modified_files.is_empty();
    Ok(json!({
        "installation_id": snapshot.installation.id,
        "operation_id": outcome.operation_id,
        "recovered": true,
        "removed_files": outcome.removed_files,
        "restored_backups": outcome.restored_backups,
        "preserved_modified_files": outcome.preserved_modified_files,
        "removed_directories": outcome.removed_directories,
        "game_files_modified": game_files_modified,
        "modded_launch_available": snapshot.modded_launch_available
    }))
}
