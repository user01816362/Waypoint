use std::collections::BTreeMap;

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

#[test]
fn profile_upsert_reorders_load_order_when_updating_mod_with_new_dependency() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let unrelated_id = package_id("unrelated");
    let mod_a = package_id("mod-a");
    let mod_b = package_id("mod-b");

    profile
        .upsert_mod(unrelated_id.clone(), entry(true))
        .expect("upsert unrelated");
    profile
        .upsert_mod(mod_a.clone(), entry(true))
        .expect("upsert existing enabled mod A");
    profile
        .upsert_mod(mod_b.clone(), entry(true))
        .expect("upsert newly added dependency B");
    assert_eq!(
        profile.load_order,
        vec![unrelated_id.clone(), mod_a.clone(), mod_b.clone()]
    );

    let mut updated_a = entry(true);
    updated_a.version = Version::new("2.0.0").expect("valid version");
    updated_a.dependencies.push(mod_b.clone());
    profile
        .upsert_mod(mod_a.clone(), updated_a)
        .expect("updating A to depend on B reorders load order cleanly");

    assert_eq!(profile.load_order, vec![unrelated_id, mod_b, mod_a]);
    profile.validate().expect("reordered profile is valid");
}

#[test]
fn profile_upsert_rejects_dependency_cycles_and_validate_catches_bad_order() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let mod_a = package_id("mod-a");
    let mod_b = package_id("mod-b");
    profile
        .upsert_mod(mod_a.clone(), entry(true))
        .expect("upsert A");
    let mut b_entry = entry(true);
    b_entry.dependencies.push(mod_a.clone());
    profile
        .upsert_mod(mod_b.clone(), b_entry)
        .expect("upsert B depending on A");

    let mut cyclic_a = entry(true);
    cyclic_a.dependencies.push(mod_b.clone());
    let before = profile.clone();
    assert_eq!(
        profile.upsert_mod(mod_a.clone(), cyclic_a),
        Err(DomainError::DependencyOrder)
    );
    assert_eq!(profile, before);

    profile.load_order = vec![mod_b, mod_a];
    assert_eq!(profile.validate(), Err(DomainError::DependencyOrder));
}

#[test]
fn profile_name_and_version_validation_reject_control_chars_and_dot_segments() {
    assert_eq!(
        validate_profile_name("Daily\n"),
        Err(DomainError::InvalidProfileName)
    );
    assert_eq!(
        validate_profile_name("\tDaily"),
        Err(DomainError::InvalidProfileName)
    );
    assert_eq!(
        validate_profile_name("Daily\r\n"),
        Err(DomainError::InvalidProfileName)
    );
    assert_eq!(
        validate_profile_name(&format!("{}a", " ".repeat(80))),
        Err(DomainError::InvalidProfileName)
    );
    assert!(validate_profile_name("Daily").is_ok());

    assert_eq!(Version::new("."), Err(DomainError::InvalidVersion));
    assert_eq!(Version::new(".."), Err(DomainError::InvalidVersion));
    assert!(Version::new("1.0.0").is_ok());
}

