//! Seam: SMBIOS bytes in, what `chasm.log` may say about the machine out.
//! Layouts are from the DMTF SMBIOS specification (DSP0134), 5.2 and 7.1-7.3.

use chasm_core::smbios::{Machine, machine, table};

/// A structure of `kind` whose formatted part is `body`, with its strings.
fn structure(kind: u8, body: &[u8], strings: &[&str]) -> Vec<u8> {
    let mut out = vec![kind, u8::try_from(4 + body.len()).unwrap(), 0, 0];
    out.extend(body);
    for s in strings {
        out.extend(s.as_bytes());
        out.push(0);
    }
    if strings.is_empty() {
        out.push(0);
    }
    out.push(0);
    out
}

fn laptop() -> Vec<u8> {
    [
        // Vendor 1, version 2, segment, date 3.
        structure(
            0,
            &[1, 2, 0, 0xE0, 3],
            &["INSYDE Corp.", "V1.12", "03/04/2022"],
        ),
        // Maker 1, product 2, version 3, serial 4, then the UUID.
        structure(
            1,
            &[&[1, 2, 3, 4][..], &[0xAB; 16]].concat(),
            &["Acme", "Swift 5", "V1", "SERIAL-1"],
        ),
        // Maker 1, product 2, version 3, serial 4.
        structure(2, &[1, 2, 3, 4], &["Acme", "Board X ", "1.0", "SERIAL-2"]),
        structure(127, &[], &[]),
    ]
    .concat()
}

#[test]
fn the_firmware_and_the_models_are_read_but_no_serial_numbers() {
    let found = machine(&laptop());
    assert_eq!(
        found,
        Machine {
            bios: vec!["INSYDE Corp.".into(), "V1.12".into(), "03/04/2022".into()],
            system: vec!["Acme".into(), "Swift 5".into()],
            board: vec!["Acme".into(), "Board X".into()],
        }
    );
    let shown = format!("{found:?}");
    assert!(!shown.contains("SERIAL"), "{shown}");
}

#[test]
fn a_table_cut_off_anywhere_is_read_as_far_as_it_goes() {
    let whole = laptop();
    for len in 0..whole.len() {
        let _ = machine(&whole[..len]);
    }
    let first = structure(0, &[1, 9, 0, 0, 0], &["Vendor"]);
    // String 9 doesn't exist and 0 means none.
    assert_eq!(machine(&first).bios, ["Vendor"]);
}

#[test]
fn nothing_after_the_end_marker_is_read() {
    let bytes = [structure(127, &[], &[]), laptop()].concat();
    assert_eq!(machine(&bytes), Machine::default());
}

#[test]
fn both_kinds_of_entry_point_lead_to_the_table() {
    let mut new = b"_SM3_".to_vec();
    new.resize(24, 0);
    new[12..16].copy_from_slice(&0x1234_u32.to_le_bytes());
    new[16..24].copy_from_slice(&0x1_0000_0000_u64.to_le_bytes());
    assert_eq!(table(&new), Some((0x1_0000_0000, 0x1234)));
    let mut old = b"_SM_".to_vec();
    old.resize(31, 0);
    old[22..24].copy_from_slice(&0x500_u16.to_le_bytes());
    old[24..28].copy_from_slice(&0x000F_0000_u32.to_le_bytes());
    assert_eq!(table(&old), Some((0x000F_0000, 0x500)));
    assert_eq!(table(b"_SM3_"), None);
    assert_eq!(table(&[0; 64]), None);
}
