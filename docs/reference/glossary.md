# Glossary

| Term | Meaning |
|---|---|
| Adapter | Versioned game/platform integration that declares and enforces supported capabilities |
| Compatibility cell | One exact game build × OS × CPU × runtime × loader/launch route |
| Game payload | Waypoint's separately built Rust code loaded into the selected game through a verified adapter |
| Loader | Game-compatible bootstrap/framework responsible for loading mods or payloads |
| Modded launch | Launch through a verified adapter using the selected profile |
| Standard launch | Launch through the game's normal route with Waypoint's payload disabled or restored |
| Profile | Isolated set of mod versions, enabled state, configuration, and supported load order |
| Recovery state | Waypoint state used to inspect/restore interrupted or failed file transactions |
| Runtime-verified | Exact stated game/build/OS/CPU/runtime/loader flow exercised and recorded |
