//! Read-only binary header, game engine, loader, and execution-environment inspector.

use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    io::Read,
    path::Path,
};

use serde::{Deserialize, Serialize};
use waypoint_domain::fs_atomic;

use super::validation::real_directory;

const MAX_INSPECT_ENTRIES: usize = 2048;
const MAX_INSPECT_DEPTH: usize = 4;
const MAX_HEADER_BYTES: usize = 4096;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameRuntimeInspection {
    pub executable_format: Option<String>,
    pub architectures: Vec<String>,
    pub primary_executable: Option<String>,
    pub engine: String,
    pub runtime: String,
    pub execution_environment: String,
    pub detected_loaders: Vec<String>,
    pub evidence: Vec<String>,
}

struct BinaryCandidate {
    relative_path: String,
    depth: usize,
    is_helper: bool,
    is_macos_bundle_binary: bool,
    file_size: u64,
    format: &'static str,
    architectures: Vec<String>,
}

#[derive(Default)]
struct ScanMarkers {
    has_unity_mono: bool,
    has_unity_il2cpp: bool,
    has_unity_player: bool,
    has_godot_pck: bool,
    has_unreal_markers: bool,
    has_version_dll: bool,
    has_lovely_marker: bool,
    has_liblovely: bool,
    loaders: BTreeSet<String>,
}

