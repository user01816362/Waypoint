use super::*;

fn game_installation_json(
    installation: &GameInstallation,
    selected: bool,
    unique_steam_install: bool,
) -> Value {
    let present = installation.is_present();
    let launch_unavailable_reason = if !present {
        Some("installation-missing")
    } else if !installation.can_open_through_steam() {
        Some("launcher-route-unavailable")
    } else if !unique_steam_install {
        Some("multiple-steam-installations")
    } else {
        None
    };
    json!({
        "id": installation.id,
        "game_id": installation.game_id,
        "display_name": installation.display_name,
        "path": installation.path,
        "source": installation.source.as_str(),
        "provider_product_id": installation.provider_product_id,
        "provider_build_id": installation.provider_build_id,
        "identity_status": installation.identity_status,
        "identity_evidence": installation.identity_evidence,
        "identity_adapter": installation.identity_adapter,
        "is_selected": selected,
        "present": present,
        "standard_launch_available": launch_unavailable_reason.is_none(),
        "standard_launch_unavailable_reason": launch_unavailable_reason,
        "modded_launch_available": false,
        "compatibility_status": "unsupported"
    })
}

impl CoreState {
    pub(crate) fn overview(&self) -> Result<Value, String> {
        let manifest = CompatibilityManifest::from_json(include_bytes!(
            "../../../../support/compatibility.json"
        ))
        .map_err(|error| error.to_string())?;
        let runtime_verified_cells = manifest
            .cells
            .iter()
            .filter(|cell| cell.status == waypoint_compatibility::EvidenceStatus::RuntimeVerified)
            .count();
        let profiles = self.profiles.list().map_err(|error| error.to_string())?;
        let game_installation_count = self.installations.list().len();
        let settings = self.settings.load().map_err(|error| error.to_string())?;
        let onboarding_step = self.onboarding.step;
        Ok(json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "data_directory_ready": self.root.is_dir(),
            "profile_count": profiles.len(),
            "game_installation_count": game_installation_count,
            "game_installation_registry_available": self.installations.is_available(),
            "active_profile": profiles.iter().find(|profile| profile.is_active).map(|profile| &profile.id),
            "appearance": settings.appearance,
            "update_channel": settings.update_channel,
            "runtime_verified_cells": runtime_verified_cells,
            "modded_launch_available": false,
            "onboarding_step": onboarding_step
        }))
    }

    pub(crate) fn list_game_installations(&mut self) -> Result<Value, String> {
        self.installations
            .reload()
            .map_err(|error| error.to_string())?;
        let installations = self.installations.list();
        let selected_id = self.installations.selected_id();
        Ok(json!({
            "installations": installations.iter().map(|installation| {
                let duplicate_steam_app_installs = installations.iter()
                    .filter(|candidate| {
                        candidate.source.as_str() == "steam"
                            && candidate.provider_product_id == installation.provider_product_id
                            && candidate.is_present()
                    })
                    .count() > 1;
                game_installation_json(
                    installation,
                    selected_id == Some(installation.id.as_str()),
                    !duplicate_steam_app_installs,
                )
            }).collect::<Vec<_>>()
        }))
    }

    pub(crate) fn discover_games(&mut self) -> Result<Value, String> {
        let discovery = self.installations.discover_known_providers();
        for warning in &discovery.warnings {
            let _ = self.diagnostics.record(
                LogLevel::Warning,
                LogComponent::Manager,
                warning,
                "A local game-store metadata source could not be fully read; other discovery results were preserved.",
                Default::default(),
            );
        }
        let discovered = discovery.installations;
        let all_installations = self.installations.list();
        Ok(json!({
            "installations": discovered.iter().map(|installation| {
                let duplicate_steam_app_installs = all_installations.iter()
                    .filter(|candidate| {
                        candidate.source.as_str() == "steam"
                            && candidate.provider_product_id == installation.provider_product_id
                            && candidate.is_present()
                    })
                    .count() > 1;
                game_installation_json(
                    installation,
                    self.installations.selected_id() == Some(installation.id.as_str()),
                    !duplicate_steam_app_installs,
                )
            }).collect::<Vec<_>>(),
            "total_installations": all_installations.len(),
            "provider_warnings": discovery.warnings,
            "game_files_modified": false,
            "modded_launch_available": false
        }))
    }

    pub(crate) fn add_game_installation(&mut self, path: String) -> Result<Value, String> {
        let installation = self
            .installations
            .add_manual(PathBuf::from(path))
            .map_err(|error| error.to_string())?;
        let selected = self.installations.selected_id() == Some(installation.id.as_str());
        Ok(game_installation_json(&installation, selected, false))
    }
}
