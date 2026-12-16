# Support data

This directory holds machine-readable support and catalog metadata embedded with or published for Waypoint.

- `compatibility.json`: the machine-readable manifest of release platforms, build targets, and runtime-verified game support cells. See [the compatibility manifest reference](../docs/reference/compatibility-manifest.md). The empty `cells: []` list means Waypoint currently supports no runtime-verified game/runtime combinations; a public release must not claim support until exact cells are runtime-verified.
- `catalog.json`: the included official Waypoint catalog index (`waypoint-official`). See [catalog sources and cached metadata](../docs/architecture/catalogs.md). It currently publishes `"packages": []` until official catalog listings are reviewed and published.
