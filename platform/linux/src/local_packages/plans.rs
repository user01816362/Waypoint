use super::*;

pub(super) fn parse_update_artifact(artifact: &Value) -> Option<UpdateArtifact> {
    let filename = artifact.get("filename")?.as_str()?.to_owned();
    let size_bytes = artifact.get("size_bytes")?.as_u64()?;
    let checksum_status = artifact
        .get("checksum_status")
        .and_then(Value::as_str)
        .unwrap_or("declared")
        .to_owned();
    if filename.is_empty() || (size_bytes == 0 && checksum_status != "computed-on-download") {
        return None;
    }
    let sha256 = match artifact.get("sha256") {
        Some(Value::String(digest)) if is_sha256(digest) => Some(digest.clone()),
        Some(Value::Null) | None if checksum_status == "computed-on-download" => None,
        _ => return None,
    };
    Some(UpdateArtifact {
        filename,
        size_bytes,
        sha256,
        checksum_status,
    })
}

fn parse_reviewed_plan_package(value: &Value) -> Result<ReviewedPlanPackage, String> {
    let package_id = value
        .get("package_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let catalog_id = value
        .get("catalog_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let action = value
        .get("action")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "add" | "update" | "keep"))
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?
        .to_owned();
    let previous_version = match value.get("previous_version") {
        Some(Value::Null) => None,
        Some(Value::String(version)) if !version.is_empty() => Some(version.clone()),
        _ => {
            return Err(gettext(
                "The manager returned an invalid resolved package row.",
            ));
        }
    };
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| gettext("The manager returned an invalid resolved package row."))?;
    let artifact_value = value
        .get("artifact")
        .ok_or_else(|| gettext("The manager returned an invalid resolved package artifact."))?;
    let artifact = parse_update_artifact(artifact_value)
        .ok_or_else(|| gettext("The manager returned an invalid resolved package artifact."))?;
    Ok(ReviewedPlanPackage {
        catalog_id,
        package_id,
        version,
        action,
        previous_version,
        enabled,
        artifact,
    })
}

pub(super) fn parse_reviewed_update(
    candidate: &CatalogUpdateCandidate,
    value: &Value,
) -> Result<ReviewedCatalogUpdate, String> {
    let identity_matches = value.get("catalog_id").and_then(Value::as_str)
        == Some(candidate.catalog_id.as_str())
        && value.get("package_id").and_then(Value::as_str) == Some(candidate.package_id.as_str())
        && value.get("current_version").and_then(Value::as_str)
            == Some(candidate.current_version.as_str())
        && value.get("candidate_version").and_then(Value::as_str)
            == Some(candidate.candidate_version.as_str());
    if !identity_matches {
        return Err(gettext(
            "The update preview does not match the selected package and version.",
        ));
    }

    let plan_values = value
        .get("plan_packages")
        .and_then(Value::as_array)
        .ok_or_else(|| gettext("The manager returned an invalid resolved update plan."))?;
    match value.get("status").and_then(Value::as_str) {
        Some("included-in-update-plan") => {
            if value.get("reason_code").and_then(Value::as_str) != Some("dependency-included")
                || !plan_values.is_empty()
            {
                return Err(gettext(
                    "The manager returned an invalid included update row.",
                ));
            }
            Ok(ReviewedCatalogUpdate {
                candidate: candidate.clone(),
                included_in_update_plan: true,
                plan_packages: Vec::new(),
            })
        }
        Some("available") => {
            let Some(plan_sha256) = value
                .get("plan_sha256")
                .and_then(Value::as_str)
                .filter(|value| is_sha256(value))
            else {
                return Err(gettext(
                    "The manager returned an invalid resolved update-plan checksum.",
                ));
            };
            if plan_values.is_empty() {
                return Err(gettext(
                    "The resolved update plan changed. Refresh and review the package again.",
                ));
            }
            let mut plan_packages = Vec::with_capacity(plan_values.len());
            let mut seen_packages = BTreeSet::new();
            for package in plan_values {
                let package = parse_reviewed_plan_package(package)?;
                if !seen_packages.insert(package.package_id.clone()) {
                    return Err(gettext(
                        "The resolved update plan contains a duplicate package.",
                    ));
                }
                if (package.action == "add" && package.previous_version.is_some())
                    || (matches!(package.action.as_str(), "update" | "keep")
                        && package.previous_version.is_none())
                {
                    return Err(gettext(
                        "The manager returned an inconsistent resolved package action.",
                    ));
                }
                plan_packages.push(package);
            }
            let root_package = plan_packages
                .iter()
                .find(|package| package.package_id == candidate.package_id);
            if !root_package.is_some_and(|package| {
                package.catalog_id == candidate.catalog_id
                    && package.version == candidate.candidate_version
                    && package.action == "update"
                    && package
                        .previous_version
                        .as_deref()
                        .is_some_and(|version| !version.is_empty())
                    && package.artifact.filename == candidate.artifact.filename
                    && package.artifact.size_bytes == candidate.artifact.size_bytes
                    && package.artifact.sha256 == candidate.artifact.sha256
            }) {
                return Err(gettext(
                    "The resolved update plan does not contain the reviewed package update.",
                ));
            }
            let mut reviewed_candidate = candidate.clone();
            reviewed_candidate.plan_sha256 = plan_sha256.to_owned();
            Ok(ReviewedCatalogUpdate {
                candidate: reviewed_candidate,
                included_in_update_plan: false,
                plan_packages,
            })
        }
        _ => Err(gettext(
            "The manager returned an invalid update preview status.",
        )),
    }
}
