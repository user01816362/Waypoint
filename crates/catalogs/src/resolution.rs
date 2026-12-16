//! Bounded, read-only dependency planning for cached catalog releases.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use semver::{Version as SemanticVersion, VersionReq};
use serde::Serialize;
use waypoint_domain::{CatalogId, PackageId, Version};

use crate::{
    CatalogError, CatalogIndex, PackageDependency, TargetArchitecture, TargetOperatingSystem,
};

const MAX_PLAN_PACKAGES: usize = 256;
const MAX_SEARCH_STATES: usize = 4_096;
const MAX_SNAPSHOT_RELEASES: usize = 100_000;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlannedRelease {
    pub catalog_id: CatalogId,
    pub package_id: PackageId,
    pub version: Version,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ResolutionPlan {
    pub root_catalog_id: CatalogId,
    pub root_package_id: PackageId,
    pub root_version: Version,
    /// Dependency-first acquisition order, including the selected root release.
    pub packages: Vec<PlannedRelease>,
}

#[derive(Debug)]
pub enum ResolutionError {
    InvalidCatalog(CatalogError),
    RootCatalogUnavailable,
    RootPackageNotFound,
    RootVersionNotFound,
    MissingDependency(PackageId),
    NoCompatibleRelease(PackageId),
    AmbiguousSource(PackageId),
    Conflict {
        package_id: PackageId,
        conflicting_package_id: PackageId,
    },
    DependencyCycle(PackageId),
    SearchLimitExceeded,
}

impl std::fmt::Display for ResolutionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCatalog(error) => write!(formatter, "catalog cannot be resolved: {error}"),
            Self::RootCatalogUnavailable => {
                formatter.write_str("selected catalog is missing or disabled")
            }
            Self::RootPackageNotFound => {
                formatter.write_str("selected package is no longer in the catalog cache")
            }
            Self::RootVersionNotFound => {
                formatter.write_str("selected package version is no longer in the catalog cache")
            }
            Self::MissingDependency(id) => write!(
                formatter,
                "required package {id} is missing from enabled catalog caches"
            ),
            Self::NoCompatibleRelease(id) => write!(
                formatter,
                "no release of package {id} satisfies all dependency version requirements"
            ),
            Self::AmbiguousSource(id) => write!(
                formatter,
                "package {id} has compatible releases in multiple catalogs; choose a source explicitly"
            ),
            Self::Conflict {
                package_id,
                conflicting_package_id,
            } => write!(
                formatter,
                "package {package_id} conflicts with {conflicting_package_id}"
            ),
            Self::DependencyCycle(id) => write!(
                formatter,
                "dependency graph contains a cycle at package {id}"
            ),
            Self::SearchLimitExceeded => {
                formatter.write_str("dependency resolution exceeded its safety limit")
            }
        }
    }
}

impl std::error::Error for ResolutionError {}

#[derive(Clone)]
struct SnapshotRelease {
    catalog_id: CatalogId,
    version: Version,
    semantic_version: SemanticVersion,
    dependencies: Vec<PackageDependency>,
    conflicts: Vec<PackageId>,
    artifact_targets: Vec<(TargetOperatingSystem, TargetArchitecture)>,
}

impl SnapshotRelease {
    fn supports_target(&self, target: Option<(TargetOperatingSystem, TargetArchitecture)>) -> bool {
        target.is_none_or(|(operating_system, architecture)| {
            self.artifact_targets
                .iter()
                .any(|(artifact_os, artifact_arch)| {
                    artifact_os.matches_os(operating_system)
                        && artifact_arch.matches_arch(architecture)
                })
        })
    }
}

/// Compact, owned catalog metadata used to resolve plans after releasing the
/// manager-state lock. It excludes descriptions, artifacts, and release notes.
#[derive(Clone, Default)]
pub struct ResolutionSnapshot {
    enabled_catalogs: BTreeSet<CatalogId>,
    candidates: BTreeMap<PackageId, Vec<SnapshotRelease>>,
}

#[derive(Clone, Default)]
struct SearchState<'a> {
    selected: BTreeMap<PackageId, &'a SnapshotRelease>,
    requirements: BTreeMap<PackageId, Vec<VersionReq>>,
    pending: BTreeSet<PackageId>,
}

