use super::*;

impl CoreState {
    pub(crate) fn search_catalogs(
        &mut self,
        query: String,
        source_id: Option<CatalogId>,
        game_id: Option<GameId>,
        installed_filter: String,
    ) -> Result<Value, String> {
        let _ = self.installations.reload();
        if query.len() > MAX_SEARCH_QUERY_BYTES || query.chars().any(char::is_control) {
            return Err(format!(
                "catalog search query must be at most {MAX_SEARCH_QUERY_BYTES} bytes and contain no control characters"
            ));
        }
        let installed_filter = match installed_filter.as_str() {
            "all" => InstalledFilter::All,
            "installed" => InstalledFilter::Installed,
            "available" => InstalledFilter::Available,
            _ => return Err("catalog installed filter is invalid".to_owned()),
        };
        let installed = match self.resolved_current_profile_target() {
            Ok(target) => self
                .profiles
                .active_profile_for(&target)
                .map_err(|error| error.to_string())?
                .map(|(profile, _)| profile.mods.into_keys().collect::<BTreeSet<_>>())
                .unwrap_or_default(),
            Err(_) => BTreeSet::new(),
        };
        let query = PackageSearch {
            text: query,
            source: source_id,
            game: game_id,
            installed,
            installed_filter,
        };
        let (hits, truncated) = self.catalogs.manager.search_limited(
            &query,
            now_unix_seconds(),
            DEFAULT_CACHE_TTL_SECONDS,
            MAX_CATALOG_SEARCH_RESULTS,
        );
        let sources = self
            .catalogs
            .manager
            .sources()
            .map(|source| (source.id.clone(), source))
            .collect::<BTreeMap<_, _>>();
        let results = hits
            .iter()
            .filter_map(|hit| {
                let source = sources.get(hit.catalog)?;
                let latest_version =
                    waypoint_catalogs::latest_release_versions(&hit.package.releases, 1)
                        .ok()
                        .and_then(|mut versions| versions.pop())
                        .or_else(|| hit.package.releases.first().map(|r| r.version.clone()));
                Some(json!({
                    "catalog_id": hit.catalog,
                    "catalog_name": source.name,
                    "origin": hit.origin,
                    "format": source.format,
                    "freshness": self.catalogs.display_freshness(hit.catalog, hit.freshness),
                    "package": {
                        "id": &hit.package.id,
                        "name": &hit.package.name,
                        "author": &hit.package.author,
                        "description": &hit.package.description,
                        "categories": &hit.package.categories,
                        "is_deprecated": hit.package.is_deprecated,
                        "downloads": hit.package.downloads,
                        "rating_score": hit.package.rating_score,
                        "latest_version": latest_version,
                        "icon_url": &hit.package.icon_url,
                        "package_url": &hit.package.package_url
                    }
                }))
            })
            .collect::<Vec<_>>();
        Ok(json!({"results": results, "truncated": truncated}))
    }
}
