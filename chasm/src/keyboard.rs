//! The next key. It comes from the firmware's console, which merges every
//! keyboard. On some firmware the console never has one while the keyboards
//! do (systemd-boot works around the same), so until the console has given
//! its first key, the extended interface of each keyboard is asked too.
//! After that only the console is: a firmware that reports a key on both
//! would otherwise count it twice.

use core::sync::atomic::{AtomicBool, Ordering};

use uefi::boot;
use uefi::proto::console::text::{Input, InputEx, Key};
use uefi::system;

use crate::shared;

/// Whether the console has given a key.
static CONSOLE_WORKS: AtomicBool = AtomicBool::new(false);
/// Whether a keyboard gave a key that the console didn't, for the log.
static FALLBACK: AtomicBool = AtomicBool::new(false);

pub fn read() -> Option<Key> {
    if let Ok(Some(key)) = system::with_stdin(Input::read_key) {
        CONSOLE_WORKS.store(true, Ordering::Relaxed);
        return Some(key);
    }
    if CONSOLE_WORKS.load(Ordering::Relaxed) {
        return None;
    }
    let key = boot::find_handles::<InputEx>()
        .unwrap_or_default()
        .into_iter()
        .find_map(|handle| {
            let mut keyboard = shared::open::<InputEx>(handle).ok()?;
            // A read may hang where there is no key, or where the interface
            // is there in name only: its event says so.
            let ready = keyboard.wait_for_key_event().ok()?;
            if !boot::check_event(&ready).ok()? {
                return None;
            }
            Some(keyboard.read_key().ok()??.key)
        })?;
    FALLBACK.store(true, Ordering::Relaxed);
    Some(key)
}

/// Whether the keyboards had to be read one by one.
pub fn fell_back() -> bool {
    FALLBACK.load(Ordering::Relaxed)
}
