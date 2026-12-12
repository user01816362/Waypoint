# Agent workflow

**Status:** required workflow for project work.

## Task sequence

1. **Intake:** state the user outcome, affected workflow or game adapter (if any), target OSes, and expected artifact. For general manager work, do not invent a target game.
2. **Inspect:** read the canonical scope/architecture and relevant code or authoritative docs. Record assumptions and missing evidence.
3. **Specify:** update the feature contract and pass/fail acceptance criteria before implementation.
4. **Plan:** split only independent work; assign one owner per file and list owned/unowned files.
5. **Delegate:** give each agent one bounded deliverable, sources, completion criteria, permitted verification, and output format.
6. **Integrate:** compare results and reconcile terminology/source versions. The task owner reviews every claim and the final diff.
7. **Verify and document:** run only the authorized checks needed for the task, record exact scope/results, and update canonical docs and changelog with behavior changes.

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
- The integrator owns shared feature tables, ADR decisions, documentation index, and final hand-off.
- Delegation does not transfer responsibility for integration, review, or accuracy.

## Stop conditions

Stop the affected adapter or launch work and report the blocker when compatibility evidence conflicts, a required OS permission/security exception is needed, the package source cannot be validated, or that game's native Rust payload path has not been established. Continue independent general-manager work when it does not rely on that adapter. Never invent an adapter to satisfy a release checklist or mark an unknown game as supported.
