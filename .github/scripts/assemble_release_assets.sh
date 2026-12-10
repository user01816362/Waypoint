#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "Usage: assemble_release_assets.sh <downloaded-artifacts> <output-directory>" >&2
  exit 2
fi

artifact_root=$1
output_dir=$2
if [[ ! -d "$artifact_root" ]]; then
  echo "Downloaded package directory does not exist: $artifact_root" >&2
  exit 1
fi
mkdir -p "$output_dir"
if [[ -n "$(find "$output_dir" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
  echo "Release asset output directory is not empty: $output_dir" >&2
  exit 1
fi

shopt -s nullglob
artifact_dirs=("$artifact_root"/waypoint-package-*)
if [[ ${#artifact_dirs[@]} -eq 0 ]]; then
  echo "No platform package artifacts were downloaded." >&2
  exit 1
fi

for artifact_dir in "${artifact_dirs[@]}"; do
  [[ -d "$artifact_dir" ]] || continue
  artifact_name=${artifact_dir##*/}
  platform=${artifact_name#waypoint-package-}
  platform=${platform%-${GITHUB_SHA:?GITHUB_SHA must be set}}
  while IFS= read -r -d '' source_file; do
    name=${source_file##*/}
    if [[ "$name" == "PACKAGE-METADATA.json" ]]; then
      name="Waypoint-${platform}-PACKAGE-METADATA.json"
    fi
    destination="$output_dir/$name"
    if [[ -e "$destination" ]]; then
      echo "Duplicate release asset name: $name" >&2
      exit 1
    fi
    cp -- "$source_file" "$destination"
  done < <(find "$artifact_dir" -type f -print0)
done

if [[ -z "$(find "$output_dir" -type f -print -quit)" ]]; then
  echo "No files were found in the downloaded platform packages." >&2
  exit 1
fi

(
  cd "$output_dir"
  files=(*)
  sha256sum "${files[@]}" > SHA256SUMS
)
