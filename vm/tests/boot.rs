//! Seam: VM end-to-end. chasm boots from a FAT ESP in QEMU + OVMF; test
//! payloads print their own path on the serial console and power off.

use std::time::Duration;

use chasm_core::menu::previous_boot;
use chasm_vm::{Esp, Options, Scratch, Vm, efi, read_from_image, usb_pointer_drivers};

/// An ESP with chasm as the fallback loader, two payloads, and `config`.
fn esp(config: &str) -> Esp {
    let payload = efi("chasm-payload");
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{config}"))
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload)
}

const TWO_ENTRIES: &str = "\
timeout 2
default_selection Bravo
menuentry Alpha {
    loader /EFI/payload/a.efi
}
menuentry Bravo {
    loader /EFI/payload/b.efi
}
";

const STARTED: &str = "chasm-payload started:";

#[test]
fn starts_the_default_entry_when_the_countdown_runs_out() {
    let scratch = Scratch::new("default");
    let vm = Vm::boot(&scratch, &esp(TWO_ENTRIES), Options::default());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    assert!(
        line.as_deref()
            .is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "expected payload b, serial was:\n{}",
        vm.serial()
    );
}

#[test]
fn harness_sees_a_payload_booted_directly_by_firmware() {
    let scratch = Scratch::new("harness");
    let esp = Esp::new().copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm-payload"));
    let vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "serial was:\n{}",
        vm.serial()
    );
}

const MENU_READY: &str = "chasm: menu";

fn with_mouse() -> Options {
    Options {
        usb_mouse: true,
        ..Options::default()
    }
}

/// `esp(config)` plus edk2's USB mouse driver in chasm's `drivers_x64`.
fn esp_with_mouse_driver(config: &str) -> Esp {
    esp(config).copy(
        "EFI/BOOT/drivers_x64/UsbMouseDxe.efi",
        &usb_pointer_drivers().join("UsbMouseDxe.efi"),
    )
}

