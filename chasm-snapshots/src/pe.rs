//! The kernel version a unified kernel image carries in its `.uname`
//! section (written by ukify).

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)).ok()
}

/// The `.uname` section's text, without trailing NULs.
#[must_use]
pub fn uname(img: &[u8]) -> Option<String> {
    if img.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(img, 0x3c)?;
    if img.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let coff = pe + 4;
    let count = usize::from(u16_at(img, coff + 2)?);
    let table = coff + 20 + usize::from(u16_at(img, coff + 16)?);
    (0..count).find_map(|i| {
        let s = table + i * 40;
        if img.get(s..s + 8)? != b".uname\0\0" {
            return None;
        }
        let size = u32_at(img, s + 16)?.min(u32_at(img, s + 8)?.max(1));
        let start = u32_at(img, s + 20)?;
        let text = img.get(start..start + size)?;
        let text = String::from_utf8_lossy(text);
        Some(text.trim_end_matches('\0').trim().to_owned())
    })
}
