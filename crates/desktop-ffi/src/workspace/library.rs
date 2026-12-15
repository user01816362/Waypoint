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

fn evaluate_target_compatibility(
    manifest: &CompatibilityManifest,
    target: &waypoint_compatibility::TargetEvidence,
) -> (&'static str, bool) {
    match manifest.check(target) {
        waypoint_compatibility::SupportDecision::Supported(cell)
            if cell.status == waypoint_compatibility::EvidenceStatus::RuntimeVerified
                && cell.capabilities.loader_orchestration
                && cell.capabilities.waypoint_payload_menu =>
        {
            ("runtime-verified", true)
        }
        _ => ("unsupported", false),
    }
}

fn runtime_target_evidence(
    _installation: &GameInstallation,
) -> Option<waypoint_compatibility::TargetEvidence> {
    // Discovery records store/folder identity only and do not supply the exact
    // 13-field OS version, CPU, runtime, loader, graphics API, launch route,
    // menu route, execution environment, and process namespace evidence
    // required by a verified launch/payload adapter. Fail closed until a
    // verified adapter supplies complete runtime evidence (AGENTS.md, ADR-0002).
    None
}

pub(crate) fn evaluate_installation_compatibility(
    manifest: &CompatibilityManifest,
    installation: &GameInstallation,
) -> (&'static str, bool) {
    // Compatibility is strictly fail-closed (AGENTS.md, ADR-0002): partial
    // metadata matches must never claim support or enable modded launch.
    let Some(target) = runtime_target_evidence(installation) else {
        return ("unsupported", false);
    };
    evaluate_target_compatibility(manifest, &target)
}

fn launch_options_json(options: &InstallationLaunchOptions) -> Value {
    json!({
        "custom_args": options.custom_args,
        "proton_dll_override": options.proton_dll_override
    })
}

fn launch_plan_json(
    installation: &GameInstallation,
    plan: &waypoint_discovery::LaunchPlan,
    standard_launch_uri: Option<String>,
    modded_launch_available: bool,
) -> Value {
    json!({
        "installation_id": installation.id,
        "launch_options": launch_options_json(&installation.launch_options),
        "parsed_env": plan.env_vars,
        "parsed_prefix": plan.wrapper_prefix,
        "parsed_args": plan.args,
        "proton_detected": plan.uses_proton_or_wine,
        "suggested_dll_override": plan.suggested_dll_override,
        "effective_dll_override": plan.effective_dll_override,
        "execution_environment": plan.execution_environment,
        "steam_launch_options_preview": plan.steam_launch_options_preview,
        "standard_launch_uri": standard_launch_uri,
        "modded_launch_available": modded_launch_available,
        "notes": plan.notes
    })
}

