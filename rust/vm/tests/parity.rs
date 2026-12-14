//! Parity with the C builds: the same scenario on stock RefindPlus, the C
//! chasm and the Rust chasm. The C binaries come from arch-uki's
//! `refindplus/out` (override with `CHASM_STOCK_EFI` / `CHASM_C_EFI`); a
//! missing binary skips its test with a message.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chasm_vm::{Esp, Options, Scratch, Vm, efi, usb_pointer_drivers};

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

fn binary(var: &str, default: &str) -> Option<PathBuf> {
    let path = std::env::var_os(var).map_or_else(
        || PathBuf::from(std::env::var("HOME").unwrap()).join(default),
        PathBuf::from,
    );
    if path.exists() {
        Some(path)
    } else {
        eprintln!("SKIPPED: {} not found (set {var})", path.display());
        None
    }
}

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
    let Some(stock) = binary(
        "CHASM_STOCK_EFI",
        "Projects/arch-uki/refindplus/out/refindplus_x64.stock.efi",
    ) else {
        return;
    };
    assert_eq!(
        boot_with_idle_mouse("parity-stock", &stock, Duration::from_secs(20)),
        None
    );
}

#[test]
fn c_chasm_autoboots_while_a_mouse_sends_idle_reports() {
    let Some(c) = binary(
        "CHASM_C_EFI",
        "Projects/arch-uki/refindplus/out/run/x64_RefindPlus-Artefacts_REL/APP_xx_000---x64_RefindPlus_REL.efi",
    ) else {
        return;
    };
    let line = boot_with_idle_mouse("parity-c", &c, Duration::from_secs(30));
    assert!(line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")));
}

#[test]
fn rust_chasm_autoboots_while_a_mouse_sends_idle_reports() {
    let line = boot_with_idle_mouse("parity-rust", &efi("chasm"), Duration::from_secs(30));
    assert!(line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")));
}
