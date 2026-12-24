//! What to do after a start of Chasm that never finished: a marker, kept in
//! a non-volatile variable while Chasm starts, holds which try this is and
//! the stage it reached (`1 drivers`). One that is still there at the next
//! start means the last one hung or panicked.

use alloc::format;
use alloc::string::String;

/// How this start goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Normal,
    /// Without what the last start stopped in.
    Safe,
    /// Leave the machine to the firmware's next boot option.
    HandBack,
}

/// Which of the drivers in `drivers_x64` to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drivers {
    All,
    /// All but the one with this file name.
    Except(String),
    None,
}

impl Drivers {
    #[must_use]
    pub fn include(&self, name: &str) -> bool {
        match self {
            Self::All => true,
            Self::Except(bad) => !bad.eq_ignore_ascii_case(name),
            Self::None => false,
        }
    }
}

/// How to start, and a line for `chasm.log` if the last start failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub start: Start,
    pub drivers: Drivers,
    /// Graphics, theme and pointers; a text menu without them.
    pub graphics: bool,
    pub note: Option<String>,
}

/// The stage of loading and connecting the driver `name`.
#[must_use]
pub fn driver_stage(name: &str) -> String {
    format!("{DRIVER}{name}")
}

const DRIVER: &str = "driver ";

/// What a safe start still uses after one that stopped in `stage`.
fn keep(stage: &str) -> (Drivers, bool) {
    if let Some(name) = stage.strip_prefix(DRIVER) {
        return (Drivers::Except(name.into()), true);
    }
    match stage {
        "screen" | "theme" | "pointers" | "menu" => (Drivers::All, false),
        // Reading a disk goes through whichever driver has it.
        "scan" => (Drivers::None, true),
        _ => (Drivers::None, false),
    }
}

/// Which try a start of this kind is, as the marker counts them. A hand-back
/// is 0: the next start is a normal one, and says what happened.
#[must_use]
pub fn attempt(start: Start) -> u8 {
    match start {
        Start::Normal => 1,
        Start::Safe => 2,
        Start::HandBack => 0,
    }
}

/// The plan after the last start left `marker` (`None`: it finished).
/// A marker Chasm didn't write counts as none.
#[must_use]
pub fn plan(marker: Option<&[u8]>) -> Plan {
    let read = marker
        .and_then(|m| core::str::from_utf8(m).ok())
        .and_then(|m| m.split_once(' '));
    let (start, note) = match read {
        Some(("0", stage)) => (
            Start::Normal,
            Some(format!(
                "two starts in a row failed, the last in \"{stage}\"; the firmware took over"
            )),
        ),
        Some(("1", stage)) => (
            Start::Safe,
            Some(format!(
                "safe start: the last start stopped in \"{stage}\" (it hung, panicked or was switched off)"
            )),
        ),
        Some(("2", stage)) => (
            Start::HandBack,
            Some(format!("the safe start stopped in \"{stage}\" too")),
        ),
        _ => (Start::Normal, None),
    };
    let (drivers, graphics) = match (start, read) {
        (Start::Safe, Some((_, stage))) => keep(stage),
        _ => (Drivers::All, true),
    };
    Plan {
        start,
        drivers,
        graphics,
        note,
    }
}

/// The stage in `marker`, to carry over when handing back.
#[must_use]
pub fn stage(marker: &[u8]) -> &str {
    core::str::from_utf8(marker)
        .ok()
        .and_then(|m| m.split_once(' '))
        .map_or("?", |(_, stage)| stage)
}
