use super::*;

#[derive(Default, Deserialize)]
struct LocalManifest {
    #[serde(default, rename = "FullName", alias = "full_name")]
    full_name: Option<String>,
    name: Option<String>,
    author: Option<String>,
    description: Option<String>,
    version_number: Option<String>,
    version: Option<String>,
    dependencies: Option<Vec<String>>,
}

#[derive(Default, Serialize)]
pub struct LocalSuggestions {
    pub(super) package_id: String,
    pub(super) version: String,
    pub(super) details: String,
}

fn read_local_manifest(path: &Path, preview: &ArchivePreview) -> Option<LocalManifest> {
    const LIMIT: u64 = 64 * 1024;
    let mut candidates = preview.entries.iter().enumerate().filter(|(_, entry)| {
        !entry.is_directory
            && entry
                .relative_path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("manifest.json"))
    });
    let (index, entry) = candidates.next()?;
    if candidates.next().is_some() || entry.uncompressed_bytes > LIMIT {
        return None;
    }
    preflight_archive(path).ok()?;
    let mut zip = ZipArchive::new(fs_atomic::open_regular_file_nofollow(path).ok()?).ok()?;
    let member = zip.by_index(index).ok()?;
    let raw_name = member.name().ok()?;
    let member_name: &str = raw_name.as_ref();
    if member_name != entry.relative_path || member.size() != entry.uncompressed_bytes {
        return None;
    }
    let mut bytes = Vec::new();
    member.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != entry.uncompressed_bytes {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn display_field(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= 512
        && !value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }))
    .then_some(value)
}

/// Suggestions are editable and never confer catalog identity or update rights.
pub fn local_suggestions(path: &Path, preview: &ArchivePreview) -> LocalSuggestions {
    let manifest = read_local_manifest(path, preview).unwrap_or_default();
    let name = manifest.name.as_deref().and_then(display_field);
    let author = manifest.author.as_deref().and_then(display_field);
    let id = manifest
        .full_name
        .as_deref()
        .and_then(display_field)
        .or(name)
        .or_else(|| path.file_stem()?.to_str())
        .unwrap_or_default();
    let normalized = normalize_suggested_package_id(id);
    let package_id = PackageId::new(normalized)
        .map(|id| id.to_string())
        .unwrap_or_default();
    let declared = match (manifest.version_number, manifest.version) {
        (Some(a), Some(b)) if a != b => None,
        (a, b) => a.or(b),
    };
    let version = declared
        .and_then(|v| Version::new(v).ok())
        .map(|v| v.as_str().to_owned())
        .unwrap_or_default();
    let mut lines = Vec::new();
    let title = [name, author]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    if !title.is_empty() {
        lines.push(title);
    }
    if let Some(description) = manifest.description.as_deref().and_then(display_field) {
        lines.push(description.to_owned());
    }
    if let Some(deps) = manifest.dependencies {
        let names = deps
            .iter()
            .filter_map(|d| display_field(d))
            .take(8)
            .collect::<Vec<_>>();
        if !names.is_empty() {
            lines.push(format!("dependencies = {}", names.join(", ")));
        }
    }
    let details = if lines.is_empty() {
        String::new()
    } else {
        format!("manifest.json\n{}", lines.join("\n"))
    };
    LocalSuggestions {
        package_id,
        version,
        details,
    }
}

pub fn is_local_library(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["dll", "dylib", "so"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

pub(super) fn library_name(path: &Path) -> Result<String, PackageError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(PackageError::InvalidArchive("invalid library filename"))?;
    validate_archive_path(name, false)
}

pub(super) fn inspect_archive(path: &Path) -> Result<Vec<ArchiveEntryPreview>, PackageError> {
    preflight_archive(path)?;
    let file = fs_atomic::open_regular_file_nofollow(path)?;
    inspect_open_archive(ZipArchive::new(file)?)
}

fn normalize_suggested_package_id(raw: &str) -> String {
    let mapped = raw
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_lowercase() || character.is_ascii_digit() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    let joined = mapped
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let mut trimmed = joined.chars().take(80).collect::<String>();
    while trimmed.ends_with('-') {
        trimmed.pop();
    }
    trimmed
}
