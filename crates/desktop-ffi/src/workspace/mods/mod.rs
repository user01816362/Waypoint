use super::*;

mod bulk;
mod config_files;
mod health;
mod listing;
mod toggles;

pub(crate) use bulk::BulkProfileModsRequest;
pub(crate) use config_files::SaveConfigFileRequest;

pub(crate) const CFG_FILES_CONFIG_KEY: &str = "__waypoint_cfg_files";

fn user_mod_config(stored: Option<&Value>) -> Option<Value> {
    match stored {
        None => None,
        Some(Value::Object(map)) => {
            let mut filtered = map.clone();
            let had_cfg_files = filtered.remove(CFG_FILES_CONFIG_KEY).is_some();
            if had_cfg_files && filtered.is_empty() {
                None
            } else {
                Some(Value::Object(filtered))
            }
        }
        Some(other) => Some(other.clone()),
    }
}

impl CoreState {
    pub(crate) fn current_mod_profile(&self) -> Result<(Profile, u64), String> {
        let target = self.resolved_current_profile_target()?;
        self.profiles
            .active_profile_for(&target)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "open Mods for the selected game before importing".to_owned())
    }

    pub(crate) fn profile_for_update(
        &self,
        profile_id: &ProfileId,
        expected_revision: u64,
    ) -> Result<Profile, String> {
        let (profile, actual_revision) = self.current_mod_profile()?;
        if &profile.id != profile_id {
            return Err("the active profile changed; review the mod again".to_owned());
        }
        if actual_revision != expected_revision {
            return Err(format!(
                "profile changed since it was opened (expected revision {expected_revision}, current revision {actual_revision})"
            ));
        }
        Ok(profile)
    }
}