#[test]
fn fs_atomic_helpers_write_publish_read_bounded_and_compare_sha256() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "waypoint-domain-fs-atomic-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("create temp root");

    let target = root.join("config.json");
    fs_atomic::write_atomic(&target, b"{\"v\":1}").expect("atomic write initial");
    assert_eq!(
        fs_atomic::read_bounded_regular_file(&target, 64).expect("read bounded"),
        b"{\"v\":1}"
    );
    fs_atomic::write_atomic(&target, b"{\"v\":2}").expect("atomic overwrite");
    assert_eq!(
        fs_atomic::read_bounded_regular_file(&target, 64).expect("read overwritten"),
        b"{\"v\":2}"
    );
    assert_eq!(
        fs_atomic::read_bounded_regular_file(&target, 3)
            .expect_err("reject oversized file")
            .kind(),
        std::io::ErrorKind::InvalidData
    );

    let immutable = root.join("rev-1.json");
    fs_atomic::write_new_immutable(&immutable, b"immutable-1").expect("write immutable");
    assert_eq!(
        fs_atomic::write_new_immutable(&immutable, b"immutable-2")
            .expect_err("reject overwrite of immutable file")
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        fs_atomic::read_bounded_regular_file(&immutable, 64).expect("read immutable"),
        b"immutable-1"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = root.join("link.json");
        symlink(&target, &link).expect("create symlink");
        assert_eq!(
            fs_atomic::read_bounded_regular_file(&link, 64)
                .expect_err("reject symlink read")
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert_eq!(
            fs_atomic::write_atomic(&link, b"nope")
                .expect_err("reject symlink write")
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
    }

    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    assert!(sha256_eq(&lower, &upper));
    assert!(!sha256_eq(&lower, &"cd".repeat(32)));
    assert!(!sha256_eq("short", "short"));

    std::fs::remove_dir_all(root).expect("clean temp root");
}

#[test]
fn preview_toggle_and_cascade_handle_transitive_dependencies_and_dependants() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let core = package_id("core-lib");
    let helper = package_id("helper-lib");
    let feature = package_id("feature-mod");
    let unrelated = package_id("unrelated-mod");

    profile
        .upsert_mod(unrelated.clone(), entry(true))
        .expect("upsert unrelated");
    profile
        .upsert_mod(core.clone(), entry(false))
        .expect("upsert core");
    let mut helper_entry = entry(false);
    helper_entry.dependencies.push(core.clone());
    profile
        .upsert_mod(helper.clone(), helper_entry)
        .expect("upsert helper");
    let mut feature_entry = entry(false);
    feature_entry.dependencies.push(helper.clone());
    feature_entry.dependencies.push(core.clone());
    profile
        .upsert_mod(feature.clone(), feature_entry)
        .expect("upsert feature");

    assert_eq!(
        profile.preview_toggle(&package_id("unknown"), true),
        Err(DomainError::UnknownPackage)
    );

    let already = profile
        .preview_toggle(&unrelated, true)
        .expect("already enabled preview");
    assert!(already.already_in_state);
    assert!(already.dependencies_to_enable.is_empty());

    let enable_preview = profile
        .preview_toggle(&feature, true)
        .expect("preview cascade enable");
    assert!(!enable_preview.already_in_state);
    assert_eq!(
        enable_preview.dependencies_to_enable,
        vec![core.clone(), helper.clone()]
    );
    assert!(enable_preview.missing_dependencies.is_empty());
    assert!(enable_preview.dependants_to_disable.is_empty());

    assert_eq!(
        profile.set_enabled_with_cascade(&feature, true, false),
        Err(DomainError::DependencyDisabled(helper.clone()))
    );

    let enabled = profile
        .set_enabled_with_cascade(&feature, true, true)
        .expect("cascade enable");
    assert_eq!(enabled, vec![core.clone(), helper.clone(), feature.clone()]);
    assert_eq!(
        profile.load_order,
        vec![
            unrelated.clone(),
            core.clone(),
            helper.clone(),
            feature.clone(),
        ]
    );
    profile.validate().expect("profile valid after cascade");

    let disable_preview = profile
        .preview_toggle(&core, false)
        .expect("preview cascade disable");
    assert_eq!(
        disable_preview.dependants_to_disable,
        vec![feature.clone(), helper.clone()]
    );

    let disabled = profile
        .set_enabled_with_cascade(&core, false, true)
        .expect("cascade disable");
    assert_eq!(
        disabled,
        vec![feature.clone(), helper.clone(), core.clone()]
    );
    assert_eq!(profile.load_order, vec![unrelated]);
    profile.validate().expect("profile valid after disable");
}

