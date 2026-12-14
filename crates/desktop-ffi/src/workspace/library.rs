use super::*;

// Count present installs once per snapshot. Different spellings of the same
// numeric Steam product ID must never make an ambiguous handoff look unique.
struct SteamRoutes(BTreeMap<u32, usize>);

impl SteamRoutes {
    fn new(installations: &[GameInstallation]) -> Self {
        let mut counts = BTreeMap::new();
        for item in installations {
            if let Some(id) = item.steam_product_id().filter(|_| item.is_present()) {
                *counts.entry(id).or_default() += 1;
            }
        }
        Self(counts)
    }

    fn reason(&self, item: &GameInstallation, present: bool) -> Option<&'static str> {
        if !present {
            return Some("installation-missing");
        }
        match item.steam_product_id().and_then(|id| self.0.get(&id)) {
            Some(1) => None,
            Some(_) => Some("multiple-steam-installations"),
            None => Some("launcher-route-unavailable"),
        }
    }
}

fn game_installation_json(
    installation: &GameInstallation,
    selected: bool,
    routes: &SteamRoutes,
) -> Value {
    let present = installation.is_present();
    let launch_unavailable_reason = routes.reason(installation, present);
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
    pub(crate) fn standard_launch_uri(&mut self, installation_id: &str) -> Result<Value, String> {
        self.installations
            .reload()
            .map_err(|error| error.to_string())?;
        if self.installations.selected_id() != Some(installation_id) {
            return Err("select this game installation in the library before launching".to_owned());
        }
        let installations = self.installations.list();
        let installation = installations
            .iter()
            .find(|item| item.id == installation_id)
            .ok_or_else(|| "select a saved game installation before launching".to_owned())?;
        let routes = SteamRoutes::new(&installations);
        if let Some(reason) = routes.reason(installation, installation.is_present()) {
            return Err(match reason {
                "multiple-steam-installations" => "multiple Steam installations are registered; Waypoint cannot choose the intended one for the standard launcher handoff",
                _ => "this installation has no available standard Steam launcher route",
            }.to_owned());
        }
        Ok(json!({
            "installation_id": installation_id,
            "provider_product_id": installation.provider_product_id,
            "uri": format!("steam://rungameid/{}", installation.provider_product_id.as_deref().unwrap_or_default()),
            "handoff_only": true,
            "game_process_tracked": false,
            "modded_launch_available": false
        }))
    }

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
        let current_target = self.current_profile_target();
        let game_installation_count = self.installations.list().len();
        let settings = self.settings.load().map_err(|error| error.to_string())?;
        let onboarding_step = self.onboarding.step;
        Ok(json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "data_directory_ready": self.root.is_dir(),
            "profile_count": profiles.len(),
            "game_installation_count": game_installation_count,
            "game_installation_registry_available": self.installations.is_available(),
            "active_profile": profiles.iter().find(|profile| profile.is_active && profile.target == current_target).map(|profile| &profile.id),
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
        let routes = SteamRoutes::new(&installations);
        let selected_id = self.installations.selected_id();
        Ok(json!({
            "installations": installations.iter().map(|installation| {
                game_installation_json(
                    installation,
                    selected_id == Some(installation.id.as_str()),
                    &routes,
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
        let routes = SteamRoutes::new(&all_installations);
        Ok(json!({
            "installations": discovered.iter().map(|installation| {
                game_installation_json(
                    installation,
                    self.installations.selected_id() == Some(installation.id.as_str()),
                    &routes,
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
        Ok(game_installation_json(
            &installation,
            selected,
            &SteamRoutes::new(&[]),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use waypoint_discovery::{IdentityEvidence, IdentityStatus, InstallSource};

    #[test]
    fn steam_handoff_requires_one_present_install_per_numeric_product() {
        let mut game = GameInstallation {
            id: "first".into(),
            game_id: None,
            display_name: "Example".into(),
            path: std::env::current_dir().unwrap(),
            source: InstallSource::steam(),
            provider_product_id: Some("42".into()),
            provider_build_id: None,
            identity_status: IdentityStatus::ProviderReported,
            identity_evidence: vec![IdentityEvidence::ProviderProductId],
            identity_adapter: None,
        };
        let single = SteamRoutes::new(std::slice::from_ref(&game));
        assert_eq!(single.reason(&game, true), None);
        assert_eq!(single.reason(&game, false), Some("installation-missing"));
        let mut other = game.clone();
        other.id = "other".into();
        other.provider_product_id = Some("042".into());
        let both = SteamRoutes::new(&[game.clone(), other]);
        assert_eq!(
            both.reason(&game, true),
            Some("multiple-steam-installations")
        );
        game.provider_product_id = Some("0".into());
        assert_eq!(
            single.reason(&game, true),
            Some("launcher-route-unavailable")
        );
    }
}
