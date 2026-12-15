use super::*;

impl CatalogStore {
    pub(crate) fn open(root: &Path, diagnostics: &mut DiagnosticLog) -> Result<Self, String> {
        let directory = ensure_catalog_directory(root)?;
        let sources_path = directory.join("sources.json");
        let mut manager = match read_bounded_regular_file(
            &sources_path,
            MAX_CATALOG_SOURCE_BYTES,
            "catalog source store",
        )? {
            Some(bytes) => CatalogManager::sources_from_json(&bytes)
                .map_err(|error| format!("catalog source store is invalid: {error}"))?,
            None => CatalogManager::default(),
        };

        // Only the compiled endpoint can carry Waypoint provenance.
        let official = CatalogSource::included(
            CatalogId::new("waypoint-official").map_err(|error| error.to_string())?,
            "Waypoint",
            "https://raw.githubusercontent.com/user01816362/Waypoint/main/support/catalog.json",
        )
        .map_err(|error| error.to_string())?;
        let mut registered = false;
        let mut migrate_official = false;
        let mut official_url_changed = false;
        for source in manager.sources() {
            if source.origin == CatalogOrigin::Included {
                if source.id != official.id {
                    return Err("unrecognized included catalog".to_owned());
                }
                if source.name != official.name
                    || source.index_url != official.index_url
                    || source.format != official.format
                {
                    migrate_official = true;
                    official_url_changed = source.index_url != official.index_url
                        || source.format != official.format;
                }
            }
            // Preserve existing custom sources, including a colliding ID.
            registered |= source.id == official.id;
        }
        if migrate_official {
            manager
                .upsert_included_source(official.clone())
                .map_err(|error| error.to_string())?;
            if official_url_changed {
                let _ = remove_regular_file_if_present(
                    &catalog_cache_path(&directory, &official.id),
                    "catalog cache",
                );
            }
            if let Ok(bytes) = manager.sources_to_json() {
                let _ =
                    write_catalog_file(&directory, &sources_path, &bytes, MAX_CATALOG_SOURCE_BYTES);
            }
            let _ = diagnostics.record(
                LogLevel::Info,
                LogComponent::Catalog,
                "official_catalog_source_migrated",
                "Updated the included Waypoint catalog endpoint to match this build.",
                Default::default(),
            );
        } else if !registered && manager.sources().count() < waypoint_catalogs::MAX_CATALOG_SOURCES
        {
            manager
                .add_included_source(official)
                .map_err(|error| error.to_string())?;
        }

        let source_ids = manager
            .sources()
            .map(|source| source.id.clone())
            .collect::<Vec<_>>();
        let mut cached_bytes = BTreeMap::new();
        let mut total_bytes = 0_usize;
        for id in source_ids {
            let path = catalog_cache_path(&directory, &id);
            let bytes = match read_bounded_regular_file(&path, MAX_CATALOG_BYTES, "catalog cache") {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(_) => {
                    record_unavailable_catalog_cache(diagnostics);
                    continue;
                }
            };
            let Some(next_total) = total_bytes.checked_add(bytes.len()) else {
                record_unavailable_catalog_cache(diagnostics);
                continue;
            };
            if next_total > MAX_TOTAL_CATALOG_CACHE_BYTES {
                record_unavailable_catalog_cache(diagnostics);
                continue;
            }
            if manager.restore_cached_catalog(&id, &bytes).is_err() {
                record_unavailable_catalog_cache(diagnostics);
                continue;
            }
            total_bytes = next_total;
            cached_bytes.insert(id, bytes.len());
        }

        Ok(Self {
            directory,
            manager,
            cached_bytes,
            refresh_attempts: BTreeMap::new(),
        })
    }

    pub(crate) fn list(&self, now_unix_seconds: u64) -> Result<Value, String> {
        let catalogs = self
            .manager
            .sources()
            .map(|source| self.summary(source, now_unix_seconds))
            .collect::<Vec<_>>();
        Ok(json!({"catalogs": catalogs}))
    }

    pub(crate) fn list_presets(&self) -> Value {
        let existing_ids: BTreeSet<&str> = self
            .manager
            .sources()
            .map(|source| source.id.as_str())
            .collect();
        let existing_urls: BTreeSet<String> = self
            .manager
            .sources()
            .map(|source| source.index_url.trim_end_matches('/').to_ascii_lowercase())
            .collect();
        let presets = waypoint_catalogs::curated_thunderstore_presets()
            .iter()
            .map(|preset| {
                let normalized_url = preset.index_url.trim_end_matches('/').to_ascii_lowercase();
                let already_added =
                    existing_ids.contains(preset.id) || existing_urls.contains(&normalized_url);
                json!({
                    "id": preset.id,
                    "name": preset.name,
                    "community_slug": preset.community_slug,
                    "game_id": preset.game_id,
                    "index_url": preset.index_url,
                    "catalog_format": preset.catalog_format,
                    "already_added": already_added
                })
            })
            .collect::<Vec<_>>();
        json!({"presets": presets})
    }

