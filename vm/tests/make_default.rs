//! Seam: VM end-to-end, the `make_default` tool. Chasm puts its own
//! firmware boot entry first in `BootOrder` (creating the entry when the
//! firmware has none, reusing it after that), and the next start is the
//! firmware starting that entry.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, read_from_image};

const CONFIG: &str = "\
timeout 0
scanfor manual
showtools make_default, shutdown
menuentry Alpha {
    loader /EFI/payload/a.efi
}
";

fn options() -> Options {
    Options {
        keep_boot_entries: true,
        ..Options::default()
    }
}

fn wait(vm: &Vm, needle: &str) -> String {
    vm.wait_for(needle, Duration::from_secs(60))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", vm.serial()))
}

#[test]
fn chasm_becomes_the_firmware_s_first_entry_and_starts_from_it_next_time() {
    let scratch = Scratch::new("make-default");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", CONFIG)
        .copy("EFI/payload/a.efi", &efi("chasm-payload"));
    let mut vm = Vm::boot(&scratch, &esp, options());
    wait(&vm, "chasm: menu");
    vm.key("down");
    vm.key("ret");
    let first = wait(&vm, "chasm: make_default:");
    assert!(first.contains("(created)"), "{first}");
    assert!(first.contains(r"\EFI\BOOT\BOOTX64.EFI"), "{first}");
    // Any key closes the result; the tool is still selected, so a second
    // press finds the entry it made and leaves the order as it is.
    vm.key("spc");
    std::thread::sleep(Duration::from_millis(500));
    vm.key("ret");
    std::thread::sleep(Duration::from_secs(2));
    let serial = vm.serial();
    let lines: Vec<&str> = serial
        .lines()
        .filter(|l| l.starts_with("chasm: make_default:"))
        .collect();
    assert_eq!(lines.len(), 2, "{serial}");
    assert!(lines[1].contains("(existing)"), "{serial}");
    assert!(lines[1].contains("already first"), "{serial}");
    let number = first
        .split_whitespace()
        .find(|w| w.starts_with("Boot") && w.len() == 8)
        .unwrap()
        .to_owned();
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    assert!(log.contains("note: make_default: "), "{log}");
    drop(vm);

    let vm = Vm::reboot(
        &scratch,
        Options {
            keep_vars: true,
            ..options()
        },
    );
    let started = wait(&vm, &format!("loading {number} \"Chasm\""));
    assert!(started.contains("BdsDxe"), "{started}");
    wait(&vm, "chasm: menu");
}
