use super::*;

impl CoreState {
    pub(crate) fn search_catalogs(
        &self,
        query: String,
        source_id: Option<CatalogId>,
        game_id: Option<GameId>,
        installed_filter: String,
    ) -> Result<Value, String> {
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
        let installed = self
            .profiles
            .active_profile_for(&self.current_profile_target())
            .map_err(|error| error.to_string())?
            .map(|(profile, _)| profile.mods.into_keys().collect::<BTreeSet<_>>())
            .unwrap_or_default();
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
                Some(json!({
                    "catalog_id": hit.catalog,
                    "catalog_name": source.name,
                    "origin": hit.origin,
                    "freshness": self.catalogs.display_freshness(hit.catalog, hit.freshness),
                    "package": {
                        "id": &hit.package.id,
                        "name": &hit.package.name,
                        "author": &hit.package.author,
                        "description": &hit.package.description
                    }
                }))
            })
            .collect::<Vec<_>>();
        Ok(json!({"results": results, "truncated": truncated}))
    }
}
