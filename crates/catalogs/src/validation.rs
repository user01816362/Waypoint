use super::*;

pub(super) fn validate_text(
    value: &str,
    maximum_bytes: usize,
    label: &'static str,
) -> Result<(), CatalogError> {
    if value.trim().is_empty() || value.len() > maximum_bytes || value.chars().any(char::is_control)
    {
        return Err(CatalogError::InvalidIndex(label));
    }
    Ok(())
}

pub(super) fn validate_unique_ids(
    ids: &[PackageId],
    owner: &PackageId,
) -> Result<(), CatalogError> {
    let set: BTreeSet<_> = ids.iter().collect();
    if set.len() != ids.len() || ids.iter().any(|id| id == owner) {
        return Err(CatalogError::InvalidIndex(
            "package relations contain duplicates or a self-reference",
        ));
    }
    Ok(())
}

pub(super) fn validate_dependencies(
    dependencies: &[PackageDependency],
    owner: &PackageId,
) -> Result<(), CatalogError> {
    let mut ids = BTreeSet::new();
    for dependency in dependencies {
        if dependency.package_id == *owner
            || dependency.version_requirement.is_empty()
            || dependency.version_requirement.len() > 128
            || !ids.insert(&dependency.package_id)
        {
            return Err(CatalogError::InvalidIndex(
                "dependency list contains a duplicate, self-reference, or invalid version constraint",
            ));
        }
        VersionReq::parse(&dependency.version_requirement)
            .map_err(|_| CatalogError::InvalidIndex("dependency version constraint is invalid"))?;
    }
    Ok(())
}

pub(super) fn validate_filename(filename: &str) -> Result<(), CatalogError> {
    if filename.is_empty()
        || filename.len() > 255
        || filename
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':' | '\0'))
        || filename == "."
        || filename == ".."
        || filename.chars().any(char::is_control)
    {
        return Err(CatalogError::InvalidIndex("artifact filename is invalid"));
    }
    Ok(())
}

pub(super) fn validate_https_url(value: &str) -> Result<Url, CatalogError> {
    let url = Url::parse(value).map_err(|_| CatalogError::InvalidIndex("URL is invalid"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(CatalogError::InvalidIndex(
            "URLs must use HTTPS, have a host, and contain no credentials or fragment",
        ));
    }
    Ok(url)
}
