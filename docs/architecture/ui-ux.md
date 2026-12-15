# Desktop and in-game UI/UX

**Status:** proposed first-release behavior. Platform acceptance has not been run.

## Surfaces and ownership

| Surface | Implementation | Responsibility |
|---|---|---|
| Desktop manager | WinUI 3/C++/WinRT, SwiftUI/AppKit, GTK 4.24/libadwaita 1.10; native OS controls | Library, profiles, catalogs, packages, configuration, launch, updates, recovery, diagnostics |
| In-game menu | Rust state and view rendered through a verified game integration | Game-specific settings and controls while the game is running |

All desktop shells use the same versioned command contract and shared Rust use cases. Windows and macOS cross the shared C ABI; the Rust GTK shell uses the safe in-process Rust client. Platform shells own native navigation, window lifecycle, dialogs, menu bars, shortcuts, accessibility integration, and platform appearance. They do not duplicate package or compatibility rules. The in-game surface does not use desktop OS controls and must not own downloads, profile files, or manager operations.

## Information architecture

Use task-based navigation organized around the active game workspace:

1. **Library:** adaptive game card grid with quick Play, Manage Mods, preset summary, Launch Options & Proton helper, Open Folder, and an on-demand Game Info popover showing read-only engine/runtime/architecture/environment/loader evidence and compatibility status.
2. **Active Game — Mods:** compact status/health/deployment bar (health doctor badge with 1-click fixes, transactional Deploy/Verify/Restore Vanilla menu), installed/browse/sources views (with game-scoped Browse and 1-click Thunderstore community presets), search/filter/sort, leading bulk multi-select checkboxes wired to atomic `bulk-profile-mods`, trailing queued optimistic enable/disable switches with dependency cascade previews, native drag-and-drop + keyboard load-order reordering, SHA-256 file-conflict inspection, and a collapsible trailing master-detail inspector pane.
3. **Active Game — Presets (Profiles):** unified user-facing `Presets` terminology; active-game/all-games scope filter; safe compact cards with explicit `Use` activation; create/select/clone/rename; copy and import offline `waypoint-profile:v1:` share codes; export/import versioned archives; restore revision history; on-demand folder sync; and delete with clear impact previews.
4. **Active Game — Configuration:** lossless comment-preserving typed editor for package and live game-folder (`BepInEx/config/`, `UserData/`, `config/`) `.cfg`/`.ini` files plus `waypoint.config.json` v1 schemas, optional sync-to-game-folder and Open Config Folder, raw text fallback, unsaved-change discard guards across file/mod/mode/navigation/close transitions, and revert/reset defaults.
5. **Settings (including Storage, Updates & Diagnostics):** auto-persisting appearance, updates + staged-update recovery, storage cleanup (scan/prune unused private packages), keyboard shortcuts with live hints, and a dedicated Diagnostics & Recovery section hosting pending package/deployment recovery, full localized recent activity timeline (CI-checked for 100% coverage), and previewable redacted support bundle export.

Surface active transfers through a **Toolbar Downloads popover** (visible whenever transfers are running) and pending package-store recovery through an **auto-surfacing top banner** rather than a permanently open top-level Activity tab. Keep the selected installation and preset visible in the shell header bar. Show compatibility summary first; expose detailed executable/runtime evidence and full logs in popovers or detail views. A selected path is an installation observation, not a verified game identity.

## Core journeys and states

- **First run:** explain support boundaries → known-install discovery or folder picker → compatibility result → choose/create profile → review loader/file changes → apply or defer → ready state. Skip, close, resume, and explicit reset remain available without deleting profiles or saves.
- **Install/update:** select package → show source/version/dependencies/conflicts/files and trust/hash status → review plan → stage with progress/cancel → commit → show result and rollback/retry action.
- **Launch:** show **Play** as the default action; offer a Standard or Modded route choice only when needed → show the game/profile/loader and effect → launch → show process and payload lifecycle → report ready only after adapter acknowledgement.
- **Recovery:** identify pending transaction → preview affected owned files/backups → confirm restore → report complete or recovery-required with diagnostics.
- **Offline:** preserve local profile and cached catalog use; mark remote information stale and disable only network-dependent actions.

Every long-running action displays a named stage, progress when measurable, cancel availability, and a persistent result. A failed action gives the next safe action, not only a generic toast. Destructive profile/file restoration requires a preview and explicit confirmation.

Always design explicit empty and failure states: no detected game; game found but unsupported; conflicting runtime evidence; no catalog results; stale/offline catalog; interrupted or partial download; dependency/conflict resolution blocked; cancelled operation; update deferred; rollback complete; and recovery-required. Each state names the reason, safe next action, and whether any files changed. Import previews identify duplicate profile/package IDs and let the user keep, replace after backup, or cancel; never silently merge or overwrite.

## Visual and interaction rules

- Follow each OS's conventions for window chrome, navigation, dialogs, context menus, shortcuts, and focus traversal.
- Provide system/light/dark appearance, honor operating-system text scaling, contrast, and reduced-motion preferences, and use searchable lists. Configurable section shortcuts are persisted in shared settings, checked for collisions, and dispatched through each platform's native keyboard model. Shells expose the current shortcut hint and offer an Off choice.
- Do not persist app-level high-contrast, reduced-motion, or scale values that the native frameworks cannot apply consistently. The settings store migrates schema version 1 to version 2 and preserves appearance, locale, update preferences, and shortcut assignments while dropping those ineffective overrides.
- Make status understandable without color; include text/icon or accessible state labels.
- Keep keyboard navigation, visible focus, accessible names/roles, large text, high contrast, reduced motion, IME/text entry, and RTL layout in scope.
- Externalize strings and allow text expansion. Avoid fixed-width text layouts and unlabeled icon-only actions.
- Test launcher and overlay separately. Overlay checks cover toggle, focus/input capture, keyboard navigation, categories, settings state, per-profile values, safe defaults, and clean exit.
- Validate overlay accessibility semantics separately from launcher assistive technology support; do not infer that an in-game canvas has native screen-reader access.

## Platform-specific ownership

| OS | Shell responsibility |
|---|---|
| Windows | WinUI 3 navigation/controls, native file dialogs, keyboard/accessibility integration, Windows packaging and unsigned-install guidance, stable Windows App SDK baseline |
| macOS | SwiftUI controls, AppKit desktop integration where needed, native file panels, VoiceOver/keyboard behavior, unsigned-package Gatekeeper guidance, deployment baseline |
| Linux | GTK 4.24 controls/dialogs and libadwaita 1.10 integration on Ubuntu 26.10, accessibility/keyboard behavior, declared distro/package baseline |

Linux support must name its packaging/runtime combinations; it does not imply identical behavior across all desktop environments.

## Acceptance evidence

For every supported OS shell, verify the same task flows plus native dialogs, text input/IME, keyboard-only use, screen-reader labels/focus, larger text, high contrast, RTL expansion, system appearance, update prompts, package checksums, unsigned-package warnings, and download provenance. Record OS/toolkit versions and runtime results. A screenshot or successful compile alone does not establish accessibility or native behavior.
