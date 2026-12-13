//! Read-only discovery below a user-selected directory. No process is started.
use std::{collections::BTreeSet, fs, path::Path};

use super::{
    DiscoveryError, GameInstallation, IdentityEvidence, IdentityStatus, InstallSource,
    installation_id, safe_display_name,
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
        if path
            .metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        {
            use std::io::Read;
            let mut magic = [0; 4];
            return fs::File::open(path)
                .and_then(|mut file| file.read_exact(&mut magic))
                .is_ok()
                && magic == *b"\x7fELF";
        }
    }
    false
}

pub(super) fn candidates(root: &Path) -> Result<Vec<GameInstallation>, DiscoveryError> {
    let mut pending = std::collections::VecDeque::from([(root.to_owned(), 0)]);
    let mut remaining = ENTRY_LIMIT;
    let mut found = BTreeSet::new();
    while let Some((path, depth)) = pending.pop_front() {
        if bundle(&path) {
            found.insert(path);
        } else {
            let Ok(entries) = fs::read_dir(&path) else {
                continue;
            };
            let mut children = Vec::new();
            let mut executable = false;
            for entry in entries {
                remaining = remaining
                    .checked_sub(1)
                    .ok_or(DiscoveryError::InvalidPath)?;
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
        if found.len() > RESULT_LIMIT {
            return Err(DiscoveryError::InvalidPath);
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
            })
        })
        .collect()
}
