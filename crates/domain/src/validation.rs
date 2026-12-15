//! Domain errors and validation helpers for profile invariants.

use std::{collections::BTreeSet, fmt};

use crate::{ModEntry, PackageId, PackageSource, Version};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DomainError {
    InvalidVersion,
    InvalidProfileName,
    InvalidProfileData(&'static str),
    InvalidRelativePath,
    InvalidDigest,
    UnknownPackage,
    MissingDependency(PackageId),
    DependencyDisabled(PackageId),
    DependencyOrder,
    PackageRequiredBy(PackageId),
    DuplicatePackage,
    InvalidLoadOrder,
}

impl fmt::Display for DomainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersion => {
                formatter.write_str("version is empty or contains unsafe characters")
            }
            Self::InvalidProfileName => {
                formatter.write_str("profile name must contain 1 to 80 visible characters")
            }
            Self::InvalidProfileData(reason) => write!(formatter, "invalid profile: {reason}"),
            Self::InvalidRelativePath => {
                formatter.write_str("asset path must be a safe relative slash-separated path")
            }
            Self::InvalidDigest => {
                formatter.write_str("SHA-256 digest must contain 64 hexadecimal characters")
            }
            Self::UnknownPackage => formatter.write_str("package is not present in the profile"),
            Self::MissingDependency(id) => {
                write!(
                    formatter,
                    "required package {id} is not present in the profile"
                )
            }
            Self::DependencyDisabled(id) => {
                write!(formatter, "required package {id} must be enabled first")
            }
            Self::DependencyOrder => formatter.write_str(
                "a package dependency must appear before its dependent in the load order",
            ),
            Self::PackageRequiredBy(id) => {
                write!(formatter, "package is still required by {id}")
            }
            Self::DuplicatePackage => formatter.write_str("profile contains a duplicate package"),
            Self::InvalidLoadOrder => {
                formatter.write_str("load order must list each enabled package exactly once")
            }
        }
    }
}

impl std::error::Error for DomainError {}

pub fn validate_profile_name(name: &str) -> Result<(), DomainError> {
    if name.chars().any(char::is_control) || name.len() > 80 {
        return Err(DomainError::InvalidProfileName);
    }
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 80 {
        return Err(DomainError::InvalidProfileName);
    }
    Ok(())
}

pub fn validate_relative_path(path: &str) -> Result<(), DomainError> {
    if path.is_empty()
        || path.len() > 1024
        || path.starts_with('/')
        || path
            .chars()
            .any(|character| matches!(character, '\\' | ':' | '\0'))
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(DomainError::InvalidRelativePath);
    }
    Ok(())
}

pub fn validate_sha256(digest: &str) -> Result<(), DomainError> {
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DomainError::InvalidDigest);
    }
    Ok(())
}

pub fn validate_mod_entry(package_id: &PackageId, entry: &ModEntry) -> Result<(), DomainError> {
    Version::new(entry.version.as_str())
        .map_err(|_| DomainError::InvalidProfileData("package has an invalid version"))?;
    if entry
        .dependencies
        .iter()
        .any(|dependency| dependency == package_id)
    {
        return Err(DomainError::InvalidProfileData("package depends on itself"));
    }
    let dependencies: BTreeSet<_> = entry.dependencies.iter().collect();
    if dependencies.len() != entry.dependencies.len() {
        return Err(DomainError::InvalidProfileData(
            "package has duplicate dependencies",
        ));
    }
    if let Some(version) = &entry.pinned_version {
        Version::new(version.as_str()).map_err(|_| {
            DomainError::InvalidProfileData("package has an invalid pinned version")
        })?;
    }
    if let Some(version) = &entry.ignored_version {
        Version::new(version.as_str()).map_err(|_| {
            DomainError::InvalidProfileData("package has an invalid ignored version")
        })?;
    }
    if let PackageSource::Local {
        sha256,
        original_filename,
    } = &entry.source
    {
        validate_sha256(sha256)?;
        if original_filename.is_empty()
            || original_filename.len() > 255
            || original_filename
                .chars()
                .any(|character| matches!(character, '/' | '\\' | '\0'))
        {
            return Err(DomainError::InvalidProfileData(
                "local package filename is invalid",
            ));
        }
    }
    Ok(())
}
