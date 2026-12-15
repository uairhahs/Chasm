//! Seam: VM end-to-end, Windows started through the firmware (`BootNext`
//! and a reset, RefindPlus's `sync_trust`), chasm's default for Windows.
//! The loader sits on a GPT data disk, as Windows' does on a real machine.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, preset_vars, read_from_image};

const GUID: &str = "D0E8FF3D-C4C0-474F-B610-BECAD73FFE44";
const STARTED: &str = "chasm-payload started:";
const LOADER: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";

fn config(extra: &str) -> String {
    format!(
        "timeout 1\nscanfor manual\n{extra}menuentry \"Windows 11\" {{\n    volume {GUID}\n    loader /EFI/Microsoft/Boot/bootmgfw.efi\n}}\n"
    )
}

/// The data disk with the "Windows" loader, and an ESP with chasm.
fn disks(scratch: &Scratch, config: &str) -> Esp {
    Esp::new()
        .copy("EFI/Microsoft/Boot/bootmgfw.efi", &efi("chasm-payload"))
        .data_disk(scratch, GUID, "Basic data partition", "WINDATA");
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", config)
}

fn resets() -> Options {
    Options {
        allow_reset: true,
        keep_boot_entries: true,
        ..Options::default()
    }
}

fn log(scratch: &Scratch) -> String {
    read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned())
}

/// Lines of the serial output from the first chasm menu on.
fn after_menu(serial: &str) -> Vec<&str> {
    serial
        .lines()
        .skip_while(|l| !l.starts_with("chasm: menu"))
        .collect()
}

#[test]
fn windows_is_started_by_the_firmware_after_a_reset() {
    let scratch = Scratch::new("bootnext-created");
    let esp = disks(&scratch, &config(""));
    let mut vm = Vm::boot(&scratch, &esp, resets());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    assert!(line.is_some_and(|l| l.contains(LOADER)), "{serial}");
    let lines = after_menu(&serial);
    // The firmware, not chasm, started it: its boot manager names the
    // entry, and chasm's menu ran only once.
    assert!(
        lines
            .iter()
            .any(|l| l.contains("BdsDxe") && l.contains("Windows 11")),
        "{serial}"
    );
    assert_eq!(serial.matches("chasm: menu").count(), 1, "{serial}");
    let log = log(&scratch);
    assert!(
        log.lines()
            .any(|l| l.starts_with("note: BootNext Boot") && l.contains("(created entry)")),
        "{log}"
    );
}

/// OVMF deletes every `Boot####` entry missing from `BootOrder` at each
/// start (checked: it does so with chasm out of the way), so the entry
/// chasm creates is gone by the next start there. Firmware that keeps such
/// entries leaves the clean-up to chasm; to see it, these tests preset an
/// entry OVMF keeps (it is in `BootOrder`) and the note chasm would have
/// left for it.
fn preset_created(scratch: &Scratch, stored: &[u8], current: &[u8]) -> Esp {
    // Inactive, so the firmware skips it in BootOrder and starts chasm.
    let inactive = |b: &[u8]| {
        let mut b = b.to_vec();
        b[0] = 0;
        b
    };
    let (stored, current) = (inactive(stored), inactive(current));
    preset_vars(
        scratch,
        &[
            ("Boot0009", current.clone()),
            ("BootOrder", vec![0x09, 0x00]),
        ],
    );
    let mut note = vec![0x09, 0x00];
    note.extend(&stored);
    disks(scratch, &config("sync_trust none\n")).file("EFI/BOOT/vars/ChasmBootEntry", note)
}

#[test]
fn the_next_start_removes_the_entry_chasm_created() {
    let scratch = Scratch::new("bootnext-cleanup");
    let entry = windows_entry("Windows 11");
    let esp = preset_created(&scratch, &entry, &entry);
    let mut vm = Vm::boot(
        &scratch,
        &esp,
        Options {
            keep_vars: true,
            ..resets()
        },
    );
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let log = log(&scratch);
    assert!(
        log.lines()
            .any(|l| l == "note: removed Boot0009, created by the previous start"),
        "{log}"
    );
    assert_eq!(
        read_from_image(
            &scratch.path().join("esp.img"),
            "EFI/BOOT/vars/ChasmBootEntry"
        ),
        None
    );
}

#[test]
fn an_entry_changed_since_chasm_created_it_is_left_alone() {
    let scratch = Scratch::new("bootnext-changed");
    let esp = preset_created(
        &scratch,
        &windows_entry("Windows 11"),
        &windows_entry("Windows Boot Manager"),
    );
    let mut vm = Vm::boot(
        &scratch,
        &esp,
        Options {
            keep_vars: true,
            ..resets()
        },
    );
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let log = log(&scratch);
    assert!(
        log.lines()
            .any(|l| l == "note: Boot0009 changed since Chasm created it; left alone"),
        "{log}"
    );
}

