use super::*;

fn package_id(value: &str) -> PackageId {
    PackageId::new(value).expect("valid package ID")
}

fn entry(enabled: bool) -> ModEntry {
    ModEntry {
        version: Version::new("1.2.3").expect("valid version"),
        enabled,
        source: PackageSource::Catalog {
            catalog_id: CatalogId::new("main").expect("valid catalog ID"),
        },
        dependencies: Vec::new(),
        pinned_version: None,
        ignored_version: None,
    }
}

#[test]
fn identifier_rejects_path_separators_and_uppercase() {
    assert!(ProfileId::new("../outside").is_err());
    assert!(PackageId::new("MixedCase").is_err());
    assert!(GameId::new("example-game").is_ok());
}

#[test]
fn profile_load_order_tracks_enabled_packages() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let id = package_id("example-mod");
    profile
        .upsert_mod(id.clone(), entry(true))
        .expect("upsert enabled mod");
    profile.validate().expect("valid enabled profile");
    profile.set_enabled(&id, false).expect("disable package");
    profile.validate().expect("valid disabled profile");
    assert!(profile.load_order.is_empty());
}

#[test]
fn profiles_default_to_unassigned_and_reject_malformed_installation_targets() {
    let profile = Profile::new(ProfileId::new("general").expect("valid ID"), "General")
        .expect("valid profile");
    assert_eq!(profile.target, ProfileTarget::Unassigned);

    let mut profile = profile;
    profile.target = ProfileTarget::Installation {
        installation_id: "install-not-a-valid-id".to_owned(),
    };
    profile.schema_version = PROFILE_SCHEMA_VERSION;
    assert!(profile.validate().is_err());
}

#[test]
fn legacy_profile_documents_remain_unassigned() {
    let legacy = Profile {
        schema_version: 1,
        id: ProfileId::new("legacy").expect("valid ID"),
        name: "Legacy".to_owned(),
        target: ProfileTarget::Unassigned,
        mods: BTreeMap::new(),
        load_order: Vec::new(),
        mod_config: BTreeMap::new(),
        assets: Vec::new(),
    };
    legacy.validate().expect("legacy profile remains valid");

    let assigned = Profile {
        target: ProfileTarget::Installation {
            installation_id: format!("install-{}", "a".repeat(24)),
        },
        ..legacy
    };
    assert!(assigned.validate().is_err());
}

#[test]
fn profile_dependency_rules_guard_enable_disable_remove_and_order() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let library_id = package_id("library");
    let mod_id = package_id("feature-mod");
    profile
        .upsert_mod(library_id.clone(), entry(false))
        .expect("upsert dependency");
    let mut feature = entry(false);
    feature.dependencies.push(library_id.clone());
    profile
        .upsert_mod(mod_id.clone(), feature)
        .expect("upsert dependent mod");

    assert_eq!(
        profile.set_enabled(&mod_id, true),
        Err(DomainError::DependencyDisabled(library_id.clone()))
    );
    profile
        .set_enabled(&library_id, true)
        .expect("enable required library first");
    profile
        .set_enabled(&mod_id, true)
        .expect("enable feature after its dependency");
    assert_eq!(profile.load_order, vec![library_id.clone(), mod_id.clone()]);
    profile.validate().expect("dependency order is valid");

    assert_eq!(
        profile.set_load_order(vec![mod_id.clone(), library_id.clone()]),
        Err(DomainError::DependencyOrder)
    );
    assert_eq!(
        profile.set_enabled(&library_id, false),
        Err(DomainError::PackageRequiredBy(mod_id.clone()))
    );
    assert_eq!(
        profile.remove_mod(&library_id),
        Err(DomainError::PackageRequiredBy(mod_id.clone()))
    );

    profile
        .set_enabled(&mod_id, false)
        .expect("disable dependent first");
    profile
        .remove_mod(&mod_id)
        .expect("remove dependent before dependency");
    profile
        .set_enabled(&library_id, false)
        .expect("disable dependency after dependents");
    profile
        .remove_mod(&library_id)
        .expect("remove dependency after dependents");
    profile.validate().expect("empty profile remains valid");
}

#[test]
fn profile_cannot_enable_a_package_with_a_missing_dependency() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let mod_id = package_id("feature-mod");
    let missing_id = package_id("missing-library");
    let mut feature = entry(false);
    feature.dependencies.push(missing_id.clone());
    profile
        .upsert_mod(mod_id.clone(), feature)
        .expect("upsert disabled mod with unresolved dependency");

    assert_eq!(
        profile.set_enabled(&mod_id, true),
        Err(DomainError::MissingDependency(missing_id))
    );
    assert!(!profile.mods[&mod_id].enabled);
    profile
        .validate()
        .expect("disabled unresolved entries can be reviewed");
}

