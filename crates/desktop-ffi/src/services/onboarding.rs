use super::*;

pub(crate) fn load_onboarding(path: &Path) -> Result<OnboardingRecord, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(OnboardingRecord::new()),
        Err(_) => Err("cannot read onboarding state".to_owned()),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err("onboarding state file is unsafe".to_owned())
        }
        Ok(metadata) if metadata.len() > MAX_ONBOARDING_BYTES => {
            Err("onboarding state file is too large".to_owned())
        }
        Ok(_) => {
            let bytes = fs::read(path).map_err(|_| "cannot read onboarding state".to_owned())?;
            let value: Value = serde_json::from_slice(&bytes)
                .map_err(|_| "onboarding state file is invalid".to_owned())?;
            let version = value
                .get("schema_version")
                .and_then(Value::as_u64)
                .ok_or_else(|| "onboarding state file is invalid".to_owned())?;
            let record: OnboardingRecord = if version == 1 {
                // Version 1 stored a game ID, which cannot distinguish multiple
                // installations. Restart setup at installation selection while
                // preserving manager profiles and game files.
                let mut migrated = OnboardingRecord::new();
                match value.get("status").and_then(Value::as_str) {
                    Some("in-progress") | Some("complete") => {
                        migrated.status = waypoint_application::OnboardingStatus::InProgress;
                        migrated.step = waypoint_application::OnboardingStep::GameSelection;
                    }
                    Some("skipped") => {
                        migrated.status = waypoint_application::OnboardingStatus::Skipped;
                        migrated.step = waypoint_application::OnboardingStep::GameSelection;
                    }
                    Some("not-started") => {}
                    _ => return Err("onboarding state file is invalid".to_owned()),
                }
                migrated
            } else if version == waypoint_application::ONBOARDING_SCHEMA_VERSION as u64 {
                serde_json::from_value(value)
                    .map_err(|_| "onboarding state file is invalid".to_owned())?
            } else {
                return Err("onboarding state file is invalid".to_owned());
            };
            record
                .validate()
                .map_err(|_| "onboarding state file is invalid".to_owned())?;
            Ok(record)
        }
    }
}

pub(crate) fn write_atomic(root: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_ONBOARDING_BYTES {
        return Err("onboarding state is too large".to_owned());
    }
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("onboarding state path is unsafe".to_owned());
        }
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = root.join(format!("onboarding-{timestamp}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|_| "cannot stage onboarding state".to_owned())?;
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("cannot write onboarding state".to_owned());
    }
    drop(file);
    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("cannot commit onboarding state".to_owned());
    }
    Ok(())
}