#[cfg(test)]
/// Resolve a chosen release against all supplied enabled catalog indexes.
/// The function does not download packages or inspect profile conflicts; it
/// returns only the release closure and conflicts inside that closure.
fn resolve_package(
    catalogs: &[&CatalogIndex],
    root_catalog_id: &CatalogId,
    root_package_id: &PackageId,
    root_version: &Version,
) -> Result<ResolutionPlan, ResolutionError> {
    ResolutionSnapshot::from_catalogs(catalogs)?.resolve_package(
        root_catalog_id,
        root_package_id,
        root_version,
    )
}

impl ResolutionSnapshot {
    /// Copy only the metadata needed for dependency planning from validated
    /// indexes so callers can resolve without holding their store lock.
    pub fn from_catalogs(catalogs: &[&CatalogIndex]) -> Result<Self, ResolutionError> {
        Self::build(catalogs, true)
    }

    pub(super) fn from_validated_catalogs(
        catalogs: &[&CatalogIndex],
    ) -> Result<Self, ResolutionError> {
        Self::build(catalogs, false)
    }

    fn build(catalogs: &[&CatalogIndex], validate: bool) -> Result<Self, ResolutionError> {
        let mut snapshot = Self::default();
        let mut release_count = 0usize;
        for catalog in catalogs {
            if validate {
                catalog
                    .validate()
                    .map_err(ResolutionError::InvalidCatalog)?;
            }
            snapshot.enabled_catalogs.insert(catalog.catalog_id.clone());
            for package in &catalog.packages {
                for release in &package.releases {
                    release_count = release_count.saturating_add(1);
                    if release_count > MAX_SNAPSHOT_RELEASES {
                        return Err(ResolutionError::SearchLimitExceeded);
                    }
                    let semantic_version = SemanticVersion::parse(release.version.as_str())
                        .map_err(|_| ResolutionError::NoCompatibleRelease(package.id.clone()))?;
                    snapshot
                        .candidates
                        .entry(package.id.clone())
                        .or_default()
                        .push(SnapshotRelease {
                            catalog_id: catalog.catalog_id.clone(),
                            version: release.version.clone(),
                            semantic_version,
                            dependencies: release.dependencies.clone(),
                            conflicts: release.conflicts.clone(),
                            artifact_targets: release
                                .artifacts
                                .iter()
                                .map(|artifact| (artifact.operating_system, artifact.architecture))
                                .collect(),
                        });
                }
            }
        }
        Ok(snapshot)
    }

    pub fn resolve_package(
        &self,
        root_catalog_id: &CatalogId,
        root_package_id: &PackageId,
        root_version: &Version,
    ) -> Result<ResolutionPlan, ResolutionError> {
        self.resolve_package_internal(root_catalog_id, root_package_id, root_version, None)
    }

    /// Resolve a release closure while requiring every planned dependency
    /// release to publish an artifact for `(operating_system, architecture)`.
    pub fn resolve_package_for_target(
        &self,
        root_catalog_id: &CatalogId,
        root_package_id: &PackageId,
        root_version: &Version,
        operating_system: TargetOperatingSystem,
        architecture: TargetArchitecture,
    ) -> Result<ResolutionPlan, ResolutionError> {
        self.resolve_package_internal(
            root_catalog_id,
            root_package_id,
            root_version,
            Some((operating_system, architecture)),
        )
    }

