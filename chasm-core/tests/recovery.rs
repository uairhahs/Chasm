//! Seam: what Chasm makes of the marker the last start left.

use chasm_core::recovery::{BadDrivers, Display, DriverFile, Drivers, Start, plan};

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

const ALL: Display = Display {
    graphics: true,
    set_mode: true,
    theme: true,
    pointers: true,
};
/// The screen as the firmware left it, with Chasm's own look and only keys.
const SIMPLE: Display = Display {
    graphics: true,
    set_mode: false,
    theme: false,
    pointers: false,
};
const TEXT: Display = Display {
    graphics: false,
    ..SIMPLE
};

fn left_out(marker: &str) -> (Drivers, Display) {
    let plan = plan(Some(marker.as_bytes()));
    assert_eq!(plan.start, Start::Safe);
    (plan.drivers, plan.display)
}

#[test]
fn a_safe_start_leaves_out_only_what_the_last_one_stopped_in() {
    let driver = Drivers::Except("ext4 x64.efi".into());
    assert_eq!(left_out("1 driver ext4 x64.efi"), (driver, ALL));
    for stage in ["1 screen", "1 menu"] {
        assert_eq!(left_out(stage), (Drivers::All, SIMPLE), "{stage}");
    }
    // The screen itself worked: Chasm's own look, or no pointer, will do.
    let plain = Display {
        theme: false,
        ..ALL
    };
    assert_eq!(left_out("1 theme"), (Drivers::All, plain));
    let keys_only = Display {
        pointers: false,
        ..ALL
    };
    assert_eq!(left_out("1 pointers"), (Drivers::All, keys_only));
    // Reading a disk goes through whichever driver has it.
    assert_eq!(left_out("1 scan"), (Drivers::None, ALL));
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
        assert_eq!(left_out(stage), (Drivers::None, SIMPLE), "{stage}");
    }
}

#[test]
fn a_normal_start_leaves_out_nothing() {
    for marker in [None, Some(&b"0 files"[..])] {
        let plan = plan(marker);
        assert_eq!((plan.drivers, plan.display), (Drivers::All, ALL));
    }
}

fn file(name: &str, size: u64) -> DriverFile {
    DriverFile {
        name: name.into(),
        size,
        modified: 7,
    }
}

#[test]
fn a_driver_is_bad_after_two_strikes_in_a_row() {
    let mut bad = BadDrivers::parse("");
    let ext4 = file("ext4 x64.efi", 10);
    bad.strike(&ext4);
    assert!(!bad.contains(&ext4));
    // Kept from one start to the next.
    let mut bad = BadDrivers::parse(&bad.encode());
    bad.strike(&ext4);
    let mut bad = BadDrivers::parse(&bad.encode());
    assert!(bad.contains(&ext4));
    assert!(!bad.contains(&file("btrfs.efi", 10)));
    // Another file by that name starts afresh.
    assert!(!bad.contains(&file("ext4 x64.efi", 11)));
    bad.strike(&file("ext4 x64.efi", 11));
    assert!(!bad.contains(&file("ext4 x64.efi", 11)));
}

#[test]
fn a_driver_that_loads_loses_its_strike() {
    let mut bad = BadDrivers::parse("");
    let ext4 = file("ext4.efi", 10);
    bad.strike(&ext4);
    assert!(bad.clear(&ext4));
    assert!(!bad.clear(&ext4), "nothing left to clear");
    bad.strike(&ext4);
    assert!(!bad.contains(&ext4));
}

#[test]
fn a_damaged_record_of_bad_drivers_is_ignored() {
    let bad = BadDrivers::parse("x\n2 a b c.efi\n\n2 10\n2 10 7 good.efi\n");
    assert!(bad.contains(&file("good.efi", 10)));
    assert_eq!(bad.encode(), "2 10 7 good.efi\n");
}

/// Text is for a screen that stopped Chasm twice: the second time with as
/// little as a graphical menu needs.
#[test]
fn a_screen_that_stops_the_safe_start_too_gets_text_then_the_firmware() {
    for stage in ["2 screen", "2 menu"] {
        let plan = plan(Some(stage.as_bytes()));
        assert_eq!(plan.start, Start::Safe, "{stage}");
        assert_eq!((plan.attempt, plan.display), (3, TEXT), "{stage}");
    }
    assert_eq!(plan(Some(b"3 menu")).start, Start::HandBack);
    assert_eq!(plan(Some(b"1 screen")).attempt, 2);
    assert_eq!(plan(None).attempt, 1);
    assert_eq!(plan(Some(b"3 menu")).attempt, 0);
}
