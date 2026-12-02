//! Purge: the single permanent deletion path (D2.1 rules 1–2). Only items in
//! Torque's quarantine; only on explicit user action (or an accepted
//! retention period); policy-checked and journaled as irreversible; "freed"
//! is reported only from the measured change in the volume's free space.

use crate::quarantine::QuarantineStore;
use std::path::Path;
use torque_actuator::{Engine, EngineError, Tier};
use torque_journal::{Storage, TxnId};
use torque_policy::{ActionClass, ActionDescriptor};

pub trait FreeSpace {
    fn free_bytes(&self, path: &Path) -> Option<u64>;
}

/// Volume free space: `statvfs` on Unix, `GetDiskFreeSpaceExW` on Windows.
#[derive(Debug, Clone, Copy, Default)]
pub struct VolumeFreeSpace;

impl FreeSpace for VolumeFreeSpace {
    #[cfg(unix)]
    #[allow(unsafe_code)]
    fn free_bytes(&self, path: &Path) -> Option<u64> {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: valid NUL-terminated path and out-pointer.
        (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0)
            .then(|| (s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
    }

    #[cfg(windows)]
    #[allow(unsafe_code)]
    fn free_bytes(&self, path: &Path) -> Option<u64> {
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let p = windows::core::HSTRING::from(path.as_os_str());
        let mut free = 0u64;
        // SAFETY: out-pointer to a local; documented API.
        unsafe { GetDiskFreeSpaceExW(&p, Some(&mut free), None, None) }
            .ok()
            .map(|()| free)
    }

    #[cfg(not(any(unix, windows)))]
    fn free_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurgeOutcome {
    pub items: usize,
    /// Sum of quarantined sizes (informational).
    pub bytes_in_quarantine: u64,
    /// Measured change in volume free space; `None` if it could not be
    /// measured. This is the only "freed" figure shown to users.
    pub freed_measured: Option<i64>,
}

/// Purges the quarantined items of `txns` (each must be an active
/// quarantine transaction). `confirmed` must come from an explicit user
/// action labeled "not undoable".
pub fn purge<S: Storage>(
    engine: &mut Engine<S>,
    store: &QuarantineStore,
    txns: &[(TxnId, String)],
    confirmed: bool,
    free: &dyn FreeSpace,
) -> Result<PurgeOutcome, EngineError> {
    if !confirmed {
        return Err(EngineError::Precondition(
            "purge needs explicit confirmation (not undoable)".into(),
        ));
    }
    let before = free.free_bytes(&store.dir);
    let mut out = PurgeOutcome {
        items: 0,
        bytes_in_quarantine: 0,
        freed_measured: None,
    };
    for (txn, item) in txns {
        let payload = store.payload(item);
        let size = std::fs::metadata(&payload).map(|m| m.len()).unwrap_or(0);
        let desc = ActionDescriptor {
            class: ActionClass::QuarantinePurge {
                quarantine_item: item.clone(),
            },
            reversible: false,
        };
        let dir = store.dir.join(item);
        engine.finalize_irreversibly(
            *txn,
            &desc,
            Tier::Safe,
            &format!("purge quarantine item {item}"),
            || {
                std::fs::remove_file(&payload).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_file(dir.join("meta.json"));
                let _ = std::fs::remove_dir(&dir);
                Ok(())
            },
        )?;
        out.items += 1;
        out.bytes_in_quarantine += size;
    }
    out.freed_measured = match (before, free.free_bytes(&store.dir)) {
        (Some(b), Some(a)) => i64::try_from(a)
            .ok()
            .zip(i64::try_from(b).ok())
            .map(|(a, b)| a - b),
        _ => None,
    };
    Ok(out)
}