    fn resolve_package_internal(
        &self,
        root_catalog_id: &CatalogId,
        root_package_id: &PackageId,
        root_version: &Version,
        target: Option<(TargetOperatingSystem, TargetArchitecture)>,
    ) -> Result<ResolutionPlan, ResolutionError> {
        if !self.enabled_catalogs.contains(root_catalog_id) {
            return Err(ResolutionError::RootCatalogUnavailable);
        }
        let package_candidates = self
            .candidates
            .get(root_package_id)
            .ok_or(ResolutionError::RootPackageNotFound)?;
        if !package_candidates
            .iter()
            .any(|candidate| candidate.catalog_id == *root_catalog_id)
        {
            return Err(ResolutionError::RootPackageNotFound);
        }
        let root_candidate = package_candidates
            .iter()
            .find(|candidate| {
                candidate.catalog_id == *root_catalog_id && candidate.version == *root_version
            })
            .ok_or(ResolutionError::RootVersionNotFound)?;
        if !root_candidate.supports_target(target) {
            return Err(ResolutionError::NoCompatibleRelease(
                root_package_id.clone(),
            ));
        }

        let mut state = SearchState::default();
        state
            .selected
            .insert(root_package_id.clone(), root_candidate);
        add_requirements(&mut state, root_package_id, root_candidate)?;
        let mut visited_states = 0;
        let state = solve(
            &self.candidates,
            root_catalog_id,
            state,
            &mut visited_states,
            target,
        )?;
        let order = dependency_order(&state.selected)?;
        let packages = order
            .into_iter()
            .map(|package_id| {
                let candidate = state
                    .selected
                    .get(&package_id)
                    .expect("dependency order contains selected releases");
                PlannedRelease {
                    catalog_id: candidate.catalog_id.clone(),
                    package_id,
                    version: candidate.version.clone(),
                }
            })
            .collect();

        Ok(ResolutionPlan {
            root_catalog_id: root_catalog_id.clone(),
            root_package_id: root_package_id.clone(),
            root_version: root_version.clone(),
            packages,
        })
    }

    /// Return the newest cached releases for a selected source, ordered by
    /// semantic version precedence, for bounded detail previews.
    pub fn latest_versions(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        limit: usize,
    ) -> Vec<Version> {
        let Some(candidates) = self.candidates.get(package_id) else {
            return Vec::new();
        };
        let mut releases = candidates
            .iter()
            .filter(|candidate| candidate.catalog_id == *catalog_id)
            .collect::<Vec<_>>();
        releases.sort_by(|left, right| {
            SemanticVersion::cmp_precedence(&right.semantic_version, &left.semantic_version)
                .then_with(|| right.version.cmp(&left.version))
        });
        releases
            .into_iter()
            .take(limit)
            .map(|candidate| candidate.version.clone())
            .collect()
    }
}

fn add_requirements<'a>(
    state: &mut SearchState<'a>,
    package_id: &PackageId,
    release: &SnapshotRelease,
) -> Result<(), ResolutionError> {
    for dependency in &release.dependencies {
        let requirement = VersionReq::parse(&dependency.version_requirement)
            .map_err(|_| ResolutionError::NoCompatibleRelease(dependency.package_id.clone()))?;
        state
            .requirements
            .entry(dependency.package_id.clone())
            .or_default()
            .push(requirement);
        if dependency.package_id != *package_id
            && !state.selected.contains_key(&dependency.package_id)
        {
            state.pending.insert(dependency.package_id.clone());
        }
    }
    Ok(())
}

