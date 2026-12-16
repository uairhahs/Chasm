//! Seam: the initramfs generator. The `ChasmRootSubvol` variable as
//! efivarfs shows it (4 attribute bytes, then the value) and the kernel
//! command line in; systemd units out.

use chasm_snapshots::generator::{read_variable, units};

/// efivarfs contents: attributes, then data.
fn var(attrs: u32, value: &str) -> Vec<u8> {
    let mut v = attrs.to_le_bytes().to_vec();
    v.extend_from_slice(value.as_bytes());
    v
}

const CMDLINE: &str = "root=UUID=4860-abcd rootflags=subvol=@,compress=zstd rw quiet\n";

#[test]
fn a_volatile_variable_mounts_the_snapshot_under_a_ram_overlay() {
    let u = units(Some(&var(0x6, "@/.snapshots/42/snapshot")), CMDLINE).unwrap();
    let names: Vec<&str> = u.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "run-chasm-lower.mount",
            "run-chasm-rw.mount",
            "chasm-overlay-dirs.service",
            "sysroot.mount"
        ]
    );
    assert!(
        u[2].1
            .contains("ExecStart=/usr/bin/chasm-snapshots mkdirs\n"),
        "{}",
        u[2].1
    );
    let lower = &u[0].1;
    assert!(
        lower.contains("What=/dev/disk/by-uuid/4860-abcd\n"),
        "{lower}"
    );
    assert!(lower.contains("Type=btrfs\n"), "{lower}");
    assert!(
        lower.contains("Options=ro,subvol=@/.snapshots/42/snapshot,compress=zstd\n"),
        "{lower}"
    );
    let root = &u[3].1;
    assert!(root.contains("Type=overlay\n"), "{root}");
    assert!(
        root.contains("Options=lowerdir=/run/chasm/lower,upperdir=/run/chasm/rw/upper,workdir=/run/chasm/rw/work\n"),
        "{root}"
    );
    assert!(
        root.contains("Requires=run-chasm-lower.mount chasm-overlay-dirs.service\n"),
        "{root}"
    );
}

#[test]
fn no_variable_or_a_non_volatile_one_changes_nothing() {
    assert!(units(None, CMDLINE).is_none());
    // Non-volatile (0x1): not set by Chasm on this boot.
    assert!(units(Some(&var(0x7, "@/.snapshots/42/snapshot")), CMDLINE).is_none());
}

#[test]
fn a_subvolume_that_could_smuggle_mount_options_is_refused() {
    for bad in [
        "@/s,user_subvol_rm_allowed",
        "@/s\nWhat=/dev/x",
        "",
        "@/s x",
    ] {
        assert!(units(Some(&var(0x6, bad)), CMDLINE).is_none(), "{bad:?}");
    }
}

#[test]
fn other_root_spellings_name_their_device() {
    let cases = [
        ("root=PARTUUID=ab-01", "/dev/disk/by-partuuid/ab-01"),
        ("root=LABEL=cachy", "/dev/disk/by-label/cachy"),
        ("root=/dev/mapper/root", "/dev/mapper/root"),
    ];
    for (cmdline, device) in cases {
        let u = units(Some(&var(0x6, "@/.snapshots/1/snapshot")), cmdline).unwrap();
        assert!(
            u[0].1.contains(&format!("What={device}\n")),
            "{cmdline}: {}",
            u[0].1
        );
        assert!(
            u[0].1
                .contains("Options=ro,subvol=@/.snapshots/1/snapshot\n"),
            "{}",
            u[0].1
        );
    }
}

#[test]
fn without_a_root_device_nothing_is_generated() {
    assert!(units(Some(&var(0x6, "@/.snapshots/1/snapshot")), "quiet rw").is_none());
}

fn scratch(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("chasm-snapshots-var-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn a_listed_variable_is_read_from_its_file() {
    let dir = scratch("listed");
    let path = dir.join("ChasmRootSubvol-x");
    std::fs::write(&path, var(0x6, "@snapshots/18/snapshot")).unwrap();
    assert_eq!(
        read_variable(&path),
        Some(var(0x6, "@snapshots/18/snapshot"))
    );
}

/// Some firmware hides variables from efivarfs's listing, so the file is
/// missing; the variable is then read through a descriptor opened
/// read-write, which asks the firmware by name. A variable that is really
/// missing still reads as none.
#[test]
fn a_missing_variable_reads_as_none() {
    let dir = scratch("missing");
    assert_eq!(read_variable(&dir.join("ChasmRootSubvol-x")), None);
}
