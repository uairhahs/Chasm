//! The CPU's timestamp counter, calibrated once against the firmware's
//! stall: for `chasm.log`'s menu timings and systemd's
//! `LoaderTimeInitUSec`/`LoaderTimeExecUSec`.

use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use uefi::boot;

/// Counter ticks a microsecond; 0 until [`calibrate`] ran, or without a
/// counter.
static TICKS_PER_US: AtomicU64 = AtomicU64::new(0);

/// The counter, where there is one (`None` elsewhere).
#[cfg_attr(target_arch = "x86_64", allow(clippy::unnecessary_wraps))]
#[allow(unsafe_code)]
pub fn ticks() -> Option<u64> {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: RDTSC only reads the counter, which every x86-64 CPU has.
        Some(unsafe { core::arch::x86_64::_rdtsc() })
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        None
    }
}

/// Measure the counter's rate over a 2 ms stall. Run once, at start-up.
pub fn calibrate() {
    let rate = ticks().and_then(|before| {
        boot::stall(Duration::from_millis(2));
        Some(ticks()?.saturating_sub(before) / 2000)
    });
    TICKS_PER_US.store(rate.unwrap_or(0), Ordering::Relaxed);
}

/// Counter ticks a microsecond (0 when unknown).
pub fn ticks_per_us() -> u64 {
    TICKS_PER_US.load(Ordering::Relaxed)
}