/// `EFI_LOAD_OPTION` for the data disk's loader, as Windows' installer
/// writes it: hard-drive node, file node, end; "WINDOWS" optional data.
fn windows_entry(description: &str) -> Vec<u8> {
    fn node(kind: u8, sub: u8, data: &[u8]) -> Vec<u8> {
        let mut n = vec![kind, sub];
        n.extend(u16::try_from(4 + data.len()).unwrap().to_le_bytes());
        n.extend(data);
        n
    }
    let g = uuid_bytes(GUID);
    let mut hd = Vec::new();
    hd.extend(1u32.to_le_bytes());
    hd.extend(2048u64.to_le_bytes());
    hd.extend(131_072u64.to_le_bytes());
    hd.extend(g);
    hd.extend([2, 2]);
    let mut file: Vec<u8> = LOADER.encode_utf16().flat_map(u16::to_le_bytes).collect();
    file.extend([0, 0]);
    let path = [node(4, 1, &hd), node(4, 4, &file), node(0x7f, 0xff, &[])].concat();
    let mut b = Vec::new();
    b.extend(1u32.to_le_bytes());
    b.extend(u16::try_from(path.len()).unwrap().to_le_bytes());
    b.extend(description.encode_utf16().flat_map(u16::to_le_bytes));
    b.extend([0, 0]);
    b.extend(path);
    b.extend(b"WINDOWS\0");
    b
}

/// A GUID's mixed-endian bytes.
fn uuid_bytes(text: &str) -> [u8; 16] {
    let hex: String = text.chars().filter(char::is_ascii_hexdigit).collect();
    let b: Vec<u8> = (0..16)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    [
        b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15],
    ]
}

#[test]
fn the_firmwares_own_windows_entry_is_reused() {
    let scratch = Scratch::new("bootnext-existing");
    preset_vars(
        &scratch,
        &[("Boot0007", windows_entry("Windows Boot Manager"))],
    );
    let esp = disks(&scratch, &config(""));
    let mut vm = Vm::boot(
        &scratch,
        &esp,
        Options {
            keep_vars: true,
            ..resets()
        },
    );
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    assert!(
        after_menu(&serial)
            .iter()
            .any(|l| l.contains("BdsDxe") && l.contains("Windows Boot Manager")),
        "{serial}"
    );
    let log = log(&scratch);
    assert!(
        log.lines()
            .any(|l| l == format!("note: BootNext Boot0007 (existing entry) for {LOADER}")),
        "{log}"
    );
}

#[test]
fn sync_trust_none_starts_windows_directly() {
    let scratch = Scratch::new("bootnext-none");
    let esp = disks(&scratch, &config("sync_trust none\n"));
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(
        vm.wait_for(STARTED, Duration::from_secs(60)).is_some(),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    assert!(
        !after_menu(&serial)
            .iter()
            .any(|l| l.contains("BdsDxe") && l.contains("Windows")),
        "{serial}"
    );
    assert!(!log(&scratch).contains("BootNext"), "{}", log(&scratch));
}

/// As on a real machine: Windows Boot Manager sits on the ESP next to
/// chasm, which is a GPT partition, and the entry's `volume` names a
/// partition that doesn't hold it. chasm has its own volume open to read
/// its config, so it must not need to open it again exclusively.
#[test]
fn windows_on_chasms_own_gpt_esp_is_started_by_the_firmware() {
    const ESP_GUID: &str = "CC8CED51-1A2B-4C3D-8E9F-001122334455";
    let scratch = Scratch::new("bootnext-own-esp");
    Esp::new().data_disk(&scratch, GUID, "Basic data partition", "WINDATA");
    let esp = Esp::new()
        .gpt(ESP_GUID)
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .copy("EFI/Microsoft/Boot/bootmgfw.efi", &efi("chasm-payload"))
        .file("EFI/BOOT/config.conf", config(""));
    let mut vm = Vm::boot(&scratch, &esp, resets());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    assert!(line.is_some_and(|l| l.contains(LOADER)), "{serial}");
    let log = log(&scratch);
    assert!(
        log.lines().any(|l| l.starts_with("note: BootNext Boot")),
        "{log}"
    );
    assert!(
        after_menu(&serial)
            .iter()
            .any(|l| l.contains("BdsDxe") && l.contains("Windows 11")),
        "{serial}"
    );
}

#[test]
fn a_scanned_windows_loader_is_started_by_the_firmware_too() {
    let scratch = Scratch::new("bootnext-scanned");
    Esp::new()
        .copy("EFI/Microsoft/Boot/bootmgfw.efi", &efi("chasm-payload"))
        .data_disk(&scratch, GUID, "Basic data partition", "WINDATA");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", "timeout 1\n");
    let mut vm = Vm::boot(&scratch, &esp, resets());
    let line = vm.wait_for(STARTED, Duration::from_secs(60));
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    assert!(line.is_some_and(|l| l.contains(LOADER)), "{serial}");
    let log = log(&scratch);
    assert!(
        log.lines().any(|l| l.starts_with("note: BootNext Boot")),
        "{log}"
    );
}
