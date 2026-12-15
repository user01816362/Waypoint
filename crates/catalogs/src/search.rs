use super::*;

pub(super) fn matches_installed(filter: InstalledFilter, installed: bool) -> bool {
    match filter {
        InstalledFilter::All => true,
        InstalledFilter::Installed => installed,
        InstalledFilter::Available => !installed,
    }
}

pub(super) fn package_matches(package: &PackageListing, needle: &str) -> bool {
    contains_case_insensitive(package.id.as_str(), needle)
        || contains_case_insensitive(&package.name, needle)
        || contains_case_insensitive(&package.author, needle)
        || contains_case_insensitive(&package.description, needle)
        || package
            .categories
            .iter()
            .any(|category| contains_case_insensitive(category, needle))
}

fn contains_case_insensitive(value: &str, lowered_needle: &str) -> bool {
    if lowered_needle.is_empty() {
        return true;
    }
    if lowered_needle.is_ascii() {
        let needle = lowered_needle.as_bytes();
        value
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
    } else {
        value.to_lowercase().contains(lowered_needle)
    }
}
