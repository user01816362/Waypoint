//! File operations that must release the manager lock before hashing or extraction.
use super::*;

pub(super) fn run(core: &CoreHandle, command: Command) -> Result<Value, String> {
    match command {
        Command::ListDownloads => core.transfers.snapshot(None),
        Command::CancelDownload { id } => {
            let result = core.transfers.snapshot(Some(id))?;
            let _ = core.lock_state().diagnostics.record(
                LogLevel::Info,
                LogComponent::Manager,
                "download_cancelled",
                "Download cancellation requested.",
                Default::default(),
            );
            Ok(result)
        }
        Command::ListStagedUpdates => {
            let root = core.lock_state().root.join("updates");
            let tags =
                waypoint_updates::staged_update_tags(&root, current_update_platform_target()?)
                    .map_err(|error| error.to_string())?;
            Ok(json!({"tags": tags}))
        }
        Command::RecoverStagedUpdate { tag } => {
            let root = core.lock_state().root.join("updates");
            let staged = waypoint_updates::recover_staged_update(
                &root,
                current_update_platform_target()?,
                &tag,
            )
            .map_err(|error| error.to_string())?;
            let _ = core.lock_state().diagnostics.record(
                LogLevel::Info,
                LogComponent::Update,
                "staged_update_recovered",
                "Staged Waypoint update verified offline.",
                BTreeMap::from([("tag".to_owned(), staged.tag.clone())]),
            );
            Ok(staged_update_json(&staged))
        }
        Command::ExportProfileBundle {
            profile_id,
            archive_path,
            selected,
            expected_revision,
        } => {
            let _permit = core.begin_package_import();
            let (profile, bytes) = {
                let guard = core.lock_state();
                let (mut profile, revision) = guard
                    .profiles
                    .get(&profile_id)
                    .map_err(|error| error.to_string())?;
                if revision != expected_revision {
                    return Err("profile changed since export review".into());
                }
                profile.schema_version = waypoint_domain::PROFILE_SCHEMA_VERSION;
                let bytes = guard
                    .profiles
                    .export(&profile_id)
                    .map_err(|error| error.to_string())?;
                (profile, bytes)
            };
            let bundle = core
                .packages
                .export_bundle(&archive_path, &bytes, &profile, &selected)
                .map_err(|error| error.to_string())?;
            let _ = core.lock_state().diagnostics.record(
                LogLevel::Info,
                LogComponent::Profile,
                "profile_bundle_exported",
                "Portable profile bundle exported.",
                Default::default(),
            );
            Ok(json!({"profile_id": profile_id, "sha256": bundle.sha256,
                "package_count": bundle.packages.len(), "total_bytes": bundle.total_bytes}))
        }
        Command::PreviewProfileBundle { archive_path } => {
            let bundle = PackageStore::preview_bundle(&archive_path).map_err(|e| e.to_string())?;
            let mut review = core.lock_state().dispatch(Command::PreviewProfileImport {
                archive_json: bundle.profile_json.clone(),
            })?;
            review["archive_json"] = Value::String(bundle.profile_json);
            review["sha256"] = json!(bundle.sha256);
            review["total_bytes"] = json!(bundle.total_bytes);
            review["packages"] = Value::Array(
                bundle
                    .packages
                    .iter()
                    .map(|entry| {
                        json!({"package_id": entry.package_id, "version": entry.version,
                    "file_count": entry.files.len()})
                    })
                    .collect(),
            );
            Ok(review)
        }
        Command::ImportProfileBundle {
            archive_path,
            expected_sha256,
            target,
            resolution,
            confirmed,
        } => {
            if !confirmed || !archive_path.is_absolute() || expected_sha256.len() != 64 {
                return Err("review and confirm the profile bundle first".into());
            }
            let _permit = core.begin_package_import();
            core.lock_state().validate_import_profile_target(&target)?;
            let bundle = core
                .packages
                .import_bundle_packages(&archive_path, &expected_sha256)
                .map_err(|error| error.to_string())?;
            let result = core.lock_state().dispatch(Command::CommitProfileImport {
                archive_json: bundle.profile_json,
                target: Some(target),
                resolution,
            })?;
            let _ = core.lock_state().diagnostics.record(
                LogLevel::Info,
                LogComponent::Profile,
                "profile_bundle_imported",
                "Portable profile bundle imported.",
                Default::default(),
            );
            Ok(result)
        }
        _ => Err("unknown file operation".into()),
    }
}
