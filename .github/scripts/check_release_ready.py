from pathlib import Path
import json
import sys

root = Path(__file__).resolve().parents[2]
manifest = json.loads((root / "support/compatibility.json").read_text(encoding="utf-8"))
platforms = set(manifest["release_platforms"])
verified = {
    cell.get("release_platform")
    for cell in manifest["cells"]
    if cell.get("status") == "runtime-verified"
}
missing = sorted(platforms - verified)
if not platforms or missing:
    print("Release blocked: runtime-verified cells are missing for: " + ", ".join(missing or ["all release platforms"]), file=sys.stderr)
    sys.exit(1)

required = ("game_id", "game_build", "os_version", "cpu", "runtime", "loader", "adapter_version", "graphics_api", "launch_route", "menu_route", "verified_on", "evidence_ref")
for index, cell in enumerate(manifest["cells"]):
    if cell.get("release_platform") in platforms and cell.get("status") == "runtime-verified":
        absent = [field for field in required if not cell.get(field)]
        if absent:
            print(f"Release blocked: cell {index} lacks {', '.join(absent)}", file=sys.stderr)
            sys.exit(1)

print("Release compatibility gate passed.")
