# Desktop and in-game UI/UX

**Status:** Implemented (desktop manager shells in source; interactive platform/accessibility acceptance and the in-game menu remain unverified/unimplemented).

## Surfaces and ownership

| Surface | Implementation | Responsibility |
|---|---|---|
| Desktop manager | WinUI 3/C++/WinRT, SwiftUI/AppKit, GTK 4.24/libadwaita 1.10; native OS controls | Library, presets (profiles), catalogs, packages, configuration, standard launch, updates, recovery, diagnostics |
| In-game menu | Rust state and view rendered through a verified game integration (not yet implemented) | Game-specific settings and controls while the game is running |

All desktop shells use the same versioned command contract and shared Rust use cases. Windows and macOS cross the shared C ABI; the Rust GTK shell uses the safe in-process Rust client. Platform shells own native navigation, window lifecycle, dialogs, menu bars, shortcuts, accessibility integration, and platform appearance. They do not duplicate package or compatibility rules. The in-game surface does not use desktop OS controls and must not own downloads, preset files, or manager operations.

## Information architecture

Use task-based navigation organized around the active game workspace:

1. **Library:** adaptive game card grid with quick Play (Steam `steam://rungameid/<id>` URI handoff plus macOS local `.app` bundle launch via `NSWorkspace`), Manage Mods, active preset summary, Launch Options with a live Steam Launch Options preview, Proton `WINEDLLOVERRIDES` helper, and 1-click copy, Open Folder, and an on-demand Game Info popover or dialog showing read-only engine, runtime, architecture, execution environment, loader evidence, and compatibility status.
2. **Active Game — Mods:** compact status, health, and deployment bar (health doctor badge with 1-click fixes and transactional Deploy/Verify/Restore Vanilla/Recovery Needed menu), installed/browse/sources views (with game-scoped Browse and 1-click Thunderstore community presets), search/filter/sort, drag-and-drop local package import (`.zip`, `.dll`, `.dylib`, `.so`) with visual drop overlays or highlights, leading bulk multi-select checkboxes wired to atomic `bulk-profile-mods`, trailing queued optimistic enable/disable switches with dependency cascade previews, native drag-and-drop and keyboard load-order reordering, SHA-256 file-conflict inspection, and a collapsible trailing master-detail inspector pane. Raw SHA-256 hashes and artifact metadata sit inside collapsed-by-default Technical Details disclosures/expanders in both the Mods inspector and Catalog detail views.
3. **Active Game — Presets:** user-facing UI labels profiles as **Presets**, while domain, storage, and command-protocol identifiers remain `profile`. Includes active-game/all-games scope filter; compact cards with explicit `Use` activation; create, select, clone, and rename; copy and import offline `waypoint-profile:v1:` share codes; export and import versioned JSON archives and portable ZIP bundles; restore revision history; on-demand folder sync; and delete with clear impact previews.
4. **Active Game — Configuration:** lossless comment-preserving typed editor for package and live game-folder (`BepInEx/config/`, `UserData/`, `config/`) `.cfg`/`.ini` files plus `waypoint.config.json` v1 schemas, optional sync-to-game-folder and Open Config Folder, raw text fallback, 3-way unsaved-change guards (Save / Discard / Cancel) across file, mod, mode, preset, navigation, and window-close transitions, and revert/reset defaults. On close/quit, macOS hooks AppKit `NSWindowDelegate.windowShouldClose` and `NSApplicationDelegate.applicationShouldTerminate` (presenting Save / Discard / Cancel for saveable config file drafts and Discard / Cancel for JSON-only drafts), Windows hooks `AppWindow.Closing`, and Linux hooks GTK `close_request` (falling back to Discard / Keep Editing when a draft is stale or has no direct save handler).
5. **Settings (Storage, Updates, Shortcuts & Diagnostics):** auto-persisting appearance, updates and offline staged-update recovery (in Settings → Updates on macOS with a jump link from Diagnostics & Recovery, Settings → General → Waypoint updates on Windows, and the App updates group in Settings on Linux), storage cleanup to scan and prune unused private packages (Settings → General on macOS, Settings → Diagnostics & Recovery on Windows, and the Storage Cleanup group in Settings on Linux), keyboard shortcuts with live hints, and a dedicated Diagnostics & Recovery section hosting pending package-store recovery (plus an Interrupted Game Deployment card on Windows), full localized recent activity timeline (CI-checked for 100% coverage), and previewable redacted support bundle export.

