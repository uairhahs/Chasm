//! The CPU's timestamp counter, calibrated once against the firmware's
//! stall: for `chasm.log`'s menu timings and systemd's
//! `LoaderTimeInitUSec`/`LoaderTimeExecUSec`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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

/// The stages of starting (see [`crate::panic::stage`]) in order, and what
/// the log calls them.
const STAGES: [(&str, &str); 12] = [
    ("start", "start"),
    ("files", "files"),
    ("disks", "disks"),
    ("drivers", "drivers"),
    ("scan", "scan"),
    ("loader interface", "loader interface"),
    ("direct start", "direct start"),
    ("screen", "screen"),
    ("theme", "theme"),
    ("pointers", "pointers"),
    ("menu", "first frame"),
    ("", "other"),
];
/// Counter ticks each of [`STAGES`] took.
static SPENT: [AtomicU64; STAGES.len()] = [const { AtomicU64::new(0) }; STAGES.len()];
/// The stage under way, since when, and when the first one began.
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static SINCE: AtomicU64 = AtomicU64::new(0);
static BEGAN: AtomicU64 = AtomicU64::new(0);
/// Whether the menu has shown: starting is over.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Starting is now at `stage`: the time from here on counts as its own.
/// Doesn't allocate, as the panic handler's stages come through here.
pub fn enter(stage: &str) {
    let Some(now) = ticks().filter(|_| !SHOWN.load(Ordering::Relaxed)) else {
        return;
    };
    let since = SINCE.swap(now, Ordering::Relaxed);
    if since == 0 {
        BEGAN.store(now, Ordering::Relaxed);
    } else {
        SPENT[CURRENT.load(Ordering::Relaxed)]
            .fetch_add(now.saturating_sub(since), Ordering::Relaxed);
    }
    let known = STAGES.iter().position(|(name, _)| *name == stage);
    CURRENT.store(known.unwrap_or(STAGES.len() - 1), Ordering::Relaxed);
}

/// The menu shows. Only the first call counts.
pub fn shown() {
    enter("");
    SHOWN.store(true, Ordering::Relaxed);
}

/// Microseconds since `began`, a value of [`ticks`].
pub fn us_since(began: Option<u64>) -> Option<u64> {
    ticks()?.saturating_sub(began?).checked_div(ticks_per_us())
}

/// Microseconds as the log shows them.
pub fn ms(us: u64) -> String {
    format!("{}.{} ms", us / 1000, us % 1000 / 100)
}

/// The line for `chasm.log` on where the time went; `None` if the menu
/// never showed or there is no counter. The counter starts with the
/// machine, so what it said when Chasm began is the firmware's share.
pub fn startup() -> Option<String> {
    if !SHOWN.load(Ordering::Relaxed) {
        return None;
    }
    let us = |ticks: u64| ticks.checked_div(ticks_per_us());
    let spent: Vec<u64> = SPENT.iter().map(|s| s.load(Ordering::Relaxed)).collect();
    let stages: Vec<String> = STAGES
        .iter()
        .zip(&spent)
        .filter(|(_, ticks)| **ticks > 0)
        .filter_map(|((_, name), ticks)| Some(format!("{name} {}", ms(us(*ticks)?))))
        .collect();
    Some(format!(
        "startup: {} until the menu showed, after {} of firmware ({})",
        ms(us(spent.iter().sum())?),
        ms(us(BEGAN.load(Ordering::Relaxed))?),
        stages.join(", ")
    ))
}
