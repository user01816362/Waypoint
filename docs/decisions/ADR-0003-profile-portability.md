# ADR-0003: Profile portability and synchronization

**Status:** proposed  
**Date:** 2026-12-10

## Context

Reference managers support profile import/export and, in some cases, share codes or sync. Waypoint needs portability without making an online account or hosted service a first-release dependency.

## Decision

Include versioned local profile export/import and optional sync through a user-selected folder. Track profile revisions; when two copies diverge, preserve both and show a conflict resolution flow. Do not use silent last-write-wins. Share codes are available only through a supported catalog service and do not replace local archives.

## Consequences

- Users can use profiles offline and without an account.
- The sync folder must never contain credentials or game saves by default.
- Profile archives need schema versioning and import preview.
- A hosted account/cloud service is outside the first release.

## Revisit when

The product has an explicit service owner, privacy model, account recovery plan, and user demand that cannot be served by local archives and user-managed sync folders.
