//! Seam: VM end-to-end, a real file system driver from `drivers_x64`:
//! rEFInd's for ext4, which the VM's firmware can't read.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, ext4_disk, ext4_driver};

const CONFIG: &str = "\
scanfor manual
timeout 1
default_selection Linux
menuentry Local {
    loader /EFI/payload/a.efi
}
menuentry Linux {
    volume linuxdisk
    loader /boot/vmlinuz.efi
}
";

#[test]
fn starts_an_entry_from_an_ext4_disk() {
    let scratch = Scratch::new("ext4-entry");
    let payload = efi("chasm-payload");
    ext4_disk(&scratch, "linuxdisk", "boot/vmlinuz.efi", &payload);
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", CONFIG)
        .copy("EFI/BOOT/drivers_x64/ext4_x64.efi", &ext4_driver())
        .copy("EFI/payload/a.efi", &payload);
    let vm = Vm::boot(&scratch, &esp, Options::default());
    let line = vm.wait_for("chasm-payload started:", Duration::from_secs(30));
    assert!(
        line.is_some_and(|l| l.contains(r"\boot\vmlinuz.efi")),
        "{}",
        vm.serial()
    );
}
