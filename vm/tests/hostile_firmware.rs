//! Seam: VM end-to-end, firmware that misbehaves. `chasm-hostile-firmware`
//! makes the VM's firmware fail in the way its file name says. Whatever the
//! fault, the default entry still starts, with nobody there.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, read_from_image};

const STARTED: &str = "chasm-payload started:";

fn esp(fault: Option<&str>, top: &str) -> Esp {
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            format!(
                "scanfor manual\ntimeout 2\n{top}\ndefault_selection Bravo\nmenuentry Alpha {{\n    loader /EFI/payload/a.efi\n}}\nmenuentry Bravo {{\n    loader /EFI/payload/b.efi\n}}\n"
            ),
        )
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload);
    match fault {
        Some(fault) => esp.copy(
            &format!("EFI/BOOT/drivers_x64/{fault}.efi"),
            &efi("chasm-hostile-firmware"),
        ),
        None => esp,
    }
}

fn boots_the_default(vm: &mut Vm) {
    let line = vm.wait_for(STARTED, Duration::from_secs(30));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "{}",
        vm.serial()
    );
    assert!(vm.wait_exit(Duration::from_secs(10)), "{}", vm.serial());
    assert!(!vm.serial().contains("[PANIC]"), "{}", vm.serial());
}

/// Boot with `fault` and return the serial log and chasm.log.
fn survives(fault: &str, top: &str) -> (String, String) {
    let scratch = Scratch::new(&format!("hostile-{fault}"));
    let mut vm = Vm::boot(&scratch, &esp(Some(fault), top), Options::default());
    boots_the_default(&mut vm);
    let serial = vm.serial();
    assert!(
        serial.contains(&format!("hostile-firmware: {fault}")),
        "the fault was never there:\n{serial}"
    );
    (serial, chasm_log(&scratch))
}

fn chasm_log(scratch: &Scratch) -> String {
    read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned())
}

/// One desktop's AMI firmware: `uefi::println!` panicked on this.
#[test]
fn a_console_that_rejects_writes() {
    let scratch = Scratch::new("hostile-console-fails");
    let mut vm = Vm::boot(
        &scratch,
        &esp(Some("console-fails"), ""),
        Options::default(),
    );
    // The payload's own `println!` panics on this console, so what counts
    // is that Chasm got as far as writing its log, just before starting it.
    vm.wait_exit(Duration::from_secs(30));
    let log = chasm_log(&scratch);
    assert!(
        log.contains(concat!("chasm ", env!("CARGO_PKG_VERSION"))),
        "{log}\n{}",
        vm.serial()
    );
    assert!(!vm.serial().contains("[PANIC]"), "{}", vm.serial());
}

#[test]
fn a_screen_that_rejects_every_image() {
    // Nothing can be drawn, so the menu goes to the text console.
    let (serial, _) = survives("blits-fail", "");
    assert!(serial.contains("> Bravo"), "{serial}");
}

#[test]
fn a_screen_that_cannot_change_mode() {
    survives("modes-fail", "resolution 1024 768");
}

#[test]
fn a_screen_that_only_says_it_changed_mode() {
    survives("modes-lie", "resolution 1024 768");
}

#[test]
fn no_screen_at_all() {
    let scratch = Scratch::new("hostile-no-graphics");
    let options = Options {
        no_graphics: true,
        ..Options::default()
    };
    let mut vm = Vm::boot(&scratch, &esp(None, ""), options);
    boots_the_default(&mut vm);
    assert!(vm.serial().contains("> Bravo"), "{}", vm.serial());
}

#[test]
fn variable_storage_that_is_full() {
    survives("variables-full", "");
}

#[test]
fn variables_that_are_write_protected() {
    survives("variables-protected", "");
}

#[test]
fn variables_that_cannot_be_listed() {
    survives("variables-hidden", "showtools make_default\nsync_trust all");
}

/// The start marker can't be deleted, but the next start must be normal.
#[test]
fn variables_that_cannot_be_deleted() {
    let scratch = Scratch::new("hostile-variables-stay");
    let options = Options {
        keep_vars: true,
        ..Options::default()
    };
    boots_the_default(&mut Vm::boot(
        &scratch,
        &esp(Some("variables-stay"), ""),
        options,
    ));
    let mut vm = Vm::reboot(&scratch, options);
    boots_the_default(&mut vm);
    assert!(!vm.serial().contains("safe start"), "{}", vm.serial());
}

