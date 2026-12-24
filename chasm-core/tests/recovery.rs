//! Seam: what Chasm makes of the marker the last start left.

use chasm_core::recovery::{Drivers, Start, plan};

#[test]
fn a_start_after_one_that_finished_is_normal() {
    let plan = plan(None);
    assert_eq!(plan.start, Start::Normal);
    assert_eq!(plan.note, None);
}

#[test]
fn failures_in_a_row_go_from_safe_to_the_firmware_and_back_to_normal() {
    assert_eq!(plan(Some(b"1 drivers")).start, Start::Safe);
    assert_eq!(plan(Some(b"2 files")).start, Start::HandBack);
    assert_eq!(plan(Some(b"0 files")).start, Start::Normal);
}

#[test]
fn the_note_names_the_stage() {
    for marker in [
        "0 loader interface",
        "1 loader interface",
        "2 loader interface",
    ] {
        let note = plan(Some(marker.as_bytes())).note.unwrap();
        assert!(note.contains("\"loader interface\""), "{note}");
    }
}

/// Firmware can hand back anything; it must never keep Chasm from starting.
#[test]
fn a_marker_that_makes_no_sense_is_ignored() {
    for marker in [&b""[..], b"1", b"9 menu", b"x", b" ", &[0xff, 0xfe, 0x20]] {
        assert_eq!(plan(Some(marker)).start, Start::Normal, "{marker:?}");
        assert_eq!(plan(Some(marker)).note, None, "{marker:?}");
    }
}

fn left_out(marker: &str) -> (Drivers, bool) {
    let plan = plan(Some(marker.as_bytes()));
    assert_eq!(plan.start, Start::Safe);
    (plan.drivers, plan.graphics)
}

#[test]
fn a_safe_start_leaves_out_only_what_the_last_one_stopped_in() {
    let driver = Drivers::Except("ext4 x64.efi".into());
    assert_eq!(left_out("1 driver ext4 x64.efi"), (driver, true));
    for stage in ["1 screen", "1 theme", "1 pointers", "1 menu"] {
        assert_eq!(left_out(stage), (Drivers::All, false), "{stage}");
    }
    // Reading a disk goes through whichever driver has it.
    assert_eq!(left_out("1 scan"), (Drivers::None, true));
}

#[test]
fn a_safe_start_leaves_out_everything_when_the_cause_is_unknown() {
    for stage in [
        "1 files",
        "1 disks",
        "1 loader interface",
        "1 ",
        "1 new stage",
    ] {
        assert_eq!(left_out(stage), (Drivers::None, false), "{stage}");
    }
}

#[test]
fn a_normal_start_leaves_out_nothing() {
    for marker in [None, Some(&b"0 files"[..])] {
        let plan = plan(marker);
        assert_eq!((plan.drivers, plan.graphics), (Drivers::All, true));
    }
}
