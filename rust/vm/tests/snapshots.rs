//! Booting btrfs snapshots (`rust/SNAPSHOTS.md`): a menuentry's
//! `snapshots` lists the snapshot entries in its submenu; starting one
//! hands the subvolume over in a volatile variable, measured into PCR 12.

use std::fmt::Write as _;
use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

const CONFIG: &str = "scanfor manual\ntimeout 20\n\
menuentry \"CachyOS\" {\n    loader /EFI/Linux/cachyos.efi\n    snapshots cachyos\n}\n";

fn esp() -> Esp {
    let snapshot = |n: u32| {
        format!(
            "title CachyOS\nversion Snapshot {n}\nsort-key cachyos\nefi /EFI/Linux/chasm-kept/k{n}.efi\nchasm-root-subvol @/.snapshots/{n}/snapshot\n"
        )
    };
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", CONFIG)
        .copy("EFI/Linux/cachyos.efi", &efi("chasm-payload"))
        .copy("EFI/Linux/chasm-kept/k41.efi", &efi("chasm-payload"))
        .copy("EFI/Linux/chasm-kept/k42.efi", &efi("chasm-payload"))
        .file("loader/entries/chasm-snapshot-root-41.conf", snapshot(41))
        .file("loader/entries/chasm-snapshot-root-42.conf", snapshot(42))
}

fn boot_with(name: &str, keys: &[&str], tpm: bool) -> Vm {
    let scratch = Scratch::new(name);
    let mut vm = Vm::boot(
        &scratch,
        &esp(),
        Options {
            tpm,
            ..Options::default()
        },
    );
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(60))
            .is_some(),
        "{}",
        vm.serial()
    );
    for key in keys {
        vm.key(key);
        std::thread::sleep(Duration::from_millis(150));
    }
    vm
}

#[test]
fn a_snapshot_from_the_submenu_starts_its_kernel_with_the_subvolume_handed_over() {
    // Submenu rows: the entry itself, then snapshots newest first.
    let vm = boot_with("snap-start", &["tab", "down", "ret"], true);
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(10));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\Linux\chasm-kept\k42.efi")),
        "{}",
        vm.serial()
    );
    let handed = vm.wait_for("chasm-payload ChasmRootSubvol:", Duration::from_secs(5));
    assert_eq!(
        handed.as_deref().map(str::trim),
        Some("chasm-payload ChasmRootSubvol: @/.snapshots/42/snapshot volatile=true")
    );
    // The measurement: an EV_IPL (0xd) event in PCR 12 holding the value.
    let hex = b"ChasmRootSubvol=@/.snapshots/42/snapshot"
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
    let event = vm.wait_for("chasm-payload event: pcr 12", Duration::from_secs(10));
    assert!(
        event
            .as_deref()
            .is_some_and(|l| l.contains("type 0xd") && l.contains(&hex[..80])),
        "{}",
        vm.serial()
    );
}

#[test]
fn the_entry_itself_starts_with_no_subvolume_handed_over() {
    let vm = boot_with("snap-main", &["ret"], false);
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(10));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\Linux\cachyos.efi")),
        "{}",
        vm.serial()
    );
    let handed = vm.wait_for("chasm-payload ChasmRootSubvol:", Duration::from_secs(5));
    assert_eq!(
        handed.as_deref().map(str::trim),
        Some("chasm-payload ChasmRootSubvol: none")
    );
}
