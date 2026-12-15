//! Starting a loader through the firmware: find (or describe) the firmware
//! boot entry (`Boot####`, an `EFI_LOAD_OPTION`, UEFI spec 3.1.3) for a
//! loader, so chasm can put its number in `BootNext` and reset. The firmware
//! then starts the loader itself, as if chasm had never run, which keeps the
//! TPM measurements (PCRs 4 and 7) and the event log those of a native boot.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::config::MenuEntry;

/// `LOAD_OPTION_ACTIVE`.
const ACTIVE: u32 = 1;

/// One firmware boot entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadOption {
    pub attributes: u32,
    pub description: String,
    /// The `FilePathList`: device path nodes, ending with an end node.
    pub device_path: Vec<u8>,
    pub optional_data: Vec<u8>,
}

impl LoadOption {
    /// An active entry with no optional data.
    #[must_use]
    pub fn new(description: &str, device_path: Vec<u8>) -> Self {
        Self {
            attributes: ACTIVE,
            description: description.into(),
            device_path,
            optional_data: Vec::new(),
        }
    }

    /// Read an entry; `None` when it is truncated or its lengths disagree.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let attributes = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?);
        let path_len = usize::from(u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?));
        let mut units = Vec::new();
        let mut at = 6;
        loop {
            let unit = u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?);
            at += 2;
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        let description = String::from_utf16(&units).ok()?;
        let device_path = bytes.get(at..at + path_len)?.to_vec();
        let optional_data = bytes[at + path_len..].to_vec();
        Some(Self {
            attributes,
            description,
            device_path,
            optional_data,
        })
    }

    /// The bytes to store in a `Boot####` variable.
    ///
    /// # Panics
    /// When the device path is longer than 65535 bytes, which no firmware
    /// device path is.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(self.attributes.to_le_bytes());
        let len = u16::try_from(self.device_path.len()).expect("device path fits in u16");
        b.extend(len.to_le_bytes());
        b.extend(self.description.encode_utf16().flat_map(u16::to_le_bytes));
        b.extend([0, 0]);
        b.extend(&self.device_path);
        b.extend(&self.optional_data);
        b
    }

    /// The GPT partition GUID of the entry's hard-drive node, as text.
    #[must_use]
    pub fn partition_guid(&self) -> Option<String> {
        nodes(&self.device_path).find_map(|(kind, sub, data)| {
            // Media / hard drive; signature type 2 is a GPT GUID.
            (kind == 4 && sub == 1 && data.len() >= 38 && data[37] == 2)
                .then(|| guid_text(&data[20..36]))
        })
    }

    /// Whether the firmware may start the entry (`LOAD_OPTION_ACTIVE`).
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.attributes & ACTIVE != 0
    }

    /// The same entry, marked active.
    #[must_use]
    pub fn activated(&self) -> Self {
        Self {
            attributes: self.attributes | ACTIVE,
            ..self.clone()
        }
    }

    /// The file the entry starts: its file-path nodes joined.
    #[must_use]
    pub fn file_path(&self) -> Option<String> {
        file_path_text(&self.device_path)
    }
}

/// The file a device path names: its file-path nodes (media, subtype 4)
/// joined with `\`, read from the bytes rather than through the firmware's
/// `DevicePathToText`, which OpenDuet (BIOS machines) doesn't provide.
/// `None` when there is no file-path node.
#[must_use]
pub fn file_path_text(device_path: &[u8]) -> Option<String> {
    let mut path = String::new();
    for (_, _, data) in nodes(device_path).filter(|(k, s, _)| *k == 4 && *s == 4) {
        let units: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        let part = String::from_utf16(&units).ok()?;
        if !path.is_empty() && !path.ends_with('\\') && !part.starts_with('\\') {
            path.push('\\');
        }
        path.push_str(&part);
    }
    (!path.is_empty()).then_some(path)
}

/// Device path nodes as (type, subtype, data), up to the end node.
fn nodes(path: &[u8]) -> impl Iterator<Item = (u8, u8, &[u8])> {
    let mut rest = path;
    core::iter::from_fn(move || {
        let kind = *rest.first()?;
        let sub = *rest.get(1)?;
        let len = usize::from(u16::from_le_bytes([*rest.get(2)?, *rest.get(3)?]));
        if kind == 0x7f || len < 4 || len > rest.len() {
            return None;
        }
        let data = &rest[4..len];
        rest = &rest[len..];
        Some((kind, sub, data))
    })
}

