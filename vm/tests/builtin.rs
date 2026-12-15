//! Seam: VM end-to-end, the built-in theme and the About screen. A config
//! with no theme still gets a background, icons, a selection and text; the
//! About tool shows Chasm's emblem and goes back to the same menu.

use std::time::{Duration, Instant};

use chasm_core::layout::layout;
use chasm_vm::{Esp, Options, Scratch, Screen, Vm, efi};

/// `chasm_core::builtin::SCREEN_RGB`.
const ABYSS: [u8; 3] = [21, 18, 23];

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

/// Pixels in the rectangle `(x, y, w, h)` that are not the background.
fn inked(shot: &Screen, (x, y, w, h): (u32, u32, u32, u32)) -> usize {
    (y..y + h)
        .flat_map(|py| (x..x + w).map(move |px| (px, py)))
        .filter(|&(px, py)| shot.pixel(px, py) != ABYSS)
        .count()
}

/// Bright violet pixels: the lit floor of Chasm's emblem.
fn violet(shot: &Screen) -> usize {
    (0..shot.height)
        .flat_map(|y| (0..shot.width).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, b] = shot.pixel(x, y);
            b > 220 && r > 140 && r < 230 && g < 200 && b > g + 30
        })
        .count()
}

fn boot(scratch: &Scratch, config: &str) -> Vm {
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", config)
        .copy("EFI/payload/a.efi", &efi("chasm-payload"));
    let vm = Vm::boot(scratch, &esp, Options::default());
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    vm
}

#[test]
fn with_no_theme_the_built_in_one_draws_the_background_an_icon_and_the_title() {
    let scratch = Scratch::new("builtin-theme");
    let config = "timeout 0\nscanfor manual\nmenuentry Alpha {\n    loader /EFI/payload/a.efi\n}\n";
    let mut vm = boot(&scratch, config);
    let shot = screen_until(&mut vm, &scratch, |s| s.pixel(2, 2) == ABYSS);
    assert_eq!(shot.pixel(2, 2), ABYSS, "built-in background");
    let size = (
        i32::try_from(shot.width).unwrap(),
        i32::try_from(shot.height).unwrap(),
    );
    let l = layout(size, 1, 0, None);
    let tile = l.entries[0];
    let icon = l.big_icon;
    let inset = u32::try_from((tile.w - i32::try_from(icon).unwrap()) / 2).unwrap();
    let (x, y) = (
        u32::try_from(tile.x).unwrap() + inset,
        u32::try_from(tile.y).unwrap() + inset,
    );
    assert!(
        inked(&shot, (x, y, icon, icon)) > usize::try_from(icon * icon / 20).unwrap(),
        "a built-in icon in Alpha's tile"
    );
    let text_y = u32::try_from(l.text_y).unwrap();
    assert!(
        inked(&shot, (0, text_y, shot.width, 24)) > 50,
        "the built-in font draws the title"
    );
}

#[test]
fn the_about_tool_shows_the_emblem_and_any_key_returns_to_the_same_menu() {
    let scratch = Scratch::new("builtin-about");
    let config = "timeout 0\nscanfor manual\nshowtools about, shutdown\n\
                  menuentry Alpha {\n    loader /EFI/payload/a.efi\n}\n";
    let mut vm = boot(&scratch, config);
    let menu = screen_until(&mut vm, &scratch, |s| s.pixel(2, 2) == ABYSS);
    let menu_violet = violet(&menu);

    vm.key("a");
    let about = screen_until(&mut vm, &scratch, |s| violet(s) > menu_violet + 200);
    assert!(
        violet(&about) > menu_violet + 200,
        "the emblem's violet floor: {} on About, {menu_violet} on the menu",
        violet(&about)
    );
    assert_eq!(about.pixel(2, 2), ABYSS, "About keeps the background");

    vm.key("esc");
    let same = |s: &Screen| {
        (0..s.height)
            .step_by(5)
            .flat_map(|y| (0..s.width).step_by(5).map(move |x| (x, y)))
            .all(|(x, y)| s.pixel(x, y) == menu.pixel(x, y))
    };
    let back = screen_until(&mut vm, &scratch, same);
    assert!(same(&back), "Esc brings back the menu as it was");
}
