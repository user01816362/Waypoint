#!/usr/bin/env bash
set -euo pipefail

fail() {
  printf 'Linux packaging failed: %s\n' "$*" >&2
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

[[ "$release_platform" == "linux-x86_64" ]] || fail "WAYPOINT_RELEASE_PLATFORM must be linux-x86_64"
[[ "$build_target" == "x86_64-unknown-linux-gnu" ]] || fail "WAYPOINT_BUILD_TARGET must be x86_64-unknown-linux-gnu"
[[ -n "$output_dir" ]] || fail "WAYPOINT_OUTPUT_DIR is required"
[[ "$commit_sha" =~ ^[0-9a-fA-F]{40}$ ]] || fail "WAYPOINT_COMMIT_SHA must be a full 40-character commit SHA"

required_secrets=(WAYPOINT_GPG_PRIVATE_KEY_BASE64 WAYPOINT_GPG_PASSPHRASE WAYPOINT_GPG_FINGERPRINT)
for name in "${required_secrets[@]}"; do
  [[ -n "${!name:-}" ]] || fail "required signing secret is missing: $name"
done
[[ "$WAYPOINT_GPG_FINGERPRINT" =~ ^([A-Fa-f0-9]{40}|[A-Fa-f0-9]{64})$ ]] \
  || fail "WAYPOINT_GPG_FINGERPRINT must be a full OpenPGP fingerprint"
expected_fingerprint="${WAYPOINT_GPG_FINGERPRINT^^}"

for tool in appimage-builder appimagetool gpg ldd dpkg-query tar zstd sha256sum python3 awk sed sort find file readlink msgfmt; do
  require_command "$tool"
done
[[ "$(uname -s)" == "Linux" ]] || fail "Linux packaging must run on a Linux GitHub-hosted runner"
[[ "$(uname -m)" == "x86_64" ]] || fail "Linux packaging runner must be x86_64"

builder_version="$(appimage-builder --version 2>&1 || true)"
grep -Eq '(^|[^0-9])1\.1\.0([^0-9]|$)' <<< "$builder_version" \
  || fail "appimage-builder 1.1.0 stable is required; found: ${builder_version:-no version output}"
appimagetool --version >/dev/null 2>&1 \
  || fail "appimagetool must be installed and callable; appimage-builder may not download an unpinned tool during release packaging"
gpg --version >/dev/null 2>&1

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
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][A-Za-z0-9.-]+)?$ ]] \
  || fail "could not read a valid workspace package version from Cargo.toml"

binary="$repo_root/target/$build_target/release/waypoint"
[[ -s "$binary" && -x "$binary" ]] \
  || fail "existing hosted GTK release output is missing or not executable: $binary"
file_description="$(file -b "$binary")"
grep -Eq 'ELF 64-bit LSB.*x86-64' <<< "$file_description" \
  || fail "the existing Linux application binary is not x86_64 ELF: $file_description"
if ldd "$binary" 2>&1 | grep -Fq 'not found'; then
  fail "the existing Linux application binary has unresolved shared-library dependencies"
fi

