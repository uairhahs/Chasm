//! The firmware's watchdog. Firmware arms it for 5 minutes before it starts
//! a boot option, and resets the machine when it runs out. Chasm leaves it
//! running while it starts up, so a driver or disk that hangs there still
//! ends in a reset. The menu keeps winding it back while it waits for
//! someone, so a screen or input device that hangs does too.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

use uefi::{Status, boot};

/// How long the menu may take between two signs of life.
static MENU: AtomicU32 = AtomicU32::new(FIVE_MINUTES);

const FIVE_MINUTES: u32 = 5 * 60;

/// Turn the watchdog off. Returns a line for `chasm.log` if the firmware
/// refused; one without a watchdog has nothing to turn off.
pub fn disarm() -> Option<String> {
    match boot::set_watchdog_timer(0, 0, None) {
        Err(e) if e.status() != Status::UNSUPPORTED => {
            Some(format!("cannot turn the firmware's watchdog off: {e}"))
        }
        _ => None,
    }
}

/// Give what is about to start 5 minutes to take over the machine, as
/// firmware gives a boot option.
pub fn arm() {
    // Without a watchdog the loader starts as it always did, so an error
    // changes nothing.
    let _ = set(FIVE_MINUTES);
}

/// A safe start is about to use the screen, which may be what hung: a
/// minute is plenty, and nobody should wait another five.
pub fn hurry() {
    MENU.store(60, Ordering::Relaxed);
    let _ = rewind();
}

/// Text is all that is left, and may be slow: no hurry any more.
pub fn patient() {
    MENU.store(FIVE_MINUTES, Ordering::Relaxed);
}

fn set(seconds: u32) -> uefi::Result {
    // Codes up to 0xffff are the firmware's own.
    boot::set_watchdog_timer(seconds as usize, 0x1_0000, None)
}

/// Wind the watchdog back while the menu waits. One that can't
/// be is turned off, with a line for `chasm.log` if that fails too.
pub fn rewind() -> Option<String> {
    set(MENU.load(Ordering::Relaxed))
        .err()
        .and_then(|_| disarm())
}

/// [`rewind`], for each pass of a loop that waits [`crate::POLL_MS`]: every
/// 5 s or so.
pub fn waiting() {
    static PASSES: AtomicU32 = AtomicU32::new(0);
    if PASSES
        .fetch_add(1, Ordering::Relaxed)
        .is_multiple_of(5000 / crate::POLL_MS)
    {
        let _ = rewind();
    }
}
