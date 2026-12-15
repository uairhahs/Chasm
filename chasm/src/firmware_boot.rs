//! Starting a loader through the firmware (`sync_trust`): point `BootNext`
//! at the firmware's boot entry for the loader and reset. The firmware then
//! starts the loader itself with a fresh TPM, so PCRs 4 and 7 and the
//! measured-boot log are those of a native boot, not of chasm chain-loading.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use chasm_core::bootnext::{self, LoadOption};
use uefi::boot;
use uefi::fs::FileSystem;
use uefi::proto::device_path::DevicePath;
use uefi::proto::device_path::build::{self, DevicePathBuilder};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{CString16, Handle, cstr16};

/// The file (in chasm's `vars` directory) holding a `Boot####` entry chasm
/// created, so the next start removes it again.
pub const CREATED: &str = "ChasmBootEntry";

/// Variables written here persist and are readable by the OS, as the
/// firmware's own boot entries are.
fn attributes() -> VariableAttributes {
    VariableAttributes::NON_VOLATILE
        | VariableAttributes::BOOTSERVICE_ACCESS
        | VariableAttributes::RUNTIME_ACCESS
}

/// What [`prepare`] did.
pub struct Prepared {
    /// A line for chasm.log.
    pub line: String,
    /// The entry chasm created, if any: its number and the bytes written.
    pub created: Option<(u16, Vec<u8>)>,
}

/// Set `BootNext` to the entry that starts `loader` on `volume`, creating
/// one (described as `title`) when the firmware has none.
///
/// `open` is chasm's own file system when `volume` is the volume chasm was
/// loaded from: chasm holds that one open, so opening it again exclusively
/// is refused (`ACCESS_DENIED`).
pub fn prepare(
    volume: Handle,
    open: Option<&mut FileSystem>,
    loader: &str,
    title: &str,
) -> Result<Prepared, String> {
    let guid = crate::disks::part_guid(volume).ok_or("the volume has no GPT partition GUID")?;
    let name = CString16::try_from(loader).map_err(|_| "bad loader path")?;
    let exists = if let Some(fs) = open {
        fs.try_exists(name.as_ref()).unwrap_or(false)
    } else {
        let sfs = boot::open_protocol_exclusive::<SimpleFileSystem>(volume)
            .map_err(|e| format!("volume: {e}"))?;
        FileSystem::new(sfs)
            .try_exists(name.as_ref())
            .unwrap_or(false)
    };
    if !exists {
        return Err(format!("{loader} is not on the volume"));
    }
    let entries = boot_entries();
    let (number, created) = if let Some(n) = bootnext::find_entry(&entries, &guid, loader) {
        (n, None)
    } else {
        let used: Vec<u16> = entries.iter().map(|(n, _)| *n).collect();
        let n = bootnext::free_number(&used).ok_or("no free Boot#### number")?;
        let bytes = LoadOption::new(title, device_path(volume, &name)?).encode();
        set(&bootnext::var_name(n), &bytes)?;
        (n, Some((n, bytes)))
    };
    set("BootNext", &number.to_le_bytes())?;
    let how = if created.is_some() {
        "created"
    } else {
        "existing"
    };
    Ok(Prepared {
        line: format!(
            "BootNext {} ({how} entry) for {loader}",
            bootnext::var_name(number)
        ),
        created,
    })
}

/// Remove the entry a previous start created, if it is still exactly what
/// chasm wrote. Returns a line for chasm.log.
pub fn remove_created(number: u16, bytes: &[u8]) -> String {
    let name = bootnext::var_name(number);
    let Ok(var) = CString16::try_from(name.as_str()) else {
        return format!("bad variable name {name}");
    };
    match runtime::get_variable_boxed(&var, &VariableVendor::GLOBAL_VARIABLE) {
        Ok((current, _)) if *current == *bytes => {
            match runtime::delete_variable(&var, &VariableVendor::GLOBAL_VARIABLE) {
                Ok(()) => format!("removed {name}, created by the previous start"),
                Err(e) => format!("cannot remove {name}: {e}"),
            }
        }
        Ok(_) => format!("{name} changed since Chasm created it; left alone"),
        Err(e) if e.status() == uefi::Status::NOT_FOUND => format!("{name} is already gone"),
        Err(e) => format!("cannot read {name}: {e}"),
    }
}

/// Every readable `Boot####` entry.
fn boot_entries() -> Vec<(u16, LoadOption)> {
    runtime::variable_keys()
        .filter_map(Result::ok)
        .filter(|k| k.vendor == VariableVendor::GLOBAL_VARIABLE)
        .filter_map(|k| {
            let number = bootnext::parse_var_name(&k.name.to_string())?;
            let (bytes, _) =
                runtime::get_variable_boxed(&k.name, &VariableVendor::GLOBAL_VARIABLE).ok()?;
            Some((number, LoadOption::decode(&bytes)?))
        })
        .collect()
}

/// The volume's device path with `file` appended, as bytes.
fn device_path(volume: Handle, file: &CString16) -> Result<Vec<u8>, String> {
    let path = boot::open_protocol_exclusive::<DevicePath>(volume).map_err(|e| format!("{e}"))?;
    let mut storage = Vec::new();
    let mut builder = DevicePathBuilder::with_vec(&mut storage);
    for node in path.node_iter() {
        builder = builder.push(&node).map_err(|_| "device path too long")?;
    }
    let full = builder
        .push(&build::media::FilePath { path_name: file })
        .map_err(|_| "device path too long")?
        .finalize()
        .map_err(|_| "device path too long")?;
    Ok(full.as_bytes().to_vec())
}

fn set(name: &str, data: &[u8]) -> Result<(), String> {
    let var = CString16::try_from(name).map_err(|_| "bad variable name")?;
    runtime::set_variable(&var, &VariableVendor::GLOBAL_VARIABLE, attributes(), data)
        .map_err(|e| format!("cannot set {name}: {e}"))
}

/// Make sure `BootNext` is not left behind when the reset doesn't happen.
pub fn cancel() {
    let _ = runtime::delete_variable(cstr16!("BootNext"), &VariableVendor::GLOBAL_VARIABLE);
}

/// The handle of the filesystem chasm was started from.
pub fn own_volume() -> Option<Handle> {
    let image = boot::open_protocol_exclusive::<uefi::proto::loaded_image::LoadedImage>(
        boot::image_handle(),
    )
    .ok()?;
    image.device()
}

/// `number` and the bytes chasm wrote, as stored in [`CREATED`].
pub fn encode_created(number: u16, bytes: &[u8]) -> Vec<u8> {
    let mut out = number.to_le_bytes().to_vec();
    out.extend(bytes);
    out
}

pub fn decode_created(stored: &[u8]) -> Option<(u16, &[u8])> {
    let number = u16::from_le_bytes(stored.get(0..2)?.try_into().ok()?);
    Some((number, &stored[2..]))
}
