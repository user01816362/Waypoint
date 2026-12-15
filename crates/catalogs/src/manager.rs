use super::*;

impl CatalogManager {
    pub fn sources_from_json(bytes: &[u8]) -> Result<Self, CatalogError> {
        if bytes.len() > MAX_CATALOG_SOURCE_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_SOURCE_BYTES,
            });
        }
        let document: CatalogSourcesDocument = serde_json::from_slice(bytes)?;
        if document.schema_version != CATALOG_SCHEMA_VERSION
            || document.sources.len() > MAX_CATALOG_SOURCES
        {
            return Err(CatalogError::InvalidState(
                "unsupported source-list version or too many sources",
            ));
        }
        let mut manager = Self::default();
        for source in document.sources {
            match source.origin {
                CatalogOrigin::Included => manager.add_included_source(source)?,
                CatalogOrigin::UserAdded => manager.add_custom_source(source)?,
            }
        }
        Ok(manager)
    }

    pub fn sources_to_json(&self) -> Result<Vec<u8>, CatalogError> {
        let document = CatalogSourcesDocument {
            schema_version: CATALOG_SCHEMA_VERSION,
            sources: self.sources.values().cloned().collect(),
        };
        let bytes = serde_json::to_vec_pretty(&document)?;
        if bytes.len() > MAX_CATALOG_SOURCE_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_SOURCE_BYTES,
            });
        }
        Ok(bytes)
    }

    pub fn add_included_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        if source.origin != CatalogOrigin::Included {
            return Err(CatalogError::InvalidSource(
                "included-source registration requires included provenance",
            ));
        }
        self.insert_source(source)
    }

    /// Update an existing included source's compiled metadata in place (or
    /// insert it if absent), preserving the user's enabled preference and
    /// clearing any stale cache when its URL changed.
    pub fn upsert_included_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        if source.origin != CatalogOrigin::Included {
            return Err(CatalogError::InvalidSource(
                "included-source registration requires included provenance",
            ));
        }
        source.validate()?;
        if let Some(existing) = self.sources.get_mut(&source.id) {
            if existing.origin != CatalogOrigin::Included {
                return Err(CatalogError::SourceAlreadyExists(source.id));
            }
            let changed =
                existing.index_url != source.index_url || existing.format != source.format;
            existing.name = source.name;
            existing.index_url = source.index_url;
            existing.format = source.format;
            if changed {
                self.cache.remove(&source.id);
            }
            return Ok(());
        }
        self.insert_source(source)
    }

    pub fn add_custom_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        if source.origin != CatalogOrigin::UserAdded {
            return Err(CatalogError::InvalidSource(
                "custom-source registration requires user-added provenance",
            ));
        }
        self.insert_source(source)
    }

    pub fn add_custom_source_with_format(
        &mut self,
        mut source: CatalogSource,
        format: Option<CatalogFormat>,
    ) -> Result<(), CatalogError> {
        if source.origin != CatalogOrigin::UserAdded {
            return Err(CatalogError::InvalidSource(
                "custom-source registration requires user-added provenance",
            ));
        }
        let url = source.validate()?;
        source.format = format.unwrap_or_else(|| detect_catalog_format(&url));
        self.insert_source(source)
    }

    pub fn remove_custom_source(&mut self, id: &CatalogId) -> Result<(), CatalogError> {
        let source = self
            .sources
            .get(id)
            .ok_or_else(|| CatalogError::SourceNotFound(id.clone()))?;
        if source.origin != CatalogOrigin::UserAdded {
            return Err(CatalogError::InvalidSource(
                "included catalogs cannot be removed",
            ));
        }
        self.sources.remove(id);
        self.cache.remove(id);
        Ok(())
    }

    pub fn set_enabled(&mut self, id: &CatalogId, enabled: bool) -> Result<(), CatalogError> {
        let source = self
            .sources
            .get_mut(id)
            .ok_or_else(|| CatalogError::SourceNotFound(id.clone()))?;
        source.enabled = enabled;
        Ok(())
    }

    pub fn sources(&self) -> impl Iterator<Item = &CatalogSource> {
        self.sources.values()
    }

    pub fn replace_cache(
        &mut self,
        id: &CatalogId,
        index: CatalogIndex,
        fetched_at_unix_seconds: u64,
    ) -> Result<(), CatalogError> {
        let source = self
            .sources
            .get(id)
            .ok_or_else(|| CatalogError::SourceNotFound(id.clone()))?;
        if !source.enabled {
            return Err(CatalogError::DisabledSource(id.clone()));
        }
        index.validate()?;
        if index.format != source.format {
            return Err(CatalogError::InvalidIndex(
                "catalog format does not match source format",
            ));
        }
        if &index.catalog_id != id {
            return Err(CatalogError::CatalogMismatch {
                expected: id.clone(),
                actual: index.catalog_id,
            });
        }
        self.cache.insert(
            id.clone(),
            CachedCatalog {
                index,
                fetched_at_unix_seconds,
            },
        );
        Ok(())
    }

    pub fn cached_catalog_to_json(&self, id: &CatalogId) -> Result<Option<Vec<u8>>, CatalogError> {
        let Some(cached) = self.cache.get(id) else {
            return Ok(None);
        };
        let bytes = match cached.index.format {
            CatalogFormat::WaypointV1 => serde_json::to_vec_pretty(cached)?,
            CatalogFormat::ThunderstoreV1 => serde_json::to_vec(cached)?,
        };
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_BYTES,
            });
        }
        Ok(Some(bytes))
    }

    pub fn restore_cached_catalog(
        &mut self,
        id: &CatalogId,
        bytes: &[u8],
    ) -> Result<(), CatalogError> {
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err(CatalogError::TooLarge {
                actual: bytes.len(),
                limit: MAX_CATALOG_BYTES,
            });
        }
        let Some(source) = self.sources.get(id) else {
            return Err(CatalogError::SourceNotFound(id.clone()));
        };
        let cached: CachedCatalog = serde_json::from_slice(bytes)?;
        cached.index.validate()?;
        if cached.index.format != source.format {
            return Err(CatalogError::InvalidIndex(
                "catalog format does not match source format",
            ));
        }
        if &cached.index.catalog_id != id {
            return Err(CatalogError::CatalogMismatch {
                expected: id.clone(),
                actual: cached.index.catalog_id,
            });
        }
        self.cache.insert(id.clone(), cached);
        Ok(())
    }

    pub fn clear_cache(&mut self, id: &CatalogId) -> Result<(), CatalogError> {
        if !self.sources.contains_key(id) {
            return Err(CatalogError::SourceNotFound(id.clone()));
        }
        self.cache.remove(id);
        Ok(())
    }

    pub fn cached_catalog(&self, id: &CatalogId) -> Option<&CachedCatalog> {
        self.cache.get(id)
    }

    /// Plan a selected release against enabled cached catalogs without writing
    /// profile or game files.
    pub fn resolve_package(
        &self,
        catalog_id: &CatalogId,
        package_id: &PackageId,
        version: &Version,
    ) -> Result<ResolutionPlan, ResolutionError> {
        let source = self
            .sources
            .get(catalog_id)
            .ok_or(ResolutionError::RootCatalogUnavailable)?;
        if !source.enabled {
            return Err(ResolutionError::RootCatalogUnavailable);
        }
        self.resolution_snapshot()?
            .resolve_package(catalog_id, package_id, version)
    }

    /// Copy compact dependency metadata from enabled cached catalogs. Callers
    /// can resolve the returned snapshot after releasing manager-state locks.
    pub fn resolution_snapshot(&self) -> Result<ResolutionSnapshot, ResolutionError> {
        let indexes = self
            .cache
            .iter()
            .filter_map(|(id, cached)| {
                self.sources
                    .get(id)
                    .filter(|source| source.enabled)
                    .map(|_| &cached.index)
            })
            .collect::<Vec<_>>();
        ResolutionSnapshot::from_validated_catalogs(&indexes)
    }

    pub fn search(
        &self,
        query: &PackageSearch,
        now_unix_seconds: u64,
        ttl_seconds: u64,
    ) -> Vec<PackageSearchHit<'_>> {
        self.search_limited(query, now_unix_seconds, ttl_seconds, usize::MAX)
            .0
    }

    /// Search cached indexes while keeping both result memory and serialization
    /// bounded. The returned flag is true only when at least one additional hit
    /// exists beyond `limit`.
    pub fn search_limited(
        &self,
        query: &PackageSearch,
        now_unix_seconds: u64,
        ttl_seconds: u64,
        limit: usize,
    ) -> (Vec<PackageSearchHit<'_>>, bool) {
        if query.text.len() > MAX_SEARCH_QUERY_BYTES {
            return (Vec::new(), false);
        }
        let needle = query.text.trim().to_lowercase();
        let mut hits = Vec::new();
        for (catalog_id, cached) in &self.cache {
            let Some(source) = self.sources.get(catalog_id) else {
                continue;
            };
            if !source.enabled
                || query
                    .source
                    .as_ref()
                    .is_some_and(|selected| selected != catalog_id)
            {
                continue;
            }
            let freshness = cached.freshness(now_unix_seconds, ttl_seconds);
            for package in &cached.index.packages {
                let is_installed = query.installed.contains(&package.id);
                if !matches_installed(query.installed_filter, is_installed)
                    || query.game.as_ref().is_some_and(|game| {
                        !package
                            .releases
                            .iter()
                            .flat_map(|release| &release.targets)
                            .any(|target| &target.game_id == game)
                    })
                    || (!needle.is_empty() && !package_matches(package, &needle))
                {
                    continue;
                }
                hits.push(PackageSearchHit {
                    catalog: catalog_id,
                    origin: source.origin,
                    freshness,
                    package,
                });
            }
        }
        hits.sort_by_cached_key(|hit| {
            (
                hit.package.name.to_lowercase(),
                hit.package.id.clone(),
                hit.catalog.clone(),
            )
        });
        let truncated = hits.len() > limit;
        hits.truncate(limit);
        (hits, truncated)
    }

    fn insert_source(&mut self, source: CatalogSource) -> Result<(), CatalogError> {
        source.validate()?;
        if self.sources.len() >= MAX_CATALOG_SOURCES {
            return Err(CatalogError::InvalidState("too many catalog sources"));
        }
        if self.sources.contains_key(&source.id) {
            return Err(CatalogError::SourceAlreadyExists(source.id));
        }
        self.sources.insert(source.id.clone(), source);
        Ok(())
    }
}
