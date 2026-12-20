//! A panic leaves a trace that outlives the screen: the message goes to a
//! non-volatile `ChasmPanic` variable before the power-off, and the next
//! start writes it to `chasm.log` and removes it. Real firmware (a 2019
//! AMI desktop) powered off after a panic whose text never showed.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, preset_guid_vars, read_from_image};

/// Chasm's vendor GUID.
const CHASM: &str = "566b7a8d-3efe-4971-b945-33f954bd69d8";

fn esp() -> Esp {
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            "scanfor manual\ntimeout 1\nmenuentry Alpha {\n    loader /EFI/payload/a.efi\n}\n",
        )
        .copy("EFI/payload/a.efi", &efi("chasm-payload"))
}

fn options() -> Options {
    Options {
        keep_vars: true,
        ..Options::default()
    }
}

#[test]
fn a_panic_is_reported_in_the_next_starts_log() {
    let scratch = Scratch::new("panic-trace");
    // ChasmTestPanic makes Chasm panic once, as early as a real one could.
    preset_guid_vars(&scratch, false, &[(CHASM, "ChasmTestPanic", vec![1])]);
    let mut vm = Vm::boot(&scratch, &esp(), options());
    assert!(
        vm.wait_for("[PANIC]", Duration::from_secs(30)).is_some(),
        "{}",
        vm.serial()
    );
    // The handler waits 10 s for someone to read it, then powers off.
    assert!(vm.wait_exit(Duration::from_secs(30)), "{}", vm.serial());
    drop(vm);

    let read_log = || {
        read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
            .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned())
    };
    let started = |vm: &mut Vm| {
        assert!(
            vm.wait_for("chasm-payload started:", Duration::from_secs(60))
                .is_some(),
            "{}",
            vm.serial()
        );
        vm.wait_exit(Duration::from_secs(10));
    };

    started(&mut Vm::reboot(&scratch, options()));
    let log = read_log();
    let note = log
        .lines()
        .find(|l| l.starts_with("note: last start panicked:"))
        .unwrap_or_else(|| panic!("no panic note in:\n{log}"));
    assert!(note.contains("chasm/src/"), "{note}");
    assert!(note.contains("test panic"), "{note}");
    assert!(note.contains("stage start"), "{note}");

    // Reported once: the variable is gone.
    started(&mut Vm::reboot(&scratch, options()));
    let log = read_log();
    assert!(!log.contains("last start panicked"), "{log}");
}

/// One desktop's AMI firmware: once Chasm has the screen, every console
/// write reports an error. `uefi::println!` panicked on that and powered
/// the machine off; Chasm's output must shrug it off and boot.
#[test]
fn a_console_that_rejects_writes_does_not_stop_the_boot() {
    let scratch = Scratch::new("broken-console");
    let esp = esp().copy(
        "EFI/BOOT/drivers_x64/broken-console.efi",
        &efi("chasm-broken-console"),
    );
    let mut vm = Vm::boot(&scratch, &esp, options());
    vm.wait_exit(Duration::from_secs(60));
    let serial = vm.serial();
    assert!(!serial.contains("[PANIC]"), "{serial}");
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    assert!(
        log.contains("chasm 0.2"),
        "Chasm never started an entry:\n{log}\n{serial}"
    );
}