    #[cfg(test)]
    pub(crate) fn add_custom_source(
        &mut self,
        source: CatalogSource,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        let format = Some(source.format);
        self.add_custom_source_with_format(source, format, now_unix_seconds)
    }

    pub(crate) fn add_custom_source_with_format(
        &mut self,
        source: CatalogSource,
        format: Option<CatalogFormat>,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        let id = source.id.clone();
        self.manager
            .add_custom_source_with_format(source, format)
            .map_err(|error| error.to_string())?;
        if let Err(error) = self.persist_sources() {
            let _ = self.manager.remove_custom_source(&id);
            return Err(error);
        }
        let source = self.source(&id)?;
        Ok(json!({"catalog": self.summary(source, now_unix_seconds)}))
    }

    pub(crate) fn set_enabled(
        &mut self,
        id: &CatalogId,
        enabled: bool,
        now_unix_seconds: u64,
    ) -> Result<Value, String> {
        let previous = self.source(id)?.enabled;
        if previous == enabled {
            let source = self.source(id)?;
            return Ok(json!({"catalog": self.summary(source, now_unix_seconds)}));
        }
        self.manager
            .set_enabled(id, enabled)
            .map_err(|error| error.to_string())?;
        if let Err(error) = self.persist_sources() {
            let _ = self.manager.set_enabled(id, previous);
            return Err(error);
        }
        let source = self.source(id)?;
        Ok(json!({"catalog": self.summary(source, now_unix_seconds)}))
    }

    pub(crate) fn remove_custom_source(&mut self, id: &CatalogId) -> Result<Value, String> {
        let source = self.source(id)?.clone();
        if source.origin != CatalogOrigin::UserAdded {
            return Err("included catalog sources cannot be removed".to_owned());
        }
        let cache_path = catalog_cache_path(&self.directory, id);
        let disk_cache =
            read_bounded_regular_file(&cache_path, MAX_CATALOG_BYTES, "catalog cache")?;
        let memory_cache = self
            .manager
            .cached_catalog_to_json(id)
            .map_err(|error| error.to_string())?;
        let cache_backup = disk_cache.or_else(|| memory_cache.clone());
        let previous_cache_size = self.cached_bytes.get(id).copied();

        remove_regular_file_if_present(&cache_path, "catalog cache")?;
        if let Err(error) = self.manager.remove_custom_source(id) {
            if let Some(bytes) = cache_backup.as_deref() {
                let _ = write_catalog_file(&self.directory, &cache_path, bytes, MAX_CATALOG_BYTES);
            }
            return Err(error.to_string());
        }
        if let Err(error) = self.persist_sources() {
            let _ = self.manager.add_custom_source(source);
            if let Some(bytes) = memory_cache.as_deref() {
                let _ = self.manager.restore_cached_catalog(id, bytes);
            }
            if let Some(bytes) = cache_backup.as_deref() {
                let _ = write_catalog_file(&self.directory, &cache_path, bytes, MAX_CATALOG_BYTES);
            }
            if let Some(size) = previous_cache_size {
                self.cached_bytes.insert(id.clone(), size);
            }
            return Err(error);
        }
        self.cached_bytes.remove(id);
        self.refresh_attempts.remove(id);
        Ok(json!({"removed_catalog_id": id}))
    }

    pub(crate) fn source(&self, id: &CatalogId) -> Result<&CatalogSource, String> {
        self.manager
            .sources()
            .find(|source| &source.id == id)
            .ok_or_else(|| format!("catalog source {id} was not found"))
    }

    pub(crate) fn source_snapshot(&self, id: &CatalogId) -> Result<CatalogSource, String> {
        self.source(id).cloned()
    }

