use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    DiscoveryError, GameIdentityAdapter, GameRuntimeInspection, IdentityEvidence, IdentityStatus,
    InstallSource, InstallationLaunchOptions, InstallationRegistry, ProviderObservation,
    build_launch_plan, hex_lower, installation_id, is_valid_product_id, parse_launch_args,
    validate_dll_override, validate_record,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use waypoint_domain::GameId;

static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn temporary_root(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "waypoint-discovery-{label}-{}-{}",
        std::process::id(),
        TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).expect("create test root");
    path
}

#[test]
fn library_scan_groups_programs_and_stops_at_application_bundles() {
    let root = temporary_root("collection");
    let games = root.join("Games");
    let app = games.join("Example/Example.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/Info.plist"), b"fixture").unwrap();
    fs::create_dir_all(games.join("Another")).unwrap();
    for exe in ["Another.exe", "launcher.exe"] {
        fs::write(games.join("Another").join(exe), b"fixture").unwrap();
    }
    let mut registry = InstallationRegistry::open(root.join("data")).unwrap();
    registry.add_manual(&games).unwrap();
    let direct = registry.add_manual(&app).unwrap();
    assert_eq!(direct.display_name, "Example");
    assert_eq!(registry.list().len(), 2);
    assert!(registry.list().iter().all(|item| item.game_id.is_none()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn manual_folders_remain_unidentified_and_removal_only_changes_waypoint_data() {
    let root = temporary_root("registry");
    let game = root.join("game");
    fs::create_dir(&game).expect("create game directory");
    fs::write(game.join("game.bin"), b"fixture").expect("write game fixture");

    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let installation = registry.add_manual(&game).expect("add game install");
    assert!(installation.is_present());
    assert_eq!(installation.identity_status, IdentityStatus::Unidentified);
    assert_eq!(installation.game_id, None);
    assert_eq!(registry.selected_id(), None);
    registry
        .select(&installation.id)
        .expect("select installation");

    let mut reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
    assert_eq!(reloaded.selected_id(), Some(installation.id.as_str()));
    assert!(
        reloaded
            .remove(&installation.id)
            .expect("remove registry entry")
    );
    assert!(
        game.join("game.bin").is_file(),
        "removing a library entry must leave game files untouched"
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn bundled_identity_adapter_can_promote_and_revoke_identity_with_provenance() {
    struct ExampleAdapter(bool);

    impl GameIdentityAdapter for ExampleAdapter {
        fn id(&self) -> &str {
            "example-adapter"
        }

        fn version(&self) -> &str {
            "1.2.3"
        }

        fn identify(&self, _installation_path: &std::path::Path) -> Option<GameId> {
            self.0
                .then(|| GameId::new("example-game").expect("valid game ID"))
        }
    }

    let root = temporary_root("adapter-identity");
    let game = root.join("game");
    fs::create_dir(&game).expect("create game directory");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let source = InstallSource::provider("test-store").expect("valid source");
    let installation = registry
        .record_provider_observations([ProviderObservation {
            source: source.clone(),
            product_id: "product-42".to_owned(),
            display_name: "Example title".to_owned(),
            path: game.clone(),
            build_id: None,
        }])
        .expect("record provider installation")
        .remove(0);
    let identified = registry
        .identify_with_adapter(&installation.id, &ExampleAdapter(true))
        .expect("adapter identity is persisted");
    assert_eq!(identified.game_id.as_deref(), Some("example-game"));
    assert_eq!(identified.identity_status, IdentityStatus::GameValidated);
    assert!(
        identified
            .identity_evidence
            .contains(&IdentityEvidence::GameAdapterMatch)
    );
    assert_eq!(
        identified.identity_adapter.as_ref().unwrap().adapter_id,
        "example-adapter"
    );
    assert!(validate_record(&identified).is_ok());

    let persisted =
        InstallationRegistry::open(root.join("data")).expect("reload verified identity");
    assert_eq!(persisted.list(), [identified]);

    let mut registry = persisted;
    let rediscovered = registry
        .record_provider_observations([ProviderObservation {
            source: source.clone(),
            product_id: "product-42".to_owned(),
            display_name: "Example title".to_owned(),
            path: game.clone(),
            build_id: Some("build-2".to_owned()),
        }])
        .expect("refresh store metadata");
    assert_eq!(
        rediscovered[0].identity_status,
        IdentityStatus::GameValidated
    );
    assert_eq!(rediscovered[0].game_id.as_deref(), Some("example-game"));

    let reset = registry
        .identify_with_adapter(&installation.id, &ExampleAdapter(false))
        .expect("stale identity is cleared");
    assert_eq!(reset.identity_status, IdentityStatus::ProviderReported);
    assert_eq!(reset.game_id, None);
    assert_eq!(reset.identity_adapter, None);
    assert!(
        !reset
            .identity_evidence
            .contains(&IdentityEvidence::GameAdapterMatch)
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn provider_observations_use_validated_provider_neutral_ids() {
    let root = temporary_root("provider-id");
    let game = root.join("install");
    fs::create_dir(&game).expect("create game directory");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let source = InstallSource::provider("gog-galaxy").expect("valid provider id");
    let discovered = registry
        .record_provider_observations([ProviderObservation {
            source,
            product_id: "product-42".to_owned(),
            display_name: "Example title".to_owned(),
            path: game.clone(),
            build_id: None,
        }])
        .expect("record provider observation");
    assert_eq!(discovered.len(), 1);
    let installation = &discovered[0];
    assert!(validate_record(installation).is_ok());
    assert_ne!(
        installation.id,
        installation_id("steam", &installation.path)
    );
    assert_eq!(installation.game_id, None);
    assert_eq!(
        installation.identity_status,
        IdentityStatus::ProviderReported
    );
    assert!(!is_valid_product_id("product id", "gog-galaxy"));
    assert!(InstallSource::provider("Bad Source").is_none());
    assert!(InstallSource::provider("manual").is_none());

    let mut reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
    assert_eq!(reloaded.list(), discovered);
    assert!(matches!(
        reloaded.record_provider_observations([ProviderObservation {
            source: InstallSource::provider("epic").expect("valid provider"),
            product_id: "bad id".to_owned(),
            display_name: "Invalid product".to_owned(),
            path: game,
            build_id: None,
        }]),
        Err(DiscoveryError::InvalidProviderObservation)
    ));
    assert_eq!(
        reloaded.list(),
        discovered,
        "invalid scans do not change the registry"
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn registry_migrates_the_previous_schema_without_preserving_unverified_identity_claims() {
    let root = temporary_root("migration");
    let data = root.join("data");
    fs::create_dir(&data).expect("create data directory");
    let game = root.join("selected-game");
    fs::create_dir(&game).expect("create selected folder");
    let old_id = format!(
        "legacy-install-{}",
        &hex_lower(&Sha256::digest(game.to_string_lossy().as_bytes()))[..24]
    );
    let old_record = json!({
        "schema_version": 1,
        "installations": [{
            "id": old_id,
            "game_id": "example-game",
            "display_name": "Example Game",
            "path": game,
            "source": "manual",
            "steam_app_id": null,
            "game_build": null,
            "identity_evidence": ["expected-executable-filename", "unity-data-directory"]
        }],
        "selected_installation_id": old_id
    });
    fs::write(
        data.join("installations.json"),
        serde_json::to_vec(&old_record).expect("encode v1 registry"),
    )
    .expect("write v1 registry");

    let mut registry = InstallationRegistry::open(&data).expect("open migrated registry");
    let installations = registry.list();
    assert_eq!(installations.len(), 1);
    let migrated = &installations[0];
    assert_eq!(migrated.id, installation_id("manual", &game));
    assert_eq!(migrated.game_id, None);
    assert_eq!(migrated.identity_status, IdentityStatus::Unidentified);
    assert_eq!(registry.selected_id(), Some(migrated.id.as_str()));
    registry
        .select(&migrated.id)
        .expect("persist migrated registry");
    let saved: serde_json::Value = serde_json::from_slice(
        &fs::read(data.join("installations.json")).expect("read migrated registry"),
    )
    .expect("parse migrated registry");
    assert_eq!(
        saved
            .get("schema_version")
            .and_then(serde_json::Value::as_u64),
        Some(4)
    );

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn manual_selection_rejects_files_and_symlink_directories() {
    let root = temporary_root("invalid");
    let file_path = root.join("not-a-folder");
    fs::write(&file_path, b"file").expect("write fixture file");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    assert!(matches!(
        registry.add_manual(&file_path),
        Err(DiscoveryError::InvalidPath)
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let target = root.join("target");
        let link = root.join("link");
        fs::create_dir(&target).expect("create target");
        symlink(&target, &link).expect("create symlink");
        assert!(matches!(
            registry.add_manual(&link),
            Err(DiscoveryError::InvalidPath)
        ));
    }
    fs::remove_dir_all(root).expect("remove test root");
}

#[cfg(unix)]
#[test]
fn registry_root_rejects_symlinks() {
    use std::os::unix::fs::symlink;

    let root = temporary_root("symlink");
    let target = root.join("target");
    let redirected = root.join("redirected");
    fs::create_dir(&target).expect("create target directory");
    symlink(&target, &redirected).expect("create registry symlink");

    assert!(matches!(
        InstallationRegistry::open(&redirected),
        Err(DiscoveryError::UnsafeRegistry)
    ));
    assert_eq!(fs::read_dir(&target).expect("read target").count(), 0);

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn manual_path_length_is_rejected_before_filesystem_access() {
    let root = temporary_root("long-path");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let oversized = PathBuf::from(format!("/{}", "a".repeat(32 * 1024)));
    assert!(matches!(
        registry.add_manual(oversized),
        Err(DiscoveryError::InvalidPath)
    ));
    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn multibyte_display_names_truncate_within_byte_limit_and_duplicate_paths_merge() {
    let root = temporary_root("utf8-and-dup");
    let game = root.join("unicode-game");
    fs::create_dir(&game).expect("create game directory");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let long_japanese = "ゲームタイトル".repeat(30);
    assert!(long_japanese.len() > 256);

    let source = InstallSource::provider("test-store").expect("valid source");
    let discovered = registry
        .record_provider_observations([
            ProviderObservation {
                source: source.clone(),
                product_id: "prod-1".to_owned(),
                display_name: long_japanese.clone(),
                path: game.clone(),
                build_id: None,
            },
            ProviderObservation {
                source,
                product_id: "prod-1".to_owned(),
                display_name: long_japanese,
                path: game,
                build_id: Some("build-9".to_owned()),
            },
        ])
        .expect("merge duplicate path observations and truncate multibyte name");
    assert_eq!(discovered.len(), 1);
    assert!(discovered[0].display_name.len() <= 256);
    assert_eq!(discovered[0].provider_build_id.as_deref(), Some("build-9"));
    assert!(validate_record(&discovered[0]).is_ok());

    fs::remove_dir_all(root).expect("remove test root");
}

#[cfg(unix)]
#[test]
fn manual_folder_scan_detects_macho_executables() {
    use std::os::unix::fs::PermissionsExt;

    let root = temporary_root("macho-scan");
    let collection = root.join("Games");
    let game_dir = collection.join("MachoGame");
    fs::create_dir_all(&game_dir).expect("create game dir");
    let binary = game_dir.join("MachoGame");
    fs::write(&binary, [0xcf, 0xfa, 0xed, 0xfe, 0x00, 0x00, 0x00, 0x00]).expect("write macho");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).expect("chmod executable");

    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let added = registry.add_manual(&collection).expect("scan collection");
    assert_eq!(added.display_name, "MachoGame");
    assert_eq!(registry.list().len(), 1);

    fs::remove_dir_all(root).expect("remove test root");
}

fn synthetic_pe(machine: u16, optional_magic: u16) -> Vec<u8> {
    let mut bytes = vec![0_u8; 0x100];
    bytes[0] = b'M';
    bytes[1] = b'Z';
    let pe_offset = 0x80_u32;
    bytes[60..64].copy_from_slice(&pe_offset.to_le_bytes());
    let off = pe_offset as usize;
    bytes[off..off + 4].copy_from_slice(b"PE\0\0");
    bytes[off + 4..off + 6].copy_from_slice(&machine.to_le_bytes());
    bytes[off + 20..off + 22].copy_from_slice(&2_u16.to_le_bytes());
    bytes[off + 22..off + 24].copy_from_slice(&0x0002_u16.to_le_bytes());
    bytes[off + 24..off + 26].copy_from_slice(&optional_magic.to_le_bytes());
    bytes
}

fn synthetic_elf(class: u8, e_type: u16, machine: u16) -> Vec<u8> {
    let mut bytes = vec![0_u8; 64];
    bytes[0..4].copy_from_slice(b"\x7fELF");
    bytes[4] = class;
    bytes[5] = 1;
    bytes[16..18].copy_from_slice(&e_type.to_le_bytes());
    bytes[18..20].copy_from_slice(&machine.to_le_bytes());
    bytes
}

fn synthetic_elf64(machine: u16) -> Vec<u8> {
    synthetic_elf(2, 3, machine)
}

fn synthetic_macho64(cputype: u32) -> Vec<u8> {
    let mut bytes = vec![0_u8; 32];
    bytes[0..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
    bytes[4..8].copy_from_slice(&cputype.to_le_bytes());
    bytes[12..16].copy_from_slice(&2_u32.to_le_bytes());
    bytes
}

fn synthetic_macho_universal(cputypes: &[u32]) -> Vec<u8> {
    let mut bytes = vec![0_u8; 8 + cputypes.len() * 20];
    bytes[0..4].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
    bytes[4..8].copy_from_slice(&(cputypes.len() as u32).to_be_bytes());
    for (index, cputype) in cputypes.iter().enumerate() {
        let offset = 8 + index * 20;
        bytes[offset..offset + 4].copy_from_slice(&cputype.to_be_bytes());
    }
    bytes
}

#[test]
fn runtime_inspector_parses_pe_elf_and_macho_headers() {
    use super::inspect::parse_binary_header;

    assert_eq!(
        parse_binary_header(&synthetic_pe(0x8664, 0x020b)),
        Some(("pe64", vec!["x86_64".to_owned()]))
    );
    assert_eq!(
        parse_binary_header(&synthetic_pe(0x014c, 0x010b)),
        Some(("pe32", vec!["x86".to_owned()]))
    );
    assert_eq!(
        parse_binary_header(&synthetic_elf64(0x003e)),
        Some(("elf64", vec!["x86_64".to_owned()]))
    );
    assert_eq!(
        parse_binary_header(&synthetic_macho64(0x0100_000c)),
        Some(("macho-arm64", vec!["arm64".to_owned()]))
    );
    assert_eq!(
        parse_binary_header(&synthetic_macho64(0x0100_0007)),
        Some(("macho-x86_64", vec!["x86_64".to_owned()]))
    );
    let universal = parse_binary_header(&synthetic_macho_universal(&[0x0100_0007, 0x0100_000c]));
    let expected_archs = vec!["arm64".to_owned(), "x86_64".to_owned()];
    assert_eq!(universal, Some(("macho-universal", expected_archs)));

    // ELF relocatable objects (ET_REL=1) and core dumps (ET_CORE=4) are ignored.
    assert_eq!(
        parse_binary_header(&synthetic_elf(2, 2, 0x003e)),
        Some(("elf64", vec!["x86_64".to_owned()]))
    );
    assert_eq!(parse_binary_header(&synthetic_elf(2, 1, 0x003e)), None);
    assert_eq!(parse_binary_header(&synthetic_elf(2, 4, 0x003e)), None);
}

#[test]
fn runtime_inspector_detects_unity_mono_il2cpp_godot_loaders_proton_and_rosetta() {
    use super::inspect::{inspect_installation_runtime, inspect_installation_runtime_for_host};

    let root = temporary_root("runtime-inspect");

    // 1. Unity Mono + BepInEx + Doorstop under Steam Proton layout.
    let proton_game = root.join("steamapps/common/MonoGame");
    let proton_pfx = root.join("steamapps/compatdata/413150/pfx");
    fs::create_dir_all(proton_game.join("MonoGame_Data/Managed")).expect("create mono data");
    fs::create_dir_all(proton_game.join("BepInEx/core")).expect("create bepinex");
    fs::create_dir_all(&proton_pfx).expect("create proton prefix");
    fs::write(
        proton_game.join("MonoGame.exe"),
        synthetic_pe(0x8664, 0x020b),
    )
    .expect("write pe64");
    fs::write(
        proton_game.join("MonoGame_Data/Managed/Assembly-CSharp.dll"),
        b"managed",
    )
    .expect("write assembly");
    fs::write(proton_game.join("doorstop_config.ini"), b"[General]").expect("write doorstop");

    let mono_linux =
        inspect_installation_runtime_for_host(&proton_game, Some(413150), "linux", "x86_64");
    assert_eq!(mono_linux.executable_format.as_deref(), Some("pe64"));
    assert_eq!(mono_linux.architectures, vec!["x86_64".to_owned()]);
    assert_eq!(
        mono_linux.primary_executable.as_deref(),
        Some("MonoGame.exe")
    );
    assert_eq!(mono_linux.engine, "unity-mono");
    assert_eq!(mono_linux.runtime, "mono");
    assert_eq!(mono_linux.execution_environment, "steam-proton");
    assert_eq!(
        mono_linux.detected_loaders,
        vec!["bepinex".to_owned(), "unity-doorstop".to_owned()]
    );
    let root_text = root.to_string_lossy();
    assert!(
        mono_linux
            .evidence
            .iter()
            .all(|line| !line.contains(root_text.as_ref()))
    );

    let mono_windows =
        inspect_installation_runtime_for_host(&proton_game, Some(413150), "windows", "x86_64");
    assert_eq!(mono_windows.execution_environment, "native");

    // 2. Unity IL2CPP fixture.
    let il2cpp_game = root.join("Il2CppGame");
    fs::create_dir_all(il2cpp_game.join("Game_Data/il2cpp_data/Metadata")).expect("create il2cpp");
    fs::write(il2cpp_game.join("Game.exe"), synthetic_pe(0x8664, 0x020b)).expect("write exe");
    fs::write(il2cpp_game.join("GameAssembly.dll"), b"il2cpp").expect("write gameassembly");
    fs::write(
        il2cpp_game.join("Game_Data/il2cpp_data/Metadata/global-metadata.dat"),
        b"meta",
    )
    .expect("write metadata");
    let il2cpp = inspect_installation_runtime(&il2cpp_game, None);
    assert_eq!(il2cpp.engine, "unity-il2cpp");
    assert_eq!(il2cpp.runtime, "il2cpp");

    // 3. Godot + GDWeave + ELF64 fixture.
    let godot_game = root.join("GodotGame");
    fs::create_dir_all(godot_game.join("GDWeave")).expect("create gdweave");
    let elf_bytes = synthetic_elf64(0x003e);
    fs::write(godot_game.join("GodotGame.x86_64"), elf_bytes).expect("write elf");
    fs::write(godot_game.join("GodotGame.pck"), b"GDPC").expect("write pck");
    let godot = inspect_installation_runtime_for_host(&godot_game, None, "linux", "x86_64");
    assert_eq!(godot.executable_format.as_deref(), Some("elf64"));
    assert_eq!(godot.engine, "godot");
    assert_eq!(godot.runtime, "gdscript-native");
    assert_eq!(godot.execution_environment, "native");
    assert_eq!(godot.detected_loaders, vec!["gdweave".to_owned()]);

    // 4. macOS Rosetta vs Universal bundle fixture.
    let rosetta_app = root.join("RosettaGame.app");
    fs::create_dir_all(rosetta_app.join("Contents/MacOS")).expect("create app bundle");
    fs::write(
        rosetta_app.join("Contents/MacOS/RosettaGame"),
        synthetic_macho64(0x0100_0007),
    )
    .expect("write x86_64 macho");
    let rosetta = inspect_installation_runtime_for_host(&rosetta_app, None, "macos", "aarch64");
    assert_eq!(rosetta.executable_format.as_deref(), Some("macho-x86_64"));
    assert_eq!(rosetta.execution_environment, "macos-rosetta");

    let universal_app = root.join("UniversalGame.app");
    fs::create_dir_all(universal_app.join("Contents/MacOS")).expect("create universal bundle");
    fs::write(
        universal_app.join("Contents/MacOS/UniversalGame"),
        synthetic_macho_universal(&[0x0100_0007, 0x0100_000c]),
    )
    .expect("write universal macho");
    let universal = inspect_installation_runtime_for_host(&universal_app, None, "macos", "aarch64");
    assert_eq!(
        universal.executable_format.as_deref(),
        Some("macho-universal")
    );
    assert_eq!(universal.execution_environment, "native");

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn runtime_inspector_checks_binary_architecture_against_host_architecture() {
    use super::inspect::inspect_installation_runtime_for_host;

    let root = temporary_root("runtime-arch");
    let env = |dir: &std::path::Path, os: &str, arch: &str| {
        inspect_installation_runtime_for_host(dir, None, os, arch).execution_environment
    };

    // macOS: arm64-only Mach-O on x86_64 host is incompatible; universal is native.
    let arm64_app = root.join("Arm64Game.app");
    fs::create_dir_all(arm64_app.join("Contents/MacOS")).expect("create arm64 app");
    let bin = arm64_app.join("Contents/MacOS/Arm64Game");
    fs::write(bin, synthetic_macho64(0x0100_000c)).expect("write arm64 macho");
    assert_eq!(env(&arm64_app, "macos", "x86_64"), "incompatible-arch");
    assert_eq!(env(&arm64_app, "macos", "aarch64"), "native");

    let uni_app = root.join("Universal.app");
    fs::create_dir_all(uni_app.join("Contents/MacOS")).expect("create universal app");
    let bin = uni_app.join("Contents/MacOS/Universal");
    let uni_bytes = synthetic_macho_universal(&[0x0100_0007, 0x0100_000c]);
    fs::write(bin, uni_bytes).expect("write universal macho");
    assert_eq!(env(&uni_app, "macos", "x86_64"), "native");

    // Linux: x86_64 ELF on aarch64 is incompatible; x86 ELF32 on x86_64 is native multilib.
    let elf_x64 = root.join("ElfX64");
    fs::create_dir_all(&elf_x64).expect("create elf x64 dir");
    let bin = elf_x64.join("game.x86_64");
    fs::write(bin, synthetic_elf64(0x003e)).expect("write elf64");
    assert_eq!(env(&elf_x64, "linux", "aarch64"), "incompatible-arch");

    let elf_arm = root.join("ElfArm64");
    fs::create_dir_all(&elf_arm).expect("create elf arm64 dir");
    let bin = elf_arm.join("game.arm64");
    fs::write(bin, synthetic_elf64(0x00b7)).expect("write arm64 elf");
    assert_eq!(env(&elf_arm, "linux", "aarch64"), "native");
    assert_eq!(env(&elf_arm, "linux", "x86_64"), "incompatible-arch");

    let elf32 = root.join("ElfX86");
    fs::create_dir_all(&elf32).expect("create elf32 dir");
    let bin = elf32.join("game.x86");
    fs::write(bin, synthetic_elf(1, 2, 0x0003)).expect("write elf32");
    assert_eq!(env(&elf32, "linux", "x86_64"), "native");

    // Windows: arm64 PE on x86_64 is incompatible; x86/x86_64 PE on aarch64 is emulated.
    let pe_arm = root.join("WinArm64");
    fs::create_dir_all(&pe_arm).expect("create pe arm64 dir");
    let bin = pe_arm.join("Game.exe");
    fs::write(bin, synthetic_pe(0xaa64, 0x020b)).expect("write arm64 pe");
    assert_eq!(env(&pe_arm, "windows", "x86_64"), "incompatible-arch");
    assert_eq!(env(&pe_arm, "windows", "aarch64"), "native");

    let pe_x64 = root.join("WinX64");
    fs::create_dir_all(&pe_x64).expect("create pe x64 dir");
    let bin = pe_x64.join("Game.exe");
    fs::write(bin, synthetic_pe(0x8664, 0x020b)).expect("write x64 pe");
    assert_eq!(env(&pe_x64, "windows", "aarch64"), "windows-emulation");

    let pe_x86 = root.join("WinX86");
    fs::create_dir_all(&pe_x86).expect("create pe x86 dir");
    let bin = pe_x86.join("Game.exe");
    fs::write(bin, synthetic_pe(0x014c, 0x010b)).expect("write x86 pe");
    assert_eq!(env(&pe_x86, "windows", "x86_64"), "native");
    assert_eq!(env(&pe_x86, "windows", "aarch64"), "windows-emulation");

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn validate_dll_override_normalizes_valid_names_and_rejects_injection() {
    assert_eq!(
        validate_dll_override("winhttp").expect("plain name"),
        "winhttp"
    );
    assert_eq!(
        validate_dll_override("  WINHTTP.DLL  ").expect("uppercase with .dll"),
        "winhttp"
    );
    assert_eq!(
        validate_dll_override("version.dll").expect("version dll"),
        "version"
    );
    assert_eq!(
        validate_dll_override("bink2w64_proxy").expect("underscore name"),
        "bink2w64_proxy"
    );

    for bad in [
        "",
        "   ",
        ".dll",
        "winhttp=n,b",
        "winhttp;evil",
        "../winhttp",
        "win http",
        "winhttp\n",
        "-bad",
        "あいう.dll",
    ] {
        assert!(validate_dll_override(bad).is_err(), "bad: {bad:?}");
    }
}

#[test]
fn parse_launch_args_splits_env_wrappers_and_args_and_rejects_shell_syntax() {
    let empty = parse_launch_args("   ").expect("parse empty");
    assert!(empty.env_vars.is_empty());
    assert!(empty.wrapper_prefix.is_empty());
    assert!(empty.args.is_empty());

    let raw_proton = concat!(
        r#"PROTON_LOG=1 WINEDLLOVERRIDES="winhttp=n,b" "#,
        r#"gamemoderun %command% --profile "My Setup" -popupwindow"#,
    );
    let proton = parse_launch_args(raw_proton).expect("parse proton args");
    assert_eq!(
        proton.env_vars.get("PROTON_LOG").map(String::as_str),
        Some("1")
    );
    assert_eq!(
        proton.env_vars.get("WINEDLLOVERRIDES").map(String::as_str),
        Some("winhttp=n,b")
    );
    assert_eq!(proton.wrapper_prefix, vec!["gamemoderun".to_owned()]);
    assert_eq!(
        proton.args,
        vec![
            "--profile".to_owned(),
            "My Setup".to_owned(),
            "-popupwindow".to_owned(),
        ]
    );

    let simple = parse_launch_args("MANGOHUD=1 --skip-intro -width=1920").expect("parse simple");
    assert_eq!(
        simple.env_vars.get("MANGOHUD").map(String::as_str),
        Some("1")
    );
    assert!(simple.wrapper_prefix.is_empty());
    assert_eq!(
        simple.args,
        vec!["--skip-intro".to_owned(), "-width=1920".to_owned()]
    );

    for invalid in [
        "foo; rm -rf /",
        "foo | cat",
        "foo && bar",
        r#"--arg "$(whoami)""#,
        "--arg `id`",
        "\"unterminated",
        "line1\nline2",
        "%command% %command%",
        "trailing\\",
    ] {
        assert!(parse_launch_args(invalid).is_err(), "bad: {invalid:?}");
    }
}

#[test]
fn build_launch_plan_suggests_proton_dlls_and_formats_steam_preview() {
    let root = temporary_root("launch-plan");
    let game = root.join("game");
    fs::create_dir(&game).expect("create game dir");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let installation = registry
        .record_provider_observations([ProviderObservation {
            source: InstallSource::steam(),
            product_id: "413150".to_owned(),
            display_name: "Example Game".to_owned(),
            path: game,
            build_id: None,
        }])
        .expect("record steam install")
        .remove(0);

    let bepinex_proton = GameRuntimeInspection {
        executable_format: Some("pe64".to_owned()),
        architectures: vec!["x86_64".to_owned()],
        primary_executable: Some("Game.exe".to_owned()),
        engine: "unity-mono".to_owned(),
        runtime: "mono".to_owned(),
        execution_environment: "steam-proton".to_owned(),
        detected_loaders: vec!["bepinex".to_owned(), "unity-doorstop".to_owned()],
        evidence: Vec::new(),
    };
    let plan = build_launch_plan(&installation, Some(&bepinex_proton), "linux")
        .expect("build bepinex proton plan");
    assert!(plan.uses_proton_or_wine);
    assert_eq!(plan.suggested_dll_override.as_deref(), Some("winhttp"));
    assert_eq!(plan.effective_dll_override.as_deref(), Some("winhttp"));
    assert_eq!(
        plan.steam_launch_options_preview.as_deref(),
        Some(r#"WINEDLLOVERRIDES="winhttp=n,b" %command%"#)
    );

    let lovely_proton = GameRuntimeInspection {
        detected_loaders: vec!["lovely".to_owned()],
        ..bepinex_proton.clone()
    };
    let lovely_plan = build_launch_plan(&installation, Some(&lovely_proton), "linux")
        .expect("build lovely proton plan");
    assert_eq!(
        lovely_plan.suggested_dll_override.as_deref(),
        Some("version")
    );
    assert_eq!(
        lovely_plan.steam_launch_options_preview.as_deref(),
        Some(r#"WINEDLLOVERRIDES="version=n,b" %command%"#)
    );

    // Native Windows host does not emit WINEDLLOVERRIDES.
    let windows_native = GameRuntimeInspection {
        execution_environment: "native".to_owned(),
        ..bepinex_proton
    };
    let win_plan =
        build_launch_plan(&installation, Some(&windows_native), "windows").expect("windows plan");
    assert!(!win_plan.uses_proton_or_wine);
    assert_eq!(win_plan.suggested_dll_override, None);
    assert_eq!(win_plan.effective_dll_override, None);
    assert_eq!(win_plan.steam_launch_options_preview, None);

    // Explicit launch options persist atomically across reload and survive provider re-scan.
    let custom_args = r#"WINEDLLOVERRIDES="dinput8=n,b" %command% --skip-intro"#.to_owned();
    let updated = registry
        .set_launch_options(
            &installation.id,
            InstallationLaunchOptions {
                custom_args,
                proton_dll_override: Some("WINHTTP.DLL".to_owned()),
            },
        )
        .expect("persist launch options");
    assert_eq!(
        updated.launch_options.proton_dll_override.as_deref(),
        Some("winhttp")
    );

    let merged = build_launch_plan(&updated, Some(&lovely_proton), "linux")
        .expect("merge explicit dll override with custom WINEDLLOVERRIDES");
    assert_eq!(merged.effective_dll_override.as_deref(), Some("winhttp"));
    assert_eq!(
        merged.env_vars.get("WINEDLLOVERRIDES").map(String::as_str),
        Some("dinput8=n,b;winhttp=n,b")
    );
    assert_eq!(
        merged.steam_launch_options_preview.as_deref(),
        Some(r#"WINEDLLOVERRIDES="dinput8=n,b;winhttp=n,b" %command% --skip-intro"#)
    );

    // Invalid launch options are rejected without modifying stored state.
    assert!(matches!(
        registry.set_launch_options(
            &installation.id,
            InstallationLaunchOptions {
                custom_args: "bad;command".to_owned(),
                proton_dll_override: None,
            },
        ),
        Err(DiscoveryError::InvalidLaunchOptions(_))
    ));

    let reloaded = InstallationRegistry::open(root.join("data")).expect("reload registry");
    assert_eq!(reloaded.list()[0].launch_options, updated.launch_options);

    fs::remove_dir_all(root).expect("remove test root");
}

#[test]
fn steam_launch_options_preview_quotes_shell_metacharacters_and_literal_placeholder() {
    let root = temporary_root("launch-preview-quoting");
    let game = root.join("game");
    fs::create_dir(&game).expect("create game dir");
    let mut registry = InstallationRegistry::open(root.join("data")).expect("open registry");
    let mut installation = registry
        .add_manual(&game)
        .expect("add manual game installation");

    let cases = [
        ("';id'", r#"";id""#),
        ("FOO='a|id'", r#"FOO="a|id" %command%"#),
        (r#"--name "O'Reilly""#, r#"--name "O'Reilly""#),
        (r#""%command%""#, r#""%command%""#),
        (
            "FOO=bar --skip-intro --windowed",
            "FOO=bar %command% --skip-intro --windowed",
        ),
        (
            r#"FOO='a|id' '%command%' %command% ';id' --name "O'Reilly" "%command%""#,
            r#"FOO="a|id" "%command%" %command% ";id" --name "O'Reilly" "%command%""#,
        ),
    ];

    for (input, expected_preview) in cases {
        installation.launch_options = InstallationLaunchOptions {
            custom_args: input.to_owned(),
            proton_dll_override: None,
        };
        let plan = build_launch_plan(&installation, None, "linux").expect("build launch plan");
        assert_eq!(
            plan.steam_launch_options_preview.as_deref(),
            Some(expected_preview),
            "unexpected preview for {input:?}"
        );
        let reparsed = parse_launch_args(expected_preview).expect("reparse formatted preview");
        assert_eq!(reparsed.env_vars, plan.env_vars, "env: {input}");
        assert_eq!(
            reparsed.wrapper_prefix,
            plan.wrapper_prefix,
            "wrapper mismatch for {input}"
        );
        assert_eq!(reparsed.args, plan.args, "args: {input}");
    }

    fs::remove_dir_all(root).expect("remove test root");
}
