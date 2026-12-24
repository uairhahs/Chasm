//! Seam: VM end-to-end, on machines that differ in their disks, firmware,
//! memory and screen. Each one has to find a loader by scanning, draw its
//! menu and start the default entry.

use std::time::{Duration, Instant};

use chasm_vm::{Bus, Esp, Firmware, Options, Scratch, Vm, efi};

const BG: [u8; 3] = [21, 18, 23];

fn boots(name: &str, options: Options) {
    let scratch = Scratch::new(&format!("hardware-{name}"));
    let payload = efi("chasm-payload");
    let mut esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            "timeout 4\nscreen_rgb 21 18 23\nscanfor internal,external\ndefault_selection grubx64.efi\n",
        )
        .copy("EFI/fedora/grubx64.efi", &payload)
        .copy("EFI/other/other.efi", &payload);
    if options.big_sectors {
        esp = esp.big_sectors();
    }
    let mut vm = Vm::boot(&scratch, &esp, options);
    let menu = vm.wait_for("chasm: menu", Duration::from_secs(30));
    assert!(
        menu.as_deref().is_some_and(|l| l.contains("(2 entries")),
        "{}",
        vm.serial()
    );
    let start = Instant::now();
    let mut drawn = false;
    while !drawn && start.elapsed() < Duration::from_secs(3) {
        drawn = vm
            .screenshot(&scratch)
            .is_some_and(|s| s.pixel(2, 2) == BG && s.pixel(s.width - 3, s.height - 3) == BG);
    }
    assert!(drawn, "the menu is not on the screen:\n{}", vm.serial());
    let line = vm.wait_for("chasm-payload started:", Duration::from_secs(20));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\fedora\grubx64.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn an_nvme_disk() {
    boots(
        "nvme",
        Options {
            bus: Bus::Nvme,
            ..Options::default()
        },
    );
}

#[test]
fn a_sata_disk() {
    boots(
        "sata",
        Options {
            bus: Bus::Sata,
            ..Options::default()
        },
    );
}

#[test]
fn a_usb_disk() {
    boots(
        "usb",
        Options {
            bus: Bus::Usb,
            ..Options::default()
        },
    );
}

#[test]
fn an_nvme_disk_with_4k_sectors() {
    boots(
        "nvme-4k",
        Options {
            bus: Bus::Nvme,
            big_sectors: true,
            ..Options::default()
        },
    );
}

#[test]
fn firmware_from_2022() {
    boots(
        "old",
        Options {
            firmware: Firmware::Old,
            bus: Bus::Nvme,
            ..Options::default()
        },
    );
}

#[test]
fn current_firmware() {
    boots(
        "new",
        Options {
            firmware: Firmware::New,
            bus: Bus::Nvme,
            ..Options::default()
        },
    );
}

#[test]
fn little_memory_and_a_big_screen() {
    boots(
        "memory",
        Options {
            memory: 192,
            resolution: Some((3840, 2160)),
            ..Options::default()
        },
    );
}

#[test]
fn a_small_laptop_screen() {
    boots(
        "1366x768",
        Options {
            resolution: Some((1366, 768)),
            ..Options::default()
        },
    );
}

#[test]
fn a_portrait_tablet_screen() {
    boots(
        "portrait",
        Options {
            resolution: Some((1200, 1920)),
            ..Options::default()
        },
    );
}

#[test]
fn a_640x480_screen() {
    boots(
        "640x480",
        Options {
            resolution: Some((640, 480)),
            ..Options::default()
        },
    );
}
