//! Seam: VM end-to-end, the tools row.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

const CONFIG: &str = "\
timeout 5
showtools shell,gdisk,shutdown
menuentry Alpha {
    loader /EFI/payload/a.efi
}
";

fn boot(name: &str) -> (Scratch, Vm) {
    boot_with(name, CONFIG)
}

fn boot_with(name: &str, config: &str) -> (Scratch, Vm) {
    let scratch = Scratch::new(name);
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", config)
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/tools/shellx64.efi", &payload);
    let vm = Vm::boot(&scratch, &esp, Options::default());
    (scratch, vm)
}

#[test]
fn hides_tools_that_are_not_installed() {
    let (_scratch, vm) = boot("tools-hidden");
    let line = vm.wait_for("chasm: menu", Duration::from_secs(30));
    assert!(
        line.as_deref().is_some_and(|l| l.contains("2 tools")),
        "{}",
        vm.serial()
    );
}

#[test]
fn starts_the_shell_from_the_tools_row() {
    let (_scratch, mut vm) = boot("tools-shell");
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    vm.key("down");
    vm.key("ret");
    let line = vm.wait_for("chasm-payload started:", Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\tools\shellx64.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn shutdown_powers_off() {
    let (_scratch, mut vm) = boot("tools-shutdown");
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    vm.key("down");
    vm.key("right");
    vm.key("ret");
    assert!(vm.wait_exit(Duration::from_secs(10)), "{}", vm.serial());
    assert!(!vm.serial().contains("chasm-payload started:"));
}

#[test]
fn firmware_sets_the_flag_and_resets() {
    // OVMF supports booting to its setup screen, so the tool is offered.
    let config = CONFIG.replace("shell,gdisk,shutdown", "firmware");
    let (_scratch, mut vm) = boot_with("tools-firmware", &config);
    let line = vm.wait_for("chasm: menu", Duration::from_secs(30));
    assert!(
        line.as_deref().is_some_and(|l| l.contains("1 tools")),
        "{}",
        vm.serial()
    );
    vm.key("down");
    vm.key("ret");
    // QEMU runs with -no-reboot, so a reset ends the VM.
    assert!(vm.wait_exit(Duration::from_secs(10)), "{}", vm.serial());
    assert!(
        !vm.serial().contains("cannot set OsIndications"),
        "{}",
        vm.serial()
    );
}
