//! Seam: VM end-to-end, loaders found by scanning disks (`scanfor`).

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

const GUID: &str = "5B0C1E2A-3D4F-4A6B-8C7D-9E0F1A2B3C4D";

/// A data disk with `EFI/ubuntu/grubx64.efi` (the test payload), and an ESP
/// with Chasm and `config`.
fn boot(name: &str, config: &str) -> (Scratch, Vm) {
    let scratch = Scratch::new(name);
    Esp::new()
        .copy("EFI/ubuntu/grubx64.efi", &efi("chasm-payload"))
        .data_disk(&scratch, GUID, "Basic data partition", "LINUXDATA");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", config.to_owned());
    let vm = Vm::boot(&scratch, &esp, Options::default());
    (scratch, vm)
}

fn menu(vm: &Vm) -> String {
    vm.wait_for("chasm: menu", Duration::from_secs(30))
        .unwrap_or_else(|| panic!("no menu: {}", vm.serial()))
}

#[test]
fn a_loader_on_another_disk_is_found_and_boots() {
    let (_s, vm) = boot("scan-found", "timeout 1\n");
    assert!(menu(&vm).contains("(1 entries"), "{}", vm.serial());
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(30));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\ubuntu\grubx64.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn scanfor_manual_shows_only_the_stanzas() {
    let config = "timeout 1\nscanfor manual\nmenuentry Shell {\n    loader /EFI/none.efi\n}\n";
    let (_s, vm) = boot("scan-manual", config);
    assert!(menu(&vm).contains("(1 entries"), "{}", vm.serial());
}

#[test]
fn scanfor_order_puts_manual_entries_first_when_asked() {
    let config =
        "timeout 1\nscanfor manual,internal\nmenuentry First {\n    loader /EFI/none.efi\n}\n";
    let (_s, vm) = boot("scan-order", config);
    assert!(menu(&vm).contains("(2 entries"), "{}", vm.serial());
    // The manual entry is the default (first) and has no loader file, so
    // nothing starts; the scanned one is second.
    let log = vm.wait_for("chasm-payload started:", Duration::from_secs(5));
    assert!(log.is_none(), "{}", vm.serial());
}

#[test]
fn dont_scan_volumes_skips_a_volume_by_label() {
    let (_s, vm) = boot(
        "scan-dont-volume",
        "timeout 1\ndont_scan_volumes LINUXDATA\n",
    );
    assert!(menu(&vm).contains("(0 entries"), "{}", vm.serial());
}

#[test]
fn dont_scan_dirs_skips_a_directory() {
    let (_s, vm) = boot("scan-dont-dir", "timeout 1\ndont_scan_dirs EFI/ubuntu\n");
    assert!(menu(&vm).contains("(0 entries"), "{}", vm.serial());
}

#[test]
fn a_kernel_in_boot_starts_with_its_initrd_and_refind_linux_conf_options() {
    let scratch = Scratch::new("scan-kernel");
    Esp::new()
        .copy("boot/vmlinuz-6.2.0", &efi("chasm-payload"))
        .file("boot/initrd.img-6.2.0", "initrd")
        .file(
            "boot/refind_linux.conf",
            "\"Standard\" \"root=PARTUUID=abc rw\"\n\"Single\" \"root=PARTUUID=abc single\"\n",
        )
        .file("etc/os-release", "ID=debian\n")
        .data_disk(&scratch, GUID, "Linux filesystem", "ROOT");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", "timeout 1\n");
    let vm = Vm::boot(&scratch, &esp, Options::default());
    let line = vm.wait_for("chasm-payload options:", Duration::from_secs(60));
    assert_eq!(
        line.as_deref(),
        Some(r"chasm-payload options: [root=PARTUUID=abc rw initrd=\boot\initrd.img-6.2.0]"),
        "{}",
        vm.serial()
    );
}

#[test]
fn a_nixos_style_esp_boots_its_newest_generation() {
    let scratch = Scratch::new("scan-bls");
    let entry = |generation: u32| {
        format!(
            "title NixOS\nversion Generation {generation}\nlinux /EFI/nixos/kernel-{generation}.efi\ninitrd /EFI/nixos/initrd-{generation}.efi\noptions init=/nix/store/s{generation}/init\nsort-key nixos\n"
        )
    };
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", "timeout 1\n")
        .file("loader/entries/nixos-generation-9.conf", entry(9))
        .file("loader/entries/nixos-generation-10.conf", entry(10))
        .copy("EFI/nixos/kernel-9.efi", &efi("chasm-payload"))
        .copy("EFI/nixos/kernel-10.efi", &efi("chasm-payload"))
        .file("EFI/nixos/initrd-9.efi", "initrd")
        .file("EFI/nixos/initrd-10.efi", "initrd");
    let vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(menu(&vm).contains("(1 entries"), "{}", vm.serial());
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(30));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\nixos\kernel-10.efi")),
        "{}",
        vm.serial()
    );
    let options = vm.wait_for("chasm-payload options:", Duration::from_secs(10));
    assert_eq!(
        options.as_deref(),
        Some(r"chasm-payload options: [init=/nix/store/s10/init initrd=\EFI\nixos\initrd-10.efi]"),
        "{}",
        vm.serial()
    );
}

/// One controller can hold up the whole start, as one desktop's did for 2 s:
/// the log says which.
#[test]
fn the_log_says_how_long_each_controller_took() {
    let (scratch, mut vm) = boot("scan-timings", "timeout 1\n");
    vm.wait_exit(Duration::from_secs(40));
    let log = chasm_vm::read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    // q35 has a SATA controller, and the harness adds a USB one.
    for part in [
        "note: scan: SATA controller took ",
        "note: scan: USB controller took ",
        "note: scan: SATA ports ",
        "note: scan: controllers ",
    ] {
        assert!(log.contains(part), "no {part:?}: {log}");
    }
    eprintln!("{log}");
}

/// NixOS keeps its initrds on Chasm's own partition as `.efi` files. Only
/// the start of a file says whether it is a program: reading all of them
/// took 2 s on one desktop.
#[test]
fn big_files_that_are_no_programs_are_not_read_whole() {
    let scratch = Scratch::new("scan-big-file");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", "timeout 1\n")
        .copy("EFI/ubuntu/grubx64.efi", &efi("chasm-payload"))
        .file("EFI/nixos/initrd.efi", vec![0x55; 8 << 20]);
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    vm.wait_exit(Duration::from_secs(40));
    let log = chasm_vm::read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    let kib: u64 = log
        .split(" KiB read)")
        .next()
        .and_then(|before| before.rsplit('(').next())
        .and_then(|kib| kib.parse().ok())
        .unwrap_or_else(|| panic!("the log doesn't say how much was read: {log}"));
    assert!(kib < 1024, "{kib} KiB read: {log}");
}
