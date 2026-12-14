"""Check native shell coverage of the manager's error codes."""
import re
from pathlib import Path
from xml.etree import ElementTree

core = Path("crates/desktop-ffi/src")
platform = Path("platform")
codes = set(re.findall(r'"([a-z]+(?:_[a-z]+)*)"', (core / "protocol/errors.rs").read_text()))
for source in core.rglob("*.rs"):
    codes.update(re.findall(r'(?:code:|error_json\()\s*"([a-z_]+)"', source.read_text()))

mac = platform / "macos/Sources/Waypoint/Resources/en.lproj/Localizable.strings"
windows = ElementTree.parse(platform / "windows/Strings/en-US/Resources.resw")
linux = (platform / "linux/src/errors.rs").read_text()
resources = {
    "macOS": set(re.findall(r'^"manager\.error\.([a-z_]+)" = ".+";', mac.read_text(), re.M)),
    "Windows": {row.attrib["name"].removeprefix("ManagerError_") for row in windows.findall("data")
                if row.attrib["name"].startswith("ManagerError_") and row.findtext("value")},
    "Linux": set(re.findall(r'"([a-z_]+)" =>', linux)),
}
if "_ => gettext(" in linux:
    resources["Linux"].add("operation_failed")
for system, available in resources.items():
    if missing := codes - available:
        raise SystemExit(f"{system} missing manager error codes {sorted(missing)}")
print(f"All native shells cover {len(codes)} manager error codes.")