fn solve<'a>(
    candidates: &'a BTreeMap<PackageId, Vec<SnapshotRelease>>,
    root_catalog_id: &CatalogId,
    mut state: SearchState<'a>,
    visited_states: &mut usize,
    target: Option<(TargetOperatingSystem, TargetArchitecture)>,
) -> Result<SearchState<'a>, ResolutionError> {
    *visited_states = (*visited_states).saturating_add(1);
    if *visited_states > MAX_SEARCH_STATES || state.selected.len() > MAX_PLAN_PACKAGES {
        return Err(ResolutionError::SearchLimitExceeded);
    }
    let Some(package_id) = state.pending.iter().next().cloned() else {
        // Validate the selected graph here so a cyclic highest-version choice
        // can backtrack to another compatible release instead of blocking the
        // entire plan after search has already committed to it.
        dependency_order(&state.selected)?;
        return Ok(state);
    };
    state.pending.remove(&package_id);

    if let Some(selected) = state.selected.get(&package_id) {
        if requirements_match(
            state.requirements.get(&package_id),
            &selected.semantic_version,
        ) && selected.supports_target(target)
        {
            return solve(candidates, root_catalog_id, state, visited_states, target);
        }
        return Err(ResolutionError::NoCompatibleRelease(package_id));
    }

    let package_candidates = candidates
        .get(&package_id)
        .ok_or_else(|| ResolutionError::MissingDependency(package_id.clone()))?;
    let requirements = state.requirements.get(&package_id);
    let mut compatible = package_candidates.iter().collect::<Vec<_>>();
    compatible.retain(|candidate| {
        requirements_match(requirements, &candidate.semantic_version)
            && candidate.supports_target(target)
    });
    if compatible.is_empty() {
        return Err(ResolutionError::NoCompatibleRelease(package_id));
    }
    let sources = compatible
        .iter()
        .map(|candidate| &candidate.catalog_id)
        .collect::<BTreeSet<_>>();
    if sources.len() > 1 {
        if sources.contains(root_catalog_id) {
            compatible.retain(|candidate| candidate.catalog_id == *root_catalog_id);
        } else {
            return Err(ResolutionError::AmbiguousSource(package_id));
        }
    }
    compatible.sort_by(|left, right| {
        SemanticVersion::cmp_precedence(&right.semantic_version, &left.semantic_version)
            .then_with(|| right.version.cmp(&left.version))
    });

    let mut last_error = None;
    for candidate in compatible {
        if let Some(conflict) = selected_conflict(&package_id, candidate, &state.selected) {
            last_error = Some(conflict);
            continue;
        }
        let mut branch = state.clone();
        branch.selected.insert(package_id.clone(), candidate);
        if let Err(error) = add_requirements(&mut branch, &package_id, candidate) {
            last_error = Some(error);
            continue;
        }
        let incompatible_selected_dependency =
            branch
                .requirements
                .iter()
                .find_map(|(dependency_id, requirements)| {
                    let selected = branch.selected.get(dependency_id)?;
                    (!requirements_match(Some(requirements), &selected.semantic_version))
                        .then(|| dependency_id.clone())
                });
        if let Some(dependency_id) = incompatible_selected_dependency {
            last_error = Some(ResolutionError::NoCompatibleRelease(dependency_id));
            continue;
        }
        match solve(candidates, root_catalog_id, branch, visited_states, target) {
            Ok(solution) => return Ok(solution),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or(ResolutionError::NoCompatibleRelease(package_id)))
}

fn requirements_match(requirements: Option<&Vec<VersionReq>>, version: &SemanticVersion) -> bool {
    requirements.is_none_or(|requirements| {
        requirements
            .iter()
            .all(|requirement| requirement.matches(version))
    })
}

fn selected_conflict(
    package_id: &PackageId,
    candidate: &SnapshotRelease,
    selected: &BTreeMap<PackageId, &SnapshotRelease>,
) -> Option<ResolutionError> {
    for (selected_id, selected_candidate) in selected {
        if candidate.conflicts.contains(selected_id)
            || selected_candidate.conflicts.contains(package_id)
        {
            return Some(ResolutionError::Conflict {
                package_id: package_id.clone(),
                conflicting_package_id: selected_id.clone(),
            });
        }
    }
    None
}

fn dependency_order(
    selected: &BTreeMap<PackageId, &SnapshotRelease>,
) -> Result<Vec<PackageId>, ResolutionError> {
    fn visit(
        package_id: &PackageId,
        selected: &BTreeMap<PackageId, &SnapshotRelease>,
        visiting: &mut HashSet<PackageId>,
        visited: &mut HashSet<PackageId>,
        order: &mut Vec<PackageId>,
    ) -> Result<(), ResolutionError> {
        if visited.contains(package_id) {
            return Ok(());
        }
        if !visiting.insert(package_id.clone()) {
            return Err(ResolutionError::DependencyCycle(package_id.clone()));
        }
        let candidate = selected
            .get(package_id)
            .ok_or_else(|| ResolutionError::MissingDependency(package_id.clone()))?;
        for dependency in &candidate.dependencies {
            if selected.contains_key(&dependency.package_id) {
                visit(&dependency.package_id, selected, visiting, visited, order)?;
            }
        }
        visiting.remove(package_id);
        visited.insert(package_id.clone());
        order.push(package_id.clone());
        Ok(())
    }

    let mut order = Vec::with_capacity(selected.len());
    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    for package_id in selected.keys() {
        visit(
            package_id,
            selected,
            &mut visiting,
            &mut visited,
            &mut order,
        )?;
    }
    Ok(order)
}

