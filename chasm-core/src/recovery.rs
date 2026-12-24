//! What to do after a start of Chasm that never finished: a marker, kept in
//! a non-volatile variable while Chasm starts, holds which try this is and
//! the stage it reached (`1 drivers`). One that is still there at the next
//! start means the last one hung or panicked.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// What the menu of a safe start is called, so nobody wonders where their
/// theme or mouse went.
pub const SAFE_TITLE: &str = "Chasm: Safe Mode";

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

/// Which parts of the graphical menu to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Display {
    /// Without it, the menu is text on the firmware's console.
    pub graphics: bool,
    /// The resolution from the config; the firmware's without it.
    pub set_mode: bool,
    /// The user's theme; Chasm's own look without it.
    pub theme: bool,
    pub pointers: bool,
}

impl Display {
    const ALL: Self = Self {
        graphics: true,
        set_mode: true,
        theme: true,
        pointers: true,
    };
    /// The least a graphical menu needs.
    const SIMPLE: Self = Self {
        graphics: true,
        set_mode: false,
        theme: false,
        pointers: false,
    };
    const TEXT: Self = Self {
        graphics: false,
        ..Self::SIMPLE
    };
}

/// How to start, and a line for `chasm.log` if the last start failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub start: Start,
    /// Which try this is, as the marker counts them. A hand-back is 0: the
    /// next start is a normal one, and says what happened.
    pub attempt: u8,
    pub drivers: Drivers,
    pub display: Display,
    pub note: Option<String>,
}

/// The stage of loading and connecting the driver `name`.
#[must_use]
pub fn driver_stage(name: &str) -> String {
    format!("{DRIVER}{name}")
}

const DRIVER: &str = "driver ";

/// What a safe start still uses after one that stopped in `stage`.
fn keep(stage: &str) -> (Drivers, Display) {
    if let Some(name) = stage.strip_prefix(DRIVER) {
        return (Drivers::Except(name.into()), Display::ALL);
    }
    match stage {
        "screen" | "menu" => (Drivers::All, Display::SIMPLE),
        "theme" => {
            let display = Display {
                theme: false,
                ..Display::ALL
            };
            (Drivers::All, display)
        }
        "pointers" => {
            let display = Display {
                pointers: false,
                ..Display::ALL
            };
            (Drivers::All, display)
        }
        // Reading a disk goes through whichever driver has it.
        "scan" => (Drivers::None, Display::ALL),
        _ => (Drivers::None, Display::SIMPLE),
    }
}

/// The plan after the last start left `marker` (`None`: it finished).
/// A marker Chasm didn't write counts as none.
#[must_use]
pub fn plan(marker: Option<&[u8]>) -> Plan {
    let read = marker
        .and_then(|m| core::str::from_utf8(m).ok())
        .and_then(|m| m.split_once(' '));
    let normal = |note| Plan {
        start: Start::Normal,
        attempt: 1,
        drivers: Drivers::All,
        display: Display::ALL,
        note,
    };
    let safe = |attempt, (drivers, display), note| Plan {
        start: Start::Safe,
        attempt,
        drivers,
        display,
        note: Some(note),
    };
    match read {
        Some(("0", stage)) => normal(Some(format!(
            "two starts in a row failed, the last in \"{stage}\"; the firmware took over"
        ))),
        Some(("1", stage)) => safe(
            2,
            keep(stage),
            format!(
                "safe start: the last start stopped in \"{stage}\" (it hung, panicked or was switched off)"
            ),
        ),
        Some(("2", stage @ ("screen" | "menu"))) => safe(
            3,
            (Drivers::All, Display::TEXT),
            format!("safe start: the last one stopped in \"{stage}\" too; using text"),
        ),
        Some(("2" | "3", stage)) => Plan {
            start: Start::HandBack,
            attempt: 0,
            ..normal(Some(format!("the safe start stopped in \"{stage}\" too")))
        },
        _ => normal(None),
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

/// A driver's file, as its directory lists it: another size or time means
/// another file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverFile {
    pub name: String,
    pub size: u64,
    pub modified: u64,
}

/// Starts in a row that must stop in a driver before normal starts leave it
/// out as well. One could be someone switching the machine off.
const STRIKES: u8 = 2;

/// The drivers that Chasm stopped in, kept in `vars\BadDrivers`: a line
/// each with strikes, size, time and name.
#[derive(Debug, Default)]
pub struct BadDrivers(Vec<(u8, DriverFile)>);

impl BadDrivers {
    /// Lines that make no sense are dropped.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let line = |line: &str| {
            let mut words = line.splitn(4, ' ');
            Some((
                words.next()?.parse().ok()?,
                DriverFile {
                    size: words.next()?.parse().ok()?,
                    modified: words.next()?.parse().ok()?,
                    name: words.next()?.into(),
                },
            ))
        };
        Self(text.lines().filter_map(line).collect())
    }

    #[must_use]
    pub fn encode(&self) -> String {
        self.0.iter().fold(String::new(), |mut text, (n, f)| {
            // Writing to a `String` can't fail.
            let _ = writeln!(text, "{n} {} {} {}", f.size, f.modified, f.name);
            text
        })
    }

    /// Whether normal starts leave `file` out.
    #[must_use]
    pub fn contains(&self, file: &DriverFile) -> bool {
        self.0.iter().any(|(n, f)| f == file && *n >= STRIKES)
    }

    /// The last start stopped in `file`.
    pub fn strike(&mut self, file: &DriverFile) {
        let strikes = self
            .0
            .iter()
            .find(|(_, f)| f == file)
            .map_or(0, |(n, _)| *n);
        self.0.retain(|(_, f)| f.name != file.name);
        self.0.push((strikes.saturating_add(1), file.clone()));
    }

    /// `file` loaded well. Whether it had a strike.
    pub fn clear(&mut self, file: &DriverFile) -> bool {
        let before = self.0.len();
        self.0.retain(|(_, f)| f.name != file.name);
        self.0.len() != before
    }
}