#[test]
fn preview_toggle_and_cascade_handle_missing_dependencies_and_cycles_without_mutation() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let broken = package_id("broken-mod");
    let missing_a = package_id("missing-a");
    let missing_b = package_id("missing-b");
    let bridge = package_id("bridge-lib");

    let mut bridge_entry = entry(false);
    bridge_entry.dependencies.push(missing_a.clone());
    profile
        .upsert_mod(bridge.clone(), bridge_entry)
        .expect("upsert bridge");
    let mut broken_entry = entry(false);
    broken_entry.dependencies.push(missing_b.clone());
    broken_entry.dependencies.push(bridge.clone());
    profile
        .upsert_mod(broken.clone(), broken_entry)
        .expect("upsert broken");

    let preview = profile
        .preview_toggle(&broken, true)
        .expect("preview with missing deps");
    assert_eq!(
        preview.missing_dependencies,
        vec![missing_a.clone(), missing_b]
    );
    let before = profile.clone();
    assert_eq!(
        profile.set_enabled_with_cascade(&broken, true, true),
        Err(DomainError::MissingDependency(missing_a))
    );
    assert_eq!(profile, before);

    let cyc_a = package_id("cycle-a");
    let cyc_b = package_id("cycle-b");
    let mut a_entry = entry(false);
    a_entry.dependencies.push(cyc_b.clone());
    let mut b_entry = entry(false);
    b_entry.dependencies.push(cyc_a.clone());
    profile
        .upsert_mod(cyc_a.clone(), a_entry)
        .expect("upsert cyc a");
    profile
        .upsert_mod(cyc_b.clone(), b_entry)
        .expect("upsert cyc b");

    let cycle_preview = profile
        .preview_toggle(&cyc_a, true)
        .expect("preview cycle safely");
    assert_eq!(cycle_preview.dependencies_to_enable, vec![cyc_b]);
    let before_cycle = profile.clone();
    assert_eq!(
        profile.set_enabled_with_cascade(&cyc_a, true, true),
        Err(DomainError::DependencyOrder)
    );
    assert_eq!(profile, before_cycle);
}

#[test]
fn set_all_enabled_enables_valid_closure_skips_missing_and_cycles_and_disables_all() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let first = package_id("first-enabled");
    let base = package_id("zeta-base");
    let child = package_id("alpha-child");
    let broken = package_id("broken-mod");
    let broken_dep = package_id("broken-dependent");
    let missing = package_id("missing-lib");
    let cyc_a = package_id("cycle-a");
    let cyc_b = package_id("cycle-b");

    profile
        .upsert_mod(first.clone(), entry(true))
        .expect("upsert first");
    profile
        .upsert_mod(base.clone(), entry(false))
        .expect("upsert base");
    let mut child_entry = entry(false);
    child_entry.dependencies.push(base.clone());
    profile
        .upsert_mod(child.clone(), child_entry)
        .expect("upsert child");

    let mut broken_entry = entry(false);
    broken_entry.dependencies.push(missing.clone());
    profile
        .upsert_mod(broken.clone(), broken_entry)
        .expect("upsert broken");
    let mut broken_dep_entry = entry(false);
    broken_dep_entry.dependencies.push(broken.clone());
    profile
        .upsert_mod(broken_dep.clone(), broken_dep_entry)
        .expect("upsert broken dep");

    let mut cyc_a_entry = entry(false);
    cyc_a_entry.dependencies.push(cyc_b.clone());
    let mut cyc_b_entry = entry(false);
    cyc_b_entry.dependencies.push(cyc_a.clone());
    profile
        .upsert_mod(cyc_a.clone(), cyc_a_entry)
        .expect("upsert cyc a");
    profile
        .upsert_mod(cyc_b.clone(), cyc_b_entry)
        .expect("upsert cyc b");

    let enable_result = profile.set_all_enabled(true).expect("enable all eligible");
    assert!(enable_result.enabled);
    assert_eq!(
        enable_result.changed_packages,
        vec![base.clone(), child.clone()]
    );
    assert_eq!(
        enable_result.skipped_missing_dependencies.get(&broken),
        Some(&vec![missing.clone()])
    );
    assert_eq!(
        enable_result.skipped_missing_dependencies.get(&broken_dep),
        Some(&vec![missing])
    );
    assert!(!profile.mods[&cyc_a].enabled);
    assert!(!profile.mods[&cyc_b].enabled);
    assert_eq!(
        profile.load_order,
        vec![first.clone(), base.clone(), child.clone()]
    );
    profile.validate().expect("valid after bulk enable");

    let disable_result = profile.set_all_enabled(false).expect("disable all");
    assert!(!disable_result.enabled);
    assert_eq!(disable_result.changed_packages, vec![first, base, child]);
    assert!(disable_result.skipped_missing_dependencies.is_empty());
    assert!(profile.load_order.is_empty());
    assert!(profile.mods.values().all(|item| !item.enabled));
    profile.validate().expect("valid after bulk disable");
}

