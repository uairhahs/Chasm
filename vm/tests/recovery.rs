//! Seam: VM end-to-end, starts of Chasm that hang or panic. The next start
//! is a safe one, without what the last one stopped in; if that fails too,
//! Chasm hands back to the firmware.

use std::time::Duration;

use chasm_vm::{
    Esp, Options, Scratch, Vm, efi, ext4_driver, preset_guid_vars, read_from_image, write_to_image,
};

/// Chasm's vendor GUID.
const CHASM: &str = "566b7a8d-3efe-4971-b945-33f954bd69d8";
const MENU: &str = "chasm: menu";
const SAFE: &str = "chasm: safe start";
const STARTED: &str = "chasm-payload started:";
const BOOT: Duration = Duration::from_secs(30);

fn esp(top: &str) -> Esp {
    esp_with_default(top, "Alpha")
}

fn esp_with_default(top: &str, default: &str) -> Esp {
    let payload = efi("chasm-payload");
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            format!(
                "scanfor manual\n{top}\ndefault_selection {default}\nmenuentry Alpha {{\n    loader /EFI/payload/a.efi\n}}\nmenuentry Bravo {{\n    loader /EFI/payload/b.efi\n}}\n"
            ),
        )
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload)
}

fn keep_vars() -> Options {
    Options {
        keep_vars: true,
        ..Options::default()
    }
}

fn log(scratch: &Scratch) -> String {
    read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned())
}

/// Wait for the default entry, and for it to power the VM off.
fn boots_alpha(vm: &mut Vm) {
    let line = vm.wait_for(STARTED, BOOT);
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "{}",
        vm.serial()
    );
    assert!(vm.wait_exit(Duration::from_secs(10)), "{}", vm.serial());
}

#[test]
fn only_the_driver_that_hangs_is_left_out_of_the_next_start() {
    let scratch = Scratch::new("recovery-hang");
    // The watchdog driver makes the firmware's 5 minutes 10 s; a VM without
    // `allow_reset` ends when it runs out.
    let esp = esp("timeout 1")
        .copy(
            "EFI/BOOT/drivers_x64/a-fast-watchdog.efi",
            &efi("chasm-fast-watchdog"),
        )
        .copy("EFI/BOOT/drivers_x64/b-hang.efi", &efi("chasm-payload"));
    let hangs = |vm: &mut Vm| {
        assert!(
            vm.wait_for("chasm-payload hangs", BOOT).is_some(),
            "{}",
            vm.serial()
        );
        assert!(!vm.serial().contains(SAFE), "{}", vm.serial());
        assert!(vm.wait_exit(Duration::from_secs(20)), "{}", vm.serial());
    };
    hangs(&mut Vm::boot(&scratch, &esp, keep_vars()));

    let mut vm = Vm::reboot(&scratch, keep_vars());
    boots_alpha(&mut vm);
    let serial = vm.serial();
    assert!(serial.contains(SAFE), "{serial}");
    assert!(
        serial.contains("loaded driver a-fast-watchdog.efi"),
        "the other driver was left out too:\n{serial}"
    );
    assert!(!serial.contains("chasm-payload hangs"), "{serial}");
    let log = log(&scratch);
    assert!(
        log.contains("note: safe start: the last start stopped in \"driver b-hang.efi\""),
        "{log}"
    );
    assert!(!log.contains("no graphics output"), "{log}");

    // Once could be a power cut: Chasm tries the driver again.
    drop(vm);
    hangs(&mut Vm::reboot(&scratch, keep_vars()));
    boots_alpha(&mut Vm::reboot(&scratch, keep_vars()));

    // Twice in a row, and it stays out of normal starts too.
    let mut vm = Vm::reboot(&scratch, keep_vars());
    boots_alpha(&mut vm);
    assert!(!vm.serial().contains(SAFE), "{}", vm.serial());
    let log = self::log(&scratch);
    assert!(
        log.contains("note: driver b-hang.efi hung or panicked twice"),
        "{log}"
    );

    // Until there is another file by that name.
    drop(vm);
    write_to_image(
        &scratch.path().join("esp.img"),
        "EFI/BOOT/drivers_x64/b-hang.efi",
        &ext4_driver(),
    );
    let mut vm = Vm::reboot(&scratch, keep_vars());
    boots_alpha(&mut vm);
    assert!(
        vm.serial().contains("loaded driver b-hang.efi"),
        "{}",
        vm.serial()
    );
}

#[test]
fn a_panic_restarts_into_a_safe_start_without_anyone_there() {
    let scratch = Scratch::new("recovery-panic");
    preset_guid_vars(&scratch, false, &[(CHASM, "ChasmTestPanic", vec![1])]);
    let options = Options {
        allow_reset: true,
        ..keep_vars()
    };
    let mut vm = Vm::boot(&scratch, &esp("timeout 1"), options);
    boots_alpha(&mut vm);
    let serial = vm.serial();
    assert!(serial.contains("[PANIC]"), "{serial}");
    assert!(serial.contains(SAFE), "{serial}");
}

