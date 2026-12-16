//! Read-only discovery below a user-selected directory. No process is started.
use std::{collections::BTreeSet, fs, path::Path};

use super::{
    DiscoveryError, GameInstallation, IdentityEvidence, IdentityStatus, InstallSource,
    InstallationLaunchOptions, installation_id, safe_display_name,
};

const ENTRY_LIMIT: usize = 8192;
const RESULT_LIMIT: usize = 256;

fn bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        && path.join("Contents/Info.plist").is_file()
        && path.join("Contents/MacOS").is_dir()
}

fn program(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    if [
        "unins",
        "setup",
        "install",
        "crash",
        "unitycrash",
        "update",
        "helper",
        "redist",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
    {
        return false;
    }
    if name.ends_with(".exe") {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::symlink_metadata(path).is_ok_and(|m| {
            waypoint_domain::fs_atomic::is_non_symlink_regular_file(&m)
                && m.permissions().mode() & 0o111 != 0
        }) {
            use std::io::Read;
            let mut magic = [0; 4];
            if waypoint_domain::fs_atomic::open_regular_file_nofollow(path)
                .and_then(|mut file| file.read_exact(&mut magic))
                .is_ok()
            {
                return matches!(
                    magic,
                    [0x7f, b'E', b'L', b'F']
                        | [0xfe, 0xed, 0xfa, 0xce]
                        | [0xce, 0xfa, 0xed, 0xfe]
                        | [0xfe, 0xed, 0xfa, 0xcf]
                        | [0xcf, 0xfa, 0xed, 0xfe]
                        | [0xca, 0xfe, 0xba, 0xbe]
                        | [0xbe, 0xba, 0xfe, 0xca]
                );
            }
        }
    }
    false
}

pub(super) fn candidates(root: &Path) -> Result<Vec<GameInstallation>, DiscoveryError> {
    let mut pending = std::collections::VecDeque::from([(root.to_owned(), 0)]);
    let mut remaining = ENTRY_LIMIT;
    let mut found = BTreeSet::new();
    'scan: while let Some((path, depth)) = pending.pop_front() {
        if bundle(&path) {
            found.insert(path);
        } else {
            let Ok(entries) = fs::read_dir(&path) else {
                continue;
            };
            let mut children = Vec::new();
            let mut executable = false;
            for entry in entries {
                let Some(next_remaining) = remaining.checked_sub(1) else {
                    if executable {
                        found.insert(path);
                    }
                    break 'scan;
                };
                remaining = next_remaining;
                let Ok(entry) = entry else { continue };
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() && depth < 2 {
                    children.push((entry.path(), depth + 1));
                } else if kind.is_file() && program(&entry.path()) {
                    executable = true;
                }
            }
            if executable {
                found.insert(path);
            } else {
                pending.extend(children);
            }
        }
        if found.len() >= RESULT_LIMIT {
            break;
        }
    }
    if found.is_empty() {
        found.insert(root.to_owned());
    }
    found
        .into_iter()
        .map(|path| {
            let source = InstallSource::manual();
            let name = if bundle(&path) {
                path.file_stem()
            } else {
                path.file_name()
            };
            let display_name = name
                .and_then(|n| n.to_str())
                .map(safe_display_name)
                .filter(|s| !s.is_empty())
                .ok_or(DiscoveryError::InvalidPath)?;
            Ok(GameInstallation {
                id: installation_id(source.as_str(), &path),
                display_name,
                path,
                source,
                game_id: None,
                provider_product_id: None,
                provider_build_id: None,
                identity_status: IdentityStatus::Unidentified,
                identity_evidence: vec![IdentityEvidence::UserSelectedFolder],
                identity_adapter: None,
                launch_options: InstallationLaunchOptions::default(),
            })
        })
        .collect()
}