fn game_installation_json(
    installation: &GameInstallation,
    selected: bool,
    routes: &SteamRoutes,
    manifest: &CompatibilityManifest,
) -> Value {
    let present = installation.is_present();
    let launch_unavailable_reason = routes.reason(installation, present);
    let (compatibility_status, modded_launch_available) =
        evaluate_installation_compatibility(manifest, installation);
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
        "launch_options": launch_options_json(&installation.launch_options),
        "is_selected": selected,
        "present": present,
        "standard_launch_available": launch_unavailable_reason.is_none(),
        "standard_launch_unavailable_reason": launch_unavailable_reason,
        "modded_launch_available": modded_launch_available,
        "compatibility_status": compatibility_status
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
        let (_, modded_launch_available) =
            evaluate_installation_compatibility(&self.compatibility, installation);
        Ok(json!({
            "installation_id": installation_id,
            "provider_product_id": installation.provider_product_id,
            "uri": format!("steam://rungameid/{}", installation.provider_product_id.as_deref().unwrap_or_default()),
            "handoff_only": true,
            "game_process_tracked": false,
            "modded_launch_available": modded_launch_available
        }))
    }

    pub(crate) fn overview(&mut self) -> Result<Value, String> {
        let _ = self.installations.reload();
        let runtime_verified_cells = self
            .compatibility
            .cells
            .iter()
            .filter(|cell| cell.status == waypoint_compatibility::EvidenceStatus::RuntimeVerified)
            .count();
        let profiles = self.profiles.list().map_err(|error| error.to_string())?;
        let current_target = self.current_profile_target();
        let installations = self.installations.list();
        let game_installation_count = installations.len();
        let modded_launch_available = installations.iter().any(|installation| {
            evaluate_installation_compatibility(&self.compatibility, installation).1
        });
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
            "modded_launch_available": modded_launch_available,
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
                    &self.compatibility,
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
        let modded_launch_available = all_installations.iter().any(|installation| {
            evaluate_installation_compatibility(&self.compatibility, installation).1
        });
        Ok(json!({
            "installations": discovered.iter().map(|installation| {
                game_installation_json(
                    installation,
                    self.installations.selected_id() == Some(installation.id.as_str()),
                    &routes,
                    &self.compatibility,
                )
            }).collect::<Vec<_>>(),
            "total_installations": all_installations.len(),
            "provider_warnings": discovery.warnings,
            "game_files_modified": false,
            "modded_launch_available": modded_launch_available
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
            &self.compatibility,
        ))
    }

    pub(crate) fn inspect_game_runtime(&mut self, installation_id: &str) -> Result<Value, String> {
        self.installations
            .reload()
            .map_err(|error| error.to_string())?;
        let installations = self.installations.list();
        let installation = installations
            .iter()
            .find(|item| item.id == installation_id)
            .ok_or_else(|| "selected installation is unavailable".to_owned())?;
        let present = installation.is_present();
        if !present {
            return Err("selected installation is unavailable".to_owned());
        }
        let inspection = waypoint_discovery::inspect_installation_runtime(
            &installation.path,
            installation.steam_product_id(),
        );
        Ok(json!({
            "installation_id": installation.id,
            "present": present,
            "inspection": inspection
        }))
    }

    fn build_installation_launch_plan_json(
        &self,
        installation: &GameInstallation,
        all_installations: &[GameInstallation],
    ) -> Result<Value, String> {
        let present = installation.is_present();
        let inspection = present.then(|| {
            waypoint_discovery::inspect_installation_runtime(
                &installation.path,
                installation.steam_product_id(),
            )
        });
        let plan = waypoint_discovery::build_launch_plan(
            installation,
            inspection.as_ref(),
            std::env::consts::OS,
        )
        .map_err(|error| error.to_string())?;
        let routes = SteamRoutes::new(all_installations);
        let product_id = installation
            .provider_product_id
            .as_deref()
            .unwrap_or_default();
        let standard_launch_uri = routes
            .reason(installation, present)
            .is_none()
            .then(|| format!("steam://rungameid/{product_id}"));
        let (_, modded_launch_available) =
            evaluate_installation_compatibility(&self.compatibility, installation);
        Ok(launch_plan_json(
            installation,
            &plan,
            standard_launch_uri,
            modded_launch_available,
        ))
    }

    pub(crate) fn set_installation_launch_options(
        &mut self,
        installation_id: String,
        custom_args: String,
        proton_dll_override: Option<String>,
    ) -> Result<Value, String> {
        let proton_dll_override = match proton_dll_override {
            Some(value) if value.is_empty() => None,
            other => other,
        };
        let options = InstallationLaunchOptions {
            custom_args,
            proton_dll_override,
        };
        let installation = self
            .installations
            .set_launch_options(&installation_id, options)
            .map_err(|error| error.to_string())?;
        let all_installations = self.installations.list();
        let launch_plan =
            self.build_installation_launch_plan_json(&installation, &all_installations)?;
        Ok(json!({
            "installation_id": installation.id,
            "launch_options": launch_options_json(&installation.launch_options),
            "launch_plan": launch_plan
        }))
    }

    pub(crate) fn get_launch_plan(&mut self, installation_id: &str) -> Result<Value, String> {
        self.installations
            .reload()
            .map_err(|error| error.to_string())?;
        let installations = self.installations.list();
        let installation = installations
            .iter()
            .find(|item| item.id == installation_id)
            .ok_or_else(|| "selected installation is unavailable".to_owned())?;
        self.build_installation_launch_plan_json(installation, &installations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use waypoint_compatibility::{
        AdapterCapabilities, BuildTarget, CompatibilityCell, EvidenceStatus, ExecutionEnvironment,
        MANIFEST_SCHEMA_VERSION, TargetEvidence,
    };
    use waypoint_discovery::{
        IdentityAdapterEvidence, IdentityEvidence, IdentityStatus, InstallSource,
    };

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
            launch_options: Default::default(),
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

    fn sample_manifest(capabilities: AdapterCapabilities) -> CompatibilityManifest {
        CompatibilityManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            release_platforms: vec!["linux-x86_64".into()],
            build_targets: vec![BuildTarget {
                release_platform: "linux-x86_64".into(),
                runner: "ubuntu-26.04".into(),
                container_image: None,
                rust_target: "x86_64-unknown-linux-gnu".into(),
                host_target: "x86_64-unknown-linux-gnu".into(),
            }],
            cells: vec![CompatibilityCell {
                release_platform: "linux-x86_64".into(),
                game_id: "example-game".into(),
                game_build: "build-123".into(),
                os_version: "linux-test-image".into(),
                cpu: "x86_64".into(),
                runtime: "unity-mono".into(),
                loader: "native-adapter-1".into(),
                adapter_version: "1.0.0".into(),
                graphics_api: "vulkan".into(),
                launch_route: "steam-native".into(),
                menu_route: "vulkan-overlay-v1".into(),
                execution_environment: ExecutionEnvironment::Native,
                process_namespace: "host".into(),
                status: EvidenceStatus::RuntimeVerified,
                verified_on: "2026-12-15".into(),
                evidence_ref: "https://example.invalid/evidence/123".into(),
                capabilities,
            }],
        }
    }

    fn sample_target() -> TargetEvidence {
        TargetEvidence {
            release_platform: "linux-x86_64".into(),
            game_id: "example-game".into(),
            game_build: "build-123".into(),
            os_version: "linux-test-image".into(),
            cpu: "x86_64".into(),
            runtime: "unity-mono".into(),
            loader: "native-adapter-1".into(),
            execution_environment: ExecutionEnvironment::Native,
            process_namespace: Some("host".into()),
            adapter_version: "1.0.0".into(),
            graphics_api: "vulkan".into(),
            launch_route: "steam-native".into(),
            menu_route: "vulkan-overlay-v1".into(),
        }
    }

    #[test]
    fn partial_installation_metadata_fails_closed() {
        let manifest = sample_manifest(AdapterCapabilities {
            identity_verified: true,
            content_deployment: true,
            loader_orchestration: true,
            waypoint_payload_menu: true,
        });
        let game = GameInstallation {
            id: "validated".into(),
            game_id: Some("example-game".into()),
            display_name: "Example".into(),
            path: std::env::current_dir().unwrap(),
            source: InstallSource::steam(),
            provider_product_id: Some("42".into()),
            provider_build_id: Some("build-123".into()),
            identity_status: IdentityStatus::GameValidated,
            identity_evidence: vec![
                IdentityEvidence::ProviderProductId,
                IdentityEvidence::GameAdapterMatch,
            ],
            identity_adapter: Some(IdentityAdapterEvidence {
                adapter_id: "example-adapter".into(),
                adapter_version: "1.0.0".into(),
            }),
            launch_options: Default::default(),
        };
        let result = evaluate_installation_compatibility(&manifest, &game);
        assert_eq!(result, ("unsupported", false));
    }

    #[test]
    fn exact_target_evidence_requires_loader_and_payload_capabilities() {
        let target = sample_target();
        let tier_one_only = sample_manifest(AdapterCapabilities {
            identity_verified: true,
            content_deployment: true,
            loader_orchestration: true,
            waypoint_payload_menu: false,
        });
        let result = evaluate_target_compatibility(&tier_one_only, &target);
        assert_eq!(result, ("unsupported", false));

        let full_verified = sample_manifest(AdapterCapabilities {
            identity_verified: true,
            content_deployment: true,
            loader_orchestration: true,
            waypoint_payload_menu: true,
        });
        let result = evaluate_target_compatibility(&full_verified, &target);
        assert_eq!(result, ("runtime-verified", true));
    }
}