There is no permanently open top-level Activity tab; the `open-activity` shortcut opens **Settings → Diagnostics & Recovery** on all three shells. Surface active package and manager transfers through a **Header/Toolbar Downloads popover** (`list-downloads`, `cancel-download`) that appears whenever transfers are running and polls automatically across all three shells (with an additional manual Refresh control inside the Windows flyout). Surface pending private package-store recovery through an **auto-surfacing top banner** on all three shells; on macOS and Windows the top banner also surfaces interrupted game-folder deployments (jumping to Mods on macOS or Diagnostics & Recovery on Windows), while all three shells expose the Mods Deploy `"Recovery Needed"` action. Keep the selected installation and preset visible in the shell header bar. Show compatibility summary first; expose detailed executable/runtime evidence and full logs in popovers or detail views. A selected path is an installation observation, not a verified game identity.

## Core journeys and states

- **First run:** the onboarding state machine (welcome → installation selection → compatibility review → preset selection → setup review → ready, with skip, resume, and reset without deleting presets or saves) is implemented in the shared Rust core (`crates/application`, `crates/desktop-ffi`), while native shell onboarding UI is pending; current shells open directly to Library.
- **Install/update:** select package → show source, version, dependencies, conflicts, files, and trust/hash status → review plan → stage with progress/cancel → commit → show result and rollback/retry action.
- **Launch:** current shells offer Standard launch (**Play**) and the Launch Options preview; Modded launch remains disabled until `support/compatibility.json` (`cells: []`) includes a runtime-verified cell. When a verified adapter exists, launch offers Standard or Modded routes as needed, shows the game/preset/loader effect, tracks process and payload lifecycle, and reports ready only after adapter acknowledgement.
- **Recovery:** identify pending transaction → preview affected owned files/backups → confirm restore → report complete or recovery-required with diagnostics.
- **Offline:** preserve local preset and cached catalog use; mark remote information stale and disable only network-dependent actions.

Every long-running action displays a named stage, progress when measurable, cancel availability, and a persistent result. A failed action gives the next safe action, not only a generic toast. Destructive preset or file restoration requires a preview and explicit confirmation.

Always design explicit empty and failure states: no detected game; game found but unsupported; conflicting runtime evidence; no catalog results; stale/offline catalog; interrupted or partial download; dependency/conflict resolution blocked; cancelled operation; update deferred; rollback complete; and recovery-required. Each state names the reason, safe next action, and whether any files changed. Import previews identify duplicate preset/package IDs and let the user keep, replace after backup, or cancel; never silently merge or overwrite.

## Visual and interaction rules

- Follow each OS's conventions for window chrome, navigation, dialogs, context menus, shortcuts, and focus traversal.
- Provide system/light/dark appearance, honor operating-system text scaling, contrast, and reduced-motion preferences, and use searchable lists. Configurable section shortcuts are persisted in shared settings, checked for collisions, and dispatched through each platform's native keyboard model. Shells expose the current shortcut hint and offer an Off choice.
- Do not persist app-level high-contrast, reduced-motion, or scale values that the native frameworks cannot apply consistently. The settings store migrates schema version 1 to version 2 and preserves appearance, locale, update preferences, and shortcut assignments while dropping those ineffective overrides.
- Make status understandable without color; include text/icon or accessible state labels.
- Keep keyboard navigation, visible focus, accessible names/roles, large text, high contrast, reduced motion, IME/text entry, and RTL layout in scope.
- Externalize strings and allow text expansion. Avoid fixed-width text layouts and unlabeled icon-only actions.
- Test launcher and overlay separately. Overlay checks cover toggle, focus/input capture, keyboard navigation, categories, settings state, per-preset values, safe defaults, and clean exit.
- Validate overlay accessibility semantics separately from launcher assistive technology support; do not infer that an in-game canvas has native screen-reader access.

## Platform-specific ownership

See [supported platforms](../reference/supported-platforms.md) for full platform baselines and target status.

| OS | Shell responsibility |
|---|---|
| Windows | Windows 11 26H2 (build 26300+) / Windows App SDK 2.7.2 / WinUI 3 navigation and controls, native file dialogs, keyboard/accessibility integration, Windows packaging, and unsigned-install guidance |
| macOS | macOS 27 / Swift 6.4 SwiftUI controls with system Liquid Glass, AppKit desktop integration (`NSWorkspace`, window/application close guards), native file panels, VoiceOver/keyboard behavior, and unsigned-package Gatekeeper guidance |
| Linux | Ubuntu 26.10 / GTK 4.24 controls/dialogs and libadwaita 1.10 integration, accessibility/keyboard behavior, and declared distro/package baseline |

Linux support must name its packaging/runtime combinations; it does not imply identical behavior across all desktop environments.

## Acceptance evidence

For every supported OS shell, verify the same task flows plus native dialogs, text input/IME, keyboard-only use, screen-reader labels/focus, larger text, high contrast, RTL expansion, system appearance, update prompts, package checksums, unsigned-package warnings, and download provenance. Record OS/toolkit versions and runtime results. A screenshot or successful compile alone does not establish accessibility or native behavior.
