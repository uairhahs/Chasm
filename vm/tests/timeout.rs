//! Seam: VM end-to-end, `timeout -1` (RefindPlus's `DirectBoot`) and
//! `shutdown_after_timeout`.

use std::time::{Duration, Instant};

use chasm_vm::{Esp, Options, Scratch, Vm, efi, read_from_image};

const STARTED: &str = "chasm-payload started:";
const MENU: &str = "chasm: menu";

fn esp(config: &str) -> Esp {
    let payload = efi("chasm-payload");
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{config}"))
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload)
}

fn config(top: &str) -> String {
    format!(
        "{top}\ndefault_selection Alpha\nmenuentry Alpha {{\n    loader /EFI/payload/a.efi\n}}\nmenuentry Bravo {{\n    loader /EFI/payload/b.efi\n}}\n"
    )
}

/// Press `key` over and over from power-on until `until` shows on serial
/// (as a person holds a key down while the machine starts).
fn hold(vm: &mut Vm, key: &str, until: &str) -> Option<String> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        vm.key(key);
        if let Some(line) = vm.wait_for(until, Duration::from_millis(15)) {
            return Some(line);
        }
    }
    None
}

#[test]
fn timeout_minus_one_starts_the_default_without_showing_the_menu() {
    let scratch = Scratch::new("direct-default");
    let mut vm = Vm::boot(&scratch, &esp(&config("timeout -1")), Options::default());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "{serial}"
    );
    assert!(!serial.contains(MENU), "the menu was shown:\n{serial}");
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    assert!(log.contains("note: timeout -1: starting Entry(0)"), "{log}");
}

#[test]
fn timeout_minus_one_with_a_shortcut_key_held_starts_that_entry() {
    let scratch = Scratch::new("direct-shortcut");
    let mut vm = Vm::boot(&scratch, &esp(&config("timeout -1")), Options::default());
    let line = hold(&mut vm, "2", STARTED);
    let serial = vm.serial();
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "{serial}"
    );
    assert!(!serial.contains(MENU), "{serial}");
}

#[test]
fn timeout_minus_one_with_backspace_held_shows_the_menu_without_a_countdown() {
    // Esc held at power-on opens the VM firmware's own setup screen, so
    // this holds Backspace, which RefindPlus treats the same.
    let scratch = Scratch::new("direct-back");
    let mut vm = Vm::boot(&scratch, &esp(&config("timeout -1")), Options::default());
    assert!(
        hold(&mut vm, "backspace", MENU).is_some(),
        "{}",
        vm.serial()
    );
    assert_eq!(
        vm.wait_for(STARTED, Duration::from_secs(4)),
        None,
        "something started on its own:\n{}",
        vm.serial()
    );
}

#[test]
fn shutdown_after_timeout_powers_off_when_the_countdown_ends() {
    let scratch = Scratch::new("shutdown-timeout");
    let options = Options {
        allow_reset: true,
        ..Options::default()
    };
    let mut vm = Vm::boot(
        &scratch,
        &esp(&config("timeout 1\nshutdown_after_timeout")),
        options,
    );
    assert!(
        vm.wait_for(MENU, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    assert!(
        vm.wait_exit(Duration::from_secs(10)),
        "still running:\n{}",
        vm.serial()
    );
    assert!(!vm.serial().contains(STARTED), "{}", vm.serial());
}

/// chasm.log times the menu loop, to tell a slow repaint from slow input
/// when a machine feels sluggish.
#[test]
fn a_countdown_boot_logs_how_long_the_menu_loop_took() {
    let scratch = Scratch::new("loop-timing");
    let mut vm = Vm::boot(&scratch, &esp(&config("timeout 1")), Options::default());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    assert!(line.is_some(), "the default didn't start:\n{}", vm.serial());
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    let timing = log
        .lines()
        .find(|l| l.starts_with("timing: slowest repaint "))
        .unwrap_or_else(|| panic!("no timing line:\n{log}"));
    assert!(timing.contains(", after the first "), "{timing}");
    assert!(timing.contains("slowest input poll "), "{timing}");
    assert!(timing.contains("(10 ms wait)"), "{timing}");
    assert!(!timing.contains("(of 0)"), "the menu was painted: {timing}");
}

/// `chasm.log` says where a start's time went, to compare machines and find
/// what to make faster.
#[test]
fn the_log_says_how_long_each_stage_of_starting_took() {
    let scratch = Scratch::new("stage-timing");
    let esp = esp(&config("timeout 1")).copy(
        "EFI/BOOT/drivers_x64/slow.efi",
        &chasm_vm::efi("chasm-fast-watchdog"),
    );
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    assert!(line.is_some(), "the default didn't start:\n{}", vm.serial());
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    let line = log
        .lines()
        .find(|l| l.starts_with("startup: "))
        .unwrap_or_else(|| panic!("no startup line:\n{log}"));
    for part in [
        "until the menu showed",
        "disks ",
        "drivers ",
        "scan ",
        "theme ",
        "screen ",
        "first frame ",
    ] {
        assert!(line.contains(part), "no {part:?}: {line}");
    }
    assert!(log.contains("driver slow.efi took "), "{log}");
}
