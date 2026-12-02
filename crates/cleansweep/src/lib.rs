//! Clean Sweep batch (master prompt D2.1, P12).
//!
//! Safety layer first: `paths` (safe roots, no link following, caps),
//! `allowlist` (closed list of roots from a pack; only verified roots are
//! scanned), exclusions (shader caches, Windows Update, saves). Then the
//! features: `scan` (Preview, the default, changes nothing), `quarantine`
//! (journaled move, byte-identical restore), `purge` (the one irreversible
//! path, explicit and journaled), `space_map`, `twins`, `radar` (Registry
//! Radar and App Radar, read-only). No registry write exists in this crate.

pub mod allowlist;
pub mod paths;
pub mod purge;
pub mod quarantine;
pub mod radar;
pub mod scan;
pub mod space_map;
pub mod twins;
