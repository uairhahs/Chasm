//! Seam: VM end-to-end, the screen mode.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

fn menu_line(name: &str, extra: &str, options: Options) -> String {
    let scratch = Scratch::new(name);
    let esp = Esp::new().copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm")).file(
        "EFI/BOOT/config.conf",
        format!("timeout 0\n{extra}\nmenuentry A {{\n    loader /x.efi\n}}\n"),
    );
    let vm = Vm::boot(&scratch, &esp, options);
    vm.wait_for("chasm: menu", Duration::from_secs(30))
        .unwrap_or_else(|| vm.serial())
}

fn size(line: &str) -> (u32, u32) {
    let size = line
        .split("screen ")
        .nth(1)
        .unwrap_or("0x0)")
        .trim_end_matches(')');
    let (w, h) = size.split_once('x').unwrap();
    (w.parse().unwrap(), h.parse().unwrap())
}

#[test]
fn an_exact_size_is_set() {
    let line = menu_line("res-exact", "resolution 1024 768", Options::default());
    assert_eq!(size(&line), (1024, 768), "{line}");
}

#[test]
fn without_a_setting_the_largest_mode_is_used() {
    // OVMF starts at 1280x800 and offers larger modes; RefindPlus switches
    // to the largest, and so does chasm.
    let line = menu_line("res-default", "", Options::default());
    let (w, h) = size(&line);
    assert!(w + h > 1280 + 800, "{line}");
}
