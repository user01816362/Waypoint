use super::*;

pub(super) fn update_candidate_display(
    item: &Value,
    profile: &ActiveProfile,
) -> (String, Option<CatalogUpdateCandidate>) {
    let package_id = item
        .get("package_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let current_version = item
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let source = item.get("source");
    if source
        .and_then(|source| source.get("kind"))
        .and_then(Value::as_str)
        == Some("local")
    {
        return (
            gettext("Catalog update checks do not apply to local packages."),
            None,
        );
    }
    let Some(candidate) = item
        .get("update_candidate")
        .filter(|value| !value.is_null())
    else {
        return (gettext("Catalog update information is unavailable."), None);
    };
    let status = candidate
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let catalog_id = candidate
        .get("catalog_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let candidate_package_id = candidate
        .get("package_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let candidate_current_version = candidate
        .get("current_version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if catalog_id.is_empty()
        || candidate_package_id != package_id
        || candidate_current_version != current_version
        || source
            .and_then(|source| source.get("catalog_id"))
            .and_then(Value::as_str)
            != Some(catalog_id)
    {
        return (gettext("Catalog update information is invalid."), None);
    }

    let Some(freshness_code) = candidate
        .get("cache_freshness")
        .and_then(Value::as_str)
        .filter(|freshness| matches!(*freshness, "fresh" | "stale" | "clock-skew" | "missing"))
    else {
        return (gettext("Catalog update information is invalid."), None);
    };
    let freshness = match freshness_code {
        "fresh" => gettext("Fresh cache"),
        "stale" => gettext("Stale cache"),
        "clock-skew" => gettext("System clock differs from cache timestamp"),
        "missing" => gettext("No cached metadata"),
        _ => gettext("Unknown cache state"),
    };
    let reason = match localized_update_reason(candidate) {
        Ok(reason) => reason,
        Err(_) => return (gettext("Catalog update information is invalid."), None),
    };
    let (details, plan) = match status {
        "available" => {
            let Some(candidate_version) = candidate
                .get("candidate_version")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            else {
                return (gettext("Catalog update information is invalid."), None);
            };
            let Some(dependency_count) = candidate.get("dependency_count").and_then(Value::as_u64)
            else {
                return (gettext("Catalog update information is invalid."), None);
            };
            let Some(plan_sha256) = candidate
                .get("plan_sha256")
                .and_then(Value::as_str)
                .filter(|value| is_sha256(value))
            else {
                return (gettext("Catalog update information is invalid."), None);
            };
            let artifact = candidate.get("artifact").and_then(|artifact| {
                let filename = artifact.get("filename")?.as_str()?.to_owned();
                let size_bytes = artifact.get("size_bytes")?.as_u64()?;
                let sha256 = artifact.get("sha256")?.as_str()?.to_owned();
                (!filename.is_empty() && size_bytes > 0 && is_sha256(&sha256)).then_some(
                    UpdateArtifact {
                        filename,
                        size_bytes,
                        sha256,
                    },
                )
            });
            let description = interpolate(
                gettext(
                    "Update available: {current} → {candidate} · {dependencies} dependencies · {freshness}",
                ),
                &[
                    ("current", current_version),
                    ("candidate", candidate_version),
                    ("dependencies", &dependency_count.to_string()),
                    ("freshness", &freshness),
                ],
            );
            let description = if let Some(artifact) = &artifact {
                format!(
                    "{description}\n{}",
                    interpolate(
                        gettext("Artifact: {filename} · {size} bytes · SHA-256 {sha256}"),
                        &[
                            ("filename", &artifact.filename),
                            ("size", &artifact.size_bytes.to_string()),
                            ("sha256", &artifact.sha256),
                        ],
                    )
                )
            } else {
                format!(
                    "{description}\n{}",
                    gettext("No usable artifact metadata is available for this Linux build.")
                )
            };
            let plan = artifact.map(|artifact| CatalogUpdateCandidate {
                profile_id: profile.id.clone(),
                profile_revision: profile.revision,
                catalog_id: catalog_id.to_owned(),
                package_id: package_id.to_owned(),
                current_version: current_version.to_owned(),
                candidate_version: candidate_version.to_owned(),
                cache_freshness: freshness_code.to_owned(),
                plan_sha256: plan_sha256.to_owned(),
                artifact,
            });
            (description, plan)
        }
        "up-to-date" => (
            interpolate(
                gettext("Up to date · {freshness}"),
                &[("freshness", &freshness)],
            ),
            None,
        ),
        "ignored" => {
            let candidate_version = candidate
                .get("candidate_version")
                .and_then(Value::as_str)
                .unwrap_or("");
            (
                interpolate(
                    gettext("Update ignored: {version} · {freshness}"),
                    &[("version", candidate_version), ("freshness", &freshness)],
                ),
                None,
            )
        }
        "pinned" => (
            interpolate(
                gettext("Updates are pinned · {freshness}"),
                &[("freshness", &freshness)],
            ),
            None,
        ),
        "blocked" => (
            match reason.as_deref() {
                Some(reason) => interpolate(
                    gettext("Update blocked · {freshness}: {reason}"),
                    &[("freshness", &freshness), ("reason", reason)],
                ),
                None => interpolate(
                    gettext("Update blocked · {freshness}"),
                    &[("freshness", &freshness)],
                ),
            },
            None,
        ),
        "metadata-unavailable" => (
            match reason.as_deref() {
                Some(reason) => interpolate(
                    gettext("Update metadata unavailable · {freshness}: {reason}"),
                    &[("freshness", &freshness), ("reason", reason)],
                ),
                None => interpolate(
                    gettext("Update metadata unavailable · {freshness}"),
                    &[("freshness", &freshness)],
                ),
            },
            None,
        ),
        _ => (gettext("Catalog update information is invalid."), None),
    };
    let details = if let Some(reason) = reason {
        format!(
            "{details}\n{}",
            interpolate(gettext("Reason: {reason}"), &[("reason", &reason)])
        )
    } else {
        details
    };
    (details, plan)
}