#[cfg(test)]
mod tests {
    use waypoint_domain::{CatalogId, GameId, PackageId, Version};

    use crate::{
        CatalogIndex, DownloadArtifact, PackageDependency, PackageListing, PackageRelease,
        TargetArchitecture, TargetOperatingSystem,
    };

    use super::{ResolutionError, ResolutionSnapshot, resolve_package};

    fn package_id(value: &str) -> PackageId {
        PackageId::new(value).expect("valid package ID")
    }

    fn release(
        version: &str,
        dependencies: Vec<PackageDependency>,
        conflicts: Vec<PackageId>,
    ) -> PackageRelease {
        PackageRelease {
            version: Version::new(version).expect("valid version"),
            release_notes: String::new(),
            dependencies,
            conflicts,
            targets: vec![crate::GameTarget {
                game_id: GameId::new("sample-game").expect("valid game ID"),
                game_builds: vec!["1.0".to_owned()],
                runtimes: vec!["test-runtime".to_owned()],
                operating_system: TargetOperatingSystem::Linux,
                architecture: TargetArchitecture::X86_64,
            }],
            artifacts: vec![DownloadArtifact {
                filename: format!("{version}.zip"),
                download_url: "https://packages.example.invalid/mod.zip".to_owned(),
                size_bytes: 1,
                sha256: Some("a".repeat(64)),
                operating_system: TargetOperatingSystem::Linux,
                architecture: TargetArchitecture::X86_64,
            }],
        }
    }

    fn listing(id: &str, releases: Vec<PackageRelease>) -> PackageListing {
        PackageListing {
            id: package_id(id),
            name: id.to_owned(),
            author: "Waypoint tests".to_owned(),
            description: "Resolver fixture".to_owned(),
            readme_url: None,
            categories: Vec::new(),
            is_deprecated: false,
            downloads: None,
            rating_score: None,
            icon_url: None,
            package_url: None,
            releases,
        }
    }

    fn index(catalog_id: &str, packages: Vec<PackageListing>) -> CatalogIndex {
        CatalogIndex {
            schema_version: crate::CATALOG_SCHEMA_VERSION,
            format: crate::CatalogFormat::WaypointV1,
            catalog_id: CatalogId::new(catalog_id).expect("valid catalog ID"),
            generated_at_unix_seconds: 1,
            packages,
        }
    }

    #[test]
    fn selects_highest_compatible_release_and_dependency_first_order() {
        let catalog = index(
            "main",
            vec![
                listing(
                    "library",
                    vec![
                        release("1.0.0", Vec::new(), Vec::new()),
                        release("1.4.0", Vec::new(), Vec::new()),
                        release("2.0.0", Vec::new(), Vec::new()),
                    ],
                ),
                listing(
                    "root-mod",
                    vec![release(
                        "1.0.0",
                        vec![PackageDependency {
                            package_id: package_id("library"),
                            version_requirement: ">=1.0.0, <2.0.0".to_owned(),
                        }],
                        Vec::new(),
                    )],
                ),
            ],
        );

        let plan = resolve_package(
            &[&catalog],
            &catalog.catalog_id,
            &package_id("root-mod"),
            &Version::new("1.0.0").expect("valid version"),
        )
        .expect("dependency plan");

        assert_eq!(plan.packages.len(), 2);
        assert_eq!(plan.packages[0].package_id, package_id("library"));
        assert_eq!(plan.packages[0].version.as_str(), "1.4.0");
        assert_eq!(plan.packages[1].package_id, package_id("root-mod"));
    }

    #[test]
    fn preview_version_limit_uses_semantic_version_order_not_catalog_order() {
        let catalog = index(
            "main",
            vec![listing(
                "sample-mod",
                vec![
                    release("1.0.0", Vec::new(), Vec::new()),
                    release("10.0.0", Vec::new(), Vec::new()),
                    release("2.0.0", Vec::new(), Vec::new()),
                ],
            )],
        );
        let snapshot = ResolutionSnapshot::from_catalogs(&[&catalog]).expect("valid snapshot");

        let versions = snapshot.latest_versions(&catalog.catalog_id, &package_id("sample-mod"), 2);

        assert_eq!(versions[0].as_str(), "10.0.0");
        assert_eq!(versions[1].as_str(), "2.0.0");
    }

