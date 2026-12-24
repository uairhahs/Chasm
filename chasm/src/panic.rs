//! Chasm's panic handler, in place of the `uefi` crate's. Like that one it
//! prints `[PANIC]` and waits 10 s; then it resets the machine for a safe
//! start (see [`crate::recovery`]), or powers off if it could not leave word
//! for one, as it might then panic forever. First it saves the message in
//! the non-volatile `ChasmPanic` variable, which the next start writes to
//! `chasm.log` and removes. Real firmware (a 2019 AMI desktop) powered
//! off after a panic whose text never reached the screen.
//!
//! [`stage`] marks what Chasm was doing, so a panic inside the `uefi` crate
//! still says which step of Chasm's start-up it came from.

use alloc::format;
use alloc::string::String;
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use core::time::Duration;

use uefi::runtime::{self, ResetType, VariableAttributes};
use uefi::{CStr16, Status, boot, cstr16, system};

use crate::snapshot::VENDOR;

const PANIC: &CStr16 = cstr16!("ChasmPanic");
/// Set (by a VM test) to make the next start panic once.
const TEST_PANIC: &CStr16 = cstr16!("ChasmTestPanic");

static STAGE: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());
static STAGE_LEN: AtomicUsize = AtomicUsize::new(0);
static PANICKING: AtomicUsize = AtomicUsize::new(0);

/// Record that Chasm is now doing `name`, for a panic and for the timings
/// in `chasm.log`.
pub fn stage(name: &'static str) {
    STAGE_LEN.store(0, Ordering::SeqCst);
    STAGE.store(name.as_ptr().cast_mut(), Ordering::SeqCst);
    STAGE_LEN.store(name.len(), Ordering::SeqCst);
    crate::clock::enter(name);
}

fn current_stage() -> &'static str {
    let len = STAGE_LEN.load(Ordering::SeqCst);
    let ptr = STAGE.load(Ordering::SeqCst);
    if ptr.is_null() || len == 0 {
        return "before start";
    }
    // SAFETY: `stage` stores the pointer and length of a `&'static str`,
    // the length last, after zeroing it, so a non-zero length belongs to
    // the pointer stored with it.
    #[allow(unsafe_code)]
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    core::str::from_utf8(bytes).unwrap_or("?")
}

/// Panic once if a VM test asked for it.
pub fn test_trigger() {
    if runtime::get_variable_boxed(TEST_PANIC, &VENDOR).is_ok() {
        let _ = runtime::delete_variable(TEST_PANIC, &VENDOR);
        panic!("test panic (ChasmTestPanic was set)");
    }
}

/// The last start's panic, for `chasm.log`; removed once read.
pub fn take_last() -> Option<String> {
    let (data, _) = runtime::get_variable_boxed(PANIC, &VENDOR).ok()?;
    let _ = runtime::delete_variable(PANIC, &VENDOR);
    Some(format!(
        "last start panicked: {}",
        String::from_utf8_lossy(&data).replace('\n', " ")
    ))
}

/// A fixed buffer that drops what doesn't fit: the handler must not
/// allocate, as the allocator may be what failed.
struct Buffer {
    bytes: [u8; 512],
    len: usize,
}

impl Write for Buffer {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        // Cut at a character boundary, so the buffer stays UTF-8.
        let mut n = s.len().min(self.bytes.len() - self.len);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    // A panic in here (printing failed, say) still powers off; one in
    // that just stops.
    match PANICKING.fetch_add(1, Ordering::SeqCst) {
        0 => {}
        1 => power_off(),
        _ => halt(),
    }
    let mut text = Buffer {
        bytes: [0; 512],
        len: 0,
    };
    let _ = write!(
        text,
        "Chasm {} stage {}: {}",
        env!("CARGO_PKG_VERSION"),
        current_stage(),
        info
    );
    let text = &text.bytes[..text.len];
    let attrs = VariableAttributes::NON_VOLATILE
        | VariableAttributes::BOOTSERVICE_ACCESS
        | VariableAttributes::RUNTIME_ACCESS;
    let saved = runtime::set_variable(PANIC, &VENDOR, attrs, text).is_ok();
    let recovers = crate::recovery::panicked(current_stage());
    // Chasm never exits boot services, so the console and stall are there.
    {
        system::with_stdout(|out| {
            let mut out = crate::console::Lenient(out);
            let _ = writeln!(
                out,
                "[PANIC]: {}",
                core::str::from_utf8(text).unwrap_or("?")
            );
            if saved {
                let _ = writeln!(out, "(saved in the ChasmPanic EFI variable)");
            }
        });
        boot::stall(Duration::from_secs(10));
    }
    if recovers {
        runtime::reset(ResetType::COLD, Status::ABORTED, None);
    }
    power_off()
}

fn power_off() -> ! {
    runtime::reset(ResetType::SHUTDOWN, Status::ABORTED, None);
    halt()
}

/// What is left when the firmware didn't power off.
fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