#[test]
fn profile_enabled_mutations_check_transitive_dependencies_and_preserve_state() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let root_id = package_id("root-mod");
    let library_id = package_id("library");
    let missing_id = package_id("missing-library");

    let mut root = entry(false);
    root.dependencies.push(library_id.clone());
    profile
        .upsert_mod(root_id.clone(), root)
        .expect("upsert root mod");
    let mut library = entry(false);
    library.dependencies.push(missing_id.clone());
    profile
        .upsert_mod(library_id.clone(), library)
        .expect("upsert disabled library");

    // Simulate an older profile saved before dependency invariants existed.
    profile
        .mods
        .get_mut(&library_id)
        .expect("library exists")
        .enabled = true;
    profile.load_order.push(library_id.clone());
    let before = profile.clone();
    assert_eq!(
        profile.set_enabled(&root_id, true),
        Err(DomainError::MissingDependency(missing_id))
    );
    assert_eq!(profile.mods, before.mods);
    assert_eq!(profile.load_order, before.load_order);
}

#[test]
fn profile_upsert_rejects_invalid_enabled_dependencies_without_mutating_state() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let mod_id = package_id("feature-mod");
    let missing_id = package_id("missing-library");
    let mut feature = entry(true);
    feature.dependencies.push(missing_id.clone());
    let before = profile.clone();

    assert_eq!(
        profile.upsert_mod(mod_id, feature),
        Err(DomainError::MissingDependency(missing_id))
    );
    assert_eq!(profile.mods, before.mods);
    assert_eq!(profile.load_order, before.load_order);
}

#[test]
fn profile_upsert_rejects_malformed_dependency_lists() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let mod_id = package_id("feature-mod");
    let dependency_id = package_id("library");
    let mut feature = entry(false);
    feature.dependencies = vec![dependency_id.clone(), dependency_id];

    assert_eq!(
        profile.upsert_mod(mod_id, feature),
        Err(DomainError::InvalidProfileData(
            "package has duplicate dependencies"
        ))
    );
    assert!(profile.mods.is_empty());
}

#[test]
fn profile_rejects_order_with_missing_or_duplicate_packages() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let id = package_id("example-mod");
    profile
        .upsert_mod(id.clone(), entry(true))
        .expect("upsert enabled mod");
    assert!(profile.set_load_order(vec![id.clone(), id]).is_err());
}

#[test]
fn profile_preserves_unknown_config_fields() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let id = package_id("example-mod");
    profile
        .upsert_mod(id.clone(), entry(false))
        .expect("upsert disabled mod");
    let config: serde_json::Value =
        serde_json::from_str(r#"{"known":true,"future":{"x":1}}"#).expect("valid JSON");
    profile
        .set_mod_config(&id, config.clone())
        .expect("configuration belongs to the profile mod");
    profile.validate().expect("profile with config is valid");
    let encoded = serde_json::to_vec(&profile).expect("profile serializes");
    let decoded: Profile = serde_json::from_slice(&encoded).expect("profile deserializes");
    assert_eq!(decoded.mod_config.values().next(), Some(&config));
}

#[test]
fn profile_rejects_oversized_and_orphaned_mod_config() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let id = package_id("example-mod");
    profile
        .upsert_mod(id.clone(), entry(false))
        .expect("upsert disabled mod");
    let oversized = serde_json::Value::String("x".repeat(MAX_MOD_CONFIG_BYTES + 1));
    assert!(profile.set_mod_config(&id, oversized).is_err());

    profile.mod_config.insert(
        package_id("missing-mod"),
        serde_json::json!({"enabled": true}),
    );
    assert!(profile.validate().is_err());
}

#[test]
fn removing_profile_mod_removes_its_config_override() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let id = package_id("example-mod");
    profile
        .upsert_mod(id.clone(), entry(false))
        .expect("upsert disabled mod");
    profile
        .set_mod_config(&id, serde_json::json!({"setting": true}))
        .expect("set profile-scoped config");

    profile.remove_mod(&id).expect("remove package and config");

    assert!(!profile.mod_config.contains_key(&id));
    profile.validate().expect("profile remains valid");
}

#[test]
fn profile_rejects_unsafe_asset_paths_and_invalid_hashes() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    profile.assets.push(ProfileAsset {
        relative_path: "../../save.dat".to_owned(),
        sha256: "0".repeat(64),
        size_bytes: 12,
    });
    assert!(profile.validate().is_err());
}
