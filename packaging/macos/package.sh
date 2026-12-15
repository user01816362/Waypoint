#!/usr/bin/env bash
set -euo pipefail

fail() {
  printf 'macOS packaging failed: %s\n' "$*" >&2
  exit 1
}

require_command() {
  command -v "$1" >/dev/null 2>&1 || fail "required command is missing: $1"
}

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd -- "$script_dir/../.." && pwd -P)"

release_platform="${WAYPOINT_RELEASE_PLATFORM:-}"
build_target="${WAYPOINT_BUILD_TARGET:-}"
output_dir="${WAYPOINT_OUTPUT_DIR:-}"
commit_sha="${WAYPOINT_COMMIT_SHA:-}"

[[ "$release_platform" == "macos-arm64" ]] || fail "WAYPOINT_RELEASE_PLATFORM must be macos-arm64"
[[ "$build_target" == "aarch64-apple-darwin" ]] || fail "WAYPOINT_BUILD_TARGET must be aarch64-apple-darwin"
[[ -n "$output_dir" ]] || fail "WAYPOINT_OUTPUT_DIR is required"
[[ "$commit_sha" =~ ^[0-9a-fA-F]{40}$ ]] || fail "WAYPOINT_COMMIT_SHA must be a full 40-character commit SHA"

for tool in codesign diskutil ditto plutil python3 swift lipo otool install_name_tool install awk sed; do
  require_command "$tool"
done
[[ -x /usr/libexec/PlistBuddy ]] || fail "Apple PlistBuddy is unavailable"
[[ "$(uname -s)" == "Darwin" ]] || fail "macOS packaging must run on a macOS GitHub-hosted runner"

