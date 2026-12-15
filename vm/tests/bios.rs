//! Seam: VM end-to-end on a machine with only a legacy BIOS (QEMU's
//! SeaBIOS, as on a VPS). Chasm's stage 1 in the MBR loads stage 2,
//! OpenDuet's UEFI environment, from the BIOS boot partition; OpenDuet
//! reads the ESP (FAT16 here) and starts Chasm as `\EFI\OC\OpenCore.efi`.
//!
//! OpenDuet has no serial console, so what a payload started is read back
//! from the `\chasm-payload.log` it writes on the ESP, after the VM powers
//! off.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, read_from_image};

fn bios() -> Options {
    Options {
        bios: true,
        ..Options::default()
    }
}

fn payload_log(vm: &mut Vm) -> String {
    assert!(
        vm.wait_exit(Duration::from_secs(90)),
        "the VM didn't power off: the payload never ran"
    );
    String::from_utf8_lossy(&read_from_image(&vm.esp, "chasm-payload.log").unwrap_or_default())
        .into_owned()
}

#[test]
fn chasm_starts_the_default_stanza_on_a_bios_machine() {
    let scratch = Scratch::new("bios-stanza");
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/OC/OpenCore.efi", &efi("chasm"))
        .file(
            "EFI/OC/config.conf",
            "scanfor manual\ntimeout 1\ndefault_selection Bravo\n\
             menuentry Alpha {\n    loader /EFI/payload/a.efi\n}\n\
             menuentry Bravo {\n    loader /EFI/payload/b.efi\n    options \"root=/dev/vda1\"\n}\n",
        )
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload)
        .bios();
    let mut vm = Vm::boot(&scratch, &esp, bios());
    let log = payload_log(&mut vm);
    assert!(
        log.contains(r"started: \EFI\payload\b.efi") && log.contains("[root=/dev/vda1]"),
        "payload log was:\n{log}"
    );
}

/// A NixOS generation as the module writes it: a Boot Loader Specification
/// entry naming a kernel and its command line.
#[test]
fn chasm_starts_a_boot_loader_spec_entry_on_a_bios_machine() {
    let scratch = Scratch::new("bios-bls");
    let esp = Esp::new()
        .copy("EFI/OC/OpenCore.efi", &efi("chasm"))
        .file("EFI/OC/config.conf", "timeout 1\n")
        .file(
            "loader/entries/nixos-generation-1.conf",
            "title NixOS\nversion Generation 1\nsort-key nixos\n\
             linux /EFI/nixos/kernel.efi\noptions init=/nix/store/system/init\n",
        )
        .copy("EFI/nixos/kernel.efi", &efi("chasm-payload"))
        .bios();
    let mut vm = Vm::boot(&scratch, &esp, bios());
    let log = payload_log(&mut vm);
    assert!(
        log.contains(r"started: \EFI\nixos\kernel.efi")
            && log.contains("init=/nix/store/system/init"),
        "payload log was:\n{log}"
    );
}
