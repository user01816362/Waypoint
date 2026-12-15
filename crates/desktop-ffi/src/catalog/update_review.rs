use super::*;

impl CatalogStore {
    pub(crate) fn preview_profile_mod_updates(
        &self,
        profile: &Profile,
        revision: u64,
        requests: Vec<ProfileModUpdateRequest>,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        if requests.is_empty() || requests.len() > MAX_PROFILE_MOD_UPDATE_PREVIEW_CANDIDATES {
            return Err(format!(
                "update review must contain between 1 and {MAX_PROFILE_MOD_UPDATE_PREVIEW_CANDIDATES} packages"
            ));
        }
        let mut requested_by_catalog = BTreeMap::<CatalogId, BTreeSet<PackageId>>::new();
        let mut requested_ids = BTreeSet::new();
        for request in &requests {
            if !requested_ids.insert(request.package_id.clone()) {
                return Err("update review contains a duplicate package".to_owned());
            }
            waypoint_domain::validate_sha256(&request.expected_plan_sha256)
                .map_err(|_| "update review plan checksum is invalid".to_owned())?;
            requested_by_catalog
                .entry(request.catalog_id.clone())
                .or_default()
                .insert(request.package_id.clone());
        }

        let resolver = self
            .manager
            .resolution_snapshot()
            .map_err(|error| error.to_string())?;
        let resolver: Result<
            waypoint_catalogs::ResolutionSnapshot,
            waypoint_catalogs::ResolutionError,
        > = Ok(resolver);
        let mut source_states = BTreeMap::new();
        let mut package_indexes = BTreeMap::new();
        for (catalog_id, requested_packages) in &requested_by_catalog {
            let source = self.source(catalog_id).ok();
            let source_available = source.is_some();
            let source_enabled = source.is_some_and(|source| source.enabled);
            let cached = self.manager.cached_catalog(catalog_id);
            let freshness = cached
                .map(|cached| {
                    self.display_freshness(
                        catalog_id,
                        cached.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                    )
                })
                .unwrap_or("missing")
                .to_owned();
            let packages = cached.map(|cached| {
                cached
                    .index
                    .packages
                    .iter()
                    .filter(|package| requested_packages.contains(&package.id))
                    .map(|package| (package.id.clone(), package))
                    .collect::<BTreeMap<_, _>>()
            });
            source_states.insert(
                catalog_id.clone(),
                (source_available, source_enabled, freshness),
            );
            package_indexes.insert(catalog_id.clone(), packages);
        }

        let mut simulated_profile = profile.clone();
        let mut simulated_updates = BTreeSet::new();
        let mut total_plan_packages = 0_usize;
        let mut total_dependency_edges = 0_usize;
        let mut previews = Vec::with_capacity(requests.len());
        for request in requests {
            let original_entry = profile.mods.get(&request.package_id).ok_or_else(|| {
                format!(
                    "package {} is no longer in this profile",
                    request.package_id
                )
            })?;
            let PackageSource::Catalog { catalog_id } = &original_entry.source else {
                return Err(format!(
                    "package {} is no longer catalog-backed",
                    request.package_id
                ));
            };
            if catalog_id != &request.catalog_id
                || original_entry.version != request.current_version
            {
                return Err(format!(
                    "package {} changed since its update was reviewed",
                    request.package_id
                ));
            }
            let entry = simulated_profile
                .mods
                .get(&request.package_id)
                .ok_or_else(|| {
                    format!(
                        "package {} disappeared from the reviewed update plan",
                        request.package_id
                    )
                })?;
            let (source_available, source_enabled, freshness) = source_states
                .get(catalog_id)
                .ok_or_else(|| "catalog source state is unavailable".to_owned())?;
            let package = package_indexes
                .get(catalog_id)
                .and_then(Option::as_ref)
                .and_then(|packages| packages.get(&request.package_id).copied());
            let mut _listed_plan = None;
            let listed_candidate = self.profile_mod_update_candidate(
                UpdateContext {
                    catalog_id,
                    package_id: &request.package_id,
                    entry: original_entry,
                    profile,
                    package,
                    source_available: *source_available,
                    source_enabled: *source_enabled,
                    freshness,
                    resolver: &resolver,
                },
                false,
                &mut _listed_plan,
            );
            if listed_candidate.get("status").and_then(Value::as_str) != Some("available")
                || listed_candidate
                    .get("candidate_version")
                    .and_then(Value::as_str)
                    != Some(request.candidate_version.as_str())
                || listed_candidate
                    .get("plan_sha256")
                    .and_then(Value::as_str)
                    .is_none_or(|digest| {
                        !waypoint_domain::sha256_eq(digest, &request.expected_plan_sha256)
                    })
            {
                return Err(format!(
                    "the update candidate for package {} changed; refresh and review it again",
                    request.package_id
                ));
            }
            if simulated_updates.contains(&request.package_id)
                && entry.version == request.candidate_version
            {
                previews.push(json!({
                    "catalog_id": request.catalog_id,
                    "package_id": request.package_id,
                    "current_version": request.current_version,
                    "candidate_version": request.candidate_version,
                    "status": "included-in-update-plan",
                    "reason_code": "dependency-included",
                    "plan_packages": []
                }));
                continue;
            }
            let mut plan = None;
            let mut candidate = self.profile_mod_update_candidate(
                UpdateContext {
                    catalog_id,
                    package_id: &request.package_id,
                    entry,
                    profile: &simulated_profile,
                    package,
                    source_available: *source_available,
                    source_enabled: *source_enabled,
                    freshness,
                    resolver: &resolver,
                },
                true,
                &mut plan,
            );
            if candidate.get("status").and_then(Value::as_str) != Some("available")
                || candidate.get("candidate_version").and_then(Value::as_str)
                    != Some(request.candidate_version.as_str())
            {
                return Err(format!(
                    "the reviewed update plan for package {} changed; refresh and review it again",
                    request.package_id
                ));
            }
            // Keep the list-time version in the response identity. The
            // per-step previous version is shown on each resolved plan row,
            // and may differ after an earlier selected update changed a
            // shared dependency.
            candidate["current_version"] = json!(request.current_version.as_str());
            let plan_package_count = candidate
                .get("plan_packages")
                .and_then(Value::as_array)
                .map(Vec::len)
                .ok_or_else(|| "the update dependency plan is unavailable".to_owned())?;
            total_plan_packages = total_plan_packages.saturating_add(plan_package_count);
            if total_plan_packages > MAX_PROFILE_MOD_UPDATE_PREVIEW_PACKAGES {
                return Err(format!(
                    "update review exceeds the {MAX_PROFILE_MOD_UPDATE_PREVIEW_PACKAGES} package preview limit; review fewer updates at a time"
                ));
            }
            let plan = plan.ok_or_else(|| {
                format!(
                    "the reviewed update plan for package {} could not be resolved",
                    request.package_id
                )
            })?;
            let plan_edges = plan.iter().fold(0_usize, |total, package| {
                total.saturating_add(package.dependencies.len())
            });
            total_dependency_edges = total_dependency_edges.saturating_add(plan_edges);
            if total_dependency_edges > MAX_PROFILE_MOD_UPDATE_PREVIEW_DEPENDENCY_EDGES {
                return Err(format!(
                    "update review exceeds the {MAX_PROFILE_MOD_UPDATE_PREVIEW_DEPENDENCY_EDGES} dependency-edge limit; review fewer updates at a time"
                ));
            }
            apply_catalog_install_plan_to_profile(&mut simulated_profile, &plan).map_err(
                |error| format!("the reviewed update plan could not be simulated: {error}"),
            )?;
            simulated_updates.extend(plan.iter().map(|item| item.release.package_id.clone()));
            previews.push(candidate);
        }

        Ok(json!({"profile_id": profile.id, "revision": revision, "updates": previews}))
    }
}
