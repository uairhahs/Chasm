//! Handing a btrfs snapshot to the initramfs (`rust/SNAPSHOTS.md`): a
//! volatile `ChasmRootSubvol` variable, which the running OS can't create,
//! measured into PCR 12 where systemd-stub measures command-line additions.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use uefi::boot;
use uefi::proto::tcg::v2::{HashLogExtendEventFlags, PcrEventInputs, Tcg};
use uefi::proto::tcg::{EventType, PcrIndex};
use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{cstr16, guid};

/// Chasm's own vendor GUID for its variables.
pub const VENDOR: VariableVendor = VariableVendor(guid!("566b7a8d-3efe-4971-b945-33f954bd69d8"));

/// Set `ChasmRootSubvol` to `subvol` (UTF-8, no terminator) for the
/// program about to start, or remove it when starting anything else.
pub fn hand_over(subvol: Option<&str>, notes: &mut Vec<String>) {
    let name = cstr16!("ChasmRootSubvol");
    let Some(subvol) = subvol else {
        let _ = runtime::delete_variable(name, &VENDOR);
        return;
    };
    let attrs = VariableAttributes::BOOTSERVICE_ACCESS | VariableAttributes::RUNTIME_ACCESS;
    match runtime::set_variable(name, &VENDOR, attrs, subvol.as_bytes()) {
        Ok(()) => notes.push(format!("snapshot: ChasmRootSubvol {subvol}")),
        Err(e) => notes.push(format!("snapshot: ChasmRootSubvol not set: {e}")),
    }
    let event = format!("ChasmRootSubvol={subvol}");
    match measure(event.as_bytes()) {
        Ok(()) => notes.push(String::from("snapshot: measured into PCR 12")),
        Err(e) => notes.push(format!("snapshot: not measured: {e}")),
    }
}

/// Extend PCR 12 with `data` and log it as an `EV_IPL` event.
fn measure(data: &[u8]) -> Result<(), String> {
    let handle = boot::get_handle_for_protocol::<Tcg>().map_err(|_| "no TPM")?;
    let mut tcg = boot::open_protocol_exclusive::<Tcg>(handle).map_err(|e| format!("{e}"))?;
    let event = PcrEventInputs::new_in_box(PcrIndex(12), EventType::IPL, data)
        .map_err(|e| format!("{e}"))?;
    tcg.hash_log_extend_event(HashLogExtendEventFlags::empty(), data, &event)
        .map_err(|e| format!("{e}"))
}
