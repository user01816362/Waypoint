# Onboarding, launch routes, and manager states

**Status:** proposed first-release behavior.

## First-run flow

1. **Welcome:** explain what Waypoint manages and show supported-game limits. Offer `Set up a game` and `Skip for now`.
2. **Find a game:** show candidates from known launcher metadata and provide a folder picker. Discovery is read-only.
3. **Verify support:** show game/build, OS, CPU, runtime, loader route, and evidence status. Stop before installation if any required fact is unsupported or unclear.
4. **Choose a profile:** create the default profile or select an existing one. Explain which mods/configuration are isolated.
5. **Review changes:** list packages, sources, versions, hashes, destination files, dependencies, and rollback plan before applying.
6. **Ready:** show game, profile, the available launch route, menu shortcut, logs, and `Play`.

## Skip, resume, and reset

Persist `not_started`, `in_progress`, `skipped`, or `complete`, plus current step and local game/profile IDs. Do not save credentials in onboarding state.

- Skipping opens the manager without installing or modifying files.
- `Help → Set up a game` and a persistent `Finish setup` action resume incomplete setup.
- Reopening a step inspects current state first; it never blindly repeats a completed install.
- Resetting onboarding does not delete profiles or game saves.
- `Skipped` is not the same as `complete`.

## Launch routes and manager states

| Choice | Behavior | Guardrail |
|---|---|---|
| **Standard launch** | Launch through the game's normal route with Waypoint's payload disabled or restored | Show which loader files remain and whether restoration is needed |
| **Modded launch** | Launch the verified adapter with the active profile | Require payload readiness acknowledgement before showing menu active |
| **Offline state** | Use local profiles and cached catalogs/packages | Label remote information stale; do not claim fresh versions |
| **Recovery state** | Inspect unfinished transactions, restore known-good files, disable modded launch, and open logs | Preview affected files and confirm destructive restore |

Do not expose an unrestricted `Inject` or `Developer` mode in the player UI.

## Accessibility and localization

Onboarding and every route or state must remain keyboard operable, show visible focus, expose accessible names/roles, support larger text and high contrast where the platform provides them, and avoid conveying status only by color. Externalize strings and test text expansion and RTL behavior independently for the manager and in-game menu.
