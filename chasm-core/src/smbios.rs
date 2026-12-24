//! The machine's makers and models, from the SMBIOS tables its firmware
//! leaves in memory (DMTF DSP0134), for `chasm.log`. The tables hold serial
//! numbers and a UUID too; those are never read, so a log can be shared.

use alloc::string::String;
use alloc::vec::Vec;

/// What to say about a machine: the strings its firmware filled in.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Machine {
    /// Firmware vendor, version and release date.
    pub bios: Vec<String>,
    /// Maker and product.
    pub system: Vec<String>,
    /// The mainboard's maker and product.
    pub board: Vec<String>,
}

/// Where the tables are and how many bytes they take at most, from an entry
/// point of either kind (`_SM3_` or `_SM_`).
#[must_use]
pub fn table(entry: &[u8]) -> Option<(u64, usize)> {
    if entry.starts_with(b"_SM3_") {
        let len = u32::from_le_bytes(entry.get(12..16)?.try_into().ok()?);
        let at = u64::from_le_bytes(entry.get(16..24)?.try_into().ok()?);
        return Some((at, usize::try_from(len).ok()?));
    }
    if entry.starts_with(b"_SM_") {
        let len = u16::from_le_bytes(entry.get(22..24)?.try_into().ok()?);
        let at = u32::from_le_bytes(entry.get(24..28)?.try_into().ok()?);
        return Some((at.into(), len.into()));
    }
    None
}

/// Read the tables, as far as they make sense.
#[must_use]
pub fn machine(mut tables: &[u8]) -> Machine {
    const END: u8 = 127;
    let mut found = Machine::default();
    // Kind, length of the formatted part, handle; then the rest of that
    // part and the strings it numbers, which an empty string ends.
    while let [kind, len, _, _, ..] = *tables {
        let len = usize::from(len);
        if kind == END || len < 4 {
            break;
        }
        let Some((formatted, rest)) = tables.split_at_checked(len) else {
            break;
        };
        let Some(end) = rest.windows(2).position(|w| w == [0, 0]) else {
            break;
        };
        let strings = |places: &[usize]| -> Vec<String> {
            places
                .iter()
                .filter_map(|&at| {
                    let number = usize::from(*formatted.get(at)?).checked_sub(1)?;
                    text(rest[..end].split(|&b| b == 0).nth(number)?)
                })
                .collect()
        };
        match kind {
            0 if found.bios.is_empty() => found.bios = strings(&[4, 5, 8]),
            1 if found.system.is_empty() => found.system = strings(&[4, 5]),
            2 if found.board.is_empty() => found.board = strings(&[4, 5]),
            _ => {}
        }
        tables = &rest[end + 2..];
    }
    found
}

/// A string fit for a line of the log; `None` when nothing is left.
fn text(bytes: &[u8]) -> Option<String> {
    let text: String = bytes
        .iter()
        .filter(|b| b.is_ascii_graphic() || **b == b' ')
        .take(64)
        .map(|&b| char::from(b))
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.into())
}
