use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Durable byte storage for the journal.
pub trait Storage {
    fn read_all(&mut self) -> io::Result<Vec<u8>>;
    /// Appends and does not return `Ok` until the bytes are durable.
    fn append_durable(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Truncates to `len` bytes, durably. Used only to drop a torn tail.
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

/// File-backed storage. Durability uses `File::sync_all`, which Rust's std
/// documents as `fsync` on Unix and `FlushFileBuffers` on Windows.
#[derive(Debug)]
pub struct FileStorage {
    path: PathBuf,
    file: File,
}

impl FileStorage {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let existed = path.exists();
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&path)?;
        if !existed {
            file.sync_all()?;
            sync_parent_dir(&path)?;
        }
        Ok(Self { path, file })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(unix)]
fn sync_parent_dir(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_dir(_path: &Path) -> io::Result<()> {
    // Directory-entry durability on NTFS is tracked as U-JRN-2 in docs/UNVERIFIED.md.
    Ok(())
}

impl Storage for FileStorage {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        let mut buf = Vec::new();
        self.file.seek(SeekFrom::Start(0))?;
        self.file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn append_durable(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)?;
        self.file.sync_all()
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.file.set_len(len)?;
        self.file.sync_all()
    }
}

/// Fault to inject into the next append of a [`MemStorage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemFault {
    /// Append fails before any byte is written.
    FailBeforeWrite,
    /// Only the first `n` bytes reach storage, then the "power" goes out
    /// (the call returns an error, as a crashed process never returns at all).
    TornWrite(usize),
}

#[derive(Debug, Default)]
struct MemDisk {
    bytes: Vec<u8>,
    pending_fault: Option<MemFault>,
}

/// In-memory "disk" with fault injection, for the simulator and tests. Clones
/// share the same disk, so a test can keep a handle after moving the storage
/// into a journal and observe exactly what was persisted.
#[derive(Debug, Default, Clone)]
pub struct MemStorage {
    disk: Arc<Mutex<MemDisk>>,
}

impl MemStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        let s = Self::new();
        s.set_bytes(bytes);
        s
    }

    fn disk(&self) -> MutexGuard<'_, MemDisk> {
        self.disk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.disk().bytes.clone()
    }

    pub fn set_bytes(&self, bytes: Vec<u8>) {
        self.disk().bytes = bytes;
    }

    /// Arms a fault for the next append.
    pub fn inject(&self, fault: MemFault) {
        self.disk().pending_fault = Some(fault);
    }
}

impl Storage for MemStorage {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        Ok(self.bytes())
    }

    fn append_durable(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut disk = self.disk();
        match disk.pending_fault.take() {
            None => {
                disk.bytes.extend_from_slice(bytes);
                Ok(())
            }
            Some(MemFault::FailBeforeWrite) => Err(io::Error::other("injected: append failed")),
            Some(MemFault::TornWrite(n)) => {
                disk.bytes.extend_from_slice(&bytes[..n.min(bytes.len())]);
                Err(io::Error::other("injected: power loss mid-append"))
            }
        }
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        let len = usize::try_from(len).map_err(io::Error::other)?;
        self.disk().bytes.truncate(len);
        Ok(())
    }
}
