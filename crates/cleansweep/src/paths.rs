use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PathError {
    #[error("{0}: cannot be resolved")]
    Unresolvable(String),
    #[error("{0}: volume roots and system directories are never cleaned")]
    Forbidden(String),
    #[error("{0}: escapes its root")]
    Escapes(String),
    #[error("{0}: links/reparse points are never followed")]
    Link(String),
}

/// Directories that are refused as roots and never descended into, on any
/// OS. Over-refusal is safe.
const FORBIDDEN_ROOT_NAMES: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "system32",
    "etc",
    "usr",
    "bin",
    "sbin",
    "boot",
    "system",
    "library",
];

/// Path components that mark content Clean Sweep must never touch:
/// GPU shader caches (D2.1 rule 4), Windows Update (rule 5), saves, cloud sync.
/// Names from memory (U-CS-2); over-matching only skips more.
pub const EXCLUDED_COMPONENTS: &[&str] = &[
    "dxcache",
    "glcache",
    "d3dscache",
    "nv_cache",
    "shadercache",
    "shader cache",
    "vkcache",
    "gpucache",
    "softwaredistribution",
    "winsxs",
    "catroot2",
    "saved games",
    "savegames",
    "saves",
    "onedrive",
    "dropbox",
    "google drive",
    "icloud drive",
    "documents",
    "pictures",
    "videos",
    "music",
    "desktop",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeRoot {
    canonical: PathBuf,
}

pub fn is_link(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT (0x400): junctions, mount points, links.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}

impl SafeRoot {
    pub fn new(root: &Path) -> Result<Self, PathError> {
        let shown = root.display().to_string();
        let meta =
            std::fs::symlink_metadata(root).map_err(|_| PathError::Unresolvable(shown.clone()))?;
        if is_link(&meta) {
            return Err(PathError::Link(shown));
        }
        let canonical = root
            .canonicalize()
            .map_err(|_| PathError::Unresolvable(shown.clone()))?;
        let normal: Vec<String> = canonical
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
                _ => None,
            })
            .collect();
        if normal.is_empty()
            || (normal.len() == 1 && FORBIDDEN_ROOT_NAMES.contains(&normal[0].as_str()))
        {
            return Err(PathError::Forbidden(shown));
        }
        if normal.iter().any(|c| {
            matches!(
                c.as_str(),
                "windows" | "system32" | "program files" | "program files (x86)"
            )
        }) && normal.len() <= 2
        {
            return Err(PathError::Forbidden(shown));
        }
        Ok(Self { canonical })
    }

    pub fn path(&self) -> &Path {
        &self.canonical
    }

    /// Confirms `p` lies inside this root after resolving its parent
    /// (the file itself is not followed if it is a link).
    pub fn contains(&self, p: &Path) -> Result<PathBuf, PathError> {
        let shown = p.display().to_string();
        let meta =
            std::fs::symlink_metadata(p).map_err(|_| PathError::Unresolvable(shown.clone()))?;
        if is_link(&meta) {
            return Err(PathError::Link(shown));
        }
        let parent = p
            .parent()
            .ok_or_else(|| PathError::Unresolvable(shown.clone()))?;
        let name = p
            .file_name()
            .ok_or_else(|| PathError::Unresolvable(shown.clone()))?;
        let full = parent
            .canonicalize()
            .map_err(|_| PathError::Unresolvable(shown.clone()))?
            .join(name);
        if full.starts_with(&self.canonical) && full != self.canonical {
            Ok(full)
        } else {
            Err(PathError::Escapes(shown))
        }
    }
}

/// Splits on both `\\` and `/` so the same rule holds for Windows-style
/// paths on any host.
pub fn excluded(p: &Path) -> Option<&'static str> {
    let text = p.to_string_lossy().to_lowercase();
    text.split(['\\', '/'])
        .find_map(|c| EXCLUDED_COMPONENTS.iter().find(|e| c == **e).copied())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkLimits {
    pub max_items: usize,
    pub max_depth: usize,
}

impl Default for WalkLimits {
    fn default() -> Self {
        Self {
            max_items: 200_000,
            max_depth: 32,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Walk {
    pub files: Vec<FileEntry>,
    /// (path, reason) for everything skipped.
    pub skipped: Vec<(PathBuf, String)>,
    pub truncated: bool,
}

/// Iterative walk that never follows links/reparse points and skips
/// excluded components. Unreadable entries are reported, not fatal.
pub fn walk(root: &SafeRoot, limits: WalkLimits) -> Walk {
    let mut w = Walk::default();
    let mut stack = vec![(root.path().to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            w.skipped.push((dir, "unreadable directory".into()));
            continue;
        };
        for e in rd.flatten() {
            if w.files.len() >= limits.max_items {
                w.truncated = true;
                return w;
            }
            let p = e.path();
            if let Some(x) = excluded(&p) {
                w.skipped.push((p, format!("excluded ({x})")));
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                w.skipped.push((p, "unreadable".into()));
                continue;
            };
            if is_link(&meta) {
                w.skipped
                    .push((p, "link/reparse point not followed".into()));
            } else if meta.is_dir() {
                if depth + 1 < limits.max_depth {
                    stack.push((p, depth + 1));
                } else {
                    w.skipped.push((p, "depth limit".into()));
                }
            } else if meta.is_file() {
                w.files.push(FileEntry {
                    path: p,
                    size: meta.len(),
                    modified: meta.modified().ok(),
                });
            }
        }
    }
    w.files.sort_by(|a, b| a.path.cmp(&b.path));
    w
}
