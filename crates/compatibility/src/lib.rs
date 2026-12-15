//! Exact, fail-closed compatibility checks for game/runtime support cells.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::Read,
    path::Path,
};

use serde::{Deserialize, Serialize};

pub const MANIFEST_SCHEMA_VERSION: u32 = 1;
pub const MAX_MANIFEST_BYTES: u64 = 1_048_576;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompatibilityManifest {
    pub schema_version: u32,
    pub release_platforms: Vec<String>,
    pub build_targets: Vec<BuildTarget>,
    pub cells: Vec<CompatibilityCell>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildTarget {
    pub release_platform: String,
    pub runner: String,
    #[serde(default)]
    pub container_image: Option<String>,
    pub rust_target: String,
    pub host_target: String,
}

/// Capability tiers declared for an adapter/cell. All tiers default to false
/// (fail-closed) unless explicitly recorded alongside runtime evidence.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterCapabilities {
    #[serde(default)]
    pub identity_verified: bool,
    #[serde(default)]
    pub content_deployment: bool,
    #[serde(default)]
    pub loader_orchestration: bool,
    #[serde(default)]
    pub waypoint_payload_menu: bool,
}

impl AdapterCapabilities {
    pub fn is_empty(&self) -> bool {
        !self.identity_verified
            && !self.content_deployment
            && !self.loader_orchestration
            && !self.waypoint_payload_menu
    }
}

pub type CapabilityTiers = AdapterCapabilities;