    pub(crate) fn commit_refresh(
        &mut self,
        expected_source: &CatalogSource,
        index: CatalogIndex,
        fetched_at_unix_seconds: u64,
    ) -> Result<Value, String> {
        let id = &expected_source.id;
        let current = self.source(id)?;
        if current != expected_source {
            return Err(
                "catalog source changed while refresh was running; review it and retry".to_owned(),
            );
        }
        if !current.enabled {
            return Err("catalog source is disabled".to_owned());
        }

        let previous_cache = self
            .manager
            .cached_catalog_to_json(id)
            .map_err(|error| error.to_string())?;
        let previous_size = self.cached_bytes.get(id).copied().unwrap_or_default();
        self.manager
            .replace_cache(id, index, fetched_at_unix_seconds)
            .map_err(|error| error.to_string())?;
        let cache_bytes = match self.manager.cached_catalog_to_json(id) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                self.restore_previous_cache(id, previous_cache.as_deref())?;
                return Err("validated catalog cache was not available after refresh".to_owned());
            }
            Err(error) => {
                self.restore_previous_cache(id, previous_cache.as_deref())?;
                return Err(error.to_string());
            }
        };

        let Some(existing_total) = self
            .cached_bytes
            .values()
            .try_fold(0_usize, |total, size| total.checked_add(*size))
        else {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err("catalog cache size accounting overflowed".to_owned());
        };
        let Some(total_without_previous) = existing_total.checked_sub(previous_size) else {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err("catalog cache size accounting is inconsistent".to_owned());
        };
        let Some(new_total) = total_without_previous.checked_add(cache_bytes.len()) else {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err("catalog cache size accounting overflowed".to_owned());
        };
        if new_total > MAX_TOTAL_CATALOG_CACHE_BYTES {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err(format!(
                "catalog cache storage is full ({MAX_TOTAL_CATALOG_CACHE_BYTES} byte limit); existing offline caches were kept"
            ));
        }

        let path = catalog_cache_path(&self.directory, id);
        if let Err(error) =
            write_catalog_file(&self.directory, &path, &cache_bytes, MAX_CATALOG_BYTES)
        {
            self.restore_previous_cache(id, previous_cache.as_deref())?;
            return Err(error);
        }
        self.cached_bytes.insert(id.clone(), cache_bytes.len());
        let source = self.source(id)?;
        let summary = self.summary(source, now_unix_seconds());
        let package_count = self
            .manager
            .cached_catalog(id)
            .map(|cached| cached.index.packages.len())
            .unwrap_or_default();
        Ok(json!({"catalog": summary, "package_count": package_count}))
    }

    fn restore_previous_cache(
        &mut self,
        id: &CatalogId,
        previous_cache: Option<&[u8]>,
    ) -> Result<(), String> {
        match previous_cache {
            Some(bytes) => self
                .manager
                .restore_cached_catalog(id, bytes)
                .map_err(|error| error.to_string()),
            None => self
                .manager
                .clear_cache(id)
                .map_err(|error| error.to_string()),
        }
    }

    pub(crate) fn display_freshness(&self, id: &CatalogId, age: CacheFreshness) -> &'static str {
        match age {
            CacheFreshness::Fresh { .. }
                if self
                    .refresh_attempts
                    .get(id)
                    .is_some_and(|attempt| attempt.status == "failed") =>
            {
                "stale"
            }
            _ => freshness_name(age),
        }
    }

    fn summary(&self, source: &CatalogSource, now_unix_seconds: u64) -> Value {
        let cached = self.manager.cached_catalog(&source.id);
        let cached_package_count = cached.map(|entry| entry.index.packages.len());
        let fetched_at_unix_seconds = cached.map(|entry| entry.fetched_at_unix_seconds);
        let freshness = cached
            .map(|entry| {
                self.display_freshness(
                    &source.id,
                    entry.freshness(now_unix_seconds, DEFAULT_CACHE_TTL_SECONDS),
                )
            })
            .unwrap_or("missing");
        let refresh_attempt = self.refresh_attempts.get(&source.id);
        json!({
            "id": source.id,
            "name": source.name,
            "index_url": source.index_url,
            "origin": source.origin,
            "format": source.format,
            "enabled": source.enabled,
            "cached_package_count": cached_package_count,
            "fetched_at_unix_seconds": fetched_at_unix_seconds,
            "freshness": freshness,
            "last_refresh_status": refresh_attempt.map(|attempt| attempt.status).unwrap_or("not-checked"),
            "last_refresh_attempt_at_unix_seconds": refresh_attempt.map(|attempt| attempt.attempted_at_unix_seconds),
            "last_refresh_error_code": refresh_attempt.and_then(|attempt| attempt.error_code)
        })
    }

    pub(crate) fn record_refresh_attempt(
        &mut self,
        id: &CatalogId,
        attempted_at_unix_seconds: u64,
        status: &'static str,
        error_code: Option<&'static str>,
    ) {
        self.refresh_attempts.insert(
            id.clone(),
            CatalogRefreshAttempt {
                attempted_at_unix_seconds,
                status,
                error_code,
            },
        );
    }

    fn persist_sources(&self) -> Result<(), String> {
        let bytes = self
            .manager
            .sources_to_json()
            .map_err(|error| error.to_string())?;
        write_catalog_file(
            &self.directory,
            &self.directory.join("sources.json"),
            &bytes,
            MAX_CATALOG_SOURCE_BYTES,
        )
    }
}
