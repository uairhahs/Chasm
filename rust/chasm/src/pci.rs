//! PCI class codes, to connect only storage and USB controllers (see
//! `connect_storage_controllers` in main.rs).

use uefi::Handle;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams};
use uefi::proto::unsafe_protocol;
use uefi_raw::protocol::pci::io::{PciIoProtocol, PciIoProtocolWidth};

/// `EFI_PCI_IO_PROTOCOL`, only for reading configuration space.
#[repr(transparent)]
#[unsafe_protocol(PciIoProtocol::GUID)]
struct PciIo(PciIoProtocol);

/// A PCI function's base class and subclass (configuration space bytes
/// 0x0B and 0x0A), or `None` for a handle that isn't a PCI function.
#[allow(unsafe_code)]
pub fn class(handle: Handle) -> Option<(u8, u8)> {
    let params = OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: GetProtocol does not take the protocol from the drivers that
    // use it (an exclusive open would disconnect them). The handle is a PCI
    // function the PCI bus driver owns for the whole boot; the protocol is
    // used only inside this function, before anything could uninstall it.
    let mut pci =
        unsafe { boot::open_protocol::<PciIo>(params, OpenProtocolAttributes::GetProtocol) }
            .ok()?;
    let mut bytes = [0u8; 4];
    let this: *mut PciIoProtocol = &raw mut pci.0;
    // SAFETY: `read` is the firmware's config-space accessor for `this`;
    // it writes `count` (4) bytes of `width` (UINT8) into `bytes`.
    let status = unsafe {
        (pci.0.pci.read)(
            this,
            PciIoProtocolWidth::UINT8,
            0x08,
            bytes.len(),
            bytes.as_mut_ptr().cast(),
        )
    };
    status.is_success().then_some((bytes[3], bytes[2]))
}

/// Connect drivers to every mass-storage (class 0x01) and USB (0x0C/0x03)
/// controller, with everything below them, so their disks can be scanned.
/// Display controllers are left alone: reconnecting them is what wiped the
/// screen when every controller was connected.
pub fn connect_storage_controllers() {
    for handle in boot::find_handles::<PciIo>().unwrap_or_default() {
        if matches!(class(handle), Some((0x01, _) | (0x0C, 0x03))) {
            let _ = boot::connect_controller(handle, &[], None, true);
        }
    }
}
