//! Installs, updates, rolls back and removes Chasm on a PC's EFI system
//! partition (ESP), from the running Linux or Windows.
//!
//! Every action is planned first ([`install`], [`rollback`], [`uninstall`]
//! return [`Step`]s and change nothing) and then done with [`apply`], so a
//! caller can show the plan and ask. Chasm's own folder is the only one
//! written to, and no other firmware boot entry is changed.

pub mod firmware;
pub mod platform;
pub mod session;
pub mod sign;
pub mod trust;

use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use chasm_core::bootnext::{
    LoadOption, encode_order, find_entry, free_number, parse_order, put_first, var_name,
};

use crate::firmware::{Firmware, GLOBAL};

/// The loader as the firmware entry names it.
pub const LOADER: &str = r"\EFI\chasm\chasm_x64.efi";
const BINARY: &str = "chasm_x64.efi";
/// The build an update replaced. Not `.efi`, so no boot manager lists it.
const BACKUP: &str = "chasm_x64.efi.previous";
const LABEL: &str = "Chasm";
/// Chasm doesn't start without a config.
const CONFIG: &str = "# Written by chasm-install. Same format as rEFInd's and RefindPlus's.\n\
    timeout 10\n\
    scanfor internal,external,manual\n\
    showtools about, reboot, shutdown, firmware\n";

/// What went wrong, for the user to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn error<T>(message: impl Into<String>) -> Result<T> {
    Err(Error(message.into()))
}

/// The ESP's place on its disk, as a firmware boot entry describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub number: u32,
    /// In the disk's logical sectors, as is `size`.
    pub start: u64,
    pub size: u64,
    /// The GPT partition GUID, as text.
    pub guid: String,
}

/// A mounted ESP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Esp {
    pub root: PathBuf,
    pub partition: Partition,
}

impl Esp {
    fn folder(&self) -> PathBuf {
        self.root.join("EFI").join("chasm")
    }

    fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let path = self.folder().join(name);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => error(format!("reading {}: {e}", path.display())),
        }
    }
}

/// One change to the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Write {
        name: &'static str,
        bytes: Vec<u8>,
        why: String,
    },
    Remove {
        name: &'static str,
    },
    CreateEntry {
        number: u16,
        option: LoadOption,
    },
    DeleteEntry {
        number: u16,
    },
    SetOrder(Vec<u16>),
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Write { name, why, .. } => write!(f, "write EFI/chasm/{name} ({why})"),
            Self::Remove { name } => write!(f, "remove EFI/chasm/{name}"),
            Self::CreateEntry { number, option } => write!(
                f,
                "create firmware entry {} \"{}\" for {LOADER}",
                var_name(*number),
                option.description
            ),
            Self::DeleteEntry { number } => {
                write!(f, "delete firmware entry {}", var_name(*number))
            }
            Self::SetOrder(order) => {
                let order: Vec<String> = order.iter().map(|n| format!("{n:04X}")).collect();
                write!(f, "set the boot order to {}", order.join(","))
            }
        }
    }
}

/// The steps an action takes, and what the user should know about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub notes: Vec<String>,
    /// Why the PC may not start Chasm afterwards.
    pub warning: Option<String>,
}

/// Chasm on this machine, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub secure_boot: bool,
    /// The installed build's version ("unknown" if it doesn't say).
    pub installed: Option<String>,
    /// Whether the firmware would start the installed build; `None` when
    /// Secure Boot is off or nothing is installed.
    pub trusted: Option<Result<()>>,
    pub backup: Option<String>,
    pub entry: Option<u16>,
    pub first: bool,
}

/// Chasm's version in a build of it.
#[must_use]
pub fn version(build: &[u8]) -> Option<String> {
    let marker = b"Chasm ";
    build.windows(marker.len()).enumerate().find_map(|(i, w)| {
        if w != marker {
            return None;
        }
        let text: String = build[i + marker.len()..]
            .iter()
            .take(24)
            .take_while(|b| b.is_ascii_digit() || **b == b'.')
            .map(|b| char::from(*b))
            .collect();
        let parts: Vec<&str> = text.trim_end_matches('.').split('.').collect();
        (parts.len() == 3 && parts.iter().all(|p| !p.is_empty())).then(|| parts.join("."))
    })
}

fn version_text(build: &[u8]) -> String {
    version(build).unwrap_or_else(|| "unknown".into())
}

/// An error unless `build` is Chasm for x86-64 UEFI.
fn check_is_chasm(build: &[u8]) -> Result<()> {
    if !trust::is_efi_program(build) {
        return error("that file is not an x86-64 EFI program");
    }
    // A file name only Chasm uses.
    let marker = b"chasm.previous.log";
    if !build.windows(marker.len()).any(|w| w == marker) {
        return error("that EFI program is not Chasm");
    }
    Ok(())
}

