//! Differential tests: the same scenario on stock RefindPlus (the pinned
//! release Chasm forked from, `vm/refindplus.nix`) and on Chasm.

use std::time::{Duration, Instant};

use chasm_vm::{Esp, Options, Scratch, Vm, efi, refindplus, usb_pointer_drivers};

const STARTED: &str = "chasm-payload started:";

const CONFIG: &str = "\
timeout 2
enable_mouse
scanfor manual
default_selection Bravo
menuentry Alpha {
    loader /EFI/payload/a.efi
}
menuentry Bravo {
    loader /EFI/payload/b.efi
}
";

/// Boot `loader` with a USB mouse whose receiver keeps sending idle reports;
/// return the payload line if anything started within `within`.
fn boot_with_idle_mouse(name: &str, loader: &std::path::Path, within: Duration) -> Option<String> {
    let scratch = Scratch::new(name);
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", loader)
        .file("EFI/BOOT/config.conf", CONFIG)
        .copy(
            "EFI/BOOT/drivers_x64/UsbMouseDxe.efi",
            &usb_pointer_drivers().join("UsbMouseDxe.efi"),
        )
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload);
    let mut vm = Vm::boot(
        &scratch,
        &esp,
        Options {
            usb_mouse: true,
            ..Options::default()
        },
    );
    let start = Instant::now();
    while start.elapsed() < within {
        vm.input(&[r#"{"type":"btn","data":{"down":false,"button":"left"}}"#]);
        if let Some(line) = vm.wait_for(STARTED, Duration::from_millis(50)) {
            return Some(line);
        }
    }
    None
}

#[test]
fn stock_refindplus_never_autoboots_while_a_mouse_sends_idle_reports() {
    let stock = refindplus();
    assert_eq!(
        boot_with_idle_mouse("parity-stock", &stock, Duration::from_secs(20)),
        None
    );
}

#[test]
fn chasm_autoboots_while_a_mouse_sends_idle_reports() {
    let line = boot_with_idle_mouse("parity-rust", &efi("chasm"), Duration::from_secs(30));
    assert!(line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")));
}

const REMEMBER: &str = "\
timeout 1
scanfor manual
default_selection \"+,Bravo\"
menuentry Alpha {
    loader /EFI/payload/a.efi
}
menuentry Bravo {
    loader /EFI/payload/b.efi
}
";

/// Boot `first` with `default_selection` set to Alpha, so it boots and
/// stores Alpha; then swap in `second` with "+,Bravo" and return what it starts.
fn remembered_across(
    name: &str,
    first: &std::path::Path,
    second: &std::path::Path,
) -> Option<String> {
    let scratch = Scratch::new(name);
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", first)
        .file(
            "EFI/BOOT/config.conf",
            REMEMBER.replace("\"+,Bravo\"", "Alpha"),
        )
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload);
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    let line = vm.wait_for(STARTED, Duration::from_secs(30));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "first boot: {}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    drop(vm);
    let img = scratch.path().join("esp.img");
    let config = scratch.path().join("config2.conf");
    std::fs::write(&config, REMEMBER).unwrap();
    chasm_vm::write_to_image(&img, "EFI/BOOT/BOOTX64.EFI", second);
    chasm_vm::write_to_image(&img, "EFI/BOOT/config.conf", &config);
    Vm::reboot(&scratch, Options::default()).wait_for(STARTED, Duration::from_secs(30))
}

#[test]
fn refindplus_remembers_what_chasm_stored() {
    let stock = refindplus();
    let line = remembered_across("parity-remember-r2c", &efi("chasm"), &stock);
    assert!(line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")));
}

#[test]
fn chasm_remembers_what_refindplus_stored() {
    let stock = refindplus();
    let line = remembered_across("parity-remember-c2r", &stock, &efi("chasm"));
    assert!(line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")));
}

/// A Windows stanza may say `volume UUID <guid>`. RefindPlus reads only the
/// word "UUID", matches no volume and looks on its own ESP instead; with the
/// loader only on the named partition, it cannot start it.
#[test]
fn refindplus_ignores_the_guid_after_uuid() {
    let stock = refindplus();
    let guid = "D0E8FF3D-C4C0-474F-B610-BECAD73FFE44";
    let scratch = Scratch::new("parity-volume-uuid");
    Esp::new()
        .copy("EFI/Microsoft/Boot/bootmgfw.efi", &efi("chasm-payload"))
        .data_disk(&scratch, guid, "Basic data partition", "WINDATA");
    let config = format!(
        "timeout 1\nscanfor manual\ndefault_selection Windows\nmenuentry Windows {{\n    volume UUID {guid}\n    loader /EFI/Microsoft/Boot/bootmgfw.efi\n}}\n"
    );
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &stock)
        .file("EFI/BOOT/config.conf", config);
    let vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(15)).is_none(),
        "{}",
        vm.serial()
    );
}

const OPTIONS_CONFIG: &str = r#"
timeout 1
scanfor manual
menuentry Linux {
    loader /EFI/payload/a.efi
    initrd /boot/initramfs-linux.img
    options "root=PARTUUID=5028fa50 rw quiet"
}
"#;

/// The command line `loader` hands to the payload for `OPTIONS_CONFIG`.
fn options_passed_by(name: &str, loader: &std::path::Path) -> Option<String> {
    let scratch = Scratch::new(name);
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", loader)
        .file("EFI/BOOT/config.conf", OPTIONS_CONFIG)
        .copy("EFI/payload/a.efi", &payload);
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    let line = vm.wait_for("chasm-payload options:", Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    line.map(|l| l.trim().to_owned())
}

#[test]
fn options_and_initrd_reach_the_loader_as_refindplus_passes_them() {
    let stock = refindplus();
    let expected = r"chasm-payload options: [root=PARTUUID=5028fa50 rw quiet initrd=\boot\initramfs-linux.img]";
    let from_refindplus = options_passed_by("options-refindplus", &stock);
    let from_chasm = options_passed_by("options-chasm", &efi("chasm"));
    assert_eq!(from_refindplus.as_deref(), Some(expected), "RefindPlus");
    assert_eq!(from_chasm.as_deref(), Some(expected), "Chasm");
}
