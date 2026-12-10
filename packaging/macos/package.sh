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

required_secrets=(
  APPLE_DEVELOPER_ID_P12_BASE64
  APPLE_DEVELOPER_ID_P12_PASSWORD
  APPLE_DEVELOPER_IDENTITY
  APPLE_TEAM_ID
  APPLE_NOTARY_API_KEY_P8_BASE64
  APPLE_NOTARY_API_KEY_ID
  APPLE_NOTARY_API_ISSUER
)
for name in "${required_secrets[@]}"; do
  [[ -n "${!name:-}" ]] || fail "required signing secret is missing: $name"
done

[[ "$APPLE_DEVELOPER_IDENTITY" == "Developer ID Application: "* ]] \
  || fail "APPLE_DEVELOPER_IDENTITY must be a Developer ID Application identity"
[[ "$APPLE_TEAM_ID" =~ ^[A-Z0-9]{10}$ ]] || fail "APPLE_TEAM_ID must be a 10-character Apple Team ID"
[[ "$APPLE_DEVELOPER_IDENTITY" == *"($APPLE_TEAM_ID)" ]] \
  || fail "APPLE_DEVELOPER_IDENTITY must belong to APPLE_TEAM_ID"
[[ "$APPLE_NOTARY_API_KEY_ID" =~ ^[A-Z0-9]{10}$ ]] \
  || fail "APPLE_NOTARY_API_KEY_ID must be a 10-character App Store Connect key ID"
[[ "$APPLE_NOTARY_API_ISSUER" =~ ^[0-9a-fA-F-]{36}$ ]] \
  || fail "APPLE_NOTARY_API_ISSUER must be an issuer UUID"

for tool in codesign security xcrun hdiutil spctl ditto plutil openssl base64 python3 find lipo otool install_name_tool; do
  require_command "$tool"
done
[[ -x /usr/libexec/PlistBuddy ]] || fail "Apple PlistBuddy is unavailable"
[[ "$(uname -s)" == "Darwin" ]] || fail "macOS packaging must run on a macOS GitHub-hosted runner"
xcrun --find notarytool >/dev/null 2>&1 || fail "Xcode notarytool is unavailable"
xcrun --find stapler >/dev/null 2>&1 || fail "Xcode stapler is unavailable"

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

macos_build_root="$repo_root/platform/macos/.build"
[[ -d "$macos_build_root" ]] || fail "existing hosted SwiftUI build output is missing: $macos_build_root"
build_candidates=()
while IFS= read -r candidate; do
  build_candidates+=("$candidate")
