//! Seam: planning. What snapper and the ESP hold in; what to copy, write
//! and remove out. No file system involved.

use chasm_snapshots::info;
use chasm_snapshots::plan::{Plan, Settings, Snapshot, plan};

fn settings() -> Settings {
    Settings {
        title: "CachyOS".into(),
        sort_key: "cachyos".into(),
        config: "root".into(),
    }
}

fn snap(num: u32, kvers: &[&str]) -> Snapshot {
    Snapshot {
        num,
        date: format!("2026-12-{num:02} 10:00:00"),
        description: format!("snap {num}"),
        subvol: format!("@/.snapshots/{num}/snapshot"),
        kvers: kvers.iter().map(|k| (*k).to_owned()).collect(),
    }
}

fn ukis(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(p, k)| ((*p).to_owned(), (*k).to_owned()))
        .collect()
}

#[test]
fn a_snapshot_with_an_installed_kernel_gets_a_kept_copy_and_an_entry() {
    let p = plan(
        &settings(),
        &[snap(12, &["6.18.2-2-cachyos"])],
        &ukis(&[("EFI/Linux/cachyos.efi", "6.18.2-2-cachyos")]),
        &[],
        &[],
    );
    assert_eq!(
        p.copy,
        [(
            "EFI/Linux/cachyos.efi".to_owned(),
            "6.18.2-2-cachyos".to_owned()
        )]
    );
    assert_eq!(p.remove_kept, [] as [String; 0]);
    assert_eq!(p.entries.len(), 1);
    let (name, text) = &p.entries[0];
    assert_eq!(name, "chasm-snapshot-root-12.conf");
    assert_eq!(
        text,
        "title CachyOS\n\
         version Snapshot 12, 2026-12-12 10:00, snap 12\n\
         sort-key cachyos\n\
         efi /EFI/Linux/chasm-kept/6.18.2-2-cachyos.efi\n\
         chasm-root-subvol @/.snapshots/12/snapshot\n"
    );
}

#[test]
fn an_already_kept_kernel_is_not_copied_again_and_unneeded_ones_go() {
    let p = plan(
        &settings(),
        &[snap(12, &["6.18.1-1-cachyos"])],
        &ukis(&[("EFI/Linux/cachyos.efi", "6.18.2-2-cachyos")]),
        &["6.18.1-1-cachyos".to_owned(), "6.17.9-1-cachyos".to_owned()],
        &[],
    );
    assert_eq!(p.copy, [] as [(String, String); 0]);
    assert_eq!(p.remove_kept, ["6.17.9-1-cachyos"]);
    assert_eq!(p.entries.len(), 1);
}

#[test]
fn a_snapshot_whose_kernel_is_nowhere_gets_no_entry() {
    let p = plan(
        &settings(),
        &[snap(3, &["6.10.0-1-cachyos"])],
        &ukis(&[("EFI/Linux/cachyos.efi", "6.18.2-2-cachyos")]),
        &[],
        &[],
    );
    assert_eq!(
        p,
        Plan {
            skipped: vec![3],
            ..Plan::default()
        }
    );
}

#[test]
fn the_newest_kernel_with_a_uki_is_used_when_a_snapshot_has_several() {
    let p = plan(
        &settings(),
        &[snap(
            5,
            &[
                "6.18.2-2-cachyos",
                "6.12.60-1-cachyos-lts",
                "6.19.0-1-cachyos",
            ],
        )],
        &ukis(&[
            ("EFI/Linux/cachyos.efi", "6.18.2-2-cachyos"),
            ("EFI/Linux/lts.efi", "6.12.60-1-cachyos-lts"),
        ]),
        &[],
        &[],
    );
    assert_eq!(
        p.copy,
        [(
            "EFI/Linux/cachyos.efi".to_owned(),
            "6.18.2-2-cachyos".to_owned()
        )]
    );
}

#[test]
fn entries_of_deleted_snapshots_are_removed_and_other_configs_left_alone() {
    let p = plan(
        &settings(),
        &[snap(12, &["6.18.2-2-cachyos"])],
        &ukis(&[("EFI/Linux/cachyos.efi", "6.18.2-2-cachyos")]),
        &[],
        &[
            "chasm-snapshot-root-11.conf".to_owned(),
            "chasm-snapshot-root-12.conf".to_owned(),
            "chasm-snapshot-home-4.conf".to_owned(),
            "nixos-generation-3.conf".to_owned(),
        ],
    );
    assert_eq!(p.remove_entries, ["chasm-snapshot-root-11.conf"]);
}

#[test]
fn snappers_info_xml_is_read() {
    let xml = "<?xml version=\"1.0\"?>\n<snapshot>\n  <type>pre</type>\n  <num>42</num>\n  <date>2026-12-15 10:02:03</date>\n  <description>pacman -Syu</description>\n  <cleanup>number</cleanup>\n</snapshot>\n";
    let i = info::parse(xml).unwrap();
    assert_eq!(
        (i.num, i.date.as_str(), i.description.as_str()),
        (42, "2026-12-15 10:02:03", "pacman -Syu")
    );
    let i =
        info::parse("<snapshot><num>7</num><date>2026-01-01 00:00:00</date></snapshot>").unwrap();
    assert_eq!(i.description, "");
    assert!(info::parse("<snapshot></snapshot>").is_none());
}

#[test]
fn xml_entities_in_descriptions_are_decoded_and_newlines_dropped() {
    let i = info::parse("<snapshot><num>1</num><date>d</date><description>a &amp; b &lt;c&gt;\nd</description></snapshot>").unwrap();
    assert_eq!(i.description, "a & b <c> d");
}
