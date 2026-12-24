//! Test driver for Chasm's VM tests: `SetWatchdogTimer` counts 30 times as
//! fast, so the 5 minutes of the UEFI spec pass in 10 s. It also arms those
//! 5 minutes, as firmware does just before it starts a boot option.
#![no_std]
#![no_main]
// The whole point is to replace a firmware function pointer.
#![allow(unsafe_code)]

use core::sync::atomic::{AtomicUsize, Ordering};

use uefi::boot;
use uefi::prelude::*;

const SPEED: usize = 30;
const FIVE_MINUTES: usize = 5 * 60;

type SetWatchdogTimer = unsafe extern "efiapi" fn(usize, u64, usize, *const u16) -> Status;

/// The firmware's own `SetWatchdogTimer`.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

unsafe extern "efiapi" fn fast(
    seconds: usize,
    code: u64,
    data_size: usize,
    data: *const u16,
) -> Status {
    // SAFETY: `ORIGINAL` is the firmware's function, saved in `main` before
    // this one is put in its place; the arguments are the caller's.
    unsafe {
        let original: SetWatchdogTimer = core::mem::transmute(ORIGINAL.load(Ordering::SeqCst));
        // 0 (off) stays 0.
        original(seconds.div_ceil(SPEED), code, data_size, data)
    }
}

#[entry]
fn main() -> Status {
    let Some(table) = uefi::table::system_table_raw() else {
        return Status::ABORTED;
    };
    // SAFETY: the firmware's tables are valid while boot services run; this
    // driver stays loaded, so `fast` does.
    unsafe {
        let services = table.as_ref().boot_services;
        if services.is_null() {
            return Status::ABORTED;
        }
        ORIGINAL.store((*services).set_watchdog_timer as usize, Ordering::SeqCst);
        (*services).set_watchdog_timer = fast;
    }
    match boot::set_watchdog_timer(FIVE_MINUTES, 0x1_0000, None) {
        Ok(()) => {
            uefi::println!("fast-watchdog: armed");
            Status::SUCCESS
        }
        Err(e) => e.status(),
    }
}