/// Inspect an installation directory read-only with strict walk and header bounds.
///
/// The returned observations are descriptive evidence only and never grant
/// runtime-verified launch compatibility.
pub fn inspect_installation_runtime(
    installation_path: &Path,
    steam_product_id: Option<u32>,
) -> GameRuntimeInspection {
    inspect_installation_runtime_for_host(
        installation_path,
        steam_product_id,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

pub(crate) fn inspect_installation_runtime_for_host(
    installation_path: &Path,
    steam_product_id: Option<u32>,
    host_os: &str,
    host_arch: &str,
) -> GameRuntimeInspection {
    if !real_directory(installation_path) {
        return GameRuntimeInspection {
            executable_format: None,
            architectures: Vec::new(),
            primary_executable: None,
            engine: "unknown".to_owned(),
            runtime: "unknown".to_owned(),
            execution_environment: "unknown".to_owned(),
            detected_loaders: Vec::new(),
            evidence: vec!["installation directory unavailable".to_owned()],
        };
    }

    let mut queue = VecDeque::from([(installation_path.to_path_buf(), String::new(), 0_usize)]);
    let mut visited_entries = 0_usize;
    let mut markers = ScanMarkers::default();
    let mut candidates = Vec::<BinaryCandidate>::new();

    'walk: while let Some((directory, relative_dir, depth)) = queue.pop_front() {
        let Ok(read_dir) = fs::read_dir(&directory) else {
            continue;
        };
        let mut entries: Vec<_> = read_dir.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());

        for entry in entries {
            if visited_entries >= MAX_INSPECT_ENTRIES {
                break 'walk;
            }
            visited_entries += 1;

            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            let is_dir = fs_atomic::is_non_symlink_directory(&metadata);
            let is_file = fs_atomic::is_non_symlink_regular_file(&metadata);
            if !is_dir && !is_file {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let relative_path = if relative_dir.is_empty() {
                name.clone()
            } else {
                format!("{relative_dir}/{name}")
            };
            let rel_lower = relative_path.to_ascii_lowercase();
            let name_lower = name.to_ascii_lowercase();
            let child_depth = depth + 1;

            if is_dir {
                record_directory_markers(&rel_lower, &name_lower, &mut markers);
                if child_depth < MAX_INSPECT_DEPTH {
                    queue.push_back((path, relative_path, child_depth));
                }
            } else {
                record_file_markers(&rel_lower, &name_lower, &mut markers);
                let inspected = should_inspect_executable(&rel_lower, &name_lower, metadata.len())
                    .then(|| inspect_binary_header(&path))
                    .flatten();
                if let Some((format, architectures)) = inspected {
                    candidates.push(BinaryCandidate {
                        relative_path,
                        depth: child_depth,
                        is_helper: is_helper_executable_name(&name_lower),
                        is_macos_bundle_binary: rel_lower.contains("contents/macos/"),
                        file_size: metadata.len(),
                        format,
                        architectures,
                    });
                }
            }
        }
    }

    if markers.has_liblovely || (markers.has_version_dll && markers.has_lovely_marker) {
        markers.loaders.insert("lovely".to_owned());
    }

    let primary = select_primary_executable(candidates);
    let (executable_format, architectures, primary_executable) = match primary {
        Some(candidate) => (
            Some(candidate.format.to_owned()),
            candidate.architectures,
            Some(candidate.relative_path),
        ),
        None => (None, Vec::new(), None),
    };

    let mut evidence = Vec::new();
    if let Some(format) = &executable_format {
        if architectures.is_empty() {
            evidence.push(format!("executable format: {format}"));
        } else {
            evidence.push(format!(
                "executable format: {format} ({})",
                architectures.join(", ")
            ));
        }
    }

    let (engine, runtime) = if markers.has_unity_il2cpp {
        evidence.push("unity il2cpp runtime markers present".to_owned());
        ("unity-il2cpp", "il2cpp")
    } else if markers.has_unity_mono {
        evidence.push("unity mono runtime markers present".to_owned());
        ("unity-mono", "mono")
    } else if markers.has_godot_pck {
        evidence.push("godot resource pack (.pck) present".to_owned());
        ("godot", "gdscript-native")
    } else if markers.has_unreal_markers {
        evidence.push("unreal engine binaries or pak markers present".to_owned());
        ("unreal", "native")
    } else {
        if markers.has_unity_player {
            evidence.push("unity player binary present without runtime markers".to_owned());
        }
        ("unknown", "unknown")
    };

    let detected_loaders: Vec<String> = markers.loaders.into_iter().collect();
    for loader in &detected_loaders {
        evidence.push(format!("detected loader: {loader}"));
    }

    let (execution_environment, env_evidence) = detect_execution_environment(
        installation_path,
        steam_product_id,
        executable_format.as_deref(),
        &architectures,
        host_os,
        host_arch,
    );
    if let Some(note) = env_evidence {
        evidence.push(note.to_owned());
    }

    GameRuntimeInspection {
        executable_format,
        architectures,
        primary_executable,
        engine: engine.to_owned(),
        runtime: runtime.to_owned(),
        execution_environment: execution_environment.to_owned(),
        detected_loaders,
        evidence,
    }
}

fn record_directory_markers(rel_lower: &str, name_lower: &str, markers: &mut ScanMarkers) {
    if name_lower == "monobleedingedge" {
        markers.has_unity_mono = true;
    }
    if rel_lower == "engine/binaries" || rel_lower.ends_with("/engine/binaries") {
        markers.has_unreal_markers = true;
    }
    if rel_lower == "bepinex/core" || rel_lower.ends_with("/bepinex/core") {
        markers.loaders.insert("bepinex".to_owned());
    }
    if name_lower == "melonloader" {
        markers.loaders.insert("melonloader".to_owned());
    }
    if name_lower == "gdweave" {
        markers.loaders.insert("gdweave".to_owned());
    }
    if name_lower == "lovely" {
        markers.has_lovely_marker = true;
    }
}

fn record_file_markers(rel_lower: &str, name_lower: &str, markers: &mut ScanMarkers) {
    if matches!(
        name_lower,
        "gameassembly.dll" | "gameassembly.dylib" | "libil2cpp.so"
    ) || rel_lower.ends_with("il2cpp_data/metadata/global-metadata.dat")
    {
        markers.has_unity_il2cpp = true;
    }
    if rel_lower == "managed/assembly-csharp.dll"
        || rel_lower.ends_with("/managed/assembly-csharp.dll")
        || name_lower.contains("mono-2.0-bdwgc")
        || name_lower.starts_with("libmonobdwgc")
    {
        markers.has_unity_mono = true;
    }
    if matches!(
        name_lower,
        "unityplayer.dll" | "unityplayer.dylib" | "unityplayer.so"
    ) {
        markers.has_unity_player = true;
    }
    if name_lower.ends_with(".pck") {
        markers.has_godot_pck = true;
    }
    if (rel_lower.starts_with("content/paks/") || rel_lower.contains("/content/paks/"))
        && name_lower.ends_with(".pak")
    {
        markers.has_unreal_markers = true;
    }
    if name_lower == "doorstop_config.ini" || name_lower.starts_with("libdoorstop") {
        markers.loaders.insert("unity-doorstop".to_owned());
    }
    if name_lower == "version.dll" {
        markers.has_version_dll = true;
    }
    if name_lower == "lovely" {
        markers.has_lovely_marker = true;
    }
    if name_lower.starts_with("liblovely.") {
        markers.has_liblovely = true;
    }
}

fn should_inspect_executable(rel_lower: &str, name_lower: &str, size: u64) -> bool {
    if size < 4 {
        return false;
    }
    if rel_lower.contains("contents/macos/") {
        return !name_lower.ends_with(".dylib") && !name_lower.ends_with(".plist");
    }
    if name_lower.ends_with(".exe")
        || name_lower.ends_with(".x86_64")
        || name_lower.ends_with(".x86")
        || name_lower.ends_with(".arm64")
        || name_lower.ends_with(".bin")
    {
        return true;
    }
    !name_lower.contains('.')
}

fn is_helper_executable_name(name_lower: &str) -> bool {
    [
        "unins",
        "setup",
        "install",
        "crash",
        "unitycrash",
        "update",
        "helper",
        "redist",
        "vcredist",
    ]
    .iter()
    .any(|prefix| name_lower.starts_with(prefix))
}

fn select_primary_executable(mut candidates: Vec<BinaryCandidate>) -> Option<BinaryCandidate> {
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|left, right| {
        left.is_helper
            .cmp(&right.is_helper)
            .then_with(|| {
                right
                    .is_macos_bundle_binary
                    .cmp(&left.is_macos_bundle_binary)
            })
            .then_with(|| left.depth.cmp(&right.depth))
            .then_with(|| right.file_size.cmp(&left.file_size))
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    candidates.into_iter().next()
}

fn inspect_binary_header(path: &Path) -> Option<(&'static str, Vec<String>)> {
    let mut file = fs_atomic::open_regular_file_nofollow(path).ok()?;
    let mut buffer = [0_u8; MAX_HEADER_BYTES];
    let mut total = 0;
    while total < buffer.len() {
        match file.read(&mut buffer[total..]) {
            Ok(0) => break,
            Ok(read) => total += read,
            Err(_) => return None,
        }
    }
    parse_binary_header(&buffer[..total])
}

pub(crate) fn parse_binary_header(header: &[u8]) -> Option<(&'static str, Vec<String>)> {
    if header.len() < 4 {
        return None;
    }
    if header[0] == b'M' && header[1] == b'Z' {
        return parse_pe_header(header);
    }
    if header.starts_with(b"\x7fELF") {
        return parse_elf_header(header);
    }
    parse_macho_header(header)
}

fn parse_pe_header(header: &[u8]) -> Option<(&'static str, Vec<String>)> {
    let pe_offset = usize::try_from(read_le_u32(header, 60)?).ok()?;
    let coff_end = pe_offset.checked_add(24)?;
    if coff_end > header.len() || &header[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return None;
    }
    let machine = read_le_u16(header, pe_offset + 4)?;
    let optional_size = read_le_u16(header, pe_offset + 20)?;
    let characteristics = read_le_u16(header, pe_offset + 22)?;
    if characteristics & 0x2000 != 0 {
        return None;
    }
    let opt_magic = if optional_size >= 2 {
        read_le_u16(header, pe_offset + 24)
    } else {
        None
    };
    let (format, arch) = match machine {
        0x8664 => ("pe64", "x86_64"),
        0xaa64 => ("pe64", "arm64"),
        0x014c => ("pe32", "x86"),
        0x01c4 => ("pe32", "arm"),
        _ if opt_magic == Some(0x020b) => ("pe64", "unknown"),
        _ => ("pe32", "unknown"),
    };
    Some((format, vec![arch.to_owned()]))
}

fn parse_elf_header(header: &[u8]) -> Option<(&'static str, Vec<String>)> {
    if header.len() < 20 {
        return None;
    }
    let format = match header[4] {
        1 => "elf32",
        2 => "elf64",
        _ => return None,
    };
    let little_endian = match header[5] {
        1 => true,
        2 => false,
        _ => return None,
    };
    let e_type = if little_endian {
        read_le_u16(header, 16)?
    } else {
        read_be_u16(header, 16)?
    };
    if !matches!(e_type, 2 | 3) {
        return None;
    }
    let e_machine = if little_endian {
        read_le_u16(header, 18)?
    } else {
        read_be_u16(header, 18)?
    };
    let arch = match e_machine {
        0x003e => "x86_64",
        0x00b7 => "arm64",
        0x0003 => "x86",
        0x0028 => "arm",
        0x00f3 if format == "elf64" => "riscv64",
        0x00f3 => "riscv32",
        _ => "unknown",
    };
    Some((format, vec![arch.to_owned()]))
}

fn parse_macho_header(header: &[u8]) -> Option<(&'static str, Vec<String>)> {
    if header.len() < 8 {
        return None;
    }
    let magic = [header[0], header[1], header[2], header[3]];
    match magic {
        [0xcf, 0xfa, 0xed, 0xfe] | [0xfe, 0xed, 0xfa, 0xcf] => {
            let little_endian = magic == [0xcf, 0xfa, 0xed, 0xfe];
            if header.len() >= 16 {
                let filetype = if little_endian {
                    read_le_u32(header, 12)?
                } else {
                    read_be_u32(header, 12)?
                };
                if filetype == 6 {
                    return None;
                }
            }
            let cputype = if little_endian {
                read_le_u32(header, 4)?
            } else {
                read_be_u32(header, 4)?
            };
            let arch = macho_cputype_arch(cputype)?;
            let format = match arch {
                "arm64" => "macho-arm64",
                "x86_64" => "macho-x86_64",
                _ => "macho-universal",
            };
            Some((format, vec![arch.to_owned()]))
        }
        [0xca, 0xfe, 0xba, 0xbe] | [0xbe, 0xba, 0xfe, 0xca] => {
            let little_endian = magic == [0xbe, 0xba, 0xfe, 0xca];
            let count = if little_endian {
                read_le_u32(header, 4)?
            } else {
                read_be_u32(header, 4)?
            } as usize;
            if count == 0 || count > 8 {
                return None;
            }
            let mut archs = BTreeSet::new();
            for index in 0..count {
                let offset = 8 + index * 20;
                if offset + 20 > header.len() {
                    break;
                }
                let cputype = if little_endian {
                    read_le_u32(header, offset)?
                } else {
                    read_be_u32(header, offset)?
                };
                if let Some(arch) = macho_cputype_arch(cputype) {
                    archs.insert(arch.to_owned());
                }
            }
            if archs.is_empty() {
                return None;
            }
            let architectures: Vec<String> = archs.into_iter().collect();
            let format = match architectures.as_slice() {
                [single] if single == "arm64" => "macho-arm64",
                [single] if single == "x86_64" => "macho-x86_64",
                _ => "macho-universal",
            };
            Some((format, architectures))
        }
        _ => None,
    }
}

fn macho_cputype_arch(cputype: u32) -> Option<&'static str> {
    match cputype {
        0x0100_000c => Some("arm64"),
        0x0100_0007 => Some("x86_64"),
        0x0000_0007 => Some("x86"),
        0x0000_000c => Some("arm"),
        _ => None,
    }
}

fn canonical_arch(arch: &str) -> &str {
    match arch {
        "aarch64" | "arm64" => "arm64",
        "x86_64" | "amd64" => "x86_64",
        "x86" | "i386" | "i686" => "x86",
        other => other,
    }
}

fn has_arch(architectures: &[String], expected: &str) -> bool {
    architectures
        .iter()
        .any(|arch| canonical_arch(arch) == expected)
}

fn has_only_unknown_arch(architectures: &[String]) -> bool {
    architectures.is_empty() || architectures.iter().all(|arch| arch == "unknown")
}

fn detect_execution_environment(
    installation_path: &Path,
    steam_product_id: Option<u32>,
    executable_format: Option<&str>,
    architectures: &[String],
    host_os: &str,
    host_arch: &str,
) -> (&'static str, Option<&'static str>) {
    let host = canonical_arch(host_arch);
    match host_os {
        "linux" => match executable_format {
            Some("pe64" | "pe32") => {
                if steam_product_id
                    .is_some_and(|app_id| steam_compatdata_prefix_exists(installation_path, app_id))
                {
                    (
                        "steam-proton",
                        Some("steam compatdata prefix found for windows executable"),
                    )
                } else {
                    ("unknown", None)
                }
            }
            Some("elf64" | "elf32") => {
                let is_multilib_x86 = host == "x86_64" && has_arch(architectures, "x86");
                if has_arch(architectures, host) || is_multilib_x86 {
                    ("native", Some("elf executable matches linux host"))
                } else if has_only_unknown_arch(architectures) {
                    ("unknown", None)
                } else {
                    (
                        "incompatible-arch",
                        Some("elf executable architecture does not match linux host"),
                    )
                }
            }
            _ => ("unknown", None),
        },
        "macos" => match executable_format {
            Some("macho-arm64" | "macho-x86_64" | "macho-universal") => {
                if has_arch(architectures, host) {
                    ("native", Some("macho executable matches macos host"))
                } else if host == "arm64" && has_arch(architectures, "x86_64") {
                    (
                        "macos-rosetta",
                        Some("x86_64-only macho binary requires rosetta on apple silicon"),
                    )
                } else if has_only_unknown_arch(architectures) {
                    ("unknown", None)
                } else {
                    (
                        "incompatible-arch",
                        Some("macho executable architecture does not match macos host"),
                    )
                }
            }
            _ => ("unknown", None),
        },
        "windows" => match executable_format {
            Some("pe64" | "pe32") => {
                let has_x86 = has_arch(architectures, "x86_64") || has_arch(architectures, "x86");
                if has_arch(architectures, host) || (host == "x86_64" && has_x86) {
                    ("native", Some("pe executable matches windows host"))
                } else if host == "arm64" && has_x86 {
                    (
                        "windows-emulation",
                        Some("x86/x86_64 pe binary requires emulation on windows arm64"),
                    )
                } else if has_only_unknown_arch(architectures) {
                    ("unknown", None)
                } else {
                    (
                        "incompatible-arch",
                        Some("pe executable architecture does not match windows host"),
                    )
                }
            }
            _ => ("unknown", None),
        },
        _ => ("unknown", None),
    }
}

fn steam_compatdata_prefix_exists(installation_path: &Path, app_id: u32) -> bool {
    let Some(common_dir) = installation_path.parent() else {
        return false;
    };
    let Some(steamapps_dir) = common_dir.parent() else {
        return false;
    };
    let pfx = steamapps_dir
        .join("compatdata")
        .join(app_id.to_string())
        .join("pfx");
    real_directory(&pfx)
}

fn read_le_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes(slice.try_into().ok()?))
}

fn read_be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_be_bytes(slice.try_into().ok()?))
}

fn read_le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes(slice.try_into().ok()?))
}
