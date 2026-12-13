# Onboarding and launch routes

**Status:** the manager setup flow is implemented in the native shells. No game/runtime combination is currently verified, so setup completion does not enable modded launch.

## Library

Choose an application, an installation directory, or a collection folder. Waypoint checks the selected directory and up to two nested directory levels for macOS applications and folders containing Windows or Linux programs. A scan reads at most 8,192 entries and accepts up to 256 candidates. Choose a smaller directory if a collection exceeds these limits. Candidates are saved as unverified locations. A folder with no matches can still be tracked manually.

On macOS, **Play** opens the selected application bundle with macOS. Steam entries retain their store launch route. Folder detection alone does not establish a launch target for arbitrary executables.

## Manager setup

Open **Settings → Setup** to review the optional setup flow.

1. **Welcome:** explain Waypoint’s role and the evidence gate for game support. Users can start, skip, resume, or reset setup.
2. **Choose an installation:** select a present installation record already listed in the Library. If none is present, return to the Library and use an available discovery source or add its folder. This records a location only; game identity and mod compatibility are verified separately.
3. **Compatibility:** explain the current support decision. Game identity, build evidence, platform, runtime, and loader evidence remain separate. Unknown or conflicting facts keep Modded launch disabled. A generic installation record does not establish identity or support.
4. **Choose a profile:** select a profile scoped to the chosen installation or create one while that installation is selected. Profiles migrated from earlier versions remain Unassigned until the user explicitly assigns or copies them to an installation.
5. **Review:** confirm the current no-change plan. With no verified game route, Waypoint cannot install loader or game files.
6. **Finish setup:** mark manager setup complete. This state does not mean a game is ready to launch with mods.

Skipping opens the manager without changing game files. Resume returns to the persisted step. Reset clears setup progress only; it leaves profiles, game installations, saves, and game files untouched. A removed or missing installation cannot be newly selected during setup.

## Launch and recovery routes

| Route | Current behavior | Limit |
|---|---|---|
| **Standard launch** | Requests the available game launch route through the OS/launcher. | The current Steam handoff confirms only that the request was accepted; Waypoint does not confirm game startup or process exit. |
| **Modded launch** | Disabled unless an exact game/build/OS/CPU/runtime/loader/payload combination is runtime verified. | No combination is currently verified. |
| **Offline use** | Local profiles and cached catalog data remain available. | The manager does not yet have a reliable connectivity state, so cache freshness can be mistaken for network freshness. |
| **Recovery** | Reviews and repairs supported interrupted Waypoint package-store operations. | Game-root restoration and disabling an installed loader are unavailable because no game-file integration exists. |

The desktop UI does not expose an unrestricted injection mode. Setup and launch controls must reflect adapter capabilities and must not claim a game is supported based only on game identity or a successful build.

## Accessibility and localization

Setup controls use native widgets and externalized strings. Keyboard navigation and accessible names are implemented in source, but screen-reader, focus, text-scaling, IME, high-contrast, RTL, and per-platform runtime acceptance remain release checks. Keep these requirements separate from game-runtime verification; neither is complete until exercised in the packaged application.