/// The firmware's boot entries and their order; `None` when the firmware
/// shows no `BootOrder` (some hide their boot variables from the OS).
struct Boot {
    order: Vec<u16>,
    options: Vec<(u16, LoadOption)>,
    used: Vec<u16>,
}

fn boot(firmware: &dyn Firmware) -> Result<Option<Boot>> {
    let Some(order) = firmware.get("BootOrder", GLOBAL)? else {
        return Ok(None);
    };
    let order = parse_order(&order);
    // Windows can't list variables, so ask for each: firmware numbers its
    // entries from 0, and the rest are in BootOrder.
    let mut numbers: Vec<u16> = (0..0x100).chain(order.iter().copied()).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let mut options = Vec::new();
    let mut used = order.clone();
    for number in numbers {
        if let Some(bytes) = firmware.get(&var_name(number), GLOBAL)? {
            used.push(number);
            if let Some(option) = LoadOption::decode(&bytes) {
                options.push((number, option));
            }
        }
    }
    Ok(Some(Boot {
        order,
        options,
        used,
    }))
}

/// # Errors
/// If the ESP or the firmware variables can't be read.
pub fn status(esp: &Esp, firmware: &dyn Firmware) -> Result<Status> {
    let secure_boot = trust::secure_boot(firmware)?;
    let installed = esp.read(BINARY)?;
    let boot = boot(firmware)?;
    let entry = boot
        .as_ref()
        .and_then(|b| find_entry(&b.options, &esp.partition.guid, LOADER));
    Ok(Status {
        secure_boot,
        trusted: installed
            .as_ref()
            .filter(|_| secure_boot)
            .map(|b| trust::check(b, firmware)),
        installed: installed.as_deref().map(version_text),
        backup: esp.read(BACKUP)?.as_deref().map(version_text),
        entry,
        first: entry.is_some() && boot.and_then(|b| b.order.first().copied()) == entry,
    })
}

const ALREADY: &str = "this build is already installed";

/// Plan installing `build`, or updating to it. A new firmware entry goes
/// first in the boot order; one that exists keeps its place unless `first`.
///
/// # Errors
/// If `build` isn't Chasm, or the machine can't be read.
pub fn install(esp: &Esp, firmware: &dyn Firmware, build: &[u8], first: bool) -> Result<Plan> {
    check_is_chasm(build)?;
    let mut plan = Plan::default();
    if trust::secure_boot(firmware)?
        && let Err(e) = trust::check(build, firmware)
    {
        plan.warning = Some(format!(
            "Secure Boot is on, and this PC's firmware won't start this build itself: {e}. To \
             start Chasm, sign it with a key the firmware trusts, start it through shim with its \
             key enrolled (MOK), or turn Secure Boot off."
        ));
    }
    let installed = esp.read(BINARY)?;
    if installed.as_deref() == Some(build) {
        plan.notes.push(ALREADY.into());
    } else {
        let mut why = format!("Chasm {}", version_text(build));
        if let Some(old) = installed {
            why = format!("{why}, replacing {}", version_text(&old));
            plan.steps.push(Step::Write {
                name: BACKUP,
                why: format!("backup of Chasm {}", version_text(&old)),
                bytes: old,
            });
        }
        plan.steps.push(Step::Write {
            name: BINARY,
            bytes: build.to_vec(),
            why,
        });
    }
    if esp.read("config.conf")?.is_none() && esp.read("refind.conf")?.is_none() {
        plan.steps.push(Step::Write {
            name: "config.conf",
            bytes: CONFIG.into(),
            why: "a config that lists what is on the disks".into(),
        });
    }
    let Some(boot) = boot(firmware)? else {
        plan.notes.push(
            "the firmware shows no BootOrder, so its boot entries are left alone; add or choose \
             Chasm in the firmware's own setup"
                .into(),
        );
        return Ok(plan);
    };
    let number = if let Some(n) = find_entry(&boot.options, &esp.partition.guid, LOADER) {
        if !first {
            if boot.order.first() != Some(&n) {
                plan.notes.push(format!(
                    "{} (Chasm) is not first in the boot order; --first puts it there",
                    var_name(n)
                ));
            }
            return Ok(plan);
        }
        n
    } else {
        let Some(n) = free_number(&boot.used) else {
            return error("the firmware has no free boot entry number");
        };
        plan.steps.push(Step::CreateEntry {
            number: n,
            option: LoadOption::new(LABEL, device_path(&esp.partition)?),
        });
        n
    };
    if boot.order.first() != Some(&number) {
        plan.steps
            .push(Step::SetOrder(put_first(&boot.order, number)));
    }
    Ok(plan)
}

