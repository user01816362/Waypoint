use super::*;

pub(crate) fn artifact_checksum_status(artifact: &DownloadArtifact) -> &'static str {
    if artifact.sha256.is_some() {
        "declared"
    } else {
        "computed-on-download"
    }
}

pub(crate) fn catalog_install_plan_sha256(
    plan: &[CatalogInstallArtifact],
    profile: &Profile,
) -> Result<String, String> {
    let profile_entries = plan
        .iter()
        .map(|item| {
            (
                &item.release.package_id,
                profile.mods.get(&item.release.package_id),
            )
        })
        .collect();
    let reviewed = ReviewedCatalogInstallPlan {
        packages: plan,
        profile_entries,
    };
    let bytes =
        serde_json::to_vec(&reviewed).map_err(|_| "update plan cannot be encoded".to_owned())?;
    Ok(waypoint_packages::sha256_hex(&bytes))
}

pub(crate) fn catalog_install_plan_preview(
    plan: &[CatalogInstallArtifact],
    profile: &Profile,
) -> Value {
    let enabled = enabled_after_install(profile, plan);
    let packages = plan
        .iter()
        .map(|item| {
            let existing = profile.mods.get(&item.release.package_id);
            let action = match existing {
                Some(entry) if entry.version == item.release.version => "keep",
                Some(_) => "update",
                None => "add",
            };
            json!({
                "catalog_id": item.release.catalog_id,
                "package_id": item.release.package_id,
                "version": item.release.version,
                "dependencies": item.dependencies,
                "action": action,
                "previous_version": existing.map(|entry| entry.version.as_str()),
                "enabled": enabled.contains(&item.release.package_id),
                "artifact": {
                    "filename": item.artifact.filename,
                    "size_bytes": item.artifact.size_bytes,
                    "sha256": item.artifact.sha256,
                    "checksum_status": artifact_checksum_status(&item.artifact)
                }
            })
        })
        .collect::<Vec<_>>();
    Value::Array(packages)
}

fn enabled_after_install(
    profile: &Profile,
    plan: &[CatalogInstallArtifact],
) -> BTreeSet<PackageId> {
    // Follow the reviewed dependency graph once, including newly required packages.
    let planned = plan
        .iter()
        .map(|item| (&item.release.package_id, &item.dependencies))
        .collect::<BTreeMap<_, _>>();
    let mut pending = planned
        .keys()
        .copied()
        .filter(|id| profile.mods.get(*id).is_some_and(|entry| entry.enabled))
        .collect::<Vec<_>>();
    let mut enabled = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if enabled.insert(id.clone()) {
            if let Some(dependencies) = planned.get(id) {
                pending.extend(dependencies.iter());
            }
        }
    }
    enabled
}

pub(crate) fn apply_catalog_install_plan_to_profile(
    profile: &mut Profile,
    plan: &[CatalogInstallArtifact],
) -> Result<bool, String> {
    let enabled = enabled_after_install(profile, plan);
    let mut changed = false;
    for item in plan {
        let package_id = &item.release.package_id;
        let entry = ModEntry {
            version: item.release.version.clone(),
            enabled: enabled.contains(package_id),
            source: PackageSource::Catalog {
                catalog_id: item.release.catalog_id.clone(),
            },
            dependencies: item.dependencies.clone(),
            pinned_version: profile
                .mods
                .get(package_id)
                .and_then(|entry| entry.pinned_version.clone()),
            ignored_version: profile
                .mods
                .get(package_id)
                .and_then(|entry| entry.ignored_version.clone()),
        };
        if profile.mods.get(package_id) == Some(&entry) {
            continue;
        }
        profile
            .upsert_mod(package_id.clone(), entry)
            .map_err(|error| error.to_string())?;
        changed = true;
    }
    Ok(changed)
}

impl CatalogPackageDetailSnapshot {
    pub(crate) fn finish(mut self) -> Result<Value, String> {
        let releases = self
            .value
            .get_mut("package")
            .and_then(Value::as_object_mut)
            .and_then(|package| package.get_mut("releases"))
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "catalog package releases are unavailable".to_owned())?;
        if releases.len() != self.versions.len() {
            return Err("catalog package release versions are inconsistent".to_owned());
        }
        let resolver_versions = match &self.resolver {
            Ok(resolver) => resolver.latest_versions(
                &self.catalog_id,
                &self.package_id,
                MAX_CATALOG_RELEASE_PLAN_PREVIEWS,
            ),
            Err(_) => Vec::new(),
        };
        let preview_versions = if resolver_versions.is_empty() {
            self.fallback_preview_versions
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
        } else {
            resolver_versions.into_iter().collect::<BTreeSet<_>>()
        };

