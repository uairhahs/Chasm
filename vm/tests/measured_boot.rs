//! Seam: VM end-to-end with a software TPM, under Secure Boot. Starting
//! "Windows" through chasm's `BootNext` must leave the same PCRs as the
//! firmware starting it directly; chain-loading it from chasm does not.
//! The payload stands in for Windows Boot Manager: signed by a second db
//! key, as Windows is by Microsoft's while chasm is by the owner's. It
//! prints SHA-256 PCRs 0-7 and the event log as it starts.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chasm_vm::{Esp, Options, Scratch, Vm, efi, preset_vars_with, signed, signed_by_vendor};

const GUID: &str = "D0E8FF3D-C4C0-474F-B610-BECAD73FFE44";
const LOADER: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";

fn options() -> Options {
    Options {
        secure_boot: true,
        tpm: true,
        allow_reset: true,
        keep_vars: true,
        keep_boot_entries: true,
        ..Options::default()
    }
}

/// The firmware's Windows entry, short form as Windows' installer writes it.
fn windows_entry() -> Vec<u8> {
    fn node(kind: u8, sub: u8, data: &[u8]) -> Vec<u8> {
        let mut n = vec![kind, sub];
        n.extend(u16::try_from(4 + data.len()).unwrap().to_le_bytes());
        n.extend(data);
        n
    }
    let hex: String = GUID.chars().filter(char::is_ascii_hexdigit).collect();
    let b: Vec<u8> = (0..16)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    let guid = [
        b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15],
    ];
    let mut hd = Vec::new();
    hd.extend(1u32.to_le_bytes());
    hd.extend(2048u64.to_le_bytes());
    hd.extend(131_072u64.to_le_bytes());
    hd.extend(guid);
    hd.extend([2, 2]);
    let mut file: Vec<u8> = LOADER.encode_utf16().flat_map(u16::to_le_bytes).collect();
    file.extend([0, 0]);
    let path = [node(4, 1, &hd), node(4, 4, &file), node(0x7f, 0xff, &[])].concat();
    let mut e = Vec::new();
    e.extend(1u32.to_le_bytes());
    e.extend(u16::try_from(path.len()).unwrap().to_le_bytes());
    e.extend(
        "Windows Boot Manager"
            .encode_utf16()
            .flat_map(u16::to_le_bytes),
    );
    e.extend([0, 0]);
    e.extend(path);
    e.extend(b"WINDOWS\0");
    e
}

/// Boot the same disks and NVRAM; `boot_next` presets `BootNext` to the
/// Windows entry, as if the firmware had been told to start it directly.
/// Returns PCR number -> SHA-256 digest as the "Windows" payload saw them.
///
/// A boot that brings no PCRs is tried again in a fresh VM, three tries in
/// all. Under heavy host load (a CI runner, or many VMs on few cores) QEMU
/// 11.1 with swtpm now and then never delivers an answer swtpm did send:
/// the firmware's log stops at a TPM command (it waits up to 90 s), or
/// OVMF logs "Tpm2 is not ready for command!" and spins on a failed ASSERT
/// in `Tcg2Dxe` (QEMU's OVMF is a debug build). It happens in the native
/// boot too, where Chasm never runs. Each try keeps its firmware and swtpm
/// logs in its scratch directory (`CHASM_VM_KEEP=1`).
fn pcrs(name: &str, config: &str, boot_next: bool) -> BTreeMap<u32, String> {
    for attempt in 1..=3 {
        match boot_for_pcrs(&format!("{name}-{attempt}"), config, boot_next) {
            Ok(pcrs) => return pcrs,
            Err(why) if attempt < 3 => eprintln!("{name}: no PCRs; booting again\n{why}"),
            Err(why) => panic!("{name}: no PCRs in three tries\n{why}"),
        }
    }
    unreachable!()
}

/// One boot for [`pcrs`]; on failure, the serial console and the end of
/// the firmware's log.
fn boot_for_pcrs(
    name: &str,
    config: &str,
    boot_next: bool,
) -> Result<BTreeMap<u32, String>, String> {
    let scratch = Scratch::new(name);
    Esp::new()
        .copy(
            "EFI/Microsoft/Boot/bootmgfw.efi",
            &signed_by_vendor(&efi("chasm-payload")),
        )
        .data_disk(&scratch, GUID, "Basic data partition", "WINDATA");
    let mut vars = vec![("Boot0007", windows_entry())];
    if boot_next {
        vars.push(("BootNext", vec![0x07, 0x00]));
    }
    preset_vars_with(&scratch, true, &vars);
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &signed(&efi("chasm")))
        .file("EFI/BOOT/config.conf", config);
    let mut vm = Vm::boot(&scratch, &esp, options());
    let firmware_log = || {
        let log = std::fs::read(scratch.path().join("firmware.log")).unwrap_or_default();
        String::from_utf8_lossy(&log).into_owned()
    };
    let began = Instant::now();
    let line = loop {
        if let Some(line) = vm.wait_for("chasm-payload pcrs:", Duration::from_secs(1)) {
            break line;
        }
        let log = firmware_log();
        // A failed ASSERT halts the firmware for good: no need to wait.
        if log.contains("ASSERT") || began.elapsed() > Duration::from_secs(90) {
            let tail: Vec<&str> = log.lines().rev().take(15).collect();
            let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
            return Err(format!(
                "serial:\n{}\nfirmware log, last lines:\n{tail}",
                vm.serial()
            ));
        }
    };
    vm.wait_exit(Duration::from_secs(10));
    Ok(line
        .trim()
        .trim_start_matches("chasm-payload pcrs: ")
        .split(' ')
        .map(|p| {
            let (n, d) = p.split_once('=').unwrap();
            (n.parse().unwrap(), d.to_owned())
        })
        .collect())
}

fn config(extra: &str) -> String {
    format!(
        "timeout 1\n{extra}menuentry \"Windows 11\" {{\n    volume {GUID}\n    loader /EFI/Microsoft/Boot/bootmgfw.efi\n}}\n"
    )
}

fn differing(a: &BTreeMap<u32, String>, b: &BTreeMap<u32, String>) -> Vec<u32> {
    a.keys().filter(|k| a.get(k) != b.get(k)).copied().collect()
}

#[test]
fn windows_through_chasm_measures_the_same_as_a_native_boot() {
    let native = pcrs("measured-native", &config(""), true);
    let chasm = pcrs("measured-bootnext", &config(""), false);
    let chained = pcrs("measured-chained", &config("sync_trust none\n"), false);
    eprintln!("native  {native:?}\nchasm   {chasm:?}\nchained {chained:?}");
    assert_eq!(native.len(), 8);
    assert_eq!(
        differing(&native, &chasm),
        Vec::<u32>::new(),
        "BootNext vs native"
    );
    // Chain-loading measures chasm as a boot application (PCR 4) and its
    // signing key (PCR 7): the difference this feature removes.
    let changed = differing(&native, &chained);
    assert_eq!(changed, [4, 7]);
}