done < <(find "$macos_build_root" -type f -path '*/release/Waypoint' -print)
[[ ${#build_candidates[@]} -eq 1 ]] \
  || fail "expected exactly one existing release executable named Waypoint under platform/macos/.build; found ${#build_candidates[@]}"
build_dir="$(dirname -- "${build_candidates[0]}")"
executable="${build_candidates[0]}"
[[ -x "$executable" ]] || fail "built SwiftUI executable is not executable: $executable"
[[ "$executable" == *"/arm64-apple-macosx/release/Waypoint" ]] \
  || fail "SwiftUI build output is not the expected arm64 macOS release product: $executable"

resource_bundles=()
for bundle in "$build_dir"/Waypoint_*.bundle; do
  [[ -d "$bundle" ]] && resource_bundles+=("$bundle")
done
[[ ${#resource_bundles[@]} -gt 0 ]] \
  || fail "SwiftPM localization/resource bundle is missing beside the existing executable in $build_dir"
icon="$repo_root/assets/icons/macos/Waypoint.icns"
[[ -s "$icon" ]] || fail "macOS app icon is missing: $icon"

if [[ "$output_dir" != /* ]]; then
  output_dir="$repo_root/$output_dir"
fi
mkdir -p -- "$output_dir"
[[ -z "$(find "$output_dir" -mindepth 1 -maxdepth 1 -print -quit)" ]] \
  || fail "package output directory must be empty to prevent stale artifacts: $output_dir"

temp_dir="$(mktemp -d "${TMPDIR:-/tmp}/waypoint-macos-package.XXXXXXXX")"
keychain_path="$temp_dir/Waypoint-signing.keychain-db"
keychain_password="$(openssl rand -hex 32)"
keychain_created=0
keychain_list_modified=0
original_keychains=()

cleanup() {
  status=$?
  trap - EXIT
  set +e
  if [[ "$keychain_list_modified" == "1" ]]; then
    security list-keychains -d user -s "${original_keychains[@]}" >/dev/null 2>&1
  fi
  if [[ "$keychain_created" == "1" ]]; then
    security delete-keychain "$keychain_path" >/dev/null 2>&1
  fi
  rm -rf -- "$temp_dir"
  exit "$status"
}
trap cleanup EXIT

cert_path="$temp_dir/developer-id.p12"
notary_key_path="$temp_dir/notary-api-key.p8"
printf '%s' "$APPLE_DEVELOPER_ID_P12_BASE64" | base64 -D > "$cert_path" \
  || fail "APPLE_DEVELOPER_ID_P12_BASE64 is not valid base64"
printf '%s' "$APPLE_NOTARY_API_KEY_P8_BASE64" | base64 -D > "$notary_key_path" \
  || fail "APPLE_NOTARY_API_KEY_P8_BASE64 is not valid base64"
chmod 600 "$cert_path" "$notary_key_path"
[[ -s "$cert_path" && -s "$notary_key_path" ]] || fail "decoded signing credentials are empty"
grep -q -- 'BEGIN PRIVATE KEY' "$notary_key_path" \
  || fail "Apple notarization key is not a valid PKCS#8 private-key file"

security create-keychain -p "$keychain_password" "$keychain_path" >/dev/null
keychain_created=1
security set-keychain-settings -lut 21600 "$keychain_path"
security unlock-keychain -p "$keychain_password" "$keychain_path"
security import "$cert_path" \
  -k "$keychain_path" \
  -P "$APPLE_DEVELOPER_ID_P12_PASSWORD" \
  -T /usr/bin/codesign \
  -T /usr/bin/security >/dev/null
security set-key-partition-list \
  -S apple-tool:,apple:,codesign: \
  -s \
  -k "$keychain_password" \
  "$keychain_path" >/dev/null

while IFS= read -r line; do
  line="${line#\"}"
  line="${line%\"}"
  [[ -n "$line" ]] && original_keychains+=("$line")
done < <(security list-keychains -d user)
security list-keychains -d user -s "$keychain_path" "${original_keychains[@]}"
keychain_list_modified=1

identities="$(security find-identity -v -p codesigning "$keychain_path")"
grep -Fq -- "\"$APPLE_DEVELOPER_IDENTITY\"" <<< "$identities" \
  || fail "the imported certificate does not contain the requested valid Developer ID identity"
grep -Fq -- "($APPLE_TEAM_ID)" <<< "$identities" \
  || fail "the imported Developer ID certificate does not match APPLE_TEAM_ID"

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
  codesign \
    --force \
    --options runtime \
    --timestamp \
    --identifier "$bundle_id.core" \
    --keychain "$keychain_path" \
    --sign "$APPLE_DEVELOPER_IDENTITY" \
    "$contents/Frameworks/libwaypoint_desktop_ffi.dylib"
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
/usr/libexec/PlistBuddy -c "Add :LSMinimumSystemVersion string 14.0" "$plist"
/usr/libexec/PlistBuddy -c "Add :LSApplicationCategoryType string public.app-category.utilities" "$plist"
/usr/libexec/PlistBuddy -c "Add :NSHighResolutionCapable bool true" "$plist"
plutil -lint "$plist" >/dev/null

lipo -verify_arch arm64 "$contents/MacOS/Waypoint" >/dev/null 2>&1 \
  || fail "the existing SwiftUI executable is not an arm64 binary"

codesign \
  --force \
  --options runtime \
  --timestamp \
  --identifier "$bundle_id" \
  --keychain "$keychain_path" \
  --sign "$APPLE_DEVELOPER_IDENTITY" \
  "$app"
codesign --verify --deep --strict --verbose=2 "$app"
signature_details="$(codesign -dv --verbose=4 "$app" 2>&1)" \
  || fail "could not inspect the signed app bundle"
grep -Fq -- "Authority=$APPLE_DEVELOPER_IDENTITY" <<< "$signature_details" \
  || fail "the app is not signed by the requested Developer ID identity"
grep -Fq -- "TeamIdentifier=$APPLE_TEAM_ID" <<< "$signature_details" \
  || fail "the app signature does not contain APPLE_TEAM_ID"
grep -Eq -- 'flags=.*\(.*runtime' <<< "$signature_details" \
  || fail "the app signature does not have the hardened runtime enabled"

notarize() {
  local submission="$1"
  local label="$2"
  local result="$temp_dir/$label-notary-result.json"
  local submission_id
  local status

  if ! xcrun notarytool submit "$submission" \
      --key "$notary_key_path" \
      --key-id "$APPLE_NOTARY_API_KEY_ID" \
      --issuer "$APPLE_NOTARY_API_ISSUER" \
      --wait \
      --output-format json > "$result"; then
    cat "$result" >&2 || true
    fail "Apple notarization submission failed for $label"
  fi

  read -r status submission_id < <(python3 - "$result" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as stream:
    result = json.load(stream)
print(result.get("status", ""), result.get("id", ""))
PY
  )
  [[ "$status" == "Accepted" && -n "$submission_id" ]] \
    || { cat "$result" >&2; fail "Apple notarization was not accepted for $label (status: ${status:-missing})"; }

  local log_path="$temp_dir/$label-notary-log.json"
  xcrun notarytool log "$submission_id" \
    --key "$notary_key_path" \
    --key-id "$APPLE_NOTARY_API_KEY_ID" \
    --issuer "$APPLE_NOTARY_API_ISSUER" \
    "$log_path" >/dev/null
  python3 - "$log_path" "$label" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as stream:
    report = json.load(stream)
issues = report.get("issues") or []
errors = [issue for issue in issues if issue.get("severity", "").lower() == "error"]
if errors:
    for issue in errors:
        print(f"{sys.argv[2]} notarization error: {issue.get('path', '')}: {issue.get('message', '')}", file=sys.stderr)
    raise SystemExit(1)
for issue in issues:
    if issue.get("severity", "").lower() == "warning":
        print(f"{sys.argv[2]} notarization warning: {issue.get('path', '')}: {issue.get('message', '')}", file=sys.stderr)
PY
  printf 'Apple notarization accepted: %s (%s)\n' "$label" "$submission_id"
}

initial_zip="$temp_dir/Waypoint-pre-staple.zip"
ditto -c -k --keepParent "$app" "$initial_zip"
notarize "$initial_zip" "app-bundle"
xcrun stapler staple "$app"
xcrun stapler validate "$app"
codesign --verify --deep --strict --verbose=2 "$app"
spctl --assess --type execute --verbose=2 "$app"

final_zip="$output_dir/Waypoint-macos-arm64.zip"
ditto -c -k --keepParent "$app" "$final_zip"
notarize "$final_zip" "zip-distribution"

volume="$temp_dir/dmg-volume"
mkdir -p "$volume"
ditto "$app" "$volume/Waypoint.app"
ln -s /Applications "$volume/Applications"
dmg="$output_dir/Waypoint-macos-arm64.dmg"
hdiutil create -srcFolder "$volume" -ov -format UDZO "$dmg"
codesign \
  --force \
  --timestamp \
  --identifier "$bundle_id.dmg" \
  --keychain "$keychain_path" \
  --sign "$APPLE_DEVELOPER_IDENTITY" \
  "$dmg"
codesign --verify --verbose=2 "$dmg"
hdiutil verify "$dmg"
notarize "$dmg" "dmg-distribution"
xcrun stapler staple "$dmg"
xcrun stapler validate "$dmg"
spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"

mount_point="$temp_dir/mounted-dmg"
mkdir -p "$mount_point"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount_point" "$dmg"
mounted_app="$mount_point/Waypoint.app"
[[ -d "$mounted_app" ]] || fail "verified disk image does not contain Waypoint.app"
codesign --verify --deep --strict --verbose=2 "$mounted_app"
xcrun stapler validate "$mounted_app"
spctl --assess --type execute --verbose=2 "$mounted_app"
hdiutil detach -quiet "$mount_point"

unpacked_zip="$temp_dir/unpacked-zip"
mkdir -p "$unpacked_zip"
ditto -x -k "$final_zip" "$unpacked_zip"
zipped_app="$unpacked_zip/Waypoint.app"
[[ -d "$zipped_app" ]] || fail "verified ZIP does not contain Waypoint.app"
codesign --verify --deep --strict --verbose=2 "$zipped_app"
xcrun stapler validate "$zipped_app"
spctl --assess --type execute --verbose=2 "$zipped_app"

python3 - "$output_dir" "$commit_sha" "$build_target" "$version" "$APPLE_TEAM_ID" <<'PY'
import hashlib
import json
import pathlib
import sys

output_dir = pathlib.Path(sys.argv[1])
commit_sha, rust_target, version, team_id = sys.argv[2:]
package_files = [
    "Waypoint-macos-arm64.dmg",
    "Waypoint-macos-arm64.zip",
]
files = []
for name in package_files:
    path = output_dir / name
    if not path.is_file() or path.stat().st_size == 0:
        raise SystemExit(f"verified package output is missing or empty: {path}")
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    files.append({"path": name, "sha256": digest.hexdigest()})

verification_assets = [
    {
        "path": "Waypoint-macos-arm64.dmg",
        "method": "Developer ID signature, hardened runtime app, Apple notarization, stapler validation, hdiutil verification, and Gatekeeper assessment",
        "result": "verified",
    },
    {
        "path": "Waypoint-macos-arm64.zip",
        "method": "Developer ID signed and stapled app, Apple notarization of final ZIP, extracted codesign/stapler validation, and Gatekeeper assessment",
        "result": "verified",
    },
]
metadata = {
    "schema_version": 1,
    "release_platform": "macos-arm64",
    "rust_target": rust_target,
    "commit_sha": commit_sha,
    "package_version": version,
    "signature_status": "signed",
    "signing_identity": "Developer ID Application",
    "apple_team_id": team_id,
    "files": files,
    "signature_verification": {
        "result": "verified",
        "assets": verification_assets,
    },
}
temporary = output_dir / ".PACKAGE-METADATA.json.tmp"
temporary.write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n", encoding="utf-8")
temporary.replace(output_dir / "PACKAGE-METADATA.json")
PY

printf 'Created and verified macOS release packages in %s\n' "$output_dir"
