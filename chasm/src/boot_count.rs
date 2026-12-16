//! Counting a try of a Boot Loader Specification entry with a boot counter
//! (`+LEFT[-DONE]` in its file name), as systemd-boot does: rename the file
//! before starting it and say where it went in `LoaderBootCountPath`, from
//! which `systemd-bless-boot` removes the counter once the system is up.
//! The names themselves come from `chasm_core::bls::Tries`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use chasm_core::bls::Tries;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::media::file::{File, FileAttribute, FileInfo, FileMode};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::{CString16, Handle};

use crate::loader_interface;

/// Count a try of the entry whose file is on `volume`; a failure is noted
/// and the entry starts anyway.
pub fn count(volume: Handle, tries: &Tries, notes: &mut Vec<String>) {
    match rename(volume, tries) {
        Ok(()) => {
            let path = tries.count_path();
            loader_interface::boot_count_path(&path);
            notes.push(format!("boot counting: {} -> {path}", tries.file));
        }
        Err(e) => notes.push(format!("boot counting: {} not renamed: {e}", tries.file)),
    }
}

#[allow(unsafe_code)]
fn rename(volume: Handle, tries: &Tries) -> Result<(), String> {
    let params = OpenProtocolParams {
        handle: volume,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: GetProtocol shares the file system with whoever holds it
    // (Chasm's own volume is held exclusively by its `FileSystem`, which
    // is not using it while this runs). The volume stays installed for
    // the whole boot, and the protocol is dropped before this returns.
    let mut sfs = unsafe {
        boot::open_protocol::<SimpleFileSystem>(params, OpenProtocolAttributes::GetProtocol)
    }
    .map_err(|e| format!("file system: {e}"))?;
    let mut root = sfs.open_volume().map_err(|e| format!("open volume: {e}"))?;
    let path = CString16::try_from(format!("loader\\entries\\{}", tries.file).as_str())
        .map_err(|_| "name is not UCS-2")?;
    let mut file = root
        .open(&path, FileMode::ReadWrite, FileAttribute::empty())
        .map_err(|e| format!("open: {e}"))?;
    let info = file
        .get_boxed_info::<FileInfo>()
        .map_err(|e| format!("info: {e}"))?;
    let next = CString16::try_from(tries.next_name().as_str()).map_err(|_| "name is not UCS-2")?;
    // The header, the name and its NUL, with room to align.
    let mut storage = vec![0u8; 128 + 2 * (next.num_chars() + 1)];
    let renamed = FileInfo::new(
        &mut storage,
        info.file_size(),
        info.physical_size(),
        *info.create_time(),
        *info.last_access_time(),
        *info.modification_time(),
        info.attribute(),
        &next,
    )
    .map_err(|e| format!("info: {e:?}"))?;
    file.set_info(renamed).map_err(|e| format!("rename: {e}"))?;
    file.flush().map_err(|e| format!("flush: {e}"))
}
