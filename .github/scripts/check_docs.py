from pathlib import Path
import json
import re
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
    target_platforms = [target["release_platform"] for target in targets]
    assert set(target_platforms) == set(platforms) and len(target_platforms) == len(set(target_platforms))
    allowed_status = {"source-reviewed", "build-verified", "runtime-verified", "unsupported"}
    allowed_environment = {"native", "proton", "wine"}
    identity_fields = ("release_platform", "game_id", "game_build", "os_version", "cpu", "runtime", "loader", "execution_environment", "process_namespace")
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

if missing:
    print("Broken local Markdown links:\n" + "\n".join(missing), file=sys.stderr)
    sys.exit(1)

print(f"Documentation links and compatibility manifest are valid ({len(list(root.rglob('*.md')))} Markdown files).")