#[test]
fn move_in_load_order_clamps_valid_moves_and_rejects_dependency_violations() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let lib = package_id("lib");
    let mod_a = package_id("mod-a");
    let mod_b = package_id("mod-b");
    let disabled = package_id("disabled-mod");

    profile
        .upsert_mod(lib.clone(), entry(true))
        .expect("upsert lib");
    let mut a_entry = entry(true);
    a_entry.dependencies.push(lib.clone());
    profile
        .upsert_mod(mod_a.clone(), a_entry)
        .expect("upsert mod a");
    profile
        .upsert_mod(mod_b.clone(), entry(true))
        .expect("upsert mod b");
    profile
        .upsert_mod(disabled.clone(), entry(false))
        .expect("upsert disabled");

    assert_eq!(
        profile.move_in_load_order(&package_id("unknown"), 0),
        Err(DomainError::UnknownPackage)
    );
    assert_eq!(
        profile.move_in_load_order(&disabled, 0),
        Err(DomainError::InvalidLoadOrder)
    );

    let reordered = profile
        .move_in_load_order(&mod_b, 0)
        .expect("move unrelated mod to front");
    assert_eq!(reordered, vec![mod_b.clone(), lib.clone(), mod_a.clone()]);

    let clamped = profile
        .move_in_load_order(&mod_b, 99)
        .expect("clamp target index to end");
    assert_eq!(clamped, vec![lib.clone(), mod_a.clone(), mod_b.clone()]);

    let before_invalid = profile.load_order.clone();
    assert_eq!(
        profile.move_in_load_order(&mod_a, 0),
        Err(DomainError::DependencyOrder)
    );
    assert_eq!(profile.load_order, before_invalid);
}

#[test]
fn valid_installation_id_enforces_prefix_length_and_lowercase_hex() {
    assert!(valid_installation_id("install-0123456789abcdef01234567"));
    assert!(!valid_installation_id("install-short"));
    assert!(!valid_installation_id(&format!(
        "install-{}",
        "A".repeat(24)
    )));
    assert!(!valid_installation_id(&format!("other-{}", "a".repeat(24))));
}

