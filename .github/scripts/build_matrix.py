from pathlib import Path
import json
import os

root = Path(__file__).resolve().parents[2]
manifest = json.loads((root / "support/compatibility.json").read_text(encoding="utf-8"))
targets = manifest["build_targets"]
matrix = {
    "include": [
        {
            "runner": target["runner"],
            "container_image": target.get("container_image"),
            "target": target["rust_target"],
            "host_target": target["host_target"],
            "release_platform": target["release_platform"],
        }
        for target in targets
    ]
}
with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
    output.write("matrix=" + json.dumps(matrix, separators=(",", ":")) + "\n")