#[derive(Eq, Hash, PartialEq)]
struct CellIdentityKey<'a> {
    release_platform: &'a str,
    game_id: &'a str,
    game_build: &'a str,
    os_version: &'a str,
    cpu: &'a str,
    runtime: &'a str,
    loader: &'a str,
    adapter_version: &'a str,
    graphics_api: &'a str,
    launch_route: &'a str,
    menu_route: &'a str,
    execution_environment: ExecutionEnvironment,
    process_namespace: &'a str,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompatibilityCell {
    pub release_platform: String,
    pub game_id: String,
    pub game_build: String,
    pub os_version: String,
    pub cpu: String,
    pub runtime: String,
    pub loader: String,
    pub adapter_version: String,
    pub graphics_api: String,
    pub launch_route: String,
    pub menu_route: String,
    pub execution_environment: ExecutionEnvironment,
    pub process_namespace: String,
    pub status: EvidenceStatus,
    pub verified_on: String,
    pub evidence_ref: String,
    #[serde(default, skip_serializing_if = "AdapterCapabilities::is_empty")]
    pub capabilities: AdapterCapabilities,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutionEnvironment {
    Native,
    Proton,
    Wine,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceStatus {
    SourceReviewed,
    BuildVerified,
    RuntimeVerified,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetEvidence {
    pub release_platform: String,
    pub game_id: String,
    pub game_build: String,
    pub os_version: String,
    pub cpu: String,
    pub runtime: String,
    pub loader: String,
    pub execution_environment: ExecutionEnvironment,
    pub process_namespace: Option<String>,
    pub adapter_version: String,
    pub graphics_api: String,
    pub launch_route: String,
    pub menu_route: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SupportDecision {
    Supported(Box<CompatibilityCell>),
    Unsupported { reasons: Vec<UnsupportedReason> },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UnsupportedReason {
    NoExactCell,
    EvidenceConflict,
    NotRuntimeVerified(EvidenceStatus),
}

#[derive(Debug)]
pub enum ManifestError {
    Io(std::io::Error),
    TooLarge { actual: u64, limit: u64 },
    Json(serde_json::Error),
    Invalid(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "cannot read compatibility manifest: {error}"),
            Self::TooLarge { actual, limit } => {
                write!(formatter, "manifest is {actual} bytes; maximum is {limit}")
            }
            Self::Json(error) => write!(formatter, "invalid compatibility manifest JSON: {error}"),
            Self::Invalid(reason) => write!(formatter, "invalid compatibility manifest: {reason}"),
        }
    }
}

impl std::error::Error for ManifestError {}

impl CompatibilityManifest {
    pub fn load(path: &Path) -> Result<Self, ManifestError> {
        let metadata = fs::symlink_metadata(path).map_err(ManifestError::Io)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(ManifestError::Invalid(
                "compatibility manifest path is not a regular file".into(),
            ));
        }
        if metadata.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                actual: metadata.len(),
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let file = File::open(path).map_err(ManifestError::Io)?;
        let opened = file.metadata().map_err(ManifestError::Io)?;
        if !opened.is_file() {
            return Err(ManifestError::Invalid(
                "compatibility manifest path is not a regular file".into(),
            ));
        }
        if opened.len() > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                actual: opened.len(),
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let mut bytes = Vec::with_capacity(usize::try_from(opened.len()).unwrap_or(0));
        file.take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(ManifestError::Io)?;
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                actual: bytes.len() as u64,
                limit: MAX_MANIFEST_BYTES,
            });
        }
        Self::from_json(&bytes)
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(ManifestError::TooLarge {
                actual: bytes.len() as u64,
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let manifest: Self = serde_json::from_slice(bytes).map_err(ManifestError::Json)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema_version != MANIFEST_SCHEMA_VERSION {
            return Err(ManifestError::Invalid(format!(
                "schema version {} is unsupported",
                self.schema_version
            )));
        }
        if self.release_platforms.is_empty() {
            return Err(ManifestError::Invalid(
                "release_platforms must contain at least one platform".into(),
            ));
        }
        let mut platforms: HashSet<&str> = HashSet::new();
        for platform in &self.release_platforms {
            if platform.trim().is_empty() || !platforms.insert(platform.as_str()) {
                return Err(ManifestError::Invalid(format!(
                    "release platform is empty or duplicated: {platform:?}"
                )));
            }
        }
        let mut target_platforms: HashSet<&str> = HashSet::new();
        for target in &self.build_targets {
            if !platforms.contains(target.release_platform.as_str())
                || target.runner.trim().is_empty()
                || target
                    .container_image
                    .as_ref()
                    .is_some_and(|image| image.trim().is_empty())
                || target.rust_target.trim().is_empty()
                || target.host_target.trim().is_empty()
                || !target_platforms.insert(target.release_platform.as_str())
            {
                return Err(ManifestError::Invalid(format!(
                    "invalid or duplicate build target for {}",
                    target.release_platform
                )));
            }
        }
        if target_platforms.len() != platforms.len() {
            return Err(ManifestError::Invalid(
                "every release platform must have exactly one declared build target".into(),
            ));
        }
        let mut cells = HashSet::new();
        for cell in &self.cells {
            if !platforms.contains(cell.release_platform.as_str()) {
                return Err(ManifestError::Invalid(format!(
                    "cell references undeclared release platform: {}",
                    cell.release_platform
                )));
            }
            let required = [
                ("game_id", cell.game_id.as_str()),
                ("game_build", cell.game_build.as_str()),
                ("os_version", cell.os_version.as_str()),
                ("cpu", cell.cpu.as_str()),
                ("runtime", cell.runtime.as_str()),
                ("loader", cell.loader.as_str()),
                ("adapter_version", cell.adapter_version.as_str()),
                ("graphics_api", cell.graphics_api.as_str()),
                ("launch_route", cell.launch_route.as_str()),
                ("menu_route", cell.menu_route.as_str()),
                ("verified_on", cell.verified_on.as_str()),
                ("evidence_ref", cell.evidence_ref.as_str()),
                ("process_namespace", cell.process_namespace.as_str()),
            ];
            for (field, value) in required {
                if value.trim().is_empty() {
                    return Err(ManifestError::Invalid(format!(
                        "cell has an empty required field: {field}"
                    )));
                }
            }
            let cell_key = CellIdentityKey {
                release_platform: cell.release_platform.as_str(),
                game_id: cell.game_id.as_str(),
                game_build: cell.game_build.as_str(),
                os_version: cell.os_version.as_str(),
                cpu: cell.cpu.as_str(),
                runtime: cell.runtime.as_str(),
                loader: cell.loader.as_str(),
                adapter_version: cell.adapter_version.as_str(),
                graphics_api: cell.graphics_api.as_str(),
                launch_route: cell.launch_route.as_str(),
                menu_route: cell.menu_route.as_str(),
                execution_environment: cell.execution_environment,
                process_namespace: cell.process_namespace.as_str(),
            };
            if !cells.insert(cell_key) {
                return Err(ManifestError::Invalid(format!(
                    "duplicate compatibility cell for {} / {} / {} / {} / {} / {}",
                    cell.game_id,
                    cell.game_build,
                    cell.release_platform,
                    cell.cpu,
                    cell.runtime,
                    cell.execution_environment.as_str()
                )));
            }
        }
        Ok(())
    }

    pub fn check(&self, target: &TargetEvidence) -> SupportDecision {
        let exact: Vec<&CompatibilityCell> = self
            .cells
            .iter()
            .filter(|cell| cell.matches_target(target))
            .collect();

        match exact.as_slice() {
            [cell] if cell.status == EvidenceStatus::RuntimeVerified => {
                SupportDecision::Supported(Box::new((*cell).clone()))
            }
            [cell] => SupportDecision::Unsupported {
                reasons: vec![UnsupportedReason::NotRuntimeVerified(cell.status)],
            },
            [] if self.cells.iter().any(|cell| {
                cell.game_id == target.game_id
                    && cell.release_platform == target.release_platform
                    && cell.os_version == target.os_version
            }) =>
            {
                SupportDecision::Unsupported {
                    reasons: vec![UnsupportedReason::EvidenceConflict],
                }
            }
            [] => SupportDecision::Unsupported {
                reasons: vec![UnsupportedReason::NoExactCell],
            },
            _ => SupportDecision::Unsupported {
                reasons: vec![UnsupportedReason::EvidenceConflict],
            },
        }
    }
}