#[test]
fn moving_the_mouse_stops_the_countdown() {
    let scratch = Scratch::new("mouse-move");
    let mut vm = Vm::boot(
        &scratch,
        &esp_with_mouse_driver(&format!("enable_mouse\n{TWO_ENTRIES}")),
        with_mouse(),
    );
    assert!(
        vm.wait_for(MENU_READY, Duration::from_secs(30)).is_some(),
        "{}",
        vm.serial()
    );
    // Pointer input in the menu's first 300 ms is ignored (settling), and a
    // hidden pointer wakes only after a deliberate distance: move like a
    // person, several reports in a row.
    std::thread::sleep(Duration::from_millis(500));
    for _ in 0..8 {
        vm.input(&[r#"{"type":"rel","data":{"axis":"x","value":40}}"#]);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(
        vm.wait_for(STARTED, Duration::from_secs(6)),
        None,
        "countdown kept running:\n{}",
        vm.serial()
    );
    vm.key("ret");
    let line = vm.wait_for(STARTED, Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn idle_mouse_reports_do_not_stop_the_countdown() {
    // Button-up reports with no movement: what idle wireless receivers send.
    let scratch = Scratch::new("mouse-idle");
    let mut vm = Vm::boot(
        &scratch,
        &esp_with_mouse_driver(&format!("enable_mouse\n{TWO_ENTRIES}")),
        with_mouse(),
    );
    assert!(
        vm.wait_for(MENU_READY, Duration::from_secs(30)).is_some(),
        "{}",
        vm.serial()
    );
    for _ in 0..60 {
        vm.input(&[r#"{"type":"btn","data":{"down":false,"button":"left"}}"#]);
        if vm.wait_for(STARTED, Duration::from_millis(50)).is_some() {
            break;
        }
    }
    let line = vm.wait_for(STARTED, Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn the_last_booted_entry_is_the_default_next_time() {
    let scratch = Scratch::new("previous");
    let config = TWO_ENTRIES.replace("default_selection Bravo", "default_selection \"+,Bravo\"");
    let config = config.replace("timeout 2", "timeout 1");
    let mut first = Vm::boot(&scratch, &esp(&config), Options::default());
    assert!(
        first
            .wait_for(MENU_READY, Duration::from_secs(30))
            .is_some(),
        "{}",
        first.serial()
    );
    first.key("left");
    first.key("ret");
    let line = first.wait_for(STARTED, Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "{}",
        first.serial()
    );
    first.wait_exit(Duration::from_secs(10));
    drop(first);

    let stored = read_from_image(
        &scratch.path().join("esp.img"),
        "EFI/BOOT/vars/PreviousBoot",
    );
    assert_eq!(
        stored,
        Some(previous_boot::encode("Alpha")),
        "what RefindPlus would have stored"
    );

    let second = Vm::reboot(&scratch, Options::default());
    let line = second.wait_for(STARTED, Duration::from_secs(30));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "{}",
        second.serial()
    );
}

#[test]
fn starting_an_entry_leaves_a_log_of_what_the_hardware_did() {
    const SERIAL: &str = "SERIAL-NUMBER";
    let scratch = Scratch::new("diag-log");
    let mut vm = Vm::boot(
        &scratch,
        &esp_with_mouse_driver(&format!("enable_mouse\n{TWO_ENTRIES}")),
        with_mouse(),
    );
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    eprintln!("{log}");
    assert!(log.contains("graphics outputs"), "{log}");
    assert!(log.contains("blits") && log.contains("failed 0"), "{log}");
    assert!(log.contains("mouse 0:") && log.contains("polls"), "{log}");
    assert!(log.contains("special keys"), "{log}");
    // What a stranger's log has to say about their machine, and mustn't.
    for part in ["firmware: ", "machine: QEMU", "Secure Boot off", "modes: "] {
        assert!(log.contains(part), "no {part:?}: {log}");
    }
    assert!(!log.contains(SERIAL) && !log.contains("5ec2e7"), "{log}");
}

#[test]
fn the_log_says_what_stopped_the_countdown() {
    let scratch = Scratch::new("diag-stopped");
    let config = TWO_ENTRIES.replace("timeout 2", "timeout 20");
    let mut vm = Vm::boot(&scratch, &esp(&config), Options::default());
    assert!(
        vm.wait_for(MENU_READY, Duration::from_secs(30)).is_some(),
        "{}",
        vm.serial()
    );
    vm.key("a");
    std::thread::sleep(Duration::from_millis(300));
    vm.key("ret");
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(20)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    eprintln!("{log}");
    assert!(
        log.lines()
            .any(|l| l.starts_with("countdown stopped at poll ") && l.contains("Key(Char('a'))")),
        "{log}"
    );
}

#[test]
fn the_log_lists_config_settings_that_had_no_effect() {
    let scratch = Scratch::new("diag-config");
    let config = format!("csr_values 10,77\nscan_delay 1\nfrobnicate\n{TWO_ENTRIES}");
    let mut vm = Vm::boot(&scratch, &esp(&config), Options::default());
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    for line in [
        "note: config: csr_values has no effect on a UEFI PC (Mac or legacy BIOS only)",
        "note: config: scan_delay is not supported by Chasm yet",
        "note: config: frobnicate is not a RefindPlus setting",
    ] {
        assert!(log.lines().any(|l| l == line), "{line}\n{log}");
    }
}

#[test]
fn the_previous_starts_log_is_kept() {
    let scratch = Scratch::new("diag-previous");
    let first = format!("frobnicate\n{TWO_ENTRIES}");
    let mut vm = Vm::boot(&scratch, &esp(&first), Options::default());
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let mut vm = Vm::reboot(&scratch, Options::default());
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let read = |name: &str| {
        read_from_image(&scratch.path().join("esp.img"), &format!("EFI/BOOT/{name}"))
            .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned())
    };
    let previous = read("chasm.previous.log");
    assert!(previous.contains("note: config: frobnicate"), "{previous}");
    // Every crate shares the workspace version, so this is chasm's too.
    let version = concat!("chasm ", env!("CARGO_PKG_VERSION"));
    assert!(read("chasm.log").contains(version));
}
