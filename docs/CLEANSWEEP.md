# Clean Sweep batch (P12)

| Rule (D2.1) | Where enforced |
|---|---|
| Three modes: Preview (default), Quarantine, Purge | `scan::preview` changes nothing; `quarantine` is a journaled R1 actuator; `purge::purge` is the only irreversible path, needs explicit confirmation, goes through `Engine::finalize_irreversibly` (policy-checked, intent/end journaled, crash → "interrupted" on restart) |
| Honest space accounting | quarantine is a same-volume rename (cross-volume refused); "freed" = measured volume free-space delta (`statvfs` / `GetDiskFreeSpaceExW`), `None` if unmeasurable |
| Allowlist only | roots from `features/clean-sweep/roots.pack.json`; only `verified` roots scanned (user temp, Torque logs); everything else reported skipped |
| Shader caches / Windows Update / saves / cloud sync / documents never touched | `paths::EXCLUDED_COMPONENTS` (component match on `\` and `/`) |
| Path safety | canonical safe roots; volume roots and system dirs refused; links/junctions/reparse points never followed; escapes refused; in-use files skipped; item/byte/depth caps |
| Not while gaming | `scan::cleaning_allowed` (unknown process list also blocks) |
| Claims | `claims_allowed: [disk_space_freed_measured]`; `screen_copy` rejects FPS/boost wording (tested) |
| No registry writes | test scans the crate's sources and dependencies |

Space Map, Twin Finder (never auto-selects; always keeps the chosen copy;
removals via quarantine), Registry Radar and App Radar (read-only, pure over
entries) are in the same crate. Not implemented: Shell recycle deletion for
Space Map (API unverified), per-browser privacy cleaning (paths unverified,
off by default anyway), and the registry *reads* feeding the radars (needs
Platform enumeration; P13).
