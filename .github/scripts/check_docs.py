from pathlib import Path
import json
import re
import struct
import sys

root = Path(__file__).resolve().parents[2]
missing = []
for document in root.rglob("*.md"):
    if ".git" in document.parts:
        continue
    for target in re.findall(r"\]\(([^)]+)\)", document.read_text(encoding="utf-8")):
        if target.startswith(("https://", "http://", "mailto:", "#")):
            continue
        local = target.split("#", 1)[0]
        if local and not (document.parent / local).exists():
            missing.append(f"{document.relative_to(root)} -> {target}")

manifest_path = root / "support/compatibility.json"
try:
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    assert manifest.get("schema_version") == 1
    platforms = manifest.get("release_platforms")
    targets = manifest.get("build_targets")
    cells = manifest.get("cells")
    assert isinstance(platforms, list) and platforms and len(platforms) == len(set(platforms))
    assert isinstance(targets, list) and isinstance(cells, list)
    assert all(all(isinstance(target.get(field), str) and target[field] for field in ("release_platform", "runner", "rust_target", "host_target")) for target in targets)
    assert all(target.get("container_image") is None or (isinstance(target["container_image"], str) and "@sha256:" in target["container_image"]) for target in targets)
    target_platforms = [target["release_platform"] for target in targets]
    assert set(target_platforms) == set(platforms) and len(target_platforms) == len(set(target_platforms))
    allowed_status = {"source-reviewed", "build-verified", "runtime-verified", "unsupported"}
    allowed_environment = {"native", "proton", "wine"}
    identity_fields = (
        "release_platform",
        "game_id",
        "game_build",
        "os_version",
        "cpu",
        "runtime",
        "loader",
        "adapter_version",
        "graphics_api",
        "launch_route",
        "menu_route",
        "execution_environment",
        "process_namespace",
    )
    identities = set()
    required_fields = ("release_platform", "game_id", "game_build", "os_version", "cpu", "runtime", "loader", "adapter_version", "graphics_api", "launch_route", "menu_route", "execution_environment", "process_namespace", "status", "verified_on", "evidence_ref")
    for cell in cells:
        assert isinstance(cell, dict)
        assert all(isinstance(cell.get(field), str) and cell[field].strip() for field in required_fields)
        assert cell["release_platform"] in platforms
        assert cell["status"] in allowed_status
        assert cell["execution_environment"] in allowed_environment
        identity = tuple(cell[field] for field in identity_fields)
        assert identity not in identities
        identities.add(identity)
except (OSError, json.JSONDecodeError, AssertionError) as error:
    print(f"Invalid compatibility manifest: {error}", file=sys.stderr)
    sys.exit(1)

try:
    targets_by_platform = {target["release_platform"]: target for target in targets}
    assert targets_by_platform["windows-x86_64"]["runner"] == "windows-2025"
    assert targets_by_platform["macos-arm64"]["runner"] == "xcode-27"
    linux_target = targets_by_platform["linux-x86_64"]
    assert linux_target["runner"] == "ubuntu-26.04"
    assert isinstance(linux_target.get("container_image"), str)
    assert linux_target["container_image"].startswith("ubuntu:26.10@sha256:")

    mac_package = (root / "platform/Package.swift").read_text(encoding="utf-8")
    mac_packager = (root / "packaging/macos/package.sh").read_text(encoding="utf-8")
    swift_sources = [source.read_text(encoding="utf-8") for source in (root / "platform/macos/Sources").rglob("*.swift")]
    assert "// swift-tools-version: 6.4" in mac_package
    assert ".macOS(.v27)" in mac_package, "SwiftPM must require macOS 27."
    assert 'LSMinimumSystemVersion string 27.0' in mac_packager, "The packaged app must require macOS 27."
    assert all(not re.search(r"#available|@available", source) for source in swift_sources), "Do not add older macOS availability branches."
    assert any('.buttonStyle(.glass)' in source for source in swift_sources), "Use Apple's standard Liquid Glass button style."
    assert any('.buttonStyle(.glassProminent)' in source for source in swift_sources), "Use Apple's prominent Liquid Glass button style for primary actions."
    assert all('.buttonStyle(.bordered' not in source for source in swift_sources), "Use official Liquid Glass styles for macOS action buttons."

    windows_project = (root / "platform/windows/WaypointWindows.vcxproj").read_text(encoding="utf-8")
    windows_manifest = (root / "platform/windows/Package.appxmanifest").read_text(encoding="utf-8")
    windows_workflow = (root / ".github/workflows/build.yml").read_text(encoding="utf-8")
    assert '<WindowsTargetPlatformVersion>10.0.28000.0</WindowsTargetPlatformVersion>' in windows_project, "Build with the current Windows SDK baseline."
    assert '<WindowsTargetPlatformMinVersion>10.0.26300.0</WindowsTargetPlatformMinVersion>' in windows_project, "The Windows desktop shell requires Windows 11 26H2."
    assert 'Version="2.7.2"' in windows_project, "Use the current stable Windows App SDK."
    assert 'Version="3.1.261203.4"' in windows_project, "Use the current C++/WinRT package."
    assert 'MinVersion="10.0.26300.0"' in windows_manifest, "The Windows package minimum must match the project."
    assert 'WindowsTargetPlatformVersion=10.0.28000.0' in windows_workflow
    assert 'WindowsTargetPlatformMinVersion=10.0.26300.0' in windows_workflow

    linux_cargo = (root / "platform/linux/Cargo.toml").read_text(encoding="utf-8")
    assert 'version = "0.11.5", features = ["v4_24"]' in linux_cargo
    assert 'version = "0.9.2", features = ["gtk_v4_24", "v1_10"]' in linux_cargo
except (OSError, AssertionError, KeyError) as error:
    print(f"Platform baseline validation failed: {error}", file=sys.stderr)
    sys.exit(1)

icon_root = root / "assets/icons"
try:
    assert (icon_root / "waypoint-icon.jpg").read_bytes().startswith(b"\xff\xd8")
    icns = (icon_root / "macos/Waypoint.icns").read_bytes()
    assert icns[:4] == b"icns" and len(icns) > 8
    ico = (icon_root / "windows/Waypoint.ico").read_bytes()
    reserved, icon_type, count = struct.unpack_from("<HHH", ico)
    assert reserved == 0 and icon_type == 1 and count >= 1
    assert len(ico) >= 6 + count * 16
    for size in (16, 24, 32, 48, 64, 128, 256, 512):
        image = (icon_root / f"linux/hicolor/{size}x{size}/apps/waypoint.png").read_bytes()
        assert image[:8] == b"\x89PNG\r\n\x1a\n"
        assert struct.unpack_from(">II", image, 16) == (size, size)
except (OSError, AssertionError, struct.error) as error:
    print(f"Invalid or missing platform icon assets: {error}", file=sys.stderr)
    sys.exit(1)

if missing:
    print("Broken local Markdown links:\n" + "\n".join(missing), file=sys.stderr)
    sys.exit(1)

print(f"Documentation links and compatibility manifest are valid ({len(list(root.rglob('*.md')))} Markdown files).")
