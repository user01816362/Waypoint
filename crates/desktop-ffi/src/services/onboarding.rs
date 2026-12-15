use super::*;

pub(crate) fn load_onboarding(path: &Path) -> Result<OnboardingRecord, String> {
    let bytes =
        match waypoint_domain::fs_atomic::read_bounded_regular_file(path, MAX_ONBOARDING_BYTES) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(OnboardingRecord::new());
            }
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                return Err("onboarding state file is unsafe".to_owned());
            }
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                return Err("onboarding state file is too large".to_owned());
            }
            Err(_) => return Err("cannot read onboarding state".to_owned()),
        };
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
        serde_json::from_value(value).map_err(|_| "onboarding state file is invalid".to_owned())?
    } else {
        return Err("onboarding state file is invalid".to_owned());
    };
    record
        .validate()
        .map_err(|_| "onboarding state file is invalid".to_owned())?;
    Ok(record)
}

pub(crate) fn write_atomic(root: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_ONBOARDING_BYTES {
        return Err("onboarding state is too large".to_owned());
    }
    if path.parent() != Some(root) {
        return Err("onboarding state path is unsafe".to_owned());
    }
    waypoint_domain::fs_atomic::write_atomic(path, bytes).map_err(|error| {
        if error.kind() == std::io::ErrorKind::InvalidInput {
            "onboarding state path is unsafe".to_owned()
        } else {
            "cannot commit onboarding state".to_owned()
        }
    })
}