if [[ "$output_dir" != /* ]]; then
  output_dir="$repo_root/$output_dir"
fi
mkdir -p -- "$output_dir"
[[ -z "$(find "$output_dir" -mindepth 1 -maxdepth 1 -print -quit)" ]] \
  || fail "package output directory must be empty to prevent stale artifacts: $output_dir"

temp_dir="$(mktemp -d "${TMPDIR:-/tmp}/waypoint-linux-package.XXXXXXXX")"
gpg_home="$temp_dir/gnupg"
appdir="$temp_dir/AppDir"
workdir="$temp_dir/work"
mkdir -m 700 "$gpg_home"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps" "$workdir"

cleanup() {
  status=$?
  trap - EXIT
  set +e
  rm -rf -- "$temp_dir"
  exit "$status"
}
trap cleanup EXIT

export GNUPGHOME="$gpg_home"
export APPIMAGETOOL_SIGN_PASSPHRASE="$WAYPOINT_GPG_PASSPHRASE"
private_key_path="$temp_dir/waypoint-gpg-private-key.asc"
printf '%s' "$WAYPOINT_GPG_PRIVATE_KEY_BASE64" | base64 --decode > "$private_key_path" \
  || fail "WAYPOINT_GPG_PRIVATE_KEY_BASE64 is not valid base64"
chmod 600 "$private_key_path"
[[ -s "$private_key_path" ]] || fail "decoded GPG private key is empty"
gpg --batch --import "$private_key_path" >/dev/null 2>&1 \
  || fail "could not import the release GPG private key"
actual_fingerprint="$(gpg --batch --with-colons --list-secret-keys "$expected_fingerprint" | awk -F: '$1 == "fpr" { print toupper($10); exit }')"
[[ "$actual_fingerprint" == "$expected_fingerprint" ]] \
  || fail "the imported secret key does not match WAYPOINT_GPG_FINGERPRINT"

icon="$repo_root/assets/icons/linux/hicolor/256x256/apps/waypoint.png"
[[ -s "$icon" ]] || fail "Linux application icon is missing: $icon"
install -m 755 "$binary" "$appdir/usr/bin/waypoint"
install -m 644 "$icon" "$appdir/waypoint.png"
install -m 644 "$icon" "$appdir/usr/share/icons/hicolor/256x256/apps/waypoint.png"
linguas_file="$repo_root/platform/linux/po/LINGUAS"
[[ -s "$linguas_file" ]] || fail "Linux localization language list is missing or empty: $linguas_file"
while IFS= read -r locale || [[ -n "$locale" ]]; do
  locale="${locale%%#*}"
  locale="${locale//[[:space:]]/}"
  [[ -n "$locale" ]] || continue
  [[ "$locale" =~ ^[A-Za-z]{2,3}([_-][A-Za-z0-9]{2,8})*$ ]] \
    || fail "invalid locale listed in LINGUAS: $locale"
  catalog="$repo_root/platform/linux/po/$locale.po"
  [[ -s "$catalog" ]] || fail "catalog listed in LINGUAS is missing: $catalog"
  locale_output="$appdir/usr/share/locale/$locale/LC_MESSAGES"
  install -d -m 755 "$locale_output"
  msgfmt --check --check-header --check-format --output-file "$locale_output/waypoint.mo" "$catalog" \
    || fail "could not compile or validate the $locale catalog"
done < "$linguas_file"
cat > "$appdir/usr/share/applications/waypoint.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Waypoint
Comment=Manage game installations, profiles, and mods
Exec=waypoint %U
Icon=waypoint
Terminal=false
Categories=Game;Utility;
StartupNotify=true
DESKTOP

[[ -f /etc/os-release ]] || fail "runner distribution is missing /etc/os-release"
# shellcheck disable=SC1091
. /etc/os-release
[[ "${ID:-}" == "ubuntu" ]] || fail "AppImage packaging currently requires an Ubuntu runner with signed Ubuntu apt repositories"
codename="${VERSION_CODENAME:-}"
[[ "$codename" =~ ^[a-z][a-z0-9-]*$ ]] || fail "could not read a valid Ubuntu VERSION_CODENAME"

dependency_packages="$temp_dir/runtime-packages.txt"
: > "$dependency_packages"
while IFS= read -r library_path; do
  [[ -n "$library_path" ]] || continue
  case "$library_path" in
    linux-vdso*|/lib64/ld-linux*|/lib/x86_64-linux-gnu/ld-linux*|/usr/lib/x86_64-linux-gnu/ld-linux*)
      continue
      ;;
  esac
  [[ "$library_path" == /* ]] || continue
  owner="$(dpkg-query -S "$library_path" 2>/dev/null | awk -F': ' 'NR == 1 { print $1 }' || true)"
  if [[ -z "$owner" ]]; then
    resolved_library="$(readlink -f "$library_path" 2>/dev/null || true)"
    if [[ -n "$resolved_library" ]]; then
      owner="$(dpkg-query -S "$resolved_library" 2>/dev/null | awk -F': ' 'NR == 1 { print $1 }' || true)"
    fi
  fi
  [[ -n "$owner" ]] || fail "could not map an application runtime library to an Ubuntu package: $library_path"
  package="${owner%%:*}"
  [[ "$package" == "libc6" ]] && continue
  [[ "$package" =~ ^[a-z0-9][a-z0-9.+-]*$ ]] || fail "unexpected runtime package name from dpkg-query: $package"
  printf '%s\n' "$package" >> "$dependency_packages"
done < <(ldd "$binary" | awk '$2 == "=>" && $3 ~ /^\// { print $3 } $1 ~ /^\// { print $1 }')

sort -u "$dependency_packages" -o "$dependency_packages"
grep -qx 'libgtk-4-1' "$dependency_packages" \
  || printf '%s\n' 'libgtk-4-1' >> "$dependency_packages"
grep -qx 'libgtk-4-common' "$dependency_packages" \
  || printf '%s\n' 'libgtk-4-common' >> "$dependency_packages"
grep -qx 'adwaita-icon-theme' "$dependency_packages" \
  || printf '%s\n' 'adwaita-icon-theme' >> "$dependency_packages"
grep -qx 'hicolor-icon-theme' "$dependency_packages" \
  || printf '%s\n' 'hicolor-icon-theme' >> "$dependency_packages"
sort -u "$dependency_packages" -o "$dependency_packages"

recipe="$workdir/AppImageBuilder.yml"
{
  cat <<EOF
version: 1
AppDir:
  path: $appdir
  app_info:
    id: com.waypoint.manager
    name: Waypoint
    icon: waypoint
    version: $version
    exec: usr/bin/waypoint
    exec_args: \$@
  apt:
    arch: amd64
    sources:
      - sourceline: 'deb [arch=amd64] https://archive.ubuntu.com/ubuntu/ $codename main restricted universe multiverse'
      - sourceline: 'deb [arch=amd64] https://archive.ubuntu.com/ubuntu/ $codename-updates main restricted universe multiverse'
      - sourceline: 'deb [arch=amd64] https://security.ubuntu.com/ubuntu/ $codename-security main restricted universe multiverse'
    include:
EOF
  while IFS= read -r package; do
    printf '      - %s\n' "$package"
  done < "$dependency_packages"
  cat <<'EOF'
    exclude:
      - libc6
EOF
  cat <<EOF
AppImage:
  arch: x86_64
  file_name: Waypoint-linux-x86_64.AppImage
EOF
} > "$recipe"

(
  cd -- "$workdir"
  appimage-builder --recipe "$recipe" --skip-test
)

appimage="$workdir/Waypoint-linux-x86_64.AppImage"
[[ -s "$appimage" && -x "$appimage" ]] \
  || fail "appimage-builder did not produce the required x86_64 AppImage"
[[ -x "$appdir/AppRun" ]] || fail "appimage-builder did not create the AppDir AppRun launcher"
[[ -s "$appdir/usr/bin/waypoint" ]] || fail "AppDir is missing the existing Waypoint binary"

appimage_output="$output_dir/Waypoint-linux-x86_64.AppImage"
install -m 755 "$appimage" "$appimage_output"
appimage_signature="$appimage_output.asc"
archive="$output_dir/Waypoint-linux-x86_64.tar.zst"
archive_signature="$archive.asc"

sign_and_verify() {
  local artifact="$1"
  local signature="$2"
  local status_file="$3"
  local description="$4"

  printf '%s\n' "$WAYPOINT_GPG_PASSPHRASE" | gpg \
    --homedir "$gpg_home" \
    --batch \
    --yes \
    --pinentry-mode loopback \
    --passphrase-fd 0 \
    --local-user "$expected_fingerprint" \
    --armor \
    --detach-sign \
    --output "$signature" \
    "$artifact" \
    >/dev/null 2>&1 \
    || fail "could not create the detached GPG signature for $description"

  gpg --homedir "$gpg_home" --batch --status-fd 1 --verify "$signature" "$artifact" > "$status_file" 2>&1 \
    || { cat "$status_file" >&2; fail "detached GPG signature verification failed for $description"; }
  awk -v expected="$expected_fingerprint" '
    $1 == "[GNUPG:]" && $2 == "VALIDSIG" {
      for (index = 3; index <= NF; index++) {
        if (toupper($index) == expected) valid = 1
      }
    }
    END { exit !valid }
  ' "$status_file" || fail "detached signature for $description does not match WAYPOINT_GPG_FINGERPRINT"
}

sign_and_verify "$appimage_output" "$appimage_signature" "$temp_dir/appimage-gpg-status.txt" "AppImage"

source_epoch="$(git -C "$repo_root" show -s --format=%ct "$commit_sha")" \
  || fail "could not read the source commit timestamp for reproducible archive metadata"
[[ "$source_epoch" =~ ^[0-9]+$ ]] || fail "source commit timestamp is not numeric"
tar \
  --sort=name \
  --mtime="@$source_epoch" \
  --owner=0 \
  --group=0 \
  --numeric-owner \
  --zstd \
  --create \
  --file "$archive" \
  --directory "$(dirname -- "$appdir")" \
  "$(basename -- "$appdir")"

sign_and_verify "$archive" "$archive_signature" "$temp_dir/archive-gpg-status.txt" "tar.zst archive"

python3 - "$output_dir" "$commit_sha" "$build_target" "$version" "$expected_fingerprint" <<'PY'
import hashlib
import json
import pathlib
import sys

output_dir = pathlib.Path(sys.argv[1])
commit_sha, rust_target, version, fingerprint = sys.argv[2:]
package_files = [
    "Waypoint-linux-x86_64.AppImage",
    "Waypoint-linux-x86_64.AppImage.asc",
    "Waypoint-linux-x86_64.tar.zst",
    "Waypoint-linux-x86_64.tar.zst.asc",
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

metadata = {
    "schema_version": 1,
    "release_platform": "linux-x86_64",
    "rust_target": rust_target,
    "commit_sha": commit_sha,
    "package_version": version,
    "signature_status": "signed",
    "signature_key_fingerprint": fingerprint,
    "files": files,
    "signature_verification": {
        "result": "verified",
        "assets": [
            {
                "path": "Waypoint-linux-x86_64.AppImage",
                "signature_file": "Waypoint-linux-x86_64.AppImage.asc",
                "method": "GnuPG verified detached OpenPGP signature over AppImage bytes and VALIDSIG matched the configured release key fingerprint",
                "result": "verified",
            },
            {
                "path": "Waypoint-linux-x86_64.tar.zst",
                "signature_file": "Waypoint-linux-x86_64.tar.zst.asc",
                "method": "GnuPG verified detached OpenPGP signature over archive bytes and VALIDSIG matched the configured release key fingerprint",
                "result": "verified",
            },
        ],
    },
}
temporary = output_dir / ".PACKAGE-METADATA.json.tmp"
temporary.write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n", encoding="utf-8")
temporary.replace(output_dir / "PACKAGE-METADATA.json")
PY

printf 'Created and verified Linux release packages in %s\n' "$output_dir"
