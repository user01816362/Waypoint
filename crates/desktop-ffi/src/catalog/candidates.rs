use super::*;

impl CatalogStore {
    pub(crate) fn profile_mod_update_candidate(
        &self,
        context: UpdateContext<'_>,
        include_plan_details: bool,
        resolved_plan: &mut Option<Vec<CatalogInstallArtifact>>,
    ) -> Value {
        let UpdateContext {
            catalog_id,
            package_id,
            entry,
            profile,
            package,
            source_available,
            source_enabled,
            freshness,
            resolver,
        } = context;
        *resolved_plan = None;
        let base = |status: &str, freshness: &str| {
            json!({
                "catalog_id": catalog_id,
                "package_id": package_id,
                "current_version": entry.version,
                "status": status,
                "cache_freshness": freshness
            })
        };
        if !source_available {
            let mut value = base("metadata-unavailable", freshness);
            value["reason_code"] = json!("source-not-configured");
            return value;
        }
        if !source_enabled {
            let mut value = base("blocked", freshness);
            value["reason_code"] = json!("source-disabled");
            return value;
        }
        let Some(package) = package else {
            let mut value = base("metadata-unavailable", freshness);
            value["reason_code"] = json!("catalog-refresh-required");
            return value;
        };
        let Ok(installed_version) = SemverVersion::parse(entry.version.as_str()) else {
            let mut value = base("blocked", freshness);
            value["reason_code"] = json!("invalid-installed-version");
            return value;
        };

        let pinned_version = entry.pinned_version.as_ref();
        let selected_release = if let Some(pinned_version) = pinned_version {
            match SemverVersion::parse(pinned_version.as_str()) {
                Ok(pinned)
                    if SemverVersion::cmp_precedence(&pinned, &installed_version)
                        != std::cmp::Ordering::Greater =>
                {
                    let mut value = base("pinned", freshness);
                    value["pinned_version"] = json!(pinned_version.as_str());
                    value["reason"] = json!("This profile pins the installed package version.");
                    return value;
                }
                Ok(_) => {}
                Err(_) => {
                    let mut value = base("blocked", freshness);
                    value["pinned_version"] = json!(pinned_version.as_str());
                    value["reason_code"] = json!("invalid-pinned-version");
                    return value;
                }
            }
            package
                .releases
                .iter()
                .find(|release| &release.version == pinned_version)
        } else {
            package
                .releases
                .iter()
                .filter_map(|release| {
                    SemverVersion::parse(release.version.as_str())
                        .ok()
                        .filter(|version| {
                            SemverVersion::cmp_precedence(version, &installed_version)
                                == std::cmp::Ordering::Greater
                        })
                        .map(|version| (version, release))
                })
                .filter(|(_, release)| entry.ignored_version.as_ref() != Some(&release.version))
                .max_by(|left, right| {
                    SemverVersion::cmp_precedence(&left.0, &right.0)
                        .then_with(|| left.1.version.cmp(&right.1.version))
                })
                .map(|(_, release)| release)
        };

        let Some(release) = selected_release else {
            if let Some(pinned_version) = pinned_version {
                let mut value = base("blocked", freshness);
                value["pinned_version"] = json!(pinned_version.as_str());
                value["reason_code"] = json!("pinned-version-unavailable");
                return value;
            }
            let ignored_newer_version = package
                .releases
                .iter()
                .filter_map(|release| {
                    SemverVersion::parse(release.version.as_str())
                        .ok()
                        .filter(|version| {
                            SemverVersion::cmp_precedence(version, &installed_version)
                                == std::cmp::Ordering::Greater
                        })
                        .map(|version| (version, release))
                })
                .filter(|(_, release)| entry.ignored_version.as_ref() == Some(&release.version))
                .max_by(|left, right| {
                    SemverVersion::cmp_precedence(&left.0, &right.0)
                        .then_with(|| left.1.version.cmp(&right.1.version))
                })
                .map(|(_, release)| release);
            if let Some(ignored) = ignored_newer_version {
                let mut value = base("ignored", freshness);
                value["candidate_version"] = json!(ignored.version.as_str());
                value["ignored_version"] = json!(ignored.version.as_str());
                value["reason"] = json!("The newest package version is ignored in this profile.");
                return value;
            }
            return base("up-to-date", freshness);
        };

        let mut value = base("available", freshness);
        value["candidate_version"] = json!(release.version.as_str());
        if let Some(pinned_version) = pinned_version {
            value["pinned_version"] = json!(pinned_version.as_str());
        }
        if let Some(ignored_version) = &entry.ignored_version {
            value["ignored_version"] = json!(ignored_version.as_str());
        }
        let Some((operating_system, architecture)) = current_catalog_target() else {
            value["status"] = json!("blocked");
            value["reason_code"] = json!("platform-target-unavailable");
            return value;
        };
        let Some(artifact) = release.artifacts.iter().find(|artifact| {
            artifact.operating_system == operating_system && artifact.architecture == architecture
        }) else {
            value["status"] = json!("blocked");
            value["reason_code"] = json!("artifact-unavailable");
            return value;
        };
        value["artifact"] = json!({
            "filename": artifact.filename,
            "size_bytes": artifact.size_bytes,
            "sha256": artifact.sha256
        });
        let plan = resolver
            .as_ref()
            .map_err(|error| error.to_string())
            .and_then(|resolver| {
                self.install_artifact_plan_from_snapshot(
                    catalog_id,
                    package_id,
                    &release.version,
                    profile,
                    resolver,
                )
            });
        match plan {
            Ok(plan) => {
                value["dependency_count"] = json!(plan.len().saturating_sub(1));
                match catalog_install_plan_sha256(&plan, profile) {
                    Ok(plan_sha256) => {
                        value["plan_sha256"] = json!(plan_sha256);
                        if include_plan_details {
                            value["plan_packages"] = catalog_install_plan_preview(&plan, profile);
                        }
                        *resolved_plan = Some(plan);
                    }
                    Err(_) => {
                        value["status"] = json!("blocked");
                        value["reason_code"] = json!("dependency-plan-blocked");
                    }
                }
            }
            Err(_) => {
                value["status"] = json!("blocked");
                value["reason_code"] = json!("dependency-plan-blocked");
            }
        }
        value
    }