        for (release, version) in releases.iter_mut().zip(&self.versions) {
            let preview = if !preview_versions.contains(version) {
                json!({
                    "status": "not-evaluated",
                    "scope": "catalog-dependency-closure",
                    "error_code": "preview-limit"
                })
            } else {
                match &self.resolver {
                    Ok(resolver) => {
                        match resolver.resolve_package(&self.catalog_id, &self.package_id, version)
                        {
                            Ok(plan) => {
                                let packages = plan
                                    .packages
                                    .iter()
                                    .map(|package| {
                                        json!({
                                            "catalog_id": package.catalog_id.as_str(),
                                            "package_id": package.package_id.as_str(),
                                            "version": package.version.as_str(),
                                            "catalog_freshness": self.catalog_freshness
                                                .get(&package.catalog_id)
                                                .map(String::as_str)
                                                .unwrap_or("missing")
                                        })
                                    })
                                    .collect::<Vec<_>>();
                                json!({
                                    "status": "ready",
                                    "scope": "catalog-dependency-closure",
                                    "packages": packages
                                })
                            }
                            Err(error) => resolution_preview_error(&error),
                        }
                    }
                    Err(error) => resolution_preview_error(error),
                }
            };
            let object = release
                .as_object_mut()
                .ok_or_else(|| "catalog release could not be represented".to_owned())?;
            object.insert("resolution_preview".to_owned(), preview);
        }
        Ok(self.value)
    }
}

