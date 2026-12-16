use super::*;

/// Archive deployment layout classifier for Thunderstore, BepInEx, MelonLoader,
/// and verbatim local mod archives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageLayout {
    Verbatim,
    Thunderstore {
        has_bepinex_root: bool,
        has_melonloader_root: bool,
        has_melonloader_markers: bool,
    },
}

impl PackageLayout {
    /// Detect whether a package's archive files follow Thunderstore conventions
    /// or should deploy verbatim.
    pub fn detect(files: &[OwnedFile]) -> Self {
        let mut has_root_manifest = false;
        let mut has_bepinex_pack_root = false;
        let mut has_bepinex_root = false;
        let mut has_melonloader_root = false;
        let mut has_melonloader_markers = false;

        for file in files {
            let path = file.relative_path.as_str();
            if !path.contains('/') && path.eq_ignore_ascii_case("manifest.json") {
                has_root_manifest = true;
            }
            if let Some((seg0, _)) = path.split_once('/') {
                if is_bepinex_pack_root(seg0) {
                    has_bepinex_pack_root = true;
                }
                if seg0.eq_ignore_ascii_case("BepInEx") {
                    has_bepinex_root = true;
                }
                if seg0.eq_ignore_ascii_case("MelonLoader") {
                    has_melonloader_root = true;
                    has_melonloader_markers = true;
                } else if seg0.eq_ignore_ascii_case("Mods")
                    || seg0.eq_ignore_ascii_case("UserLibs")
                    || seg0.eq_ignore_ascii_case("UserData")
                {
                    has_melonloader_markers = true;
                }
            }
        }

        if !has_root_manifest && !has_bepinex_pack_root {
            Self::Verbatim
        } else {
            Self::Thunderstore {
                has_bepinex_root,
                has_melonloader_root,
                has_melonloader_markers,
            }
        }
    }

    /// Map an archive-relative path to its deployment-relative path inside a
    /// game installation, returning `None` for metadata files that must not be
    /// deployed.
    pub fn map_deploy_path(
        &self,
        package_id: &PackageId,
        archive_relative_path: &str,
    ) -> Option<String> {
        if archive_relative_path.eq_ignore_ascii_case(OWNERSHIP_FILE) {
            return None;
        }
        let Self::Thunderstore {
            has_bepinex_root,
            has_melonloader_root,
            has_melonloader_markers,
        } = *self
        else {
            return Some(archive_relative_path.to_owned());
        };

        let segments: Vec<&str> = archive_relative_path.split('/').collect();
        let pkg_dir = safe_package_dir(package_id);

        // Rule 1: Exclude Thunderstore root metadata files.
        if segments.len() == 1 {
            let lower = segments[0].to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "manifest.json"
                    | "icon.png"
                    | "readme.md"
                    | "changelog.md"
                    | "license"
                    | "license.md"
                    | "license.txt"
            ) {
                return None;
            }
        }

        // Rule 2: Unwrap BepInExPack* root directories verbatim into the game root.
        if segments.len() >= 2 && is_bepinex_pack_root(segments[0]) {
            let unwrapped = segments[1..].join("/");
            if unwrapped.eq_ignore_ascii_case(OWNERSHIP_FILE) {
                return None;
            }
            return Some(unwrapped);
        }

        // Rule 3: Normalize explicit BepInEx/ trees.
        if segments.len() >= 2 && segments[0].eq_ignore_ascii_case("BepInEx") {
            if segments.len() >= 3 {
                let sub = segments[1].to_ascii_lowercase();
                if matches!(sub.as_str(), "config" | "core") {
                    return Some(format!("BepInEx/{sub}/{}", segments[2..].join("/")));
                }
                if matches!(sub.as_str(), "plugins" | "patchers" | "monomod") {
                    return Some(format_bepinex_subdir(&sub, &pkg_dir, &segments[2..]));
                }
                return Some(format!("BepInEx/{}", segments[1..].join("/")));
            }
            return Some(format!("BepInEx/{}", segments[1]));
        }

        // Rule 4: Preserve MelonLoader directory roots and proxy libraries verbatim.
        if segments.len() >= 2
            && (segments[0].eq_ignore_ascii_case("Mods")
                || segments[0].eq_ignore_ascii_case("UserLibs")
                || segments[0].eq_ignore_ascii_case("UserData")
                || segments[0].eq_ignore_ascii_case("MelonLoader"))
        {
            return Some(archive_relative_path.to_owned());
        }
        if segments.len() >= 2
            && !has_bepinex_root
            && (segments[0] == "Plugins"
                || (has_melonloader_markers && segments[0].eq_ignore_ascii_case("Plugins")))
        {
            return Some(archive_relative_path.to_owned());
        }
        if has_melonloader_root
            && segments.len() == 1
            && (segments[0].eq_ignore_ascii_case("dobby.dll")
                || segments[0].eq_ignore_ascii_case("version.dll"))
        {
            return Some(archive_relative_path.to_owned());
        }

        // Rule 5: Map shorthand BepInEx directories into BepInEx/<dir>/.
        if segments.len() >= 2 {
            let dir = segments[0].to_ascii_lowercase();
            if matches!(dir.as_str(), "config" | "core") {
                return Some(format!("BepInEx/{dir}/{}", segments[1..].join("/")));
            }
            if matches!(dir.as_str(), "plugins" | "patchers" | "monomod") {
                return Some(format_bepinex_subdir(&dir, &pkg_dir, &segments[1..]));
            }
        }

        // Rule 6: Extension-based routing and default BepInEx/plugins/<pkg_dir>/ fallback.
        if has_melonloader_markers && !has_bepinex_root && segments.len() == 1 {
            let file_lower = segments[0].to_ascii_lowercase();
            if file_lower.ends_with(".lib.dll") {
                return Some(format!("UserLibs/{}", segments[0]));
            }
            if file_lower.ends_with(".managed.dll") {
                return Some(format!("MelonLoader/Managed/{}", segments[0]));
            }
            if file_lower.ends_with(".dll") {
                return Some(format!("Mods/{}", segments[0]));
            }
        }
        let leaf = segments.last().copied().unwrap_or_default();
        if leaf.to_ascii_lowercase().ends_with(".mm.dll") {
            return Some(format!("BepInEx/monomod/{pkg_dir}/{archive_relative_path}"));
        }
        Some(format!("BepInEx/plugins/{pkg_dir}/{archive_relative_path}"))
    }
}

fn is_bepinex_pack_root(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    lower == "bepinexpack"
        || lower.starts_with("bepinexpack_")
        || lower.starts_with("bepinexpack-")
}

fn safe_package_dir(package_id: &PackageId) -> String {
    let trimmed = package_id.as_str().trim_end_matches('.');
    if trimmed.is_empty() || is_windows_reserved_name(trimmed) {
        format!("pkg-{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

fn format_bepinex_subdir(subdir: &str, pkg_dir: &str, tail: &[&str]) -> String {
    if tail.len() >= 2 && tail[0].eq_ignore_ascii_case(pkg_dir) {
        format!("BepInEx/{subdir}/{}", tail.join("/"))
    } else {
        format!("BepInEx/{subdir}/{pkg_dir}/{}", tail.join("/"))
    }
}
