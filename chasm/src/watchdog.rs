//! The firmware's watchdog. Firmware arms it for 5 minutes before it starts
//! a boot option, and resets the machine when it runs out. Chasm leaves it
//! running while it starts up, so a driver or disk that hangs there still
//! ends in a reset, and turns it off once the menu waits for someone.

use alloc::format;
use alloc::string::String;

use uefi::{Status, boot};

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
    // Codes up to 0xffff are the firmware's own. Without a watchdog the
    // loader starts as it always did, so an error changes nothing.
    let _ = boot::set_watchdog_timer(5 * 60, 0x1_0000, None);
}
