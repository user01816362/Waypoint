use gettextrs::gettext;

pub(super) fn message(code: &str) -> String {
    match code {
        "invalid_request" => {
            gettext("Waypoint could not read the request. Check your entries and try again.")
        }
        "unsupported_request" => {
            gettext("The app and manager versions do not match. Reinstall the same release.")
        }
        "internal_error" => {
            gettext("Waypoint could not process the response. Restart the app and try again.")
        }
        "manager_busy" => gettext("The manager is unavailable. Restart Waypoint and try again."),
        "response_too_large" => {
            gettext("This operation exceeds the size limit. Select fewer items and try again.")
        }
        "schema_invalid" => gettext(
            "The package settings definition is invalid or has changed. Check the package files.",
        ),
        "schema_value" => gettext(
            "Check the required fields, types, limits and allowed values in waypoint.config.json.",
        ),
        "profile_name" => gettext("Enter a preset name with 1 to 80 visible characters."),
        "integrity" => {
            gettext("The files failed verification. Review the source and download a fresh copy.")
        }
        "package_exists" => {
            gettext("A different copy of this package version is already stored. Check its source.")
        }
        "catalog_disabled" => gettext("Enable this catalog in Sources and try again."),
        "installation_missing" => gettext(
            "The game folder is unavailable. Reconnect the drive or choose another installation.",
        ),
        "profile_required" => gettext("Open Manage Mods for a game before importing a package."),
        "invalid_version" => gettext("Enter a version without spaces or path separators."),
        "config_invalid" => gettext("Check the JSON syntax, value types and configuration size."),
        "dependency_required" => gettext("Install and enable the required dependencies first."),
        "dependent" => {
            gettext("Another enabled mod needs this package. Disable the dependent mod first.")
        }
        "review_changed" => gettext(
            "The selection or reviewed data changed. Refresh and review the operation again.",
        ),
        "profile_exists" => {
            gettext("A preset with this name already exists. Choose another name.")
        }
        "confirmation" => gettext("Review and confirm the changes before continuing."),
        "archive_invalid" => {
            gettext("Check the archive format, contents and size before importing again.")
        }
        "source_conflict" => gettext(
            "This mod ID belongs to another source in the preset. Review the installed mod first.",
        ),
        "pinned" => gettext("Clear the pinned version before choosing another release."),
        "ignored" => gettext("Resume updates for this version before installing it."),
        "catalog_error" => gettext("Check the catalog source and refresh its package data."),
        "profile_error" => gettext("Check the preset and its storage location, then refresh."),
        "package_error" => gettext(
            "Check the package files and available space, then open Settings → Diagnostics.",
        ),
        "update_error" => gettext("Check your connection and update channel, then try again."),
        _ => gettext(
            "Waypoint could not complete this action. Open Settings → Diagnostics for details.",
        ),
    }
}
