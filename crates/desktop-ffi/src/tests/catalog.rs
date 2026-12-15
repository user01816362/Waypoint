use super::*;

#[test]
fn catalog_source_commands_require_confirmation_and_persist_user_choice() {
    let root = test_root("catalog-source");
    let manager = ManagerClient::open(&root).unwrap();

    let initial = manager.request(json!({"type": "list-catalogs"})).unwrap();
    assert_eq!(initial["catalogs"].as_array().unwrap().len(), 1);

    let unconfirmed = manager.request(json!({
        "type": "add-custom-catalog",
        "id": "sample-source",
        "name": "Sample source",
        "index_url": "https://mods.example.org/index.json",
        "confirmed": false
    }));
    assert!(unconfirmed.unwrap_err().contains("confirmation"));

    let added = manager
        .request(json!({
            "type": "add-custom-catalog",
            "id": "sample-source",
            "name": "Sample source",
            "index_url": "https://mods.example.org/index.json",
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(added["catalog"]["id"], "sample-source");
    assert_eq!(added["catalog"]["origin"], "user-added");
    assert_eq!(added["catalog"]["freshness"], "missing");
    assert_eq!(added["catalog"]["last_refresh_status"], "not-checked");
    assert!(added["catalog"]["last_refresh_attempt_at_unix_seconds"].is_null());
    assert!(added["catalog"]["last_refresh_error_code"].is_null());

    let attempted_at = now_unix_seconds();
    manager
        .core
        .state
        .lock()
        .unwrap()
        .catalogs
        .record_refresh_attempt(
            &CatalogId::new("sample-source").unwrap(),
            attempted_at,
            "failed",
            Some("network-failure"),
        );
    let failed_refresh = manager.request(json!({"type": "list-catalogs"})).unwrap();
    assert_eq!(
        failed_refresh["catalogs"][0]["last_refresh_status"],
        "failed"
    );
    assert_eq!(
        failed_refresh["catalogs"][0]["last_refresh_attempt_at_unix_seconds"],
        attempted_at
    );
    assert_eq!(
        failed_refresh["catalogs"][0]["last_refresh_error_code"],
        "network-failure"
    );

    let disabled = manager
        .request(json!({
            "type": "set-catalog-enabled",
            "id": "sample-source",
            "enabled": false
        }))
        .unwrap();
    assert_eq!(disabled["catalog"]["enabled"], false);

    drop(manager);
    let reopened = ManagerClient::open(&root).unwrap();
    let list = reopened.request(json!({"type": "list-catalogs"})).unwrap();
    assert_eq!(list["catalogs"][0]["id"], "sample-source");
    assert_eq!(list["catalogs"][0]["enabled"], false);
    assert_eq!(list["catalogs"][0]["last_refresh_status"], "not-checked");
    assert!(
        reopened
            .request(json!({
                "type": "remove-custom-catalog",
                "id": "sample-source",
                "confirmed": false
            }))
            .is_err()
    );

    let removed = reopened
        .request(json!({
            "type": "remove-custom-catalog",
            "id": "sample-source",
            "confirmed": true
        }))
        .unwrap();
    assert_eq!(removed["removed_catalog_id"], "sample-source");
    let list = reopened.request(json!({"type": "list-catalogs"})).unwrap();
    assert_eq!(list["catalogs"].as_array().unwrap().len(), 1);

    drop(reopened);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn catalog_refresh_is_single_flight_per_source_until_permit_drops() {
    let root = test_root("catalog-refresh-single-flight");
    let manager = ManagerClient::open(&root).unwrap();
    let catalog_id = CatalogId::new("sample-source").unwrap();

    let permit = manager
        .core
        .begin_catalog_refresh(&catalog_id)
        .expect("first refresh claims the source");
    assert!(
        manager
            .core
            .begin_catalog_refresh(&catalog_id)
            .err()
            .unwrap()
            .contains("already running")
    );
    drop(permit);
    assert!(manager.core.begin_catalog_refresh(&catalog_id).is_ok());

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cached_catalog_indexes_survive_reopen_and_disable_without_being_deleted() {
    let root = test_root("catalog-cache");
    fs::create_dir_all(&root).unwrap();
    let root = fs::canonicalize(root).unwrap();
    let mut diagnostics =
        DiagnosticLog::open(root.join("diagnostics"), RedactionRules::for_current_user()).unwrap();
    let mut catalogs = CatalogStore::open(&root, &mut diagnostics).unwrap();
    let catalog_id = CatalogId::new("sample-source").unwrap();
    let source = CatalogSource::user_added(
        catalog_id.clone(),
        "Sample source",
        "https://mods.example.org/index.json",
        true,
    )
    .unwrap();
    let now = now_unix_seconds();
    catalogs.add_custom_source(source, now).unwrap();
    let source_snapshot = catalogs.source_snapshot(&catalog_id).unwrap();
    let result = catalogs
        .commit_refresh(
            &source_snapshot,
            CatalogIndex {
                schema_version: waypoint_catalogs::CATALOG_SCHEMA_VERSION,
                catalog_id: catalog_id.clone(),
                generated_at_unix_seconds: now,
                packages: Vec::new(),
            },
            now,
        )
        .unwrap();
    assert_eq!(result["package_count"], 0);
    catalogs.set_enabled(&catalog_id, false, now).unwrap();
    drop(catalogs);
    drop(diagnostics);

    let mut reopened_diagnostics =
        DiagnosticLog::open(root.join("diagnostics"), RedactionRules::for_current_user()).unwrap();
    let reopened = CatalogStore::open(&root, &mut reopened_diagnostics).unwrap();
    let list = reopened.list(now).unwrap();
    let source = &list["catalogs"][0];
    assert_eq!(source["enabled"], false);
    assert_eq!(source["cached_package_count"], 0);
    assert_eq!(source["fetched_at_unix_seconds"], now);
    assert_eq!(source["freshness"], "fresh");

    drop(reopened);
    drop(reopened_diagnostics);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn catalog_search_and_detail_return_nested_validated_package_listings() {
    let root = test_root("catalog-detail");
    let mut state = CoreState::open(root.clone()).unwrap();
    let catalog_id = CatalogId::new("sample-source").unwrap();
    let package_id = PackageId::new("sample-mod").unwrap();
    let source = CatalogSource::user_added(
        catalog_id.clone(),
        "Sample source",
        "https://mods.example.org/index.json",
        true,
    )
    .unwrap();
    state
        .catalogs
        .add_custom_source(source, now_unix_seconds())
        .unwrap();
    let source_snapshot = state.catalogs.source_snapshot(&catalog_id).unwrap();
    state
        .catalogs
        .commit_refresh(
            &source_snapshot,
            sample_catalog_index(catalog_id.clone()),
            now_unix_seconds(),
        )
        .unwrap();

    let results = state
        .dispatch(Command::SearchCatalogs {
            query: "sample".to_owned(),
            source_id: Some(catalog_id.clone()),
            game_id: Some(GameId::new("sample-game").unwrap()),
            installed_filter: "all".to_owned(),
        })
        .unwrap();
    assert_eq!(results["truncated"], false);
    assert_eq!(results["results"].as_array().unwrap().len(), 1);
    assert_eq!(results["results"][0]["catalog_name"], "Sample source");
    assert_eq!(results["results"][0]["package"]["author"], "Waypoint team");

    let detail = state
        .dispatch(Command::GetCatalogPackage {
            catalog_id: catalog_id.clone(),
            package_id,
        })
        .unwrap();
    assert_eq!(detail["catalog_id"], "sample-source");
    assert_eq!(detail["freshness"], "fresh");
    assert_eq!(detail["package"]["releases"][0]["version"], "1.2.3");
    assert_eq!(
        detail["package"]["releases"][0]["resolution_preview"]["status"],
        "ready"
    );
    assert_eq!(
        detail["package"]["releases"][0]["resolution_preview"]["packages"][0]["catalog_freshness"],
        "fresh"
    );
    let expected_sha256 = "a".repeat(64);
    assert_eq!(
        detail["package"]["releases"][0]["artifacts"][0]["sha256"].as_str(),
        Some(expected_sha256.as_str())
    );

    drop(state);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn official_included_catalog_migrates_in_place_when_url_or_name_changes() {
    let root = test_root("catalog-official-migration");
    let catalogs_dir = root.join("catalogs");
    fs::create_dir_all(&catalogs_dir).unwrap();
    fs::write(
        catalogs_dir.join("sources.json"),
        serde_json::to_vec_pretty(&json!({
            "schema_version": 1,
            "sources": [{
                "id": "waypoint-official",
                "name": "Old Waypoint Name",
                "index_url": "https://legacy.example.org/catalog.json",
                "origin": "included",
                "enabled": false
            }]
        }))
        .unwrap(),
    )
    .unwrap();

    let manager = ManagerClient::open(&root).expect("migrate official catalog on open");
    let listed = manager.request(json!({"type": "list-catalogs"})).unwrap();
    let sources = listed["catalogs"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["id"], "waypoint-official");
    assert_eq!(sources[0]["name"], "Waypoint");
    assert_eq!(
        sources[0]["index_url"],
        "https://raw.githubusercontent.com/user01816362/Waypoint/main/support/catalog.json"
    );
    assert_eq!(sources[0]["enabled"], false);

    drop(manager);
    fs::remove_dir_all(root).unwrap();
}
