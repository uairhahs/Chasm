//! Reading whole files. The `uefi` crate asks for a file in one read and,
//! if the firmware returns less, pads the rest with zeros: a corrupt loader
//! or a cut-off config that looks complete. Here a file is read until all
//! of it is there, or it is an error.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU64, Ordering};

use uefi::fs::FileSystem;
use uefi::proto::media::file::{File, FileAttribute, FileInfo, FileMode, RegularFile};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::{CString16, Handle};

/// The most asked for in one read, as in Linux's EFI stub: some firmware
/// fails on bigger ones.
const CHUNK: usize = 1 << 20;

/// Bytes read from files so far, for the log.
static READ: AtomicU64 = AtomicU64::new(0);

pub fn bytes_read() -> u64 {
    READ.load(Ordering::Relaxed)
}

/// A volume Chasm holds open: the `uefi` crate's `FileSystem`, except that
/// [`Files::read`] reads all of a file.
pub struct Files {
    volume: Handle,
    fs: FileSystem,
}

impl Files {
    pub fn open(volume: Handle) -> uefi::Result<Self> {
        let sfs = crate::shared::open::<SimpleFileSystem>(volume)?;
        Ok(Self {
            volume,
            fs: FileSystem::new(sfs),
        })
    }

    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        let mut file = open_file(self.volume, path)?;
        read_all(&mut file).map_err(|e| format!("{path}: {e}"))
    }

    /// The first `len` bytes of `path`, or all of it if it is shorter.
    pub fn head(&mut self, path: &str, len: usize) -> Result<Vec<u8>, String> {
        let mut file = open_file(self.volume, path)?;
        read_up_to(&mut file, len).map_err(|e| format!("{path}: {e}"))
    }
}

impl Deref for Files {
    type Target = FileSystem;
    fn deref(&self) -> &FileSystem {
        &self.fs
    }
}

impl DerefMut for Files {
    fn deref_mut(&mut self) -> &mut FileSystem {
        &mut self.fs
    }
}

fn open_file(volume: Handle, path: &str) -> Result<RegularFile, String> {
    let name = CString16::try_from(path.replace('/', "\\").as_str())
        .map_err(|_| format!("{path}: bad path"))?;
    let mut sfs =
        crate::shared::open::<SimpleFileSystem>(volume).map_err(|e| format!("file system: {e}"))?;
    sfs.open_volume()
        .and_then(|mut root| root.open(&name, FileMode::Read, FileAttribute::empty()))
        .map_err(|e| format!("{path}: {e}"))?
        .into_regular_file()
        .ok_or_else(|| format!("{path}: not a file"))
}

/// All of `file`.
pub fn read_all(file: &mut RegularFile) -> Result<Vec<u8>, String> {
    let info = file
        .get_boxed_info::<FileInfo>()
        .map_err(|e| format!("size: {e}"))?;
    let size = usize::try_from(info.file_size()).map_err(|_| "too big")?;
    let bytes = read_up_to(file, size)?;
    if bytes.len() == size {
        Ok(bytes)
    } else {
        Err(format!(
            "only {} of {size} bytes could be read",
            bytes.len()
        ))
    }
}

/// The next `len` bytes of `file`, or fewer if it ends first.
pub fn read_up_to(file: &mut RegularFile, len: usize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0; len];
    let mut have = 0;
    while have < len {
        let end = len.min(have + CHUNK);
        match file.read(&mut bytes[have..end]) {
            Ok(0) => break,
            Ok(n) => have += n,
            Err(e) => return Err(format!("read: {}", e.status())),
        }
    }
    READ.fetch_add(have as u64, Ordering::Relaxed);
    bytes.truncate(have);
    Ok(bytes)
}
