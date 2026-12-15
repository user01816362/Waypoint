use super::*;

const MAX_BULK_PROFILE_MODS: usize = 4_096;

pub(crate) struct BulkProfileModsRequest {
    pub(crate) profile_id: ProfileId,
    pub(crate) action: BulkModAction,
    pub(crate) package_ids: Vec<PackageId>,
    pub(crate) expected_revision: u64,
    pub(crate) cascade: bool,
    pub(crate) confirmed: bool,
}

impl CoreState {
    pub(crate) fn bulk_profile_mods(
        &self,
        request: BulkProfileModsRequest,
    ) -> Result<Value, String> {
        let BulkProfileModsRequest {
            profile_id,
            action,
            package_ids,
            expected_revision,
            cascade,
            confirmed,
        } = request;

        if package_ids.len() > MAX_BULK_PROFILE_MODS {
            return Err(format!(
                "bulk mod action cannot exceed {MAX_BULK_PROFILE_MODS} packages"
            ));
        }
        if action == BulkModAction::Remove && !confirmed {
            return Err("removing profile mods requires explicit confirmation".to_owned());
        }

        let mut profile = self.profile_for_update(&profile_id, expected_revision)?;
        let outcome = profile
            .apply_bulk_mod_action(action, &package_ids, cascade)
            .map_err(|error| error.to_string())?;
        let revision = if outcome.changed_packages.is_empty() {
            expected_revision
        } else {
            self.profiles
                .save(profile.clone(), expected_revision)
                .map_err(|error| error.to_string())?
        };
        Ok(json!({
            "profile_id": profile_id,
            "revision": revision,
            "action": outcome.action,
            "changed_packages": outcome.changed_packages,
            "affected_dependencies": outcome.affected_dependencies,
            "skipped": outcome.skipped,
            "load_order": profile.load_order
        }))
    }
}
