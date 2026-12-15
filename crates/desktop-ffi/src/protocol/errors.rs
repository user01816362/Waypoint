//! Map legacy manager failures once at the ABI boundary. Never render paths,
//! third-party messages or untranslated diagnostics as primary UI copy.
use crate::workspace::schema::{INVALID_SCHEMA, INVALID_VALUE};

pub(crate) fn presentation_code(detail: &str) -> &'static str {
    match detail {
        INVALID_SCHEMA => "schema_invalid",
        INVALID_VALUE => "schema_value",
        "Waypoint manager state is unavailable"
        | "manager unavailable"
        | "package import state is unavailable"
        | "catalog refresh state is unavailable"
        | "download tracking unavailable" => "manager_busy",
        "profile name must contain 1 to 80 visible characters"
        | "profile name must contain 1 to 80 characters"
        | "profile name must include an ASCII letter or digit" => "profile_name",
        "archive changed after review or failed its content check"
        | "staged package identity or contents do not match"
        | "package ownership record is invalid" => "integrity",
        "this package version is already installed"
        | "this package ID is already present in the selected profile" => "package_exists",
        "catalog source is disabled" => "catalog_disabled",
        "selected installation is unavailable" => "installation_missing",
        "open Mods for the selected game before importing" => "profile_required",
        "version is empty or contains unsafe characters" => "invalid_version",
        "Enter a valid configuration value of the original type."
        | "Use the JSON editor for this configuration." => "config_invalid",
        _ if detail.contains("1 to 80 visible characters")
            || detail.contains("1 to 80 characters")
            || detail.contains("ASCII letter or digit") =>
        {
            "profile_name"
        }
        _ if detail.contains("version is empty or contains unsafe characters") => "invalid_version",
        _ if detail.contains("already present in the selected profile") => "package_exists",
        _ if detail.contains("manager unavailable") => "manager_busy",
        _ if detail.starts_with("invalid launch options:")
            || detail.starts_with("launch arguments ")
            || detail.starts_with("launch options ") =>
        {
            "invalid_request"
        }
        _ if detail.starts_with("catalog ") && detail.contains(" is disabled") => {
            "catalog_disabled"
        }
        _ if detail.starts_with("package configuration") => "config_invalid",
        _ if detail.starts_with("required package ") => "dependency_required",
        _ if detail.starts_with("package is still required by ") => "dependent",
        _ if detail.starts_with("profile changed since")
            || detail.starts_with("profile changed before")
            || detail.starts_with("the active profile changed")
            || detail.starts_with("local package review expired")
            || detail.contains("review the package again")
            || detail.contains("review it again") =>
        {
            "review_changed"
        }
        _ if detail.starts_with("profile ") && detail.ends_with(" already exists") => {
            "profile_exists"
        }
        _ if detail.starts_with("confirm ")
            || detail.starts_with("review and confirm ")
            || detail.contains("and confirm ")
            || detail.contains("explicit confirmation")
            || detail.contains("explicit user confirmation") =>
        {
            "confirmation"
        }
        _ if detail.starts_with("archive ")
            || detail.starts_with("package archive ")
            || detail.starts_with("selected archive")
            || detail.starts_with("select a ZIP")
            || detail.starts_with("select a local package ") =>
        {
            "archive_invalid"
        }
        _ if detail.contains("belongs to another source") => "source_conflict",
        _ if detail.contains("is pinned to version") => "pinned",
        _ if detail.contains("is ignored in this profile") => "ignored",
        _ if detail.starts_with("catalog ") => "catalog_error",
        _ if detail.starts_with("profile ") => "profile_error",
        _ if detail.starts_with("package ") => "package_error",
        _ if detail.starts_with("app update")
            || detail.starts_with("update ")
            || detail.starts_with("selected update ")
            || detail.starts_with("the selected update ") =>
        {
            "update_error"
        }
        _ => "operation_failed",
    }
}
