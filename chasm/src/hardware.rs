//! The machine Chasm runs on, for `chasm.log`: enough to tell which
//! firmware a report is about, and nothing that identifies its owner.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use chasm_core::smbios::{self, Machine};
use uefi::runtime::{self, VariableVendor};
use uefi::table::cfg::ConfigTableEntry;
use uefi::{CStr16, cstr16, system};

/// The firmware's name and version, as UEFI has them.
pub fn firmware() -> String {
    format!(
        "{} {}.{:02}",
        system::firmware_vendor(),
        system::firmware_revision() >> 16,
        system::firmware_revision() & 0xffff
    )
}

/// The lines for the log.
pub fn report() -> Vec<String> {
    let mut lines = Vec::from([format!(
        "firmware: {}, UEFI {}, Secure Boot {}",
        firmware(),
        system::uefi_revision(),
        secure_boot()
    )]);
    let found = machine();
    for (name, strings) in [
        ("BIOS", found.bios),
        ("machine", found.system),
        ("board", found.board),
    ] {
        if !strings.is_empty() {
            lines.push(format!("{name}: {}", strings.join(", ")));
        }
    }
    lines
}

fn secure_boot() -> &'static str {
    let is_set = |name: &CStr16| {
        runtime::get_variable_boxed(name, &VariableVendor::GLOBAL_VARIABLE)
            .is_ok_and(|(data, _)| *data == [1])
    };
    if is_set(cstr16!("SecureBoot")) {
        "on"
    } else if is_set(cstr16!("SetupMode")) {
        "off (setup mode)"
    } else {
        "off"
    }
}

/// What the firmware's SMBIOS tables say.
#[allow(unsafe_code)]
fn machine() -> Machine {
    /// The bytes [`smbios::table`] needs of either entry point, which both have.
    const ENTRY: usize = 28;
    const ENTRY3: usize = 24;
    /// More than any machine's; a wrong length must not reach far.
    const MAX: usize = 1 << 16;
    let find = |guid| {
        system::with_config_table(|tables| {
            tables.iter().find(|t| t.guid == guid).map(|t| t.address)
        })
        .filter(|at| !at.is_null())
    };
    let (at, len) = match (
        find(ConfigTableEntry::SMBIOS3_GUID),
        find(ConfigTableEntry::SMBIOS_GUID),
    ) {
        (Some(at), _) => (at, ENTRY3),
        (None, Some(at)) => (at, ENTRY),
        (None, None) => return Machine::default(),
    };
    // SAFETY: the firmware's configuration table says an SMBIOS entry point
    // of this kind, at least `len` bytes long, is there. It stays until the
    // OS runs, and memory is identity-mapped until then.
    let entry = unsafe { core::slice::from_raw_parts(at.cast::<u8>(), len) };
    let Some((at, len)) = smbios::table(entry) else {
        return Machine::default();
    };
    let Some(at) = usize::try_from(at).ok().filter(|&at| at != 0) else {
        return Machine::default();
    };
    // SAFETY: as above, for the tables the entry point leads to.
    let tables = unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance(at), len.min(MAX))
    };
    smbios::machine(tables)
}
