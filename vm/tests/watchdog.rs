//! Seam: VM end-to-end, the firmware's watchdog. Firmware arms it for 5
//! minutes before it starts a boot option and resets the machine when it
//! runs out (UEFI 2.10, 3.1.2 and 7.5). `chasm-fast-watchdog` makes those
//! 5 minutes 10 s. A reset ends the VM.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

const MENU: &str = "chasm: menu";
const HANGS: &str = "chasm-payload hangs";

/// Longer than the 10 s the sped-up watchdog takes.
const PAST_THE_WATCHDOG: Duration = Duration::from_secs(15);

fn esp(config: &str) -> Esp {
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .copy(
            "EFI/BOOT/drivers_x64/fast-watchdog.efi",
            &efi("chasm-fast-watchdog"),
        )
        .file(
            "EFI/BOOT/config.conf",
            format!(
                "scanfor manual\n{config}\nmenuentry Alpha {{\n    loader /EFI/payload/a.efi\n}}\n"
            ),
        )
        .copy("EFI/payload/a.efi", &efi("chasm-payload"))
}

#[test]
fn a_menu_left_open_is_not_reset() {
    let scratch = Scratch::new("watchdog-menu");
    let mut vm = Vm::boot(&scratch, &esp("timeout 0"), Options::default());
    assert!(
        vm.wait_for(MENU, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    assert!(
        !vm.wait_exit(PAST_THE_WATCHDOG),
        "the watchdog reset the machine while the menu waited:\n{}",
        vm.serial()
    );
}

#[test]
fn a_boot_entry_that_hangs_is_reset() {
    let scratch = Scratch::new("watchdog-loader");
    let esp = esp("timeout 1").file("chasm-payload.hang", "");
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(
        vm.wait_for(HANGS, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    assert!(
        vm.wait_exit(PAST_THE_WATCHDOG),
        "a loader that hangs was left hanging:\n{}",
        vm.serial()
    );
}

/// A partition editor or shell stays open as long as someone uses it.
#[test]
fn a_tool_left_open_is_not_reset() {
    let scratch = Scratch::new("watchdog-tool");
    let esp = esp("timeout 0\nshowtools shell")
        .copy("EFI/tools/shellx64.efi", &efi("chasm-payload"))
        .file("chasm-payload.hang", "");
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(
        vm.wait_for(MENU, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.key("down");
    vm.key("ret");
    assert!(
        vm.wait_for(HANGS, Duration::from_secs(10)).is_some(),
        "{}",
        vm.serial()
    );
    assert!(vm.serial().contains(r"\EFI\tools\shellx64.efi"));
    assert!(
        !vm.wait_exit(PAST_THE_WATCHDOG),
        "the watchdog reset the machine while a tool ran:\n{}",
        vm.serial()
    );
}

#[test]
fn the_menu_is_not_reset_after_a_boot_entry_returns_to_it() {
    let scratch = Scratch::new("watchdog-return");
    let esp = esp(
        "timeout 1\ndefault_selection Returns\nmenuentry Returns {\n    loader /EFI/payload/returns.efi\n}",
    )
    .copy("EFI/payload/returns.efi", &efi("chasm-payload"));
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    let line = vm.wait_for("chasm-payload started:", Duration::from_secs(60));
    assert!(
        line.is_some_and(|l| l.contains("returns.efi")),
        "{}",
        vm.serial()
    );
    assert!(
        !vm.wait_exit(PAST_THE_WATCHDOG),
        "the watchdog reset the machine back in the menu:\n{}",
        vm.serial()
    );
}

/// The About screen waits in a loop of its own.
#[test]
fn an_about_screen_left_open_is_not_reset() {
    let scratch = Scratch::new("watchdog-about");
    let mut vm = Vm::boot(
        &scratch,
        &esp("timeout 0\nshowtools about"),
        Options::default(),
    );
    assert!(
        vm.wait_for(MENU, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    std::thread::sleep(Duration::from_millis(500));
    vm.key("a");
    assert!(
        !vm.wait_exit(PAST_THE_WATCHDOG),
        "the watchdog reset the machine while About was open:\n{}",
        vm.serial()
    );
}
