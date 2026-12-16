use super::*;
use waypoint_domain::sha256_eq;

const DEPLOYMENT_JOURNAL_SCHEMA_VERSION: u32 = 1;
const DEPLOYMENT_JOURNAL_FILE: &str = "journal.json";

/// Relative path prefixes reserved for player save data that deployment and
/// live installation config editing must never read or overwrite.
pub const PROTECTED_SAVE_PREFIXES: &[&str] = &[
    "saves",
    "savedata",
    "save",
    "userdata/saves",
    "userdata/savedata",
    "userdata/save",
];

/// Return `true` when `relative_path` targets a protected player save directory
/// or any file inside it.
pub fn is_protected_save_path(relative_path: &str) -> bool {
    let normalized = relative_path.replace('\\', "/").to_lowercase();
    let trimmed = normalized.trim_matches('/');
    PROTECTED_SAVE_PREFIXES.iter().any(|prefix| {
        trimmed == *prefix
            || trimmed
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeploymentPhase {
    Staging,
    BackedUp,
    Deploying,
    Committed,
    Restored,
    RolledBack,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentFile {
    pub relative_path: String,
    pub source_path: PathBuf,
    pub expected_sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentBackup {
    pub relative_path: String,
    pub backup_relative_path: String,
    pub original_sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeploymentPlan {
    pub operation_id: String,
    pub target_root: PathBuf,
    pub rollback_dir: PathBuf,
    pub protected_prefixes: Vec<String>,
    pub files: Vec<DeploymentFile>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentJournal {
    pub schema_version: u32,
    pub operation_id: String,
    pub phase: DeploymentPhase,
    pub deployed_files: Vec<OwnedFile>,
    pub created_directories: Vec<String>,
    pub backups: Vec<DeploymentBackup>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentVerification {
    pub operation_id: String,
    pub phase: DeploymentPhase,
    pub intact: bool,
    pub missing_files: Vec<String>,
    pub modified_files: Vec<String>,
    pub missing_backups: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreOutcome {
    pub operation_id: String,
    pub removed_files: Vec<String>,
    pub restored_backups: Vec<String>,
    pub preserved_modified_files: Vec<String>,
    pub removed_directories: usize,
}

/// Transactional, backup-verified deployment and vanilla-restore engine.
pub struct DeploymentEngine;

impl DeploymentEngine {
    /// Validate all inputs, back up pre-existing files, persist phase journals
    /// atomically, deploy verified files, and roll back automatically on error.
    pub fn apply(plan: &DeploymentPlan) -> Result<DeploymentJournal, PackageError> {
        validate_operation_id(&plan.operation_id)?;
        ensure_real_directory(&plan.target_root)?;
        create_owned_directory(&plan.rollback_dir)?;

        let canonical_target = fs::canonicalize(&plan.target_root)?;
        let canonical_rollback = fs::canonicalize(&plan.rollback_dir)?;
        if canonical_rollback.starts_with(&canonical_target)
            || canonical_target.starts_with(&canonical_rollback)
        {
            return Err(PackageError::InvalidStorePath);
        }

        let journal_path = plan.rollback_dir.join(DEPLOYMENT_JOURNAL_FILE);
        let mut reuse_rollback = false;
        match fs::symlink_metadata(&journal_path) {
            Ok(metadata) if !fs_atomic::is_non_symlink_regular_file(&metadata) => {
                return Err(PackageError::InvalidStorePath);
            }
            Ok(_) => {
                let existing = read_journal(&plan.rollback_dir)?;
                if !matches!(
                    existing.phase,
                    DeploymentPhase::Restored | DeploymentPhase::RolledBack
                ) {
                    return Err(PackageError::AlreadyInstalled);
                }
                reuse_rollback = true;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }

        validate_plan_files(plan)?;
        let created_directories = collect_missing_directories(&plan.target_root, &plan.files)?;

        if reuse_rollback {
            clear_stale_rollback_directories(&plan.rollback_dir, &plan.files)?;
        }

        let mut journal = DeploymentJournal {
            schema_version: DEPLOYMENT_JOURNAL_SCHEMA_VERSION,
            operation_id: plan.operation_id.clone(),
            phase: DeploymentPhase::Staging,
            deployed_files: Vec::new(),
            created_directories,
            backups: Vec::new(),
        };
        write_journal(&plan.rollback_dir, &journal)?;

        let apply_result = apply_phases(plan, &mut journal);
        if let Err(error) = apply_result {
            let _ = rollback_journal(
                &plan.target_root,
                &plan.rollback_dir,
                &mut journal,
                DeploymentPhase::RolledBack,
                false,
            );
            return Err(error);
        }
        Ok(journal)
    }

    /// Verify deployed files and backup records against the persisted journal.
    pub fn verify(
        target_root: &Path,
        rollback_dir: &Path,
    ) -> Result<DeploymentVerification, PackageError> {
        ensure_real_directory(target_root)?;
        ensure_real_directory(rollback_dir)?;
        let journal = read_journal(rollback_dir)?;

        let mut missing_files = Vec::new();
        let mut modified_files = Vec::new();
        for file in &journal.deployed_files {
            match verify_target_file(
                target_root,
                &file.relative_path,
                file.size_bytes,
                &file.sha256,
            ) {
                Ok(FileCheck::Intact) => {}
                Ok(FileCheck::Missing) => missing_files.push(file.relative_path.clone()),
                Ok(FileCheck::Modified) => modified_files.push(file.relative_path.clone()),
                Err(error) => return Err(error),
            }
        }

        let mut missing_backups = Vec::new();
        for backup in &journal.backups {
            match verify_target_file(
                rollback_dir,
                &backup.backup_relative_path,
                backup.size_bytes,
                &backup.original_sha256,
            ) {
                Ok(FileCheck::Intact) => {}
                Ok(FileCheck::Missing | FileCheck::Modified) => {
                    missing_backups.push(backup.relative_path.clone());
                }
                Err(error) => return Err(error),
            }
        }

        let intact = journal.phase == DeploymentPhase::Committed
            && missing_files.is_empty()
            && modified_files.is_empty()
            && missing_backups.is_empty();

        Ok(DeploymentVerification {
            operation_id: journal.operation_id,
            phase: journal.phase,
            intact,
            missing_files,
            modified_files,
            missing_backups,
        })
    }

    /// Remove unmodified deployed files, preserve user-modified files, restore
    /// verified vanilla backups, clean empty created directories, and mark the
    /// journal as `Restored`.
    pub fn restore_vanilla(
        target_root: &Path,
        rollback_dir: &Path,
    ) -> Result<RestoreOutcome, PackageError> {
        ensure_real_directory(target_root)?;
        ensure_real_directory(rollback_dir)?;
        let mut journal = read_journal(rollback_dir)?;
        if matches!(
            journal.phase,
            DeploymentPhase::Restored | DeploymentPhase::RolledBack
        ) {
            return Ok(RestoreOutcome {
                operation_id: journal.operation_id,
                removed_files: Vec::new(),
                restored_backups: Vec::new(),
                preserved_modified_files: Vec::new(),
                removed_directories: 0,
            });
        }
        rollback_journal(
            target_root,
            rollback_dir,
            &mut journal,
            DeploymentPhase::Restored,
            true,
        )
    }

    /// Recover a deployment that was interrupted before `Committed`, or restore
    /// a committed deployment cleanly back to vanilla.
    pub fn recover_interrupted(
        target_root: &Path,
        rollback_dir: &Path,
    ) -> Result<RestoreOutcome, PackageError> {
        ensure_real_directory(target_root)?;
        ensure_real_directory(rollback_dir)?;
        let mut journal = read_journal(rollback_dir)?;
        match journal.phase {
            DeploymentPhase::Restored | DeploymentPhase::RolledBack => Ok(RestoreOutcome {
                operation_id: journal.operation_id,
                removed_files: Vec::new(),
                restored_backups: Vec::new(),
                preserved_modified_files: Vec::new(),
                removed_directories: 0,
            }),
            DeploymentPhase::Committed => rollback_journal(
                target_root,
                rollback_dir,
                &mut journal,
                DeploymentPhase::Restored,
                true,
            ),
            DeploymentPhase::Staging | DeploymentPhase::BackedUp | DeploymentPhase::Deploying => {
                rollback_journal(
                    target_root,
                    rollback_dir,
                    &mut journal,
                    DeploymentPhase::RolledBack,
                    false,
                )
            }
        }
    }
}

enum FileCheck {
    Intact,
    Missing,
    Modified,
}

fn validate_plan_files(plan: &DeploymentPlan) -> Result<(), PackageError> {
    if plan.files.len() > MAX_ARCHIVE_ENTRIES {
        return Err(PackageError::TooManyEntries);
    }

    let mut protected = Vec::with_capacity(plan.protected_prefixes.len());
    for prefix in &plan.protected_prefixes {
        let trimmed = prefix.trim_matches('/');
        if trimmed.is_empty() {
            return Err(PackageError::InvalidStorePath);
        }
        let normalized = validate_archive_path(trimmed, true)?;
        protected.push(normalized.to_lowercase());
    }

    let mut seen = BTreeSet::new();
    let mut total_bytes = 0_u64;
    for file in &plan.files {
        let normalized = validate_archive_path(&file.relative_path, false)?;
        if normalized != file.relative_path {
            return Err(PackageError::InvalidArchive(
                "deployment path is not normalized",
            ));
        }
        let folded = file.relative_path.to_lowercase();
        if !seen.insert(folded.clone()) {
            return Err(PackageError::InvalidArchive(
                "deployment plan contains colliding paths",
            ));
        }
        if protected
            .iter()
            .any(|prefix| folded == *prefix || folded.starts_with(&format!("{prefix}/")))
        {
            return Err(PackageError::InvalidStorePath);
        }
        waypoint_domain::validate_sha256(&file.expected_sha256)?;
        if file.size_bytes > MAX_FILE_BYTES {
            return Err(PackageError::UncompressedLimitExceeded);
        }
        total_bytes = total_bytes
            .checked_add(file.size_bytes)
            .ok_or(PackageError::UncompressedLimitExceeded)?;
        if total_bytes > MAX_TOTAL_UNCOMPRESSED_BYTES {
            return Err(PackageError::UncompressedLimitExceeded);
        }

        let source_meta = fs::symlink_metadata(&file.source_path)?;
        if !fs_atomic::is_non_symlink_regular_file(&source_meta) {
            return Err(PackageError::InvalidStorePath);
        }
        let (actual_size, actual_sha256) = hash_path(&file.source_path, MAX_FILE_BYTES)?;
        if actual_size != file.size_bytes || !sha256_eq(&actual_sha256, &file.expected_sha256) {
            return Err(PackageError::IntegrityMismatch);
        }

        validate_target_path_safety(&plan.target_root, &file.relative_path)?;
    }

    Ok(())
}

fn validate_target_path_safety(root: &Path, relative_path: &str) -> Result<(), PackageError> {
    validate_relative_path(relative_path)?;
    let mut current = root.to_path_buf();
    let components: Vec<_> = Path::new(relative_path).components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err(PackageError::InvalidStorePath);
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                let is_leaf = index + 1 == components.len();
                let valid = if is_leaf {
                    fs_atomic::is_non_symlink_regular_file(&metadata)
                } else {
                    fs_atomic::is_non_symlink_directory(&metadata)
                };
                if !valid {
                    return Err(PackageError::InvalidStorePath);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn collect_missing_directories(
    target_root: &Path,
    files: &[DeploymentFile],
) -> Result<Vec<String>, PackageError> {
    let mut missing = BTreeSet::new();
    for file in files {
        let parts: Vec<&str> = file.relative_path.split('/').collect();
        if parts.len() <= 1 {
            continue;
        }
        let mut current = target_root.to_path_buf();
        for count in 1..parts.len() {
            current.push(parts[count - 1]);
            match fs::symlink_metadata(&current) {
                Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => {}
                Ok(_) => return Err(PackageError::InvalidStorePath),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    missing.insert(parts[..count].join("/"));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(missing.into_iter().collect())
}

fn copy_and_hash_stream(
    src: &mut File,
    dst: &mut File,
    max_bytes: u64,
) -> Result<(u64, String), PackageError> {
    copy_and_hash(src, dst, max_bytes)
}

fn apply_phases(
    plan: &DeploymentPlan,
    journal: &mut DeploymentJournal,
) -> Result<(), PackageError> {
    let vanilla_dir = plan.rollback_dir.join("vanilla");
    create_owned_directory(&vanilla_dir)?;

    for file in &plan.files {
        validate_target_path_safety(&plan.target_root, &file.relative_path)?;
        let destination = plan.target_root.join(&file.relative_path);
        match fs::symlink_metadata(&destination) {
            Ok(metadata) => {
                if !fs_atomic::is_non_symlink_regular_file(&metadata) {
                    return Err(PackageError::InvalidStorePath);
                }
                let mut original_file = fs_atomic::open_regular_file_nofollow(&destination)?;
                let backup_relative_path = format!("vanilla/{}", file.relative_path);
                let backup_destination = plan.rollback_dir.join(&backup_relative_path);
                if let Some(parent) = backup_destination.parent() {
                    create_directory_tree(&plan.rollback_dir, parent)?;
                }
                let (original_size, original_sha256) =
                    fs_atomic::write_atomic_with(&backup_destination, |dst| {
                        copy_and_hash_stream(&mut original_file, dst, MAX_FILE_BYTES)
                    })?;
                let (verified_size, verified_sha256) =
                    hash_path(&backup_destination, MAX_FILE_BYTES)?;
                if verified_size != original_size || !sha256_eq(&verified_sha256, &original_sha256)
                {
                    return Err(PackageError::IntegrityMismatch);
                }
                journal.backups.push(DeploymentBackup {
                    relative_path: file.relative_path.clone(),
                    backup_relative_path,
                    original_sha256,
                    size_bytes: verified_size,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    journal.phase = DeploymentPhase::BackedUp;
    write_journal(&plan.rollback_dir, journal)?;

    journal.deployed_files = plan
        .files
        .iter()
        .map(|file| OwnedFile {
            relative_path: file.relative_path.clone(),
            size_bytes: file.size_bytes,
            sha256: file.expected_sha256.clone(),
        })
        .collect();
    journal.phase = DeploymentPhase::Deploying;
    write_journal(&plan.rollback_dir, journal)?;

    for file in &plan.files {
        validate_target_path_safety(&plan.target_root, &file.relative_path)?;
        let destination = plan.target_root.join(&file.relative_path);
        if let Some(parent) = destination.parent() {
            create_directory_tree(&plan.target_root, parent)?;
        }
        let mut source_file = fs_atomic::open_regular_file_nofollow(&file.source_path)?;
        fs_atomic::write_atomic_with(&destination, |dst| -> Result<(), PackageError> {
            let (streamed_size, streamed_sha256) =
                copy_and_hash_stream(&mut source_file, dst, MAX_FILE_BYTES)?;
            if streamed_size != file.size_bytes
                || !sha256_eq(&streamed_sha256, &file.expected_sha256)
            {
                return Err(PackageError::IntegrityMismatch);
            }
            Ok(())
        })?;
        let (written_size, written_sha256) = hash_path(&destination, MAX_FILE_BYTES)?;
        if written_size != file.size_bytes || !sha256_eq(&written_sha256, &file.expected_sha256) {
            return Err(PackageError::IntegrityMismatch);
        }
    }

    journal.phase = DeploymentPhase::Committed;
    write_journal(&plan.rollback_dir, journal)?;
    Ok(())
}

fn rollback_journal(
    target_root: &Path,
    rollback_dir: &Path,
    journal: &mut DeploymentJournal,
    final_phase: DeploymentPhase,
    preserve_user_modifications: bool,
) -> Result<RestoreOutcome, PackageError> {
    ensure_real_directory(target_root)?;
    ensure_real_directory(rollback_dir)?;
    let mut backup_entries = BTreeMap::<String, (DeploymentBackup, PathBuf)>::new();
    for backup in &journal.backups {
        let backup_path = safe_child(rollback_dir, &backup.backup_relative_path)?;
        let (size, sha256) = hash_path(&backup_path, MAX_FILE_BYTES)?;
        if size != backup.size_bytes || !sha256_eq(&sha256, &backup.original_sha256) {
            return Err(PackageError::IntegrityMismatch);
        }
        let key = backup.relative_path.to_lowercase();
        backup_entries.insert(key, (backup.clone(), backup_path));
    }

    let mut removed_files = Vec::new();
    let mut restored_backups = Vec::new();
    let mut preserved_modified_files = Vec::new();
    let mut skipped_backup_keys = BTreeSet::new();

    for file in &journal.deployed_files {
        let folded = file.relative_path.to_lowercase();
        let has_backup = backup_entries.contains_key(&folded);
        match verify_target_file(
            target_root,
            &file.relative_path,
            file.size_bytes,
            &file.sha256,
        )? {
            FileCheck::Missing => {}
            FileCheck::Intact => {
                if !has_backup {
                    let path = safe_child(target_root, &file.relative_path)?;
                    fs::remove_file(&path)?;
                    if let Some(parent) = path.parent() {
                        sync_directory(parent);
                    }
                    removed_files.push(file.relative_path.clone());
                }
            }
            FileCheck::Modified => {
                if preserve_user_modifications {
                    preserved_modified_files.push(file.relative_path.clone());
                    if has_backup {
                        skipped_backup_keys.insert(folded);
                    }
                } else if !has_backup {
                    let path = safe_child(target_root, &file.relative_path)?;
                    fs::remove_file(&path)?;
                    if let Some(parent) = path.parent() {
                        sync_directory(parent);
                    }
                    removed_files.push(file.relative_path.clone());
                }
            }
        }
    }

    for (folded, (backup, backup_path)) in backup_entries {
        if skipped_backup_keys.contains(&folded) {
            continue;
        }
        validate_target_path_safety(target_root, &backup.relative_path)?;
        let destination = target_root.join(&backup.relative_path);
        if let Some(parent) = destination.parent() {
            create_directory_tree(target_root, parent)?;
        }
        let mut backup_file = fs_atomic::open_regular_file_nofollow(&backup_path)?;
        fs_atomic::write_atomic_with(&destination, |dst| -> Result<(), PackageError> {
            let (streamed_size, streamed_sha256) =
                copy_and_hash_stream(&mut backup_file, dst, MAX_FILE_BYTES)?;
            if streamed_size != backup.size_bytes
                || !sha256_eq(&streamed_sha256, &backup.original_sha256)
            {
                return Err(PackageError::IntegrityMismatch);
            }
            Ok(())
        })?;
        let (restored_size, restored_sha256) = hash_path(&destination, MAX_FILE_BYTES)?;
        if restored_size != backup.size_bytes
            || !sha256_eq(&restored_sha256, &backup.original_sha256)
        {
            return Err(PackageError::IntegrityMismatch);
        }
        restored_backups.push(backup.relative_path.clone());
    }

    let mut dirs_to_clean: Vec<&String> = journal.created_directories.iter().collect();
    dirs_to_clean.sort_by_key(|dir| std::cmp::Reverse(dir.matches('/').count()));
    let mut removed_directories = 0;
    for relative in dirs_to_clean {
        let Some(dir_path) = safe_existing_directory(target_root, relative)? else {
            continue;
        };
        if fs::remove_dir(&dir_path).is_ok() {
            removed_directories += 1;
            if let Some(parent) = dir_path.parent() {
                sync_directory(parent);
            }
        }
    }

    journal.phase = final_phase;
    write_journal(rollback_dir, journal)?;
    if preserved_modified_files.is_empty() {
        let no_preserved = BTreeSet::new();
        let _ = remove_owned_subtree_if_present(&rollback_dir.join("vanilla"), &no_preserved, 0);
    }

    Ok(RestoreOutcome {
        operation_id: journal.operation_id.clone(),
        removed_files,
        restored_backups,
        preserved_modified_files,
        removed_directories,
    })
}

fn safe_existing_directory(
    root: &Path,
    relative_path: &str,
) -> Result<Option<PathBuf>, PackageError> {
    validate_relative_path(relative_path)?;
    ensure_real_directory(root)?;
    let mut current = root.to_path_buf();
    let components: Vec<_> = Path::new(relative_path).components().collect();
    if components.is_empty() {
        return Err(PackageError::InvalidStorePath);
    }
    for component in components {
        let Component::Normal(name) = component else {
            return Err(PackageError::InvalidStorePath);
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if fs_atomic::is_non_symlink_directory(&metadata) => {}
            Ok(_) => return Err(PackageError::InvalidStorePath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(Some(current))
}

fn verify_target_file(
    root: &Path,
    relative_path: &str,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<FileCheck, PackageError> {
    let path = match safe_child(root, relative_path) {
        Ok(path) => path,
        Err(PackageError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(FileCheck::Missing);
        }
        Err(error) => return Err(error),
    };
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FileCheck::Missing),
        Err(error) => return Err(error.into()),
    };
    if !fs_atomic::is_non_symlink_regular_file(&metadata) {
        return Err(PackageError::InvalidStorePath);
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Ok(FileCheck::Modified);
    }
    let (actual_size, actual_sha256) = match hash_path(&path, MAX_FILE_BYTES) {
        Ok(result) => result,
        Err(PackageError::ArchiveTooLarge { .. }) => return Ok(FileCheck::Modified),
        Err(error) => return Err(error),
    };
    if actual_size == expected_size && sha256_eq(&actual_sha256, expected_sha256) {
        Ok(FileCheck::Intact)
    } else {
        Ok(FileCheck::Modified)
    }
}

fn read_journal(rollback_dir: &Path) -> Result<DeploymentJournal, PackageError> {
    let path = rollback_dir.join(DEPLOYMENT_JOURNAL_FILE);
    let bytes = fs_atomic::read_bounded_regular_file(&path, MAX_OWNERSHIP_BYTES as u64)?;
    let journal: DeploymentJournal = serde_json::from_slice(&bytes)?;
    if journal.schema_version != DEPLOYMENT_JOURNAL_SCHEMA_VERSION {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    validate_operation_id(&journal.operation_id)?;
    for file in &journal.deployed_files {
        validate_archive_path(&file.relative_path, false)?;
        waypoint_domain::validate_sha256(&file.sha256)?;
    }
    for backup in &journal.backups {
        validate_archive_path(&backup.relative_path, false)?;
        validate_archive_path(&backup.backup_relative_path, false)?;
        waypoint_domain::validate_sha256(&backup.original_sha256)?;
    }
    for dir in &journal.created_directories {
        validate_archive_path(dir, true)?;
    }
    Ok(journal)
}

fn write_journal(rollback_dir: &Path, journal: &DeploymentJournal) -> Result<(), PackageError> {
    let bytes = serde_json::to_vec_pretty(journal)?;
    if bytes.len() > MAX_OWNERSHIP_BYTES {
        return Err(PackageError::OwnershipManifestInvalid);
    }
    fs_atomic::write_atomic(&rollback_dir.join(DEPLOYMENT_JOURNAL_FILE), &bytes)?;
    Ok(())
}

fn clear_stale_rollback_directories(
    rollback_dir: &Path,
    plan_files: &[DeploymentFile],
) -> Result<(), PackageError> {
    let no_preserved = BTreeSet::new();
    remove_owned_subtree_if_present(&rollback_dir.join("vanilla"), &no_preserved, 0)?;

    let mut preserved_sources = BTreeSet::new();
    for file in plan_files {
        preserved_sources.insert(fs::canonicalize(&file.source_path)?);
    }
    remove_owned_subtree_if_present(&rollback_dir.join("overrides"), &preserved_sources, 0)?;
    Ok(())
}

fn remove_owned_subtree_if_present(
    path: &Path,
    preserved: &BTreeSet<PathBuf>,
    depth: usize,
) -> Result<bool, PackageError> {
    if depth > 64 {
        return Err(PackageError::InvalidStorePath);
    }
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    };
    if !fs_atomic::is_non_symlink_directory(&metadata) {
        return Err(PackageError::InvalidStorePath);
    }
    let mut all_removed = true;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        let child_meta = fs::symlink_metadata(&child)?;
        if fs_atomic::is_non_symlink_directory(&child_meta) {
            if !remove_owned_subtree_if_present(&child, preserved, depth + 1)? {
                all_removed = false;
            }
        } else if fs_atomic::is_non_symlink_regular_file(&child_meta) {
            if preserved.is_empty() || !preserved.contains(&fs::canonicalize(&child)?) {
                fs::remove_file(&child)?;
            } else {
                all_removed = false;
            }
        } else {
            return Err(PackageError::InvalidStorePath);
        }
    }
    if all_removed {
        fs::remove_dir(path)?;
        if let Some(parent) = path.parent() {
            sync_directory(parent);
        }
    }
    Ok(all_removed)
}
