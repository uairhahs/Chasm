//! Test driver for Chasm's VM tests: from when it is loaded, the console's
//! `OutputString` still shows the text (so the serial log keeps it) but
//! returns `DEVICE_ERROR`, as a 2019 AMI firmware's console did once
//! Chasm had the screen, which made `uefi::println!` panic.
#![no_std]
#![no_main]
// The whole point is to replace a firmware function pointer.
#![allow(unsafe_code)]

use core::sync::atomic::{AtomicUsize, Ordering};

use uefi::prelude::*;
use uefi_raw::Char16;
use uefi_raw::protocol::console::SimpleTextOutputProtocol;

type OutputString =
    unsafe extern "efiapi" fn(*mut SimpleTextOutputProtocol, *const Char16) -> Status;

/// The firmware's own `OutputString`.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

unsafe extern "efiapi" fn failing(
    this: *mut SimpleTextOutputProtocol,
    text: *const Char16,
) -> Status {
    let original = ORIGINAL.load(Ordering::SeqCst);
    if original != 0 {
        // SAFETY: `original` is the firmware's function, saved in `main`.
        unsafe {
            let original: OutputString = core::mem::transmute(original);
            let _ = original(this, text);
        }
    }
    Status::DEVICE_ERROR
}

#[entry]
fn main() -> Status {
    let Some(table) = uefi::table::system_table_raw() else {
        return Status::ABORTED;
    };
    // SAFETY: the firmware's system table and console protocol are valid
    // while boot services run; this driver stays loaded, so `failing` does.
    unsafe {
        let stdout = table.as_ref().stdout;
        if stdout.is_null() {
            return Status::ABORTED;
        }
        ORIGINAL.store((*stdout).output_string as usize, Ordering::SeqCst);
        (*stdout).output_string = failing;
    }
    Status::SUCCESS
}
