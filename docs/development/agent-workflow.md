# Agent workflow

**Status:** Accepted

## Task sequence

1. **Intake:** state the user outcome, affected workflow or game adapter (if any), target OSes, and expected artifact. For general manager work, do not invent a target game.
2. **Inspect:** read the canonical [first-release scope](../product/first-release-scope.md), [system architecture](../architecture/overview.md), and relevant code or authoritative docs. Record assumptions and missing evidence.
3. **Specify:** update the feature contract in [FEATURES.md](../../FEATURES.md) and pass/fail acceptance criteria before implementation.
4. **Plan:** split only independent work; assign one owner per file and list owned/unowned files.
5. **Delegate:** give each agent one bounded deliverable, sources, completion criteria, permitted verification, and output format.
6. **Integrate:** compare results and reconcile terminology/source versions. The task owner reviews every claim and the final diff.
7. **Verify and document:** run only the authorized checks needed for the task, record exact scope/results, and update canonical docs (following the [documentation standard](documentation-standard.md)) and [CHANGELOG.md](../../CHANGELOG.md) with behavior changes.

## Required hand-off

Each agent reports:

- Files changed and paths.
- Findings with source/revision links.
- Assumptions, conflicts, and open questions.
- Commands or manual checks actually performed and results.
- Checks not performed and any release blocker.

Do not accept a build as runtime proof. Do not report a feature or platform as verified unless the exact acceptance flow ran on the named game/build/OS/CPU/runtime/loader combination.

## File ownership

- Use one writer per Markdown file during parallel work.
- Parallelize research or separate files, not concurrent edits to the same canonical spec.
- The integrator owns shared feature tables ([FEATURES.md](../../FEATURES.md)), ADR decisions, the [documentation index](../README.md), and final hand-off.
- Delegation does not transfer responsibility for integration, review, or accuracy.

## Stop conditions

Stop affected modded-launch or Tier 2 payload work and report the blocker when compatibility evidence conflicts, a required OS permission or security exception is needed, the package source cannot be validated, or that game's verified native Rust payload route has not been established (see [ADR-0002](../decisions/ADR-0002-runtime-loading.md)). Independent general-manager work and Tier 1 capability work may proceed under their own verification gates when they do not rely on an unestablished payload route. Never invent an adapter to satisfy a release checklist or mark an unknown game as supported.