version="$(awk '
  /^\[workspace\.package\]$/ { in_section = 1; next }
  in_section && /^\[/ { exit }
  in_section && /^version[[:space:]]*=/ {
    sub(/^[^=]*=[[:space:]]*"/, "")
    sub(/"[[:space:]]*$/, "")
    print
    exit
  }
' "$repo_root/Cargo.toml")"
[[ "$version" =~ ^[0-9]+(\.[0-9]+){1,2}$ ]] \
  || fail "could not read a numeric macOS-compatible workspace version from Cargo.toml"

build_dir="$(swift build --package-path "$repo_root/platform" --configuration release --show-bin-path)" \
  || fail "SwiftPM could not locate the existing release output directory"
[[ -d "$build_dir" ]] || fail "existing hosted SwiftUI build output directory is missing: $build_dir"
executable="$build_dir/Waypoint"
[[ -x "$executable" ]] || fail "built SwiftUI executable is not executable: $executable"

resource_bundles=()
for bundle in "$build_dir"/*.bundle; do
  [[ -d "$bundle" ]] && resource_bundles+=("$bundle")
done
[[ ${#resource_bundles[@]} -gt 0 ]] \
  || fail "SwiftPM produced no localization/resource bundle beside the existing executable in $build_dir"
icon="$repo_root/assets/icons/macos/Waypoint.icns"
[[ -s "$icon" ]] || fail "macOS app icon is missing: $icon"

if [[ "$output_dir" != /* ]]; then
  output_dir="$repo_root/$output_dir"
fi
mkdir -p -- "$output_dir"
[[ -z "$(find "$output_dir" -mindepth 1 -maxdepth 1 -print -quit)" ]] \
  || fail "package output directory must be empty to prevent stale artifacts: $output_dir"

temp_dir="$(mktemp -d "${TMPDIR:-/tmp}/waypoint-macos-package.XXXXXXXX")"
mount_point="$temp_dir/mounted-dmg"
mounted=0
mounted_device=""
cleanup() {
  status=$?
  trap - EXIT
  set +e
  if [[ "$mounted" == "1" ]]; then
    if [[ -n "$mounted_device" ]]; then
      diskutil eject "$mounted_device" >/dev/null 2>&1
    else
      diskutil eject "$mount_point" >/dev/null 2>&1 || diskutil unmount "$mount_point" >/dev/null 2>&1
    fi
  fi
  rm -rf -- "$temp_dir"
  exit "$status"
}
trap cleanup EXIT

app="$temp_dir/Waypoint.app"
contents="$app/Contents"
bundle_id="com.waypoint.manager"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$executable" "$contents/MacOS/Waypoint"
install -m 644 "$icon" "$contents/Resources/Waypoint.icns"
for bundle in "${resource_bundles[@]}"; do
  ditto "$bundle" "$contents/Resources/$(basename -- "$bundle")"
done

core_dylib="$repo_root/target/$build_target/release/libwaypoint_desktop_ffi.dylib"
core_reference="$(otool -L "$contents/MacOS/Waypoint" | sed -nE 's/^[[:space:]]*(.*libwaypoint_desktop_ffi\.dylib) \(compatibility version.*$/\1/p' | head -n 1)"
if [[ -n "$core_reference" ]]; then
  [[ -s "$core_dylib" ]] || fail "SwiftUI executable links the Rust core dynamically, but its existing release artifact is missing: $core_dylib"
  lipo -verify_arch arm64 "$core_dylib" >/dev/null 2>&1 \
    || fail "the existing Rust core dynamic library is not an arm64 binary"
  mkdir -p "$contents/Frameworks"
  install -m 755 "$core_dylib" "$contents/Frameworks/libwaypoint_desktop_ffi.dylib"
  install_name_tool -id "@rpath/libwaypoint_desktop_ffi.dylib" "$contents/Frameworks/libwaypoint_desktop_ffi.dylib"
  if [[ "$core_reference" != "@rpath/libwaypoint_desktop_ffi.dylib" ]]; then
    install_name_tool -change "$core_reference" "@rpath/libwaypoint_desktop_ffi.dylib" "$contents/MacOS/Waypoint"
  fi
  if ! otool -l "$contents/MacOS/Waypoint" | grep -Fq '@executable_path/../Frameworks'; then
    install_name_tool -add_rpath '@executable_path/../Frameworks' "$contents/MacOS/Waypoint"
  fi
  codesign --force --sign - "$contents/Frameworks/libwaypoint_desktop_ffi.dylib"
fi

plist="$contents/Info.plist"
printf 'APPL????' > "$contents/PkgInfo"
cat > "$plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict/>
</plist>
PLIST
/usr/libexec/PlistBuddy -c "Add :CFBundleExecutable string Waypoint" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleIdentifier string $bundle_id" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleInfoDictionaryVersion string 6.0" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleName string Waypoint" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleDisplayName string Waypoint" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleDevelopmentRegion string en" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundlePackageType string APPL" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string $version" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleVersion string $version" "$plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleIconFile string Waypoint" "$plist"
/usr/libexec/PlistBuddy -c "Add :LSMinimumSystemVersion string 27.0" "$plist"
/usr/libexec/PlistBuddy -c "Add :LSApplicationCategoryType string public.app-category.utilities" "$plist"
/usr/libexec/PlistBuddy -c "Add :NSHighResolutionCapable bool true" "$plist"
plutil -lint "$plist" >/dev/null

lipo -verify_arch arm64 "$contents/MacOS/Waypoint" >/dev/null 2>&1 \
  || fail "the existing SwiftUI executable is not an arm64 binary"

codesign --force --sign - "$app"
codesign --verify --strict "$app"

final_zip="$output_dir/Waypoint-macos-arm64.zip"
ditto -c -k --keepParent "$app" "$final_zip"

volume="$temp_dir/dmg-volume"
mkdir -p "$volume"
ditto "$app" "$volume/Waypoint.app"
ln -s /Applications "$volume/Applications"
dmg="$output_dir/Waypoint-macos-arm64.dmg"
diskutil image create from --format UDZO --volumeName Waypoint "$volume" "$dmg" >/dev/null

mkdir -p "$mount_point"
attach_output="$(diskutil image attach --readOnly --nobrowse --mountPoint "$mount_point" "$dmg")"
mounted=1
mounted_device="$(printf '%s\n' "$attach_output" | awk 'NF { device=$1; sub("^/dev/", "", device); print device; exit }')"
[[ "$mounted_device" =~ ^disk[0-9]+(s[0-9]+)?$ ]] \
  || fail "disk image was attached, but diskutil did not return a usable device identifier"
mounted_app="$mount_point/Waypoint.app"
[[ -d "$mounted_app" ]] || fail "disk image does not contain Waypoint.app"
[[ -x "$mounted_app/Contents/MacOS/Waypoint" ]] \
  || fail "disk image app bundle executable is missing or not executable"
plutil -lint "$mounted_app/Contents/Info.plist" >/dev/null
diskutil eject "$mounted_device" >/dev/null
mounted=0
mounted_device=""

unpacked_zip="$temp_dir/unpacked-zip"
mkdir -p "$unpacked_zip"
ditto -x -k "$final_zip" "$unpacked_zip"
zipped_app="$unpacked_zip/Waypoint.app"
[[ -d "$zipped_app" ]] || fail "ZIP does not contain Waypoint.app"
[[ -x "$zipped_app/Contents/MacOS/Waypoint" ]] \
  || fail "ZIP app bundle executable is missing or not executable"
plutil -lint "$zipped_app/Contents/Info.plist" >/dev/null

python3 - "$output_dir" "$commit_sha" "$build_target" "$version" <<'PY'
import hashlib
import json
import pathlib
import sys

output_dir = pathlib.Path(sys.argv[1])
commit_sha, rust_target, version = sys.argv[2:]
package_files = [
    "Waypoint-macos-arm64.dmg",
    "Waypoint-macos-arm64.zip",
]
files = []
for name in package_files:
    path = output_dir / name
    if not path.is_file() or path.stat().st_size == 0:
        raise SystemExit(f"package output is missing or empty: {path}")
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    files.append({"path": name, "sha256": digest.hexdigest()})

verification_assets = [
    {
        "path": name,
        "method": "No code signing or notarization is performed; container integrity was checked and a SHA-256 digest is recorded",
        "result": "not-signed",
    }
    for name in package_files
]
metadata = {
    "schema_version": 1,
    "release_platform": "macos-arm64",
    "rust_target": rust_target,
    "commit_sha": commit_sha,
    "package_version": version,
    "signature_status": "unsigned",
    "files": files,
    "signature_verification": {
        "result": "not-signed",
        "method": "No platform code signature or notarization is produced; container integrity is checked and SHA-256 digests are recorded.",
        "assets": verification_assets,
    },
}
temporary = output_dir / ".PACKAGE-METADATA.json.tmp"
temporary.write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n", encoding="utf-8")
temporary.replace(output_dir / "PACKAGE-METADATA.json")
PY

printf 'Created unsigned macOS release packages in %s\n' "$output_dir"
