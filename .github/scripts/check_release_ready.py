from pathlib import Path
import argparse
import hashlib
import json
import sys

ROOT = Path(__file__).resolve().parents[2]
ALLOWED_STATUSES = {"source-reviewed", "build-verified", "runtime-verified", "unsupported"}
REQUIRED_PACKAGE_FORMATS = {
    "windows-x86_64": (".msix", ".zip"),
    "macos-arm64": (".dmg", ".zip"),
    "linux-x86_64": (".appimage", ".tar.zst"),
}
REQUIRED_CELL_FIELDS = (
    "release_platform", "game_id", "game_build", "os_version", "cpu", "runtime", "loader",
    "adapter_version", "graphics_api", "launch_route", "menu_route", "execution_environment",
    "process_namespace", "status", "verified_on", "evidence_ref",
)


def fail(message: str) -> None:
    print(f"Release blocked: {message}", file=sys.stderr)
    raise SystemExit(1)


def load_manifest(require_runtime_support: bool = True) -> dict:
    try:
        data = json.loads((ROOT / "support/compatibility.json").read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"cannot read compatibility manifest: {error}")
    if data.get("schema_version") != 1:
        fail("unsupported or missing compatibility schema version")
    platforms = data.get("release_platforms")
    cells = data.get("cells")
    targets = data.get("build_targets")
    if not isinstance(platforms, list) or not platforms or not all(isinstance(p, str) and p for p in platforms):
        fail("release_platforms must be a non-empty list of names")
    if len(set(platforms)) != len(platforms):
        fail("release_platforms contains duplicates")
    if not isinstance(cells, list) or not isinstance(targets, list):
        fail("cells and build_targets must be lists")

    target_map = {}
    for target in targets:
        if not isinstance(target, dict) or not all(target.get(field) for field in ("release_platform", "runner", "rust_target", "host_target")):
            fail("each build target needs release_platform, runner, rust_target, and host_target")
        platform = target["release_platform"]
        if platform not in platforms or platform in target_map:
            fail(f"invalid or duplicate build target for {platform}")
        target_map[platform] = target
    if set(target_map) != set(platforms):
        fail("every release platform must have exactly one build target")

    identities = set()
    for index, cell in enumerate(cells):
        if not isinstance(cell, dict):
            fail(f"cell {index} is not an object")
        absent = [key for key in REQUIRED_CELL_FIELDS if not isinstance(cell.get(key), str) or not cell[key].strip()]
        if absent:
            fail(f"cell {index} lacks required fields: {', '.join(absent)}")
        if cell["status"] not in ALLOWED_STATUSES:
            fail(f"cell {index} has unknown status {cell['status']!r}")
        if cell["execution_environment"] not in {"native", "proton", "wine"}:
            fail(f"cell {index} has unknown execution environment")
        if cell["release_platform"] not in platforms:
            fail(f"cell {index} references undeclared platform {cell['release_platform']}")
        identity = tuple(cell[field] for field in (
            "release_platform", "game_id", "game_build", "os_version", "cpu", "runtime", "loader",
            "execution_environment", "process_namespace",
        ))
        if identity in identities:
            fail(f"duplicate/conflicting compatibility cell at index {index}")
        identities.add(identity)
        reference = cell["evidence_ref"]
        if reference.startswith("/") or ".." in Path(reference).parts:
            fail(f"cell {index} evidence_ref must be a URL or safe repository-relative path")

    if require_runtime_support:
        verified = {cell["release_platform"] for cell in cells if cell["status"] == "runtime-verified"}
        missing = sorted(set(platforms) - verified)
        if missing:
            fail("runtime-verified cells are missing for: " + ", ".join(missing))
    return data


