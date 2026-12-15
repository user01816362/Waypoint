"""Check Rust registration and native shell coverage of Waypoint's activity codes."""
import argparse
import re
from pathlib import Path

EXCLUDED_CODES = {"activity_cleared"}


def strip_cfg_test(text: str) -> str:
    match = re.search(r"\n#\[cfg\(test\)\]\s*mod\s+tests\b", text)
    return text if not match else text[: match.start()]


def load_known_activity_codes(activity_file: Path) -> set[str]:
    text = activity_file.read_text(encoding="utf-8")
    match = re.search(
        r"pub const KNOWN_ACTIVITY_CODES:\s*&\[&str\]\s*=\s*&\[(.*?)\];",
        text,
        re.S,
    )
    if not match:
        raise SystemExit(f"KNOWN_ACTIVITY_CODES not found in {activity_file}")
    codes = re.findall(r'"([a-z0-9_]+)"', match.group(1))
    if not codes:
        raise SystemExit(f"KNOWN_ACTIVITY_CODES is empty in {activity_file}")
    seen: set[str] = set()
    duplicates = sorted({code for code in codes if code in seen or seen.add(code)})
    if duplicates:
        raise SystemExit(f"Duplicate entries in KNOWN_ACTIVITY_CODES: {duplicates}")
    if EXCLUDED_CODES & seen:
        raise SystemExit(f"Internal codes must not appear in KNOWN_ACTIVITY_CODES: {sorted(EXCLUDED_CODES & seen)}")
    return seen


def scan_emitted_activity_codes(core: Path) -> set[str]:
    emitted: set[str] = set()
    patterns = [
        # Direct diagnostics.record(level, component, "code", ...)
        re.compile(
            r'diagnostics\.record\(\s*[^,]+,\s*[^,]+,\s*"([a-z][a-z0-9_]*)"',
            re.S,
        ),
        # Update event helper: record_update_event(core, level, "code", ...)
        re.compile(
            r'record_update_event\(\s*[^,]+,\s*[^,]+,\s*"([a-z][a-z0-9_]*)"',
            re.S,
        ),
        # Tuple/match metadata carrying (LogComponent::X, "code", ...)
        re.compile(
            r'LogComponent::[A-Za-z]+\s*,\s*"([a-z][a-z0-9_]*)"',
            re.S,
        ),
        # Tuple/match metadata carrying (LogLevel::X, "code", ...)
        re.compile(
            r'LogLevel::[A-Za-z]+\s*,\s*"([a-z][a-z0-9_]*)"',
            re.S,
        ),
        # Recovery activity tuples: Some(("code", "message"))
        re.compile(
            r'Some\(\(\s*"([a-z][a-z0-9_]*)"\s*,',
            re.S,
        ),
        # Update outcome tuples: Ok((result, "code", fields))
        re.compile(
            r'Ok\(\(\s*[^,)\n]+,\s*"([a-z][a-z0-9_]*)"\s*,',
            re.S,
        ),
    ]

    for source in sorted(core.rglob("*.rs")):
        rel = source.relative_to(core)
        if rel.parts[0] == "tests" or rel.name == "tests.rs":
            continue
        text = strip_cfg_test(source.read_text(encoding="utf-8"))
        for pattern in patterns:
            emitted.update(pattern.findall(text))

    # Discovery provider warning codes forwarded into diagnostics.record.
    discovery = Path("crates/discovery/src")
    warning_pattern = re.compile(r'warnings\s*\.push\(\s*"([a-z][a-z0-9_]*)"', re.S)
    for filename in ("lib.rs", "providers.rs"):
        path = discovery / filename
        if path.is_file():
            text = strip_cfg_test(path.read_text(encoding="utf-8"))
            emitted.update(warning_pattern.findall(text))

    # Diagnostics crate self-emitted codes (e.g. skipped malformed log lines).
    diagnostics_lib = Path("crates/diagnostics/src/lib.rs")
    if diagnostics_lib.is_file():
        text = strip_cfg_test(diagnostics_lib.read_text(encoding="utf-8"))
        emitted.update(re.findall(r'code:\s*"([a-z][a-z0-9_]*)"', text))

    return emitted - EXCLUDED_CODES


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--rust-only",
        action="store_true",
        help="Only verify that all emitted Rust activity codes are registered in KNOWN_ACTIVITY_CODES.",
    )
    args = parser.parse_args()

    core = Path("crates/desktop-ffi/src")
    known = load_known_activity_codes(core / "protocol/activity.rs")
    emitted = scan_emitted_activity_codes(core)

    unregistered = emitted - known
    if unregistered:
        raise SystemExit(
            f"Emitted activity codes missing from KNOWN_ACTIVITY_CODES: {sorted(unregistered)}"
        )
    stale = known - emitted
    if stale:
        raise SystemExit(
            f"KNOWN_ACTIVITY_CODES contains unused/unemitted codes: {sorted(stale)}"
        )

    if args.rust_only:
        print(f"All {len(known)} emitted Rust activity codes are registered in KNOWN_ACTIVITY_CODES.")
        return

    platform = Path("platform")
    mac = (
        platform / "macos/Sources/Waypoint/Resources/en.lproj/Localizable.strings"
    ).read_text(encoding="utf-8")
    windows = (platform / "windows/Activity/Diagnostics.cpp").read_text(encoding="utf-8")
    linux = (platform / "linux/src/activity/events.rs").read_text(encoding="utf-8")

    resources = {
        "macOS": set(re.findall(r'^"activity\.event\.([a-z0-9_]+)" = ".+";', mac, re.M)),
        "Windows": set(re.findall(r'L"([a-z][a-z0-9_]*)"', windows)),
        "Linux": set(re.findall(r'"([a-z][a-z0-9_]*)"\s*=>', linux)),
    }

    missing_any = []
    for system, available in resources.items():
        missing = sorted(known - available)
        if missing:
            missing_any.append(f"{system} missing {len(missing)} activity codes: {missing}")
    if missing_any:
        raise SystemExit("\n".join(missing_any))

    print(f"All native shells cover {len(known)} manager activity codes.")


if __name__ == "__main__":
    main()
