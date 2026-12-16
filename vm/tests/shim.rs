//! Secure Boot through shim, as distributions do it: the firmware trusts
//! only the key that signed shim; shim trusts its vendor certificate (here
//! a stand-in for a Machine Owner Key) and starts Chasm as `grubx64.efi`.
//! What Chasm starts is checked against what shim trusts.

use std::path::Path;
use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, shim, signed, signed_by_mok};

const CONFIG: &str = "\
timeout 1
default_selection Alpha
menuentry Alpha {
    loader /EFI/payload/a.efi
}
";

fn boot(name: &str, chasm: &Path, payload: &Path) -> (Scratch, Vm) {
    let scratch = Scratch::new(name);
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &shim())
        .copy("EFI/BOOT/grubx64.efi", chasm)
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

fn started(vm: &Vm) -> bool {
    vm.wait_for("chasm-payload started:", Duration::from_secs(40))
        .is_some()
}

#[test]
fn shim_starts_a_chasm_signed_with_the_mok() {
    let (_s, vm) = boot(
        "shim-chasm",
        &signed_by_mok(&efi("chasm")),
        &signed(&efi("chasm-payload")),
    );
    assert!(started(&vm), "{}", vm.serial());
}

#[test]
fn chasm_starts_a_loader_signed_with_the_mok() {
    // The firmware's db doesn't have the MOK: only shim can vouch for it.
    let (_s, vm) = boot(
        "shim-mok-payload",
        &signed_by_mok(&efi("chasm")),
        &signed_by_mok(&efi("chasm-payload")),
    );
    assert!(started(&vm), "{}", vm.serial());
}

#[test]
fn chasm_refuses_an_unsigned_loader_under_shim() {
    let (_s, vm) = boot(
        "shim-unsigned-payload",
        &signed_by_mok(&efi("chasm")),
        &efi("chasm-payload"),
    );
    let refused = vm.wait_for("chasm: load", Duration::from_secs(40));
    assert!(refused.is_some(), "{}", vm.serial());
    assert!(
        !vm.serial().contains("chasm-payload started:"),
        "{}",
        vm.serial()
    );
}