#[test]
fn apply_bulk_mod_action_handles_enable_disable_and_remove_atomically() {
    let mut profile =
        Profile::new(ProfileId::new("daily").expect("valid ID"), "Daily").expect("valid profile");
    let core = package_id("core-lib");
    let mid = package_id("mid-lib");
    let top = package_id("top-mod");
    let broken = package_id("broken-mod");
    let missing = package_id("missing-lib");
    let cyc_a = package_id("cycle-a");
    let cyc_b = package_id("cycle-b");

    profile
        .upsert_mod(core.clone(), entry(false))
        .expect("upsert core");
    let mut mid_entry = entry(false);
    mid_entry.dependencies.push(core.clone());
    profile
        .upsert_mod(mid.clone(), mid_entry)
        .expect("upsert mid");
    let mut top_entry = entry(false);
    top_entry.dependencies.push(mid.clone());
    profile
        .upsert_mod(top.clone(), top_entry)
        .expect("upsert top");
    profile
        .set_mod_config(&top, serde_json::json!({"enabled": true}))
        .expect("set top config");

    let mut broken_entry = entry(false);
    broken_entry.dependencies.push(missing);
    profile
        .upsert_mod(broken.clone(), broken_entry)
        .expect("upsert broken");

    let mut cyc_a_entry = entry(false);
    cyc_a_entry.dependencies.push(cyc_b.clone());
    let mut cyc_b_entry = entry(false);
    cyc_b_entry.dependencies.push(cyc_a.clone());
    profile
        .upsert_mod(cyc_a.clone(), cyc_a_entry)
        .expect("upsert cyc a");
    profile
        .upsert_mod(cyc_b.clone(), cyc_b_entry)
        .expect("upsert cyc b");

    // Unknown package fails cleanly without mutating state.
    let before = profile.clone();
    assert_eq!(
        profile.apply_bulk_mod_action(
            BulkModAction::Enable,
            &[core.clone(), package_id("nope")],
            true,
        ),
        Err(DomainError::UnknownPackage)
    );
    assert_eq!(profile, before);

    // Enable without cascade skips disabled dependencies, missing dependencies, and cycles.
    let no_cascade = profile
        .apply_bulk_mod_action(
            BulkModAction::Enable,
            &[
                top.clone(),
                broken.clone(),
                cyc_a.clone(),
                cyc_b.clone(),
                top.clone(),
            ],
            false,
        )
        .expect("bulk enable without cascade");
    assert_eq!(no_cascade.action, BulkModAction::Enable);
    assert!(no_cascade.changed_packages.is_empty());
    assert!(no_cascade.affected_dependencies.is_empty());
    assert_eq!(
        no_cascade.skipped.get(&top).map(String::as_str),
        Some("dependency-disabled")
    );
    assert_eq!(
        no_cascade.skipped.get(&broken).map(String::as_str),
        Some("missing-dependency")
    );
    assert_eq!(
        no_cascade.skipped.get(&cyc_a).map(String::as_str),
        Some("dependency-cycle")
    );
    assert_eq!(
        no_cascade.skipped.get(&cyc_b).map(String::as_str),
        Some("dependency-cycle")
    );

    // Enable with cascade pulls in transitive dependencies in topological order.
    let cascade_enable = profile
        .apply_bulk_mod_action(
            BulkModAction::Enable,
            &[top.clone(), broken.clone(), cyc_a.clone()],
            true,
        )
        .expect("bulk enable with cascade");
    assert_eq!(
        cascade_enable.changed_packages,
        vec![core.clone(), mid.clone(), top.clone()]
    );
    assert_eq!(
        cascade_enable.affected_dependencies,
        vec![core.clone(), mid.clone()]
    );
    assert_eq!(
        cascade_enable.skipped.get(&broken).map(String::as_str),
        Some("missing-dependency")
    );
    assert_eq!(
        cascade_enable.skipped.get(&cyc_a).map(String::as_str),
        Some("dependency-cycle")
    );
    assert_eq!(
        profile.load_order,
        vec![core.clone(), mid.clone(), top.clone()]
    );
    profile.validate().expect("valid after bulk enable");

    // Disable without cascade skips mods required by unselected enabled dependants.
    let pair = [core.clone(), mid.clone()];
    let blocked_disable = profile
        .apply_bulk_mod_action(BulkModAction::Disable, &pair, false)
        .expect("bulk disable without cascade");
    assert!(blocked_disable.changed_packages.is_empty());
    assert_eq!(
        blocked_disable.skipped.get(&core).map(String::as_str),
        Some("required-by-dependent")
    );
    assert_eq!(
        blocked_disable.skipped.get(&mid).map(String::as_str),
        Some("required-by-dependent")
    );

    // Disable with cascade disables dependants before dependencies.
    let cascade_disable = profile
        .apply_bulk_mod_action(BulkModAction::Disable, std::slice::from_ref(&core), true)
        .expect("bulk disable with cascade");
    assert_eq!(
        cascade_disable.changed_packages,
        vec![top.clone(), mid.clone(), core.clone()]
    );
    assert_eq!(
        cascade_disable.affected_dependencies,
        vec![top.clone(), mid.clone()]
    );
    assert!(profile.load_order.is_empty());
    profile.validate().expect("valid after bulk disable");

    // Remove without cascade skips core when mid still depends on it.
    let blocked_remove = profile
        .apply_bulk_mod_action(BulkModAction::Remove, std::slice::from_ref(&core), false)
        .expect("bulk remove blocked");
    assert!(blocked_remove.changed_packages.is_empty());
    assert_eq!(
        blocked_remove.skipped.get(&core).map(String::as_str),
        Some("required-by-dependent")
    );

    // Removing a full selected chain (plus a closed cycle) cleans mods, config, and load_order.
    let removed = profile
        .apply_bulk_mod_action(
            BulkModAction::Remove,
            &[
                core.clone(),
                mid.clone(),
                top.clone(),
                cyc_a.clone(),
                cyc_b.clone(),
            ],
            false,
        )
        .expect("bulk remove chain and cycle");
    assert!(removed.skipped.is_empty());
    assert!(removed.affected_dependencies.is_empty());
    assert_eq!(
        removed.changed_packages,
        vec![
            top.clone(),
            mid.clone(),
            core.clone(),
            cyc_a.clone(),
            cyc_b.clone(),
        ]
    );
    assert!(!profile.mods.contains_key(&core));
    assert!(!profile.mods.contains_key(&mid));
    assert!(!profile.mods.contains_key(&top));
    assert!(!profile.mods.contains_key(&cyc_a));
    assert!(!profile.mods.contains_key(&cyc_b));
    assert!(!profile.mod_config.contains_key(&top));
    assert!(profile.mods.contains_key(&broken));
    profile.validate().expect("valid after bulk remove");
}

