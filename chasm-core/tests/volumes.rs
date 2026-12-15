//! Seam: choosing the volume for a stanza's `volume` line. Rules from
//! RefindPlus's `VolumeMatchesDescription` (Main/lib.c): a GUID matches the
//! partition's unique GUID, anything else a filesystem, volume or partition
//! name, ignoring case.

use chasm_core::volumes::{Volume, pick_volume};

fn vol(guid: Option<&str>, fs: Option<&str>, part: Option<&str>) -> Volume {
    Volume {
        part_guid: guid.map(str::to_owned),
        fs_label: fs.map(str::to_owned),
        part_name: part.map(str::to_owned),
    }
}

fn disks() -> Vec<Volume> {
    vec![
        vol(
            Some("11111111-2222-3333-4444-555555555555"),
            Some("ESP"),
            Some("EFI system partition"),
        ),
        vol(
            Some("D0E8FF3D-C4C0-474F-B610-BECAD73FFE44"),
            Some("WINDATA"),
            Some("Basic data partition"),
        ),
    ]
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn a_guid_matches_the_partition_guid_ignoring_case() {
    assert_eq!(
        pick_volume(&words("d0e8ff3d-c4c0-474f-b610-becad73ffe44"), &disks()),
        Some(1)
    );
}

#[test]
fn laptops_volume_uuid_line_finds_the_guid_after_the_word_uuid() {
    // RefindPlus only reads "UUID" here, matches nothing and falls back to its
    // own volume; chasm tries each word.
    assert_eq!(
        pick_volume(
            &words("UUID D0E8FF3D-C4C0-474F-B610-BECAD73FFE44"),
            &disks()
        ),
        Some(1)
    );
}

#[test]
fn a_name_matches_the_filesystem_label_or_partition_name() {
    assert_eq!(pick_volume(&words("windata"), &disks()), Some(1));
    assert_eq!(
        pick_volume(&["EFI system partition".to_owned()], &disks()),
        Some(0)
    );
}

#[test]
fn a_guid_never_matches_a_name() {
    let named = vec![vol(
        None,
        Some("D0E8FF3D-C4C0-474F-B610-BECAD73FFE44"),
        None,
    )];
    assert_eq!(
        pick_volume(&words("D0E8FF3D-C4C0-474F-B610-BECAD73FFE44"), &named),
        None
    );
}

#[test]
fn nothing_matching_or_no_volume_line_gives_none() {
    assert_eq!(pick_volume(&words("NOPE"), &disks()), None);
    assert_eq!(pick_volume(&[], &disks()), None);
}
