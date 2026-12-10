#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 5 ]]; then
  echo "Usage: publish_release.sh <tag> <target-sha> <prerelease:true|false> <title> <notes>" >&2
  exit 2
fi

tag=$1
target_sha=$2
prerelease=$3
title=$4
notes=$5
assets_dir=dist/release

if [[ ! "$target_sha" =~ ^[0-9a-f]{40}$ ]]; then
  echo "Release target must be a full Git commit SHA." >&2
  exit 2
fi
if [[ "$prerelease" != true && "$prerelease" != false ]]; then
  echo "Prerelease flag must be true or false." >&2
  exit 2
fi
if [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ && ! "$tag" =~ ^nightly-[0-9]+-[0-9a-f]{7,40}$ ]]; then
  echo "Release tag has an unsupported format: $tag" >&2
  exit 2
fi

shopt -s nullglob
assets=("$assets_dir"/*)
if [[ ${#assets[@]} -eq 0 ]]; then
  echo "No assembled release assets are available." >&2
  exit 1
fi

tag_ref="refs/tags/$tag"
direct_object=
peeled_object=
while read -r object ref; do
  case "$ref" in
    "$tag_ref") direct_object=$object ;;
    "$tag_ref^{}") peeled_object=$object ;;
  esac
done < <(git ls-remote origin "$tag_ref" "$tag_ref^{}")
tag_commit=${peeled_object:-$direct_object}

if [[ -n "$tag_commit" && "$tag_commit" != "$target_sha" ]]; then
  echo "Release tag $tag already points to $tag_commit, not requested commit $target_sha." >&2
  exit 1
fi

if gh release view "$tag" >/dev/null 2>&1; then
  if [[ -z "$tag_commit" ]]; then
    echo "Release $tag exists but its remote tag could not be verified." >&2
    exit 1
  fi
  existing_draft=$(gh release view "$tag" --json isDraft --jq '.isDraft')
  if [[ "$existing_draft" != false ]]; then
    echo "Release $tag exists as a draft; refusing to treat an unpublished draft as a completed release." >&2
    exit 1
  fi
  existing_prerelease=$(gh release view "$tag" --json isPrerelease --jq '.isPrerelease')
  if [[ "$existing_prerelease" != "$prerelease" ]]; then
    echo "Release $tag already exists with a different release channel." >&2
    exit 1
  fi
  existing_assets=$(gh release view "$tag" --json assets --jq '.assets[].name' | LC_ALL=C sort)
  expected_assets=$(printf '%s\n' "${assets[@]##*/}" | LC_ALL=C sort)
  if [[ "$existing_assets" != "$expected_assets" ]]; then
    echo "Release $tag already exists with a different asset set; refusing to overwrite it." >&2
    exit 1
  fi
  checksum_dir=$(mktemp -d)
  trap 'rm -rf "$checksum_dir"' EXIT
  if ! gh release download "$tag" --dir "$checksum_dir" >/dev/null; then
    echo "Release $tag assets could not be downloaded for integrity verification." >&2
    exit 1
  fi
  if ! cmp -s "$assets_dir/SHA256SUMS" "$checksum_dir/SHA256SUMS"; then
    echo "Release $tag has different asset checksums; refusing to overwrite it." >&2
    exit 1
  fi
  downloaded_assets=$(find "$checksum_dir" -maxdepth 1 -type f -printf '%f\n' | LC_ALL=C sort)
  if [[ "$downloaded_assets" != "$expected_assets" ]]; then
    echo "Release $tag's downloaded asset set differs from its release listing." >&2
    exit 1
  fi
  if ! (cd "$checksum_dir" && sha256sum --check --status SHA256SUMS); then
    echo "Release $tag contains an asset that does not match its published SHA256SUMS file." >&2
    exit 1
  fi
  echo "Release $tag already exists for $target_sha with the expected assets; nothing to change."
  exit 0
fi

release_args=("$tag" "${assets[@]}" --title "$title")
if [[ "$prerelease" == true ]]; then
  release_args+=(--notes "$notes" --prerelease --latest=false)
else
  release_args+=(--generate-notes)
fi

if [[ -n "$tag_commit" ]]; then
  echo "Using existing tag $tag at the verified target commit."
  gh release create "${release_args[@]}" --verify-tag
else
  echo "Creating missing release tag $tag at $target_sha after package gates passed."
  gh release create "${release_args[@]}" --target "$target_sha"
fi