/// As [`install`], but writes `build` again when it is already installed.
/// The earlier build's backup stays as it is.
///
/// # Errors
/// As [`install`].
pub fn flash(esp: &Esp, firmware: &dyn Firmware, build: &[u8], first: bool) -> Result<Plan> {
    let mut plan = install(esp, firmware, build, first)?;
    if esp.read(BINARY)?.as_deref() == Some(build) {
        plan.notes.retain(|n| n != ALREADY);
        plan.steps.insert(
            0,
            Step::Write {
                name: BINARY,
                bytes: build.to_vec(),
                why: format!("Chasm {}, the same build again", version_text(build)),
            },
        );
    }
    Ok(plan)
}

/// Plan putting back the build the last update replaced.
///
/// # Errors
/// If there is no backup, or as [`install`].
pub fn rollback(esp: &Esp, firmware: &dyn Firmware) -> Result<Plan> {
    let Some(backup) = esp.read(BACKUP)? else {
        return error("there is no earlier build to go back to");
    };
    install(esp, firmware, &backup, false)
}

/// Plan removing Chasm. Its config, themes and logs stay.
///
/// # Errors
/// If nothing else would be left to boot, or the machine can't be read.
pub fn uninstall(esp: &Esp, firmware: &dyn Firmware) -> Result<Plan> {
    let mut plan = Plan::default();
    if let Some(boot) = boot(firmware)? {
        if let Some(number) = find_entry(&boot.options, &esp.partition.guid, LOADER) {
            let rest: Vec<u16> = boot
                .order
                .iter()
                .copied()
                .filter(|n| *n != number)
                .collect();
            let other = boot
                .options
                .iter()
                .any(|(n, o)| rest.contains(n) && o.is_active() && o.file_path().is_some());
            if !other {
                return error(
                    "Chasm is the only boot loader in the firmware's boot order; add another first",
                );
            }
            if rest != boot.order {
                plan.steps.push(Step::SetOrder(rest));
            }
            plan.steps.push(Step::DeleteEntry { number });
        }
    } else {
        plan.notes
            .push("the firmware shows no BootOrder, so its boot entries are left alone".into());
    }
    for name in [BINARY, BACKUP] {
        if esp.read(name)?.is_some() {
            plan.steps.push(Step::Remove { name });
        }
    }
    plan.notes
        .push("Chasm's config, themes and logs stay in EFI/chasm".into());
    Ok(plan)
}

/// Do one step, and check that it took.
///
/// # Errors
/// If it fails. Files are replaced whole: a failed write leaves the old one.
pub fn apply(esp: &Esp, firmware: &mut dyn Firmware, step: &Step) -> Result<()> {
    match step {
        Step::Write { name, bytes, .. } => write_file(&esp.folder(), name, bytes),
        Step::Remove { name } => std::fs::remove_file(esp.folder().join(name))
            .map_err(|e| Error(format!("removing {name}: {e}"))),
        Step::CreateEntry { number, option } => {
            set_variable(firmware, &var_name(*number), &option.encode())
        }
        Step::DeleteEntry { number } => firmware.delete(&var_name(*number)),
        Step::SetOrder(order) => set_variable(firmware, "BootOrder", &encode_order(order)),
    }
}

fn set_variable(firmware: &mut dyn Firmware, name: &str, data: &[u8]) -> Result<()> {
    firmware.set(name, data)?;
    if firmware.get(name, GLOBAL)?.as_deref() != Some(data) {
        return error(format!("the firmware did not keep {name}"));
    }
    Ok(())
}

/// Write to a temporary file, read it back, then rename it into place.
fn write_file(folder: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let temporary = folder.join(format!("{name}.new"));
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if std::fs::read(&temporary)? != bytes {
            return Err(std::io::Error::other("it reads back differently"));
        }
        std::fs::rename(&temporary, folder.join(name))
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        Error(format!("writing {name}: {e}"))
    })
}

/// A GUID's text as the 16 bytes GPT and UEFI store.
pub(crate) fn guid_bytes(text: &str) -> Option<[u8; 16]> {
    let hex: String = text
        .trim_matches(['{', '}'])
        .chars()
        .filter(|c| *c != '-')
        .collect();
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut b = [0; 16];
    for (i, byte) in b.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    // The first three fields are little-endian.
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    Some(b)
}

/// `HD(...)/File(LOADER)`, the short form Windows and efibootmgr write.
fn device_path(partition: &Partition) -> Result<Vec<u8>> {
    let Some(guid) = guid_bytes(&partition.guid) else {
        return error(format!("{:?} is not a partition GUID", partition.guid));
    };
    let mut path = vec![4, 1, 42, 0];
    path.extend(partition.number.to_le_bytes());
    path.extend(partition.start.to_le_bytes());
    path.extend(partition.size.to_le_bytes());
    path.extend(guid);
    path.extend([2, 2]); // GPT, and the signature is a GUID
    let file: Vec<u8> = LOADER
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let length = u16::try_from(file.len() + 4).expect("LOADER is short");
    path.extend([4, 4]);
    path.extend(length.to_le_bytes());
    path.extend(file);
    path.extend([0x7f, 0xff, 4, 0]);
    Ok(path)
}
