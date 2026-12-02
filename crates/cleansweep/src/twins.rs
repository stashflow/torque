//! Twin Finder: exact duplicates by size then SHA-256 over a user-chosen
//! folder. Never auto-selects; a removal plan always keeps the copy the user
//! chose, and removals go to quarantine.

use crate::paths::{walk, SafeRoot, WalkLimits};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwinGroup {
    pub sha256: String,
    pub size: u64,
    pub files: Vec<PathBuf>,
}

pub fn find_twins(root: &SafeRoot, min_size: u64) -> Vec<TwinGroup> {
    let w = walk(root, WalkLimits::default());
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    for f in w.files.into_iter().filter(|f| f.size >= min_size.max(1)) {
        by_size.entry(f.size).or_default().push(f.path);
    }
    let mut groups = Vec::new();
    for (size, paths) in by_size.into_iter().filter(|(_, p)| p.len() > 1) {
        let mut by_hash: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for p in paths {
            if let Ok(b) = std::fs::read(&p) {
                by_hash
                    .entry(hex::encode(Sha256::digest(&b)))
                    .or_default()
                    .push(p);
            }
        }
        for (sha256, mut files) in by_hash.into_iter().filter(|(_, f)| f.len() > 1) {
            files.sort();
            groups.push(TwinGroup {
                sha256,
                size,
                files,
            });
        }
    }
    groups
}

/// Files to quarantine so that only `keep` remains. Refuses if `keep` is not
/// in the group (so at least one copy always survives).
pub fn removal_plan(group: &TwinGroup, keep: &PathBuf) -> Result<Vec<PathBuf>, String> {
    if !group.files.contains(keep) {
        return Err("the copy to keep must be one of the duplicates".into());
    }
    Ok(group.files.iter().filter(|f| *f != keep).cloned().collect())
}
