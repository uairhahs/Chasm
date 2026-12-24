//! PCI class codes, to connect only storage and USB controllers (see
//! `connect_storage_controllers` in main.rs).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use uefi::Handle;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol};
use uefi::proto::media::block::BlockIO;
use uefi::proto::unsafe_protocol;
use uefi_raw::protocol::pci::io::{PciIoProtocol, PciIoProtocolWidth};
use uefi_raw::table::boot::OpenProtocolInformationEntry;

use crate::clock;

/// `EFI_PCI_IO_PROTOCOL`, only for reading configuration space.
#[repr(transparent)]
#[unsafe_protocol(PciIoProtocol::GUID)]
struct PciIo(PciIoProtocol);

/// Open `handle`'s PCI function without taking it from its drivers.
#[allow(unsafe_code)]
fn open(handle: Handle) -> Option<ScopedProtocol<PciIo>> {
    let params = OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: GetProtocol does not take the protocol from the drivers that
    // use it (an exclusive open would disconnect them). The handle is a PCI
    // function the PCI bus driver owns for the whole boot, and callers here
    // close it before anything could uninstall it.
    unsafe { boot::open_protocol::<PciIo>(params, OpenProtocolAttributes::GetProtocol) }.ok()
}

impl PciIo {
    /// Four bytes of configuration space.
    #[allow(unsafe_code)]
    fn config(&mut self, offset: u32) -> Option<[u8; 4]> {
        let mut bytes = [0u8; 4];
        let this: *mut PciIoProtocol = &raw mut self.0;
        // SAFETY: `read` is the firmware's config-space accessor for `this`;
        // it writes `count` (4) bytes of `width` (UINT8) into `bytes`.
        let status = unsafe {
            (self.0.pci.read)(
                this,
                PciIoProtocolWidth::UINT8,
                offset,
                bytes.len(),
                bytes.as_mut_ptr().cast(),
            )
        };
        status.is_success().then_some(bytes)
    }

    /// The 32-bit register at `offset` of memory region `bar`.
    #[allow(unsafe_code)]
    fn register(&mut self, bar: u8, offset: u64) -> Option<u32> {
        let mut value = 0u32;
        let this: *mut PciIoProtocol = &raw mut self.0;
        // SAFETY: `read` is the firmware's accessor for `this`'s memory
        // regions, which checks the region and offset; it writes one UINT32.
        let status = unsafe {
            (self.0.mem.read)(
                this,
                PciIoProtocolWidth::UINT32,
                bar,
                offset,
                1,
                (&raw mut value).cast(),
            )
        };
        status.is_success().then_some(value)
    }
}

/// A PCI function's base class and subclass (configuration space bytes
/// 0x0B and 0x0A), or `None` for a handle that isn't a PCI function.
pub fn class(handle: Handle) -> Option<(u8, u8)> {
    let bytes = open(handle)?.config(0x08)?;
    Some((bytes[3], bytes[2]))
}

/// What a SATA (AHCI) controller's ports see, for the log: the SATA status
/// of each port it has, whose lowest digit is 0 where nothing is attached.
/// Only reads registers.
fn sata_ports(handle: Handle) -> String {
    const AHCI_BAR: u8 = 5;
    const PORTS_IMPLEMENTED: u64 = 0x0C;
    const MEMORY_ON: u8 = 0x02;
    let read = || {
        let mut pci = open(handle)?;
        if pci.config(0x04)?[0] & MEMORY_ON == 0 {
            return None;
        }
        let ports = pci.register(AHCI_BAR, PORTS_IMPLEMENTED)?;
        let status: Vec<String> = (0..32u8)
            .filter(|port| ports & (1 << port) != 0)
            .filter_map(|port| pci.register(AHCI_BAR, 0x128 + 0x80 * u64::from(port)))
            .map(|status| format!("{status:x}"))
            .collect();
        Some(status.join(" "))
    };
    read().unwrap_or_else(|| "off".into())
}

/// Whether a driver already runs the controller `handle`.
#[allow(unsafe_code)]
fn in_use(handle: Handle) -> bool {
    const BY_DRIVER: u32 = 0x10;
    let Some(table) = uefi::table::system_table_raw() else {
        return false;
    };
    let mut entries: *mut OpenProtocolInformationEntry = core::ptr::null_mut();
    let mut count = 0;
    // SAFETY: boot services run as long as Chasm does. On success the
    // firmware has put `count` entries in a pool buffer that is then ours,
    // read before it is freed.
    unsafe {
        let services = table.as_ref().boot_services;
        let status = ((*services).open_protocol_information)(
            handle.as_ptr(),
            &PciIoProtocol::GUID,
            (&raw mut entries).cast(),
            &raw mut count,
        );
        if !status.is_success() || entries.is_null() {
            return false;
        }
        let used = core::slice::from_raw_parts(entries, count)
            .iter()
            .any(|e| e.attributes & BY_DRIVER != 0);
        let _ = ((*services).free_pool)(entries.cast());
        used
    }
}

/// Connect drivers to every mass-storage (class 0x01) and USB (0x0C/0x03)
/// controller, with everything below them, so their disks can be scanned.
/// Display controllers are left alone: reconnecting them is what wiped the
/// screen when every controller was connected. Says in `notes` how long
/// each took.
pub fn connect_storage_controllers(notes: &mut Vec<String>) {
    let disks = || boot::find_handles::<BlockIO>().map_or(0, |found| found.len());
    for handle in boot::find_handles::<PciIo>().unwrap_or_default() {
        let name = match class(handle) {
            Some((0x01, 0x06)) => "SATA",
            Some((0x01, 0x08)) => "NVMe",
            Some((0x01, _)) => "storage",
            Some((0x0C, 0x03)) => "USB",
            _ => continue,
        };
        let state = if in_use(handle) { "in use" } else { "idle" };
        let sata = name == "SATA";
        let ports = sata.then(|| sata_ports(handle));
        let (began, before) = (clock::ticks(), disks());
        let _ = boot::connect_controller(handle, &[], None, true);
        if let Some(us) = clock::us_since(began) {
            notes.push(format!(
                "scan: {name} controller took {} ({state} before, {} new disks)",
                clock::ms(us),
                disks().saturating_sub(before)
            ));
        }
        if let Some(ports) = ports {
            let now = sata_ports(handle);
            notes.push(format!("scan: SATA ports {ports}, then {now}"));
        }
    }
}
