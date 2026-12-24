//! Seam: VM end-to-end. The image people try Chasm with (`.#usb-image`),
//! on a USB stick in a computer with an OS on its own disk.

use std::time::Duration;

use chasm_vm::{Bus, Esp, Options, Scratch, Vm, efi, flake_package};

#[test]
fn the_usb_image_lists_the_computers_os_and_waits() {
    let scratch = Scratch::new("usb-image");
    Esp::new()
        .copy("EFI/fedora/grubx64.efi", &efi("chasm-payload"))
        .data_disk(
            &scratch,
            "0F0E0D0C-0B0A-4908-8706-050403020100",
            "EFI system partition",
            "COMPUTER",
        );
    let image = flake_package(".#usb-image").join("chasm-usb.img");
    let mut vm = Vm::boot(
        &scratch,
        &Esp::disk_image(&image),
        Options {
            bus: Bus::Usb,
            ..Options::default()
        },
    );
    let menu = vm.wait_for("chasm: menu", Duration::from_secs(30));
    assert!(
        menu.is_some_and(|l| l.contains("(1 entries, 4 tools")),
        "{}",
        vm.serial()
    );
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(8));
    assert!(started.is_none(), "it didn't wait: {}", vm.serial());
    vm.key("ret");
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(20));
    assert!(started.is_some(), "{}", vm.serial());
}