/// A GUID's 16 bytes (first three fields little-endian) as lower-case text.
fn guid_text(b: &[u8]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[3],
        b[2],
        b[1],
        b[0],
        b[5],
        b[4],
        b[7],
        b[6],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// `\`-separated, leading `\`, for comparing paths.
fn normal_path(path: &str) -> String {
    let path = path.replace('/', "\\");
    if path.starts_with('\\') {
        path
    } else {
        format!("\\{path}")
    }
}

/// The number of the entry in `options` that starts `loader` from the
/// partition `partition_guid`, ignoring case and slash direction.
#[must_use]
pub fn find_entry(
    options: &[(u16, LoadOption)],
    partition_guid: &str,
    loader: &str,
) -> Option<u16> {
    let loader = normal_path(loader);
    options.iter().find_map(|(number, option)| {
        let same_disk = option
            .partition_guid()
            .is_some_and(|g| g.eq_ignore_ascii_case(partition_guid));
        let same_file = option
            .file_path()
            .is_some_and(|f| normal_path(&f).eq_ignore_ascii_case(&loader));
        (same_disk && same_file).then_some(*number)
    })
}

/// The number of the entry for Chasm itself: one with exactly
/// `device_path`, else (when Chasm's partition has a GPT GUID) one starting
/// `loader` from that partition, as [`find_entry`] matches.
#[must_use]
pub fn find_own(
    options: &[(u16, LoadOption)],
    device_path: &[u8],
    partition_guid: Option<&str>,
    loader: &str,
) -> Option<u16> {
    options
        .iter()
        .find(|(_, o)| o.device_path == device_path)
        .map(|(n, _)| *n)
        .or_else(|| partition_guid.and_then(|g| find_entry(options, g, loader)))
}

/// `BootOrder`'s entry numbers (little-endian `u16`s; a stray odd byte is
/// dropped).
#[must_use]
pub fn parse_order(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect()
}

/// The bytes to store in `BootOrder`.
#[must_use]
pub fn encode_order(order: &[u16]) -> Vec<u8> {
    order.iter().flat_map(|n| n.to_le_bytes()).collect()
}

/// `order` with `number` first and every other entry after it, in the
/// order they had. Nothing is removed but a repeat of `number`.
#[must_use]
pub fn put_first(order: &[u16], number: u16) -> Vec<u16> {
    core::iter::once(number)
        .chain(order.iter().copied().filter(|&n| n != number))
        .collect()
}

/// The lowest entry number not in `used`.
#[must_use]
pub fn free_number(used: &[u16]) -> Option<u16> {
    (0..=u16::MAX).find(|n| !used.contains(n))
}

/// `Boot####` for entry `number`.
#[must_use]
pub fn var_name(number: u16) -> String {
    format!("Boot{number:04X}")
}

/// The entry number of a `Boot####` variable name; `None` for other names.
#[must_use]
pub fn parse_var_name(name: &str) -> Option<u16> {
    let hex = name.strip_prefix("Boot")?;
    (hex.len() == 4 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u16::from_str_radix(hex, 16).ok())
        .flatten()
}

/// RefindPlus's test for a Windows entry: `ostype W`, "Windows" in the
/// title; and, as RefindPlus's loader defaults do, Windows Boot Manager as
/// the loader.
#[must_use]
pub fn is_windows(entry: &MenuEntry) -> bool {
    entry.ostype == Some('W')
        || entry.title.to_ascii_lowercase().contains("windows")
        || entry.loader.as_deref().is_some_and(|l| {
            l.rsplit(['\\', '/'])
                .next()
                .is_some_and(|f| f.eq_ignore_ascii_case("bootmgfw.efi"))
        })
}

/// RefindPlus's test for a Linux entry: `ostype L` or "Linux" in the title.
#[must_use]
pub fn is_linux(entry: &MenuEntry) -> bool {
    entry.ostype == Some('L') || entry.title.to_ascii_lowercase().contains("linux")
}
