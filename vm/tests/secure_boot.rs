//! Seam: VM end-to-end under Secure Boot, with a throwaway test key enrolled
//! as PK, KEK and db (no Microsoft keys).

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, signed, test_key};

const CONFIG: &str = "\
timeout 1
default_selection Alpha
menuentry Alpha {
    loader /EFI/payload/a.efi
}
";

fn boot(name: &str, chasm: &std::path::Path, payload: &std::path::Path) -> (Scratch, Vm) {
    let scratch = Scratch::new(name);
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", chasm)
        .file("EFI/BOOT/config.conf", CONFIG)
        .copy("EFI/payload/a.efi", payload);
    let vm = Vm::boot(
        &scratch,
        &esp,
        Options {
            secure_boot: true,
            ..Options::default()
        },
    );
    (scratch, vm)
}

#[test]
fn a_signed_chasm_starts_a_signed_loader() {
    let (_s, vm) = boot(
        "sb-signed",
        &signed(&efi("chasm")),
        &signed(&efi("chasm-payload")),
    );
    assert!(
        vm.wait_for("chasm-payload started:", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
}

#[test]
fn the_firmware_starts_what_chasm_install_signed() {
    let scratch = Scratch::new("sb-own-signature");
    let file = scratch.path().join("chasm.efi");
    let signer = chasm_install::sign::Signer::read(&[test_key().0]).unwrap();
    let build = std::fs::read(efi("chasm")).unwrap();
    std::fs::write(&file, signer.sign(&build).unwrap()).unwrap();
    let (_s, vm) = boot("sb-own", &file, &signed(&efi("chasm-payload")));
    assert!(
        vm.wait_for("chasm-payload started:", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
}

#[test]
fn a_signed_chasm_refuses_an_unsigned_loader() {
    let (_s, vm) = boot(
        "sb-unsigned-payload",
        &signed(&efi("chasm")),
        &efi("chasm-payload"),
    );
    let refused = vm.wait_for("chasm: load", Duration::from_secs(30));
    assert!(refused.is_some(), "{}", vm.serial());
    assert!(
        !vm.serial().contains("chasm-payload started:"),
        "{}",
        vm.serial()
    );
}

#[test]
fn the_firmware_refuses_an_unsigned_chasm() {
    let (_s, vm) = boot(
        "sb-unsigned-chasm",
        &efi("chasm"),
        &signed(&efi("chasm-payload")),
    );
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(20))
            .is_none(),
        "{}",
        vm.serial()
    );
}