    #[test]
    fn rejects_conflicts_within_the_resolved_dependency_set() {
        let catalog = index(
            "main",
            vec![
                listing(
                    "library",
                    vec![release("1.0.0", Vec::new(), vec![package_id("root-mod")])],
                ),
                listing(
                    "root-mod",
                    vec![release(
                        "1.0.0",
                        vec![PackageDependency {
                            package_id: package_id("library"),
                            version_requirement: "^1.0.0".to_owned(),
                        }],
                        Vec::new(),
                    )],
                ),
            ],
        );

        assert!(matches!(
            resolve_package(
                &[&catalog],
                &catalog.catalog_id,
                &package_id("root-mod"),
                &Version::new("1.0.0").expect("valid version")
            ),
            Err(ResolutionError::Conflict { .. })
        ));
    }

    #[test]
    fn retries_a_lower_release_when_the_highest_choice_cycles() {
        let catalog = index(
            "main",
            vec![
                listing(
                    "library",
                    vec![
                        release(
                            "2.0.0",
                            vec![PackageDependency {
                                package_id: package_id("bridge"),
                                version_requirement: "^1.0.0".to_owned(),
                            }],
                            Vec::new(),
                        ),
                        release("1.0.0", Vec::new(), Vec::new()),
                    ],
                ),
                listing(
                    "bridge",
                    vec![release(
                        "1.0.0",
                        vec![PackageDependency {
                            package_id: package_id("library"),
                            version_requirement: "^2.0.0".to_owned(),
                        }],
                        Vec::new(),
                    )],
                ),
                listing(
                    "root-mod",
                    vec![release(
                        "1.0.0",
                        vec![PackageDependency {
                            package_id: package_id("library"),
                            version_requirement: ">=1.0.0, <3.0.0".to_owned(),
                        }],
                        Vec::new(),
                    )],
                ),
            ],
        );

        let plan = resolve_package(
            &[&catalog],
            &catalog.catalog_id,
            &package_id("root-mod"),
            &Version::new("1.0.0").expect("valid version"),
        )
        .expect("resolver should try a compatible non-cyclic release");

        assert_eq!(plan.packages.len(), 2);
        assert_eq!(plan.packages[0].package_id, package_id("library"));
        assert_eq!(plan.packages[0].version.as_str(), "1.0.0");
        assert_eq!(plan.packages[1].package_id, package_id("root-mod"));
    }

    #[test]
    fn target_aware_resolution_selects_release_with_matching_platform_artifact() {
        let mut lib_v2_windows_only = release("2.0.0", Vec::new(), Vec::new());
        lib_v2_windows_only.artifacts[0].operating_system = TargetOperatingSystem::Windows;
        let lib_v1_linux = release("1.5.0", Vec::new(), Vec::new());

        let catalog = index(
            "main",
            vec![
                listing("library", vec![lib_v2_windows_only, lib_v1_linux]),
                listing(
                    "root-mod",
                    vec![release(
                        "1.0.0",
                        vec![PackageDependency {
                            package_id: package_id("library"),
                            version_requirement: ">=1.0.0".to_owned(),
                        }],
                        Vec::new(),
                    )],
                ),
            ],
        );
        let snapshot = ResolutionSnapshot::from_catalogs(&[&catalog]).expect("valid snapshot");
        let plan = snapshot
            .resolve_package_for_target(
                &catalog.catalog_id,
                &package_id("root-mod"),
                &Version::new("1.0.0").expect("valid version"),
                TargetOperatingSystem::Linux,
                TargetArchitecture::X86_64,
            )
            .expect("resolve for Linux x86_64");

        assert_eq!(plan.packages[0].package_id, package_id("library"));
        assert_eq!(plan.packages[0].version.as_str(), "1.5.0");
    }

