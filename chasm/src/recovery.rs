//! Recovery from a start that hangs or panics. While Chasm starts, the
//! non-volatile `ChasmStarting` variable says how far it got; it is removed
//! once the menu waits or something else starts. The firmware's watchdog
//! resets a hang and the panic handler resets a panic, and the next start
//! finds the variable: see [`chasm_core::recovery`].

use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use chasm_core::recovery::{self, Plan, Start};
use uefi::runtime::{self, VariableAttributes};
use uefi::{CStr16, cstr16};

use crate::snapshot::VENDOR;

const STARTING: &CStr16 = cstr16!("ChasmStarting");

/// This start's number in the marker; 0 until [`begin`].
static ATTEMPT: AtomicU8 = AtomicU8::new(0);
/// What this start shows: a safe one may leave parts out.
static GRAPHICS: AtomicBool = AtomicBool::new(true);
static SET_MODE: AtomicBool = AtomicBool::new(true);
static THEME: AtomicBool = AtomicBool::new(true);
static POINTERS: AtomicBool = AtomicBool::new(true);
/// Whether the variable is there and has to go.
static MARKED: AtomicBool = AtomicBool::new(false);

/// Decide how to start, and mark that Chasm is starting.
pub fn begin() -> Plan {
    let last = runtime::get_variable_boxed(STARTING, &VENDOR)
        .ok()
        .map(|(data, _)| data);
    let plan = recovery::plan(last.as_deref());
    ATTEMPT.store(plan.attempt, Ordering::SeqCst);
    GRAPHICS.store(plan.display.graphics, Ordering::SeqCst);
    SET_MODE.store(plan.display.set_mode, Ordering::SeqCst);
    THEME.store(plan.display.theme, Ordering::SeqCst);
    POINTERS.store(plan.display.pointers, Ordering::SeqCst);
    match (plan.start, &last) {
        (Start::HandBack, Some(last)) => {
            set(recovery::stage(last));
        }
        _ => reached("files"),
    }
    plan
}

/// Whether to use graphics at all.
pub fn graphics() -> bool {
    GRAPHICS.load(Ordering::SeqCst)
}

/// Whether to change the screen's mode.
pub fn set_mode() -> bool {
    SET_MODE.load(Ordering::SeqCst)
}

/// Whether to use the user's theme.
pub fn theme() -> bool {
    THEME.load(Ordering::SeqCst)
}

/// Whether to use mice and touch screens.
pub fn pointers() -> bool {
    POINTERS.load(Ordering::SeqCst)
}

/// Whether this is a safe start.
pub fn safe() -> bool {
    ATTEMPT.load(Ordering::SeqCst) > 1
}

/// Chasm is about to do `stage`, which could hang. Each call writes to the
/// firmware's flash, so only the few stages that lean on the firmware most
/// have one.
pub fn reached(stage: &str) {
    set(stage);
}

fn set(stage: &str) -> bool {
    write(format!("{} {stage}", ATTEMPT.load(Ordering::SeqCst)).as_bytes())
}

fn write(marker: &[u8]) -> bool {
    let attrs = VariableAttributes::NON_VOLATILE
        | VariableAttributes::BOOTSERVICE_ACCESS
        | VariableAttributes::RUNTIME_ACCESS;
    let written = runtime::set_variable(STARTING, &VENDOR, attrs, marker).is_ok();
    if written {
        MARKED.store(true, Ordering::SeqCst);
    }
    written
}

/// Chasm panicked: have the next start treat this one as failed, also when
/// it had already finished starting. `false` if that could not be saved.
/// Doesn't allocate, as the allocator may be what failed.
pub fn panicked(stage: &str) -> bool {
    let attempt = ATTEMPT.load(Ordering::SeqCst).max(1);
    let mut marker = [0; 64];
    let len = stage.len().min(marker.len() - 2);
    marker[0] = b'0' + attempt;
    marker[1] = b' ';
    marker[2..2 + len].copy_from_slice(&stage.as_bytes()[..len]);
    write(&marker[..2 + len])
}

/// This start is over, and went well.
pub fn finished() {
    if MARKED.swap(false, Ordering::SeqCst) && runtime::delete_variable(STARTING, &VENDOR).is_err()
    {
        // A marker that stays would make good starts look failed; one that
        // makes no sense is ignored.
        let _ = write(b"-");
        MARKED.store(false, Ordering::SeqCst);
    }
}
