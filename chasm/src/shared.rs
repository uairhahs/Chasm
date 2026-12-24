//! Protocols opened without taking them over. The `uefi` crate's safe way
//! to open one is exclusive, and firmware stops the drivers that use a
//! protocol before it lets someone have it alone: more than Chasm needs to
//! read a device path or a file, and a loader Chasm starts could not open
//! what Chasm still holds. Only the screen and pointers are taken over.

use uefi::Handle;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol};
use uefi::proto::ProtocolPointer;

#[allow(unsafe_code)]
pub fn open<P: ProtocolPointer + ?Sized>(handle: Handle) -> uefi::Result<ScopedProtocol<P>> {
    let params = OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: with GetProtocol the interface could be removed while in use.
    // That takes disconnecting its driver or closing its image, and Chasm,
    // the only one running, does neither to what it opens here: volumes,
    // disks, the TPM, keyboards and loaded images. It only takes over, and so
    // disconnects drivers from, screens and pointers.
    unsafe { boot::open_protocol::<P>(params, OpenProtocolAttributes::GetProtocol) }
}