fn resolution_preview_error(error: &waypoint_catalogs::ResolutionError) -> Value {
    use waypoint_catalogs::ResolutionError;

    let mut value = json!({
        "status": "blocked",
        "scope": "catalog-dependency-closure"
    });
    let Some(object) = value.as_object_mut() else {
        return value;
    };
    match error {
        ResolutionError::InvalidCatalog(_) => {
            object.insert("error_code".to_owned(), json!("catalog-invalid"));
        }
        ResolutionError::RootCatalogUnavailable => {
            object.insert("error_code".to_owned(), json!("catalog-unavailable"));
        }
        ResolutionError::RootPackageNotFound => {
            object.insert("error_code".to_owned(), json!("package-not-found"));
        }
        ResolutionError::RootVersionNotFound => {
            object.insert("error_code".to_owned(), json!("version-not-found"));
        }
        ResolutionError::MissingDependency(package_id) => {
            object.insert("error_code".to_owned(), json!("dependency-missing"));
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::NoCompatibleRelease(package_id) => {
            object.insert(
                "error_code".to_owned(),
                json!("dependency-version-unavailable"),
            );
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::AmbiguousSource(package_id) => {
            object.insert(
                "error_code".to_owned(),
                json!("dependency-source-ambiguous"),
            );
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::Conflict {
            package_id,
            conflicting_package_id,
        } => {
            object.insert("error_code".to_owned(), json!("package-conflict"));
            object.insert("package_id".to_owned(), json!(package_id));
            object.insert(
                "conflicting_package_id".to_owned(),
                json!(conflicting_package_id),
            );
        }
        ResolutionError::DependencyCycle(package_id) => {
            object.insert("error_code".to_owned(), json!("dependency-cycle"));
            object.insert("package_id".to_owned(), json!(package_id));
        }
        ResolutionError::SearchLimitExceeded => {
            object.insert("error_code".to_owned(), json!("search-limit"));
        }
    }
    value
}

impl CatalogStore {
    pub(crate) fn package_detail_snapshot(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        now_unix_seconds: u64,
    ) -> Result<CatalogPackageDetailSnapshot, String> {
        let source = self.source(catalog_id)?.clone();
        let cached = self.manager.cached_catalog(catalog_id).ok_or_else(|| {
            "catalog has no cached index; refresh it before opening packages".to_owned()
        })?;
        let package = cached
            .index
            .packages
            .iter()
            .find(|package| &package.id == package_id)
            .ok_or_else(|| "package was not found in the selected catalog cache".to_owned())?;
        let releases = package
            .releases
            .iter()
            .map(|release| {
                let mut value = serde_json::to_value(release).map_err(|error| error.to_string())?;
                if let Some(artifacts) = value.get_mut("artifacts").and_then(Value::as_array_mut) {
                    for (artifact_value, artifact) in artifacts.iter_mut().zip(&release.artifacts) {
                        if let Some(object) = artifact_value.as_object_mut() {
                            object.insert(
                                "checksum_status".to_owned(),
                                json!(artifact_checksum_status(artifact)),
                            );
                        }
                    }
                }
                Ok(value)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let versions = package
            .releases
            .iter()
            .map(|release| release.version.clone())
            .collect();
        let fallback_preview_versions = waypoint_catalogs::latest_release_versions(
            &package.releases,
            MAX_CATALOG_RELEASE_PLAN_PREVIEWS,
        )
        .map_err(|error| error.to_string())?;
        let package_value = json!({
            "id": package.id,
            "name": package.name,
            "author": package.author,
            "description": package.description,
            "readme_url": package.readme_url,
            "categories": package.categories,
            "is_deprecated": package.is_deprecated,
            "downloads": package.downloads,
            "rating_score": package.rating_score,
            "icon_url": package.icon_url,
            "package_url": package.package_url,
            "releases": releases
        });
        let value = json!({
            "catalog_id": catalog_id,
            "catalog_name": source.name,
            "origin": source.origin,
            "format": source.format,
            "freshness": self.display_freshness(catalog_id, cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS)),
            "package": package_value
        });
        let resolver = self.manager.resolution_snapshot();
        let catalog_freshness = self
            .manager
            .sources()
            .filter_map(|source| {
                self.manager.cached_catalog(&source.id).map(|cached| {
                    (
                        source.id.clone(),
                        self.display_freshness(
                            &source.id,
                            cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                        )
                        .to_owned(),
                    )
                })
            })
            .collect();
        Ok(CatalogPackageDetailSnapshot {
            value,
            resolver,
            catalog_id: catalog_id.clone(),
            package_id: package_id.clone(),
            versions,
            fallback_preview_versions,
            catalog_freshness,
        })
    }

    pub(crate) fn install_artifact_plan(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        version: &Version,
        profile: &Profile,
    ) -> Result<Vec<CatalogInstallArtifact>, String> {
        let resolver = self
            .manager
            .resolution_snapshot()
            .map_err(|error| error.to_string())?;
        self.install_artifact_plan_from_snapshot(
            catalog_id, package_id, version, profile, &resolver,
        )
    }

    pub(crate) fn install_artifact_plan_from_snapshot(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        version: &Version,
        profile: &Profile,
        resolver: &waypoint_catalogs::ResolutionSnapshot,
    ) -> Result<Vec<CatalogInstallArtifact>, String> {
        let (operating_system, architecture) = current_catalog_target()
            .ok_or_else(|| "this Waypoint build has no catalog artifact target".to_owned())?;
        let plan = resolver
            .resolve_package_for_target(
                catalog_id,
                package_id,
                version,
                operating_system,
                architecture,
            )
            .map_err(|error| error.to_string())?;
        let planned_ids = plan
            .packages
            .iter()
            .map(|release| release.package_id.clone())
            .collect::<BTreeSet<_>>();
        let mut artifacts = Vec::with_capacity(plan.packages.len());

        for planned in plan.packages {
            let cached = self
                .manager
                .cached_catalog(&planned.catalog_id)
                .ok_or_else(|| {
                    format!("catalog {} has no cached package data", planned.catalog_id)
                })?;
            let release = cached
                .index
                .packages
                .iter()
                .find(|package| package.id == planned.package_id)
                .and_then(|package| {
                    package
                        .releases
                        .iter()
                        .find(|release| release.version == planned.version)
                })
                .ok_or_else(|| {
                    format!(
                        "package {} version {} is no longer available in its catalog cache",
                        planned.package_id,
                        planned.version.as_str()
                    )
                })?;
            let artifact = release
                .select_artifact(operating_system, architecture)
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "package {} version {} has no artifact for this operating system and CPU",
                        planned.package_id,
                        planned.version.as_str()
                    )
                })?;
            if cached.index.format == CatalogFormat::WaypointV1 && artifact.sha256.is_none() {
                return Err(format!(
                    "package {} version {} is missing its declared SHA-256 checksum",
                    planned.package_id,
                    planned.version.as_str()
                ));
            }

            if let Some(existing) = profile.mods.get(&planned.package_id) {
                if !matches!(&existing.source, PackageSource::Catalog { catalog_id } if catalog_id == &planned.catalog_id)
                {
                    return Err(format!(
                        "package {} already belongs to another source in this profile",
                        planned.package_id
                    ));
                }
                if let Some(pinned) = &existing.pinned_version {
                    if pinned != &planned.version {
                        return Err(format!(
                            "package {} is pinned to version {}; clear its pin before selecting another version",
                            planned.package_id,
                            pinned.as_str()
                        ));
                    }
                }
                if existing.ignored_version.as_ref() == Some(&planned.version) {
                    return Err(format!(
                        "package {} version {} is ignored in this profile",
                        planned.package_id,
                        planned.version.as_str()
                    ));
                }
            }

            for conflict in &release.conflicts {
                if profile.mods.contains_key(conflict) && !planned_ids.contains(conflict) {
                    return Err(format!(
                        "package {} conflicts with package {} already present in this profile",
                        planned.package_id, conflict
                    ));
                }
            }

            artifacts.push(CatalogInstallArtifact {
                release: planned,
                artifact,
                dependencies: release
                    .dependencies
                    .iter()
                    .map(|dependency| dependency.package_id.clone())
                    .collect(),
            });
        }

        for (existing_id, existing) in &profile.mods {
            if planned_ids.contains(existing_id) {
                continue;
            }
            let PackageSource::Catalog { catalog_id } = &existing.source else {
                continue;
            };
            let Some(cached) = self.manager.cached_catalog(catalog_id) else {
                continue;
            };
            let existing_release = cached
                .index
                .packages
                .iter()
                .find(|package| package.id == *existing_id)
                .and_then(|package| {
                    package
                        .releases
                        .iter()
                        .find(|release| release.version == existing.version)
                });
            if let Some(existing_release) = existing_release {
                if let Some(conflict) = artifacts.iter().find(|artifact| {
                    existing_release
                        .conflicts
                        .contains(&artifact.release.package_id)
                }) {
                    return Err(format!(
                        "package {} conflicts with package {} already present in this profile",
                        conflict.release.package_id, existing_id
                    ));
                }
            }
        }

        Ok(artifacts)
    }
}