    pub(crate) fn profile_mod_update_candidates(
        &self,
        profile: &Profile,
        now_unix_seconds: u64,
    ) -> BTreeMap<PackageId, Value> {
        let mut requested_by_catalog = BTreeMap::<CatalogId, BTreeMap<PackageId, &ModEntry>>::new();
        for (package_id, entry) in &profile.mods {
            if let PackageSource::Catalog { catalog_id } = &entry.source {
                requested_by_catalog
                    .entry(catalog_id.clone())
                    .or_default()
                    .insert(package_id.clone(), entry);
            }
        }
        if requested_by_catalog.is_empty() {
            return BTreeMap::new();
        }

        let mut updates = BTreeMap::new();
        let resolver = self.manager.resolution_snapshot();
        for (catalog_id, requested) in requested_by_catalog {
            let source = self.source(&catalog_id).ok();
            let source_available = source.is_some();
            let source_enabled = source.is_some_and(|source| source.enabled);
            let cached = self.manager.cached_catalog(&catalog_id);
            let freshness = cached
                .map(|cached| {
                    self.display_freshness(
                        &catalog_id,
                        cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                    )
                })
                .unwrap_or("missing");
            let packages = cached.map(|cached| {
                cached
                    .index
                    .packages
                    .iter()
                    .filter(|package| requested.contains_key(&package.id))
                    .map(|package| (package.id.clone(), package))
                    .collect::<BTreeMap<_, _>>()
            });

            for (package_id, entry) in requested {
                let package = packages
                    .as_ref()
                    .and_then(|packages| packages.get(&package_id).copied());
                let mut resolved_plan = None;
                updates.insert(
                    package_id.clone(),
                    self.profile_mod_update_candidate(
                        UpdateContext {
                            catalog_id: &catalog_id,
                            package_id: &package_id,
                            entry,
                            profile,
                            package,
                            source_available,
                            source_enabled,
                            freshness,
                            resolver: &resolver,
                        },
                        false,
                        &mut resolved_plan,
                    ),
                );
            }
        }
        updates
    }
}
