//! Seam: reading a UKI's kernel version from its `.uname` PE section.

#![allow(clippy::cast_possible_truncation)] // fake PE images are tiny

use chasm_snapshots::pe;

/// A minimal PE image with the given sections (name, contents).
fn pe_with(sections: &[(&str, &[u8])]) -> Vec<u8> {
    let mut img = vec![0u8; 0x400];
    img[0] = b'M';
    img[1] = b'Z';
    img[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    img[0x80..0x84].copy_from_slice(b"PE\0\0");
    let coff = 0x84;
    img[coff + 2..coff + 4].copy_from_slice(&(sections.len() as u16).to_le_bytes());
    let opt_size: u16 = 0xf0;
    img[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());
    let mut table = coff + 20 + usize::from(opt_size);
    for (name, data) in sections {
        let offset = img.len();
        img.extend_from_slice(data);
        let mut n = [0u8; 8];
        n[..name.len()].copy_from_slice(name.as_bytes());
        img[table..table + 8].copy_from_slice(&n);
        img[table + 8..table + 12].copy_from_slice(&(data.len() as u32).to_le_bytes());
        img[table + 16..table + 20].copy_from_slice(&(data.len() as u32).to_le_bytes());
        img[table + 20..table + 24].copy_from_slice(&(offset as u32).to_le_bytes());
        table += 40;
    }
    img
}

#[test]
fn the_uname_section_gives_the_kernel_version() {
    let img = pe_with(&[
        (".osrel", b"ID=cachyos\n"),
        (".uname", b"6.18.2-2-cachyos\0\0"),
    ]);
    assert_eq!(pe::uname(&img).as_deref(), Some("6.18.2-2-cachyos"));
}

#[test]
fn no_uname_section_or_no_pe_gives_none() {
    assert_eq!(pe::uname(&pe_with(&[(".osrel", b"x")])), None);
    assert_eq!(pe::uname(b"not a PE file"), None);
}