    #[test]
    fn target_aware_resolution_accepts_any_wildcard_artifacts() {
        let mut universal_dep = release("1.0.0", Vec::new(), Vec::new());
        universal_dep.artifacts[0].operating_system = TargetOperatingSystem::Any;
        universal_dep.artifacts[0].architecture = TargetArchitecture::Any;

        let mut root_release = release(
            "1.0.0",
            vec![PackageDependency {
                package_id: package_id("library"),
                version_requirement: ">=1.0.0".to_owned(),
            }],
            Vec::new(),
        );
        root_release.artifacts[0].operating_system = TargetOperatingSystem::Any;
        root_release.artifacts[0].architecture = TargetArchitecture::Any;

        let catalog = index(
            "main",
            vec![
                listing("library", vec![universal_dep]),
                listing("root-mod", vec![root_release]),
            ],
        );
        let snapshot = ResolutionSnapshot::from_catalogs(&[&catalog]).expect("valid snapshot");
        let plan = snapshot
            .resolve_package_for_target(
                &catalog.catalog_id,
                &package_id("root-mod"),
                &Version::new("1.0.0").expect("valid version"),
                TargetOperatingSystem::MacOs,
                TargetArchitecture::Aarch64,
            )
            .expect("resolve Any artifacts for macOS aarch64");

        assert_eq!(plan.packages.len(), 2);
        assert_eq!(plan.packages[0].package_id, package_id("library"));
        assert_eq!(plan.packages[1].package_id, package_id("root-mod"));
    }

    #[test]
    fn prefers_root_catalog_when_multiple_communities_publish_same_dependency() {
        let lethal = index(
            "thunderstore-lethal-company",
            vec![
                listing(
                    "bepinex-bepinexpack",
                    vec![release("5.4.2100", Vec::new(), Vec::new())],
                ),
                listing(
                    "author-lc-mod",
                    vec![release(
                        "1.0.0",
                        vec![PackageDependency {
                            package_id: package_id("bepinex-bepinexpack"),
                            version_requirement: ">=5.4.2100".to_owned(),
                        }],
                        Vec::new(),
                    )],
                ),
            ],
        );
        let valheim = index(
            "thunderstore-valheim",
            vec![listing(
                "bepinex-bepinexpack",
                vec![release("5.4.2200", Vec::new(), Vec::new())],
            )],
        );

        let plan = resolve_package(
            &[&lethal, &valheim],
            &lethal.catalog_id,
            &package_id("author-lc-mod"),
            &Version::new("1.0.0").expect("valid version"),
        )
        .expect("resolve shared dependency from root community catalog");

        assert_eq!(plan.packages.len(), 2);
        assert_eq!(
            plan.packages[0].package_id,
            package_id("bepinex-bepinexpack")
        );
        assert_eq!(plan.packages[0].catalog_id, lethal.catalog_id);
        assert_eq!(plan.packages[0].version.as_str(), "5.4.2100");
        assert_eq!(plan.packages[1].package_id, package_id("author-lc-mod"));
    }

    #[test]
    fn rejects_ambiguous_dependency_absent_from_root_catalog() {
        let root_cat = index(
            "root-catalog",
            vec![listing(
                "root-mod",
                vec![release(
                    "1.0.0",
                    vec![PackageDependency {
                        package_id: package_id("shared-lib"),
                        version_requirement: ">=1.0.0".to_owned(),
                    }],
                    Vec::new(),
                )],
            )],
        );
        let mirror_a = index(
            "mirror-a",
            vec![listing(
                "shared-lib",
                vec![release("1.0.0", Vec::new(), Vec::new())],
            )],
        );
        let mirror_b = index(
            "mirror-b",
            vec![listing(
                "shared-lib",
                vec![release("1.0.0", Vec::new(), Vec::new())],
            )],
        );

        let result = resolve_package(
            &[&root_cat, &mirror_a, &mirror_b],
            &root_cat.catalog_id,
            &package_id("root-mod"),
            &Version::new("1.0.0").expect("valid version"),
        );
        assert!(matches!(
            result,
            Err(ResolutionError::AmbiguousSource(id)) if id == package_id("shared-lib")
        ));
    }
}
