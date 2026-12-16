# Documentation standard

Use this standard for Waypoint documentation. Keep product requirements in one canonical place, link to them, and remove stale duplicates when decisions change.

## Document types

Use Diátaxis to match the reader's task:

| Type | Reader need | Waypoint example |
|---|---|---|
| Tutorial | Learn through a guided first result | Set up one supported game and launch a preset |
| How-to | Complete or recover a task | Update a mod, switch presets, restore original game files |
| Explanation | Understand why the system behaves this way | Runtime adapter boundary and platform differences |
| Reference | Look up exact facts | Compatibility matrix, manifest fields, settings, error codes, activity codes |

Product requirements and ADRs are planning records; user guides do not carry unresolved design debate. User-facing documentation uses **Preset** for the UI concept, while internal specifications, storage formats, and command protocols use `profile` (see the [glossary](../reference/glossary.md)).

## Markdown rules

- Use one clear `#` title and sentence-case section headings.
- Put the document purpose or decision first. Keep paragraphs short and use direct verbs.
- Use numbered steps for sequences, bullets for unordered lists, and tables for lookup/comparison.
- Use tagged code fences and mark placeholders. Make examples copyable and do not fabricate command output.
- Use descriptive relative links within Waypoint docs. Put external source citations next to changing or consequential claims.
- Record source revision/date when platform, loader, or compatibility facts may change.
- Use diagrams when they clarify one system boundary or flow; include a short text explanation.
- Add frontmatter only when a tool needs structured fields. Add a table of contents only when it improves navigation.
- Avoid repeated requirements, arbitrary document scores, mandatory BLUF word counts, and boilerplate sections that do not change reader behavior.

## Evidence and status

Distinguish source-confirmed behavior, official documentation, runtime-checked behavior, proposals, assumptions, and open questions. Source presence, documentation, and successful compilation do not prove in-game compatibility.

Use `Draft`, `Proposed`, `Accepted`, `Implemented`, `Verified`, and `Superseded` only when a status helps readers. `Verified` means the stated acceptance check ran in the stated environment.

## Keep docs current

Update the canonical spec and relevant user guide in the same change as product behavior. Keep [README.md](../../README.md), [supported-platform status](../reference/supported-platforms.md), the [documentation index](../README.md), and [CHANGELOG.md](../../CHANGELOG.md) aligned. Explain rationale and gotchas that cannot be found directly in code/config; link to cheap lookups instead of copying them.