#[test]
fn fs_atomic_nofollow_and_write_atomic_with_protect_targets_and_cleanup() {
    use std::{
        io::{Read, Write},
        time::{SystemTime, UNIX_EPOCH},
    };

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "waypoint-domain-nofollow-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).expect("create temp root");

    let dir_meta = std::fs::symlink_metadata(&root).expect("stat temp root");
    assert!(fs_atomic::is_non_symlink_directory(&dir_meta));
    assert!(!fs_atomic::is_non_symlink_regular_file(&dir_meta));

    let target = root.join("payload.bin");
    let written = fs_atomic::write_atomic_with(&target, |file| -> std::io::Result<usize> {
        file.write_all(b"streamed-payload")?;
        Ok(16)
    })
    .expect("write_atomic_with succeeds");
    assert_eq!(written, 16);

    let file_meta = std::fs::symlink_metadata(&target).expect("stat payload");
    assert!(fs_atomic::is_non_symlink_regular_file(&file_meta));
    assert!(!fs_atomic::is_non_symlink_directory(&file_meta));

    let mut opened = fs_atomic::open_regular_file_nofollow(&target).expect("open nofollow");
    let mut buf = Vec::new();
    opened.read_to_end(&mut buf).expect("read opened file");
    assert_eq!(buf, b"streamed-payload");

    // Failed closure leaves original file intact and cleans temp files.
    let failed: Result<(), std::io::Error> = fs_atomic::write_atomic_with(&target, |file| {
        file.write_all(b"partial-bad")?;
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "simulated failure",
        ))
    });
    assert!(failed.is_err());
    assert_eq!(
        fs_atomic::read_bounded_regular_file(&target, 64).expect("original intact"),
        b"streamed-payload"
    );
    let temp_leftovers: Vec<_> = std::fs::read_dir(&root)
        .expect("read temp dir")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(temp_leftovers.is_empty());

    // Directory is rejected by open_regular_file_nofollow.
    assert_eq!(
        fs_atomic::open_regular_file_nofollow(&root)
            .expect_err("reject directory")
            .kind(),
        std::io::ErrorKind::InvalidInput
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = root.join("link.bin");
        symlink(&target, &link).expect("create symlink");
        assert_eq!(
            fs_atomic::open_regular_file_nofollow(&link)
                .expect_err("reject symlink")
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
    }

    std::fs::remove_dir_all(root).expect("clean temp root");
}
