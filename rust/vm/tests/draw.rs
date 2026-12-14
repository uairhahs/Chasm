//! Seam: VM end-to-end, drawing. chasm paints the menu through GOP; the test
//! checks QEMU screenshots at points the (host-tested) layout predicts.

use std::time::{Duration, Instant};

use chasm_core::layout::layout;
use chasm_vm::{Esp, Options, Scratch, Screen, Vm, efi, png_solid};

const BG: [u8; 3] = [21, 18, 23];
const RED: [u8; 4] = [200, 0, 0, 255];
const GREEN: [u8; 4] = [0, 200, 0, 255];

const CONFIG: &str = "\
timeout 0
screen_rgb 21 18 23
default_selection Bravo
menuentry Alpha {
    icon /EFI/icons/red.png
    loader /EFI/payload/a.efi
}
menuentry Bravo {
    icon /EFI/icons/green.png
    loader /EFI/payload/b.efi
}
";

/// Screenshots until `ok` holds or 20 s pass; the last screenshot either way.
fn screen_until(vm: &mut Vm, scratch: &Scratch, ok: impl Fn(&Screen) -> bool) -> Screen {
    let start = Instant::now();
    loop {
        let shot = vm.screenshot(scratch);
        if let Some(shot) = shot
            && (ok(&shot) || start.elapsed() > Duration::from_secs(20))
        {
            return shot;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn centre(r: chasm_core::menu::Rect) -> (u32, u32) {
    (
        u32::try_from(r.x + r.w / 2).unwrap(),
        u32::try_from(r.y + r.h / 2).unwrap(),
    )
}

#[test]
fn draws_the_background_colour_and_each_entry_icon_in_its_tile() {
    let scratch = Scratch::new("draw");
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", CONFIG)
        .file("EFI/icons/red.png", png_solid(128, 128, RED))
        .file("EFI/icons/green.png", png_solid(128, 128, GREEN))
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload);
    let mut vm = Vm::boot(&scratch, &esp, Options::default());
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    let shot = screen_until(&mut vm, &scratch, |s| s.pixel(2, 2) == BG);
    let size = (
        i32::try_from(shot.width).unwrap(),
        i32::try_from(shot.height).unwrap(),
    );
    let l = layout(size, 2, 0, None);
    let (ax, ay) = centre(l.entries[0]);
    let (bx, by) = centre(l.entries[1]);
    assert_eq!(shot.pixel(2, 2), BG, "background");
    assert_eq!(shot.pixel(ax, ay), [200, 0, 0], "Alpha's icon");
    assert_eq!(shot.pixel(bx, by), [0, 200, 0], "Bravo's icon");
}