#[test]
fn a_disk_that_reads_a_little_at_a_time() {
    survives("reads-short", "");
}

#[test]
fn a_disk_that_cannot_be_written() {
    survives("disk-read-only", "");
}

#[test]
fn a_mouse_that_never_stops_reporting() {
    let (serial, _) = survives("mouse-floods", "enable_mouse");
    assert!(serial.contains("1 pointer devices"), "{serial}");
}

/// The first frame never returns: the watchdog resets the machine, and the
/// next start does without graphics.
#[test]
fn a_screen_that_hangs() {
    let scratch = Scratch::new("hostile-blits-hang");
    let options = Options {
        keep_vars: true,
        ..Options::default()
    };
    let esp = esp(Some("blits-hang"), "").copy(
        "EFI/BOOT/drivers_x64/fast-watchdog.efi",
        &efi("chasm-fast-watchdog"),
    );
    let mut vm = Vm::boot(&scratch, &esp, options);
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    assert!(
        vm.wait_exit(Duration::from_secs(20)),
        "left hanging:\n{}",
        vm.serial()
    );
    drop(vm);

    // The simple graphics of a safe start hang on this screen as well, but
    // get only a minute (2 s here).
    let mut vm = Vm::reboot(&scratch, options);
    let began = std::time::Instant::now();
    assert!(
        vm.wait_exit(Duration::from_secs(20)),
        "left hanging:\n{}",
        vm.serial()
    );
    assert!(
        began.elapsed() < Duration::from_secs(9),
        "{:?}",
        began.elapsed()
    );
    assert!(!vm.serial().contains("> Bravo"), "{}", vm.serial());
    drop(vm);

    let mut vm = Vm::reboot(&scratch, options);
    boots_the_default(&mut vm);
    assert!(vm.serial().contains("> Bravo"), "{}", vm.serial());
}

/// Seen by systemd-boot (`console_key_read`): the console never has a key,
/// but the keyboards do.
#[test]
fn a_console_without_keys() {
    let scratch = Scratch::new("hostile-keyboard-dead");
    let mut vm = Vm::boot(
        &scratch,
        &esp(Some("keyboard-dead"), "timeout 0\n"),
        Options::default(),
    );
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    // From Bravo to Alpha: each key must count, and count once.
    std::thread::sleep(Duration::from_secs(1));
    vm.key("left");
    std::thread::sleep(Duration::from_millis(500));
    vm.key("ret");
    let line = vm.wait_for(STARTED, Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let log = chasm_log(&scratch);
    assert!(log.contains("the console gave no keys"), "{log}");
}

/// Seen on a laptop: text took so long to draw that the keys pressed
/// meanwhile queued up, and the menu looked dead for a minute.
#[test]
fn a_console_that_is_slow_keeps_up_with_the_keys() {
    let scratch = Scratch::new("hostile-console-slow");
    let entries: Vec<String> = (0..12)
        .map(|i| format!("menuentry Entry{i:02} {{\n loader /EFI/payload/a.efi\n}}\n"))
        .collect();
    let esp = esp(
        Some("console-slow"),
        &format!("timeout 0\n{}", entries.concat()),
    );
    let options = Options {
        no_graphics: true,
        ..Options::default()
    };
    let mut vm = Vm::boot(&scratch, &esp, options);
    let shows = |vm: &Vm, what: &str, seconds: u64| {
        let until = std::time::Instant::now() + Duration::from_secs(seconds);
        while std::time::Instant::now() < until && !vm.serial().contains(what) {
            std::thread::sleep(Duration::from_millis(50));
        }
        vm.serial().contains(what)
    };
    assert!(shows(&vm, "Enter: start", 40), "{}", vm.serial());
    std::thread::sleep(Duration::from_millis(500));
    vm.key("home");
    assert!(shows(&vm, "> Entry00", 3), "{}", vm.serial());
    std::thread::sleep(Duration::from_secs(1));
    for _ in 0..11 {
        vm.key("down");
        // The virtual keyboard holds only a few keys.
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(shows(&vm, "> Entry11", 3), "{}", vm.serial());
}
