//! Shared product types and invariants for Waypoint's manager workflows.

pub mod fs_atomic;
mod identifiers;
mod mods;
mod profile;
mod validation;

pub const PROFILE_SCHEMA_VERSION: u32 = 2;
pub const MAX_MOD_CONFIG_BYTES: usize = 1024 * 1024;

pub use fs_atomic::sha256_eq;
pub use identifiers::{
    CatalogId, GameId, IdentifierError, PackageId, ProfileId, ProfileTarget, Version,
    valid_installation_id,
};
pub use mods::{BulkModAction, BulkModOutcome, BulkToggleResult, ModTogglePreview};
pub use profile::{ModEntry, PackageSource, Profile, ProfileAsset};
pub use validation::{
    DomainError, validate_mod_entry, validate_profile_name, validate_relative_path, validate_sha256,
};

#[cfg(test)]
mod tests;
