//! Seam: VM end-to-end, absolute pointers (touchscreens). QEMU's usb-tablet
//! is not understood by edk2's `UsbMouseAbsolutePointerDxe`, which turns a USB
//! mouse's movement into absolute positions, starting mid-range. That still
//! exercises chasm's absolute-pointer path.

use std::time::Duration;

use chasm_core::layout::layout;
use chasm_core::menu::{AbsoluteRange, absolute_to_screen};
use chasm_vm::{Esp, Options, Scratch, Vm, efi, usb_pointer_drivers};

const CONFIG: &str = "\
timeout 2
enable_touch
default_selection Bravo
menuentry Alpha {
    loader /EFI/payload/a.efi
}
menuentry Bravo {
    loader /EFI/payload/b.efi
}
";

fn boot(name: &str) -> (Scratch, Vm) {
    let scratch = Scratch::new(name);
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{CONFIG}"))
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload)
        .copy(
            "EFI/BOOT/drivers_x64/UsbMouseAbsolutePointerDxe.efi",
            &usb_pointer_drivers().join("UsbMouseAbsolutePointerDxe.efi"),
        );
    let options = Options {
        usb_mouse: true,
        ..Options::default()
    };
    let vm = Vm::boot(&scratch, &esp, options);
    (scratch, vm)
}

/// "screen `WxH`" from chasm's menu line.
fn screen(line: &str) -> (i32, i32) {
    let size = line.split("screen ").nth(1).unwrap().trim_end_matches(')');
    let (w, h) = size.split_once('x').unwrap();
    (w.parse().unwrap(), h.parse().unwrap())
}

/// "chasm: touch device A..B x C..D".
fn range(line: &str) -> AbsoluteRange {
    let spec = line.split("touch device ").nth(1).unwrap();
    let (x, y) = spec.split_once(" x ").unwrap();
    let pair = |s: &str| {
        let (a, b) = s.trim().split_once("..").unwrap();
        (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap())
    };
    let (x, y) = (pair(x), pair(y));
    AbsoluteRange {
        min: (x.0, y.0),
        max: (x.1, y.1),
    }
}

fn rel(dx: i64, dy: i64) -> [String; 2] {
    [
        format!(r#"{{"type":"rel","data":{{"axis":"x","value":{dx}}}}}"#),
        format!(r#"{{"type":"rel","data":{{"axis":"y","value":{dy}}}}}"#),
    ]
}

fn btn(down: bool) -> String {
    format!(r#"{{"type":"btn","data":{{"down":{down},"button":"left"}}}}"#)
}

#[test]
fn only_the_real_device_is_read() {
    // Not the console splitter's merged copy of it.
    let (_scratch, vm) = boot("touch-found");
    let line = vm.wait_for("chasm: menu", Duration::from_secs(30));
    assert!(
        line.is_some_and(|l| l.contains("1 touch devices")),
        "{}",
        vm.serial()
    );
}

#[test]
fn idle_touch_reports_do_not_stop_the_countdown() {
    let (_scratch, mut vm) = boot("touch-idle");
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    for _ in 0..10 {
        vm.input(&[&btn(false)]);
        std::thread::sleep(Duration::from_millis(100));
    }
    let line = vm.wait_for("chasm-payload started:", Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\b.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn tapping_an_entry_starts_it() {
    let (_scratch, mut vm) = boot("touch-tap");
    let device = range(
        &vm.wait_for("chasm: touch device", Duration::from_secs(30))
            .unwrap_or_default(),
    );
    let size = screen(
        &vm.wait_for("chasm: menu", Duration::from_secs(30))
            .unwrap_or_default(),
    );
    let alpha = layout(size, 2, 0, None).entries[0];
    let target = (alpha.x + alpha.w / 2, alpha.y + alpha.h / 2);
    // The driver starts mid-range and adds mouse movement one count per unit.
    let start = (
        u64::midpoint(device.min.0, device.max.0),
        u64::midpoint(device.min.1, device.max.1),
    );
    let mut want = start;
    // Find the absolute position that maps onto the target pixel.
    let span = |min: u64, max: u64| max - min;
    want.0 = device.min.0
        + u64::try_from(target.0).unwrap() * span(device.min.0, device.max.0)
            / u64::try_from(size.0 - 1).unwrap();
    want.1 = device.min.1
        + u64::try_from(target.1).unwrap() * span(device.min.1, device.max.1)
            / u64::try_from(size.1 - 1).unwrap();
    assert!(
        absolute_to_screen(want, device, size)
            .is_some_and(|p| alpha.x <= p.0 && p.0 < alpha.x + alpha.w)
    );
    let dx = i64::try_from(want.0).unwrap() - i64::try_from(start.0).unwrap();
    let dy = i64::try_from(want.1).unwrap() - i64::try_from(start.1).unwrap();
    let [x, y] = rel(dx, dy);
    // Pointer input in the menu's first 300 ms is ignored (settling).
    std::thread::sleep(Duration::from_millis(500));
    vm.input(&[&x, &y]);
    std::thread::sleep(Duration::from_millis(200));
    vm.input(&[&btn(true)]);
    std::thread::sleep(Duration::from_millis(200));
    vm.input(&[&btn(false)]);
    let line = vm.wait_for("chasm-payload started:", Duration::from_secs(10));
    assert!(
        line.is_some_and(|l| l.contains(r"\EFI\payload\a.efi")),
        "{}",
        vm.serial()
    );
}
