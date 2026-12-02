//! Space Map (read-only): sizes per directory and the largest files.
//! Never follows links; nothing here deletes.

use crate::paths::{walk, SafeRoot, WalkLimits};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceMap {
    /// Total bytes under each directory (inclusive), keyed by path.
    pub dir_bytes: BTreeMap<PathBuf, u64>,
    pub largest: Vec<(PathBuf, u64)>,
    pub total: u64,
    pub truncated: bool,
}

pub fn space_map(root: &SafeRoot, top_n: usize) -> SpaceMap {
    let w = walk(root, WalkLimits::default());
    let mut dir_bytes: BTreeMap<PathBuf, u64> = BTreeMap::new();
    let mut total = 0u64;
    for f in &w.files {
        total += f.size;
        let mut d = f.path.parent();
        while let Some(p) = d {
            *dir_bytes.entry(p.to_path_buf()).or_default() += f.size;
            if p == root.path() {
                break;
            }
            d = p.parent();
        }
    }
    let mut largest: Vec<(PathBuf, u64)> =
        w.files.iter().map(|f| (f.path.clone(), f.size)).collect();
    largest.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    largest.truncate(top_n);
    SpaceMap {
        dir_bytes,
        largest,
        total,
        truncated: w.truncated,
    }
}