impl CompatibilityCell {
    fn matches_target(&self, target: &TargetEvidence) -> bool {
        self.release_platform == target.release_platform
            && self.game_id == target.game_id
            && self.game_build == target.game_build
            && self.os_version == target.os_version
            && self.cpu == target.cpu
            && self.runtime == target.runtime
            && self.loader == target.loader
            && self.execution_environment == target.execution_environment
            && target.process_namespace.as_deref() == Some(self.process_namespace.as_str())
            && self.adapter_version == target.adapter_version
            && self.graphics_api == target.graphics_api
            && self.launch_route == target.launch_route
            && self.menu_route == target.menu_route
    }
}

impl ExecutionEnvironment {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Proton => "proton",
            Self::Wine => "wine",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
      "schema_version": 1,
      "release_platforms": ["linux-x86_64"],
      "build_targets": [{"release_platform":"linux-x86_64","runner":"ubuntu-26.04","container_image":"ubuntu:26.10@sha256:ed2128eae94f1dce83f9aafb8e1dc2e3f098b5ce733ed4a13ccaf94330e3e0a8","rust_target":"x86_64-unknown-linux-gnu","host_target":"x86_64-unknown-linux-gnu"}],
      "cells": [{
        "release_platform": "linux-x86_64",
        "game_id": "example-game",
        "game_build": "build-123",
        "os_version": "linux-test-image",
        "cpu": "x86_64",
        "runtime": "unity-mono",
        "loader": "native-adapter-1",
        "adapter_version": "1.0.0",
        "graphics_api": "vulkan",
        "launch_route": "steam-native",
        "menu_route": "vulkan-overlay-v1",
        "execution_environment": "native",
        "process_namespace": "host",
        "status": "runtime-verified",
        "verified_on": "2026-12-10",
        "evidence_ref": "https://example.invalid/evidence/123"
      }]
    }"#;

    fn target() -> TargetEvidence {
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
    fn supports_only_an_exact_runtime_verified_cell() {
        let manifest = CompatibilityManifest::from_json(MANIFEST.as_bytes()).unwrap();
        assert!(matches!(
            manifest.check(&target()),
            SupportDecision::Supported(_)
        ));
    }

    #[test]
    fn proton_is_not_treated_as_native_linux() {
        let manifest = CompatibilityManifest::from_json(MANIFEST.as_bytes()).unwrap();
        let mut evidence = target();
        evidence.execution_environment = ExecutionEnvironment::Proton;
        assert!(matches!(
            manifest.check(&evidence),
            SupportDecision::Unsupported { reasons }
                if reasons == vec![UnsupportedReason::EvidenceConflict]
        ));
    }

    #[test]
    fn unknown_game_stays_unsupported() {
        let manifest = CompatibilityManifest::from_json(MANIFEST.as_bytes()).unwrap();
        let mut evidence = target();
        evidence.game_id = "unlisted-game".into();
        assert!(matches!(
            manifest.check(&evidence),
            SupportDecision::Unsupported { reasons }
                if reasons == vec![UnsupportedReason::NoExactCell]
        ));
    }

    #[test]
    fn unknown_process_namespace_stays_unsupported() {
        let manifest = CompatibilityManifest::from_json(MANIFEST.as_bytes()).unwrap();
        let mut evidence = target();
        evidence.process_namespace = None;
        assert!(matches!(
            manifest.check(&evidence),
            SupportDecision::Unsupported { reasons }
                if reasons == vec![UnsupportedReason::EvidenceConflict]
        ));
    }

    #[test]
    fn source_review_does_not_enable_modded_launch() {
        let source_reviewed = MANIFEST.replace("runtime-verified", "source-reviewed");
        let manifest = CompatibilityManifest::from_json(source_reviewed.as_bytes()).unwrap();
        assert!(matches!(
            manifest.check(&target()),
            SupportDecision::Unsupported { reasons }
                if reasons == vec![UnsupportedReason::NotRuntimeVerified(EvidenceStatus::SourceReviewed)]
        ));
    }

    #[test]
    fn rejects_unknown_fields_and_duplicate_cells() {
        let unknown = MANIFEST.replace(
            "\"schema_version\": 1,",
            "\"schema_version\": 1, \"guess\": true,",
        );
        assert!(CompatibilityManifest::from_json(unknown.as_bytes()).is_err());
        let duplicate = MANIFEST.replace("]\n    }", ", {\"release_platform\":\"linux-x86_64\",\"game_id\":\"example-game\",\"game_build\":\"build-123\",\"os_version\":\"linux-test-image\",\"cpu\":\"x86_64\",\"runtime\":\"unity-mono\",\"loader\":\"native-adapter-1\",\"adapter_version\":\"1.0.0\",\"graphics_api\":\"vulkan\",\"launch_route\":\"steam-native\",\"menu_route\":\"vulkan-overlay-v1\",\"execution_environment\":\"native\",\"process_namespace\":\"host\",\"status\":\"runtime-verified\",\"verified_on\":\"2026-12-10\",\"evidence_ref\":\"evidence\"}]\n    }");
        assert!(CompatibilityManifest::from_json(duplicate.as_bytes()).is_err());
    }

    #[test]
    fn distinct_graphics_backends_coexist_and_other_platforms_report_no_exact_cell() {
        let multi_backend = MANIFEST.replace("]\n    }", ", {\"release_platform\":\"linux-x86_64\",\"game_id\":\"example-game\",\"game_build\":\"build-123\",\"os_version\":\"linux-test-image\",\"cpu\":\"x86_64\",\"runtime\":\"unity-mono\",\"loader\":\"native-adapter-1\",\"adapter_version\":\"1.0.0\",\"graphics_api\":\"opengl\",\"launch_route\":\"steam-native\",\"menu_route\":\"opengl-overlay-v1\",\"execution_environment\":\"native\",\"process_namespace\":\"host\",\"status\":\"runtime-verified\",\"verified_on\":\"2026-12-10\",\"evidence_ref\":\"evidence-gl\",\"capabilities\":{\"identity_verified\":true,\"content_deployment\":true}}]\n    }");
        let manifest = CompatibilityManifest::from_json(multi_backend.as_bytes()).unwrap();
        assert_eq!(manifest.cells.len(), 2);
        assert!(manifest.cells[1].capabilities.identity_verified);
        assert!(manifest.cells[1].capabilities.content_deployment);
        assert!(!manifest.cells[1].capabilities.waypoint_payload_menu);

        let mut other_platform = target();
        other_platform.release_platform = "macos-arm64".into();
        other_platform.os_version = "macos-27".into();
        assert!(matches!(
            manifest.check(&other_platform),
            SupportDecision::Unsupported { reasons }
                if reasons == vec![UnsupportedReason::NoExactCell]
        ));
    }
}
