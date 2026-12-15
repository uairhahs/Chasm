//! Seam: VM end-to-end, stanzas whose loader is on another partition.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

const GUID: &str = "D0E8FF3D-C4C0-474F-B610-BECAD73FFE44";

fn boot_windows(name: &str, volume_line: &str) -> (Scratch, Vm) {
    let scratch = Scratch::new(name);
    let payload = efi("chasm-payload");
    let config = format!(
        "timeout 1\ndefault_selection Windows\nmenuentry Windows {{\n    {volume_line}\n    loader /EFI/Microsoft/Boot/bootmgfw.efi\n}}\n"
    );
    // The loader exists only on the second disk.
    Esp::new()
        .copy("EFI/Microsoft/Boot/bootmgfw.efi", &payload)
        .data_disk(&scratch, GUID, "Basic data partition", "WINDATA");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", config);
    // Windows starts through the firmware (BootNext and a reset) by default.
    let options = Options {
        allow_reset: true,
        ..Options::default()
    };
    let vm = Vm::boot(&scratch, &esp, options);
    (scratch, vm)
}

fn started(vm: &Vm) -> bool {
    vm.wait_for("chasm-payload started:", Duration::from_secs(30))
        .is_some_and(|l| l.contains(r"\EFI\Microsoft\Boot\bootmgfw.efi"))
}

#[test]
fn laptops_volume_uuid_line_boots_from_that_partition() {
    let (_scratch, vm) = boot_windows("volume-guid", &format!("volume UUID {GUID}"));
    assert!(started(&vm), "{}", vm.serial());
}

#[test]
fn a_filesystem_label_boots_from_that_partition() {
    let (_scratch, vm) = boot_windows("volume-label", "volume WINDATA");
    assert!(started(&vm), "{}", vm.serial());
}

#[test]
fn falls_back_to_its_own_volume_when_the_named_one_lacks_the_loader() {
    // As on the laptop today: the GUID names some partition, but bootmgfw.efi is on
    // the ESP next to the boot manager. RefindPlus boots it; so must chasm.
    let scratch = Scratch::new("volume-fallback");
    let payload = efi("chasm-payload");
    Esp::new().file("README.txt", "no loader here").data_disk(
        &scratch,
        GUID,
        "Basic data partition",
        "WINDATA",
    );
    let config = format!(
        "timeout 1\ndefault_selection Windows\nmenuentry Windows {{\n    volume UUID {GUID}\n    loader /EFI/Microsoft/Boot/bootmgfw.efi\n}}\n"
    );
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", config)
        .copy("EFI/Microsoft/Boot/bootmgfw.efi", &payload);
    let vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(started(&vm), "{}", vm.serial());
}
