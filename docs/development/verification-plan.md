# Verification plan

**Status:** planned. No checks in this file have been run.

All app builds and release artifacts run on GitHub-hosted Actions runners. The developer Mac is not a build runner. A successful hosted build proves compilation and packaging only; it does not establish game-runtime support.

## Release flow per support cell

For each game build × OS × CPU × runtime × loader cell:

1. Discover/select the game and record evidence.
2. Confirm the exact compatibility entry and explain unsupported cases.
3. Create/select a profile and inspect catalog metadata.
4. Install a package into staging; verify hash/path checks, ownership manifest, and rollback after forced failure.
5. Enable/update/remove a mod and confirm only owned files change.
6. Launch through the Standard and Modded routes; require a positive payload-ready acknowledgement for Modded.
7. Open/close the in-game menu, exercise keyboard/input/focus, and verify game state remains stable.
8. Exit normally and through a failed launch; inspect logs and restore/recovery state.
9. Test offline behavior, stale metadata, profile import/export, and sync conflict preservation.
10. Repeat the same flow on all OS/CPU cells advertised as supported.

## UI checks per desktop OS

Verify native controls, keyboard navigation, native dialogs, accessibility labels, VoiceOver/Narrator/Orca behavior as applicable, IME composition/candidate input, focus restoration after dialogs, text scaling, high contrast, reduced motion, RTL layout, update prompts, package sizes and hashes, unsigned-package OS warnings, and distribution behavior. Build with deprecation warnings denied for Waypoint-owned code. The launcher and in-game menu have separate checks; a canvas overlay is not assumed to expose native screen-reader semantics.

## Performance evidence

Measure manager cold/warm startup, idle CPU/memory, search/list response, install/update time, and overlay frame-time/allocation overhead on the same game build and hardware. Record baseline, method, sample count, and p50/p95. Do not present third-party benchmarks as Waypoint measurements.

## Evidence record

Each result records date, app commit, game build, OS version, CPU, runtime, loader, graphics API, scenario, expected result, observed result, and logs/artifact references. A CI compile matrix is build evidence only.

## GitHub Actions release flow

- Run pull-request checks before merge and hosted OS build jobs after merge to the default branch.
- Build Rust crates on hosted Linux, Windows, and macOS runners. Build each native shell and package on its corresponding OS runner once that shell has a buildable project.
- Upload per-OS artifacts with commit, target triple, toolchain/SDK baseline, and compatibility-manifest digest.
- Create an automatic unsigned nightly prerelease only after every required platform build, package, digest, and provenance gate succeeds. A manager-preview nightly may have no runtime-verified game cells only when its release notes state that modded launch is unavailable; it must not imply game support.
- Create a stable release only after every declared platform has a runtime-verified compatibility cell and the full release checklist passes. Keep nightly artifacts distinct from stable releases.
- Update GitHub Actions through reviewed automated update PRs. Enable Cargo dependency updates after the workspace manifest exists. Use stable toolchains/SDKs, keep lockfiles, and refresh platform baselines on a scheduled maintenance review; “latest” means latest stable and supported, never preview.
