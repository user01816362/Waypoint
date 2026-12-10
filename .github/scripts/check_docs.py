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
    assert isinstance(manifest.get("release_platforms"), list)
    assert isinstance(manifest.get("cells"), list)
except (OSError, json.JSONDecodeError, AssertionError) as error:
    print(f"Invalid compatibility manifest: {error}", file=sys.stderr)
    sys.exit(1)

if missing:
    print("Broken local Markdown links:\n" + "\n".join(missing), file=sys.stderr)
    sys.exit(1)

print(f"Documentation links and compatibility manifest are valid ({len(list(root.rglob('*.md')))} Markdown files).")