def verify_packages(manifest: dict, artifact_root: Path, expected_commit: str | None) -> None:
    targets = {target["release_platform"]: target for target in manifest["build_targets"]}
    for platform in manifest["release_platforms"]:
        candidates = sorted(artifact_root.glob(f"waypoint-package-{platform}-*"))
        if len(candidates) != 1 or not candidates[0].is_dir():
            fail(f"expected exactly one package artifact directory for {platform}")
        package_dir = candidates[0]
        if package_dir.is_symlink():
            fail(f"{platform} package artifact directory must not be a symbolic link")
        metadata_path = package_dir / "PACKAGE-METADATA.json"
        if metadata_path.is_symlink():
            fail(f"{platform} package metadata must not be a symbolic link")
        try:
            package = json.loads(metadata_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as error:
            fail(f"{platform} package metadata is missing or invalid: {error}")
        if package.get("release_platform") != platform:
            fail(f"package metadata target does not match {platform}")
        if package.get("rust_target") != targets[platform]["rust_target"]:
            fail(f"package Rust target does not match the declared target for {platform}")
        if expected_commit and package.get("commit_sha") != expected_commit:
            fail(f"{platform} package was not built from this commit")
        if package.get("signature_status") != "signed":
            fail(f"{platform} package is not signed; release publication is blocked")
        files = package.get("files")
        if not isinstance(files, list) or not files:
            fail(f"{platform} package metadata has no installable files")
        file_paths = set()
        for record in files:
            if not isinstance(record, dict):
                fail(f"{platform} package file record is not an object")
            relative = Path(record.get("path", ""))
            expected_digest = record.get("sha256")
            if relative.is_absolute() or ".." in relative.parts or not isinstance(expected_digest, str) or not expected_digest:
                fail(f"{platform} package contains an invalid file record")
            file_path = (package_dir / relative).resolve()
            if package_dir.resolve() not in file_path.parents or not file_path.is_file():
                fail(f"{platform} package file is missing or escapes its artifact directory")
            if file_path.stat().st_size == 0:
                fail(f"{platform} package file is empty: {relative}")
            digest = hashlib.sha256(file_path.read_bytes()).hexdigest()
            if digest.lower() != expected_digest.lower():
                fail(f"{platform} package checksum does not match: {relative}")
            normalized = relative.as_posix().lower()
            if normalized in file_paths:
                fail(f"{platform} package metadata lists a file more than once: {relative}")
            file_paths.add(normalized)

        actual_paths = set()
        for path in package_dir.rglob("*"):
            if path.is_symlink():
                fail(f"{platform} package artifact contains a symbolic link: {path.relative_to(package_dir)}")
            if path.is_file() and path != metadata_path:
                actual_paths.add(path.relative_to(package_dir).as_posix().lower())
        if actual_paths != file_paths:
            untracked = sorted(actual_paths - file_paths)
            missing = sorted(file_paths - actual_paths)
            details = []
            if untracked:
                details.append("unverified files: " + ", ".join(untracked))
            if missing:
                details.append("missing metadata files: " + ", ".join(missing))
            fail(f"{platform} package file set does not exactly match its metadata ({'; '.join(details)})")

        missing_formats = [
            extension for extension in REQUIRED_PACKAGE_FORMATS[platform]
            if not any(path.endswith(extension) for path in file_paths)
        ]
        if missing_formats:
            fail(f"{platform} package is missing required formats: {', '.join(missing_formats)}")

        verification = package.get("signature_verification")
        if not isinstance(verification, dict) or verification.get("result") != "verified":
            fail(f"{platform} package metadata lacks successful platform signature verification")
        verified_assets = verification.get("assets")
        if not isinstance(verified_assets, list):
            fail(f"{platform} package metadata lacks per-file signature verification results")
        verified_paths = {}
        for record in verified_assets:
            if not isinstance(record, dict) or record.get("result") != "verified":
                fail(f"{platform} package contains an unsigned or unverified output")
            path = record.get("path")
            method = record.get("method")
            if not isinstance(path, str) or not isinstance(method, str) or not method.strip():
                fail(f"{platform} package has an invalid signature verification record")
            verified_paths[Path(path).as_posix().lower()] = record

        for extension in REQUIRED_PACKAGE_FORMATS[platform]:
            required_paths = [path for path in file_paths if path.endswith(extension)]
            for path in required_paths:
                if path not in verified_paths:
                    fail(f"{platform} package format {path} has no verified-signature record")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--artifacts-dir", type=Path)
    parser.add_argument("--commit")
    parser.add_argument(
        "--allow-unsupported-games",
        action="store_true",
        help="Allow a signed preview build while keeping unverified game integrations disabled.",
    )
    args = parser.parse_args()
    manifest = load_manifest(require_runtime_support=not args.allow_unsupported_games)
    if args.artifacts_dir:
        verify_packages(manifest, args.artifacts_dir, args.commit)
    print("Release support and integrity gates passed.")


if __name__ == "__main__":
    main()