/// The text menu writes in place, so its lines have no line breaks.
fn shows(vm: &Vm, what: &str) -> bool {
    let until = std::time::Instant::now() + BOOT;
    while std::time::Instant::now() < until {
        if vm.serial().contains(what) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn start_after(marker: &str, scratch: &Scratch) -> Vm {
    let marker = marker.as_bytes().to_vec();
    preset_guid_vars(scratch, false, &[(CHASM, "ChasmStarting", marker)]);
    let esp = esp("timeout 0\nshowtools about, reboot").copy(
        "EFI/BOOT/drivers_x64/a-fast-watchdog.efi",
        &efi("chasm-fast-watchdog"),
    );
    Vm::boot(scratch, &esp, keep_vars())
}

#[test]
fn a_safe_start_that_stopped_at_the_screen_gets_a_text_menu_and_its_drivers() {
    let scratch = Scratch::new("recovery-text");
    let mut vm = start_after("2 screen", &scratch);
    assert!(shows(&vm, "> Alpha"), "{}", vm.serial());
    assert!(vm.serial().contains("  Bravo"), "{}", vm.serial());
    assert!(vm.serial().contains("loaded driver"), "{}", vm.serial());
    assert!(vm.serial().contains("Chasm: Safe Mode"), "{}", vm.serial());
    std::thread::sleep(Duration::from_millis(500));

    // Down goes to the next row, and leaves the others alone.
    let tools = vm.serial().matches("System Restart").count();
    vm.key("down");
    assert!(shows(&vm, "> Bravo"), "{}", vm.serial());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(vm.serial().matches("System Restart").count(), tools);
    vm.screenshot(&scratch).expect("a screenshot");

    // From the last entry on to the tools, which work without graphics.
    vm.key("down");
    assert!(shows(&vm, "> About"), "{}", vm.serial());
    vm.key("ret");
    assert!(shows(&vm, "Press any key to return"), "{}", vm.serial());
    std::thread::sleep(Duration::from_millis(500));
    vm.key("spc");
    std::thread::sleep(Duration::from_millis(500));
    vm.key("up");
    std::thread::sleep(Duration::from_millis(500));
    vm.key("ret");
    let line = vm.wait_for(STARTED, Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "{}",
        vm.serial()
    );
}

/// A cut in the power or a bug can stop a start at any stage. None of them
/// says that the screen can't be used.
#[test]
fn a_safe_start_has_a_graphical_menu() {
    for stage in ["theme", "screen", "files"] {
        let scratch = Scratch::new(&format!("recovery-graphical-{stage}"));
        let mut vm = start_after(&format!("1 {stage}"), &scratch);
        assert!(vm.wait_for(MENU, BOOT).is_some(), "{}", vm.serial());
        std::thread::sleep(Duration::from_secs(1));
        vm.key("ret");
        boots_alpha(&mut vm);
        assert!(!vm.serial().contains("> Alpha"), "{}", vm.serial());
        let log = log(&scratch);
        assert!(!log.contains("no graphics output"), "{log}");
        assert!(log.contains("blits ") && log.contains("failed 0"), "{log}");
        assert!(log.contains("safe start: "), "{log}");
    }
}

#[test]
fn when_a_safe_start_fails_too_the_firmware_takes_over() {
    let scratch = Scratch::new("recovery-hand-back");
    preset_guid_vars(
        &scratch,
        false,
        &[(CHASM, "ChasmStarting", b"2 files".to_vec())],
    );
    let vm = Vm::boot(&scratch, &esp("timeout 1"), keep_vars());
    assert!(
        vm.wait_for("chasm: handing back to the firmware", BOOT)
            .is_some(),
        "{}",
        vm.serial()
    );
    std::thread::sleep(Duration::from_secs(3));
    assert!(!vm.serial().contains(MENU), "{}", vm.serial());
    drop(vm);

    // Whoever starts it again gets a normal start, and the log says why.
    let mut vm = Vm::reboot(&scratch, keep_vars());
    boots_alpha(&mut vm);
    assert!(!vm.serial().contains(SAFE), "{}", vm.serial());
    let log = log(&scratch);
    assert!(
        log.contains("note: two starts in a row failed, the last in \"files\""),
        "{log}"
    );
}

/// Every way a start ends well must leave the next one normal.
fn next_start_is_normal(name: &str, top: &str) {
    let scratch = Scratch::new(name);
    let esp = esp(top);
    boots_alpha(&mut Vm::boot(&scratch, &esp, keep_vars()));
    let mut vm = Vm::reboot(&scratch, keep_vars());
    boots_alpha(&mut vm);
    assert!(!vm.serial().contains(SAFE), "{}", vm.serial());
}

#[test]
fn a_start_through_the_menu_leaves_the_next_one_normal() {
    next_start_is_normal("recovery-menu", "timeout 1");
}

#[test]
fn a_start_without_the_menu_leaves_the_next_one_normal() {
    next_start_is_normal("recovery-direct", "timeout -1");
}

/// The default may be on a disk only the skipped driver can read. Another
/// entry must not start in its place with nobody there.
#[test]
fn a_safe_start_without_the_default_entry_waits() {
    let scratch = Scratch::new("recovery-no-default");
    preset_guid_vars(
        &scratch,
        false,
        &[(CHASM, "ChasmStarting", b"1 driver ext4_x64.efi".to_vec())],
    );
    let esp = esp_with_default("timeout 1", "Gone")
        .copy("EFI/BOOT/drivers_x64/ext4_x64.efi", &efi("chasm-payload"));
    let mut vm = Vm::boot(&scratch, &esp, keep_vars());
    assert!(vm.wait_for(MENU, BOOT).is_some(), "{}", vm.serial());
    assert_eq!(
        vm.wait_for(STARTED, Duration::from_secs(5)),
        None,
        "{}",
        vm.serial()
    );
    vm.key("ret");
    boots_alpha(&mut vm);
}
