//! Seam: VM end-to-end, the built-in theme and the About screen. A config
//! with no theme still gets Chasm's banner, icons, a selection and text;
//! the About tool shows Chasm's details and goes back to the same menu.

use std::time::{Duration, Instant};

use chasm_core::layout::layout;
use chasm_vm::{Esp, Options, Scratch, Screen, Vm, efi};

/// `chasm_core::builtin::SCREEN_RGB`.
const ABYSS: [u8; 3] = [21, 18, 23];

/// Screenshots until `ok` holds or 20 s pass; the last screenshot either way.
fn screen_until(vm: &mut Vm, scratch: &Scratch, mut ok: impl FnMut(&Screen) -> bool) -> Screen {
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

/// The menu once all of it is drawn. The frame reaches the screen top to
/// bottom, so a screenshot can catch it half done: wait for two alike.
fn whole_menu(vm: &mut Vm, scratch: &Scratch) -> Screen {
    let mut last = None;
    screen_until(vm, scratch, |s| s.pixel(2, 2) == ABYSS);
    screen_until(vm, scratch, |s| {
        let same = last.as_ref() == Some(s);
        last = Some(s.clone());
        same
    })
}

/// Light pixels (icons and text) in the rectangle `(x, y, w, h)`; the
/// banner's background, terraces and glow are all dark.
fn inked(shot: &Screen, (x, y, w, h): (u32, u32, u32, u32)) -> usize {
    (y..y + h)
        .flat_map(|py| (x..x + w).map(move |px| (px, py)))
        .filter(|&(px, py)| shot.pixel(px, py).iter().all(|&c| c > 150))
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
fn with_no_theme_the_built_in_one_draws_the_banner_an_icon_and_the_title() {
    let scratch = Scratch::new("builtin-theme");
    let config = "timeout 0\nscanfor manual\nmenuentry Alpha {\n    loader /EFI/payload/a.efi\n}\n";
    let mut vm = boot(&scratch, config);
    let shot = whole_menu(&mut vm, &scratch);
    assert_eq!(shot.pixel(2, 2), ABYSS, "built-in background");
    assert!(
        inked(
            &shot,
            (0, 0, shot.width, u32::try_from(l_top(&shot)).unwrap())
        ) > 500,
        "the emblem and wordmark above the entry row"
    );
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

/// Top of the entry row for one entry on `shot`'s screen.
fn l_top(shot: &Screen) -> i32 {
    let size = (
        i32::try_from(shot.width).unwrap(),
        i32::try_from(shot.height).unwrap(),
    );
    layout(size, 1, 0, None).entries[0].y
}

#[test]
fn the_about_tool_shows_chasm_s_details_and_any_key_returns_to_the_same_menu() {
    let scratch = Scratch::new("builtin-about");
    let config = "timeout 0\nscanfor manual\nshowtools about, shutdown\n\
                  menuentry Alpha {\n    loader /EFI/payload/a.efi\n}\n";
    let mut vm = boot(&scratch, config);
    let menu = whole_menu(&mut vm, &scratch);
    // A band a quarter of the way in: empty on the menu (its tiles and title
    // are near the centre), crossed by the About screen's long credit line.
    let band = (
        menu.width / 4,
        menu.height / 4,
        menu.width / 10,
        menu.height / 2,
    );
    assert_eq!(inked(&menu, band), 0, "nothing light there on the menu");

    vm.key("a");
    let about = screen_until(&mut vm, &scratch, |s| inked(s, band) > 0);
    assert!(inked(&about, band) > 50, "About's credit line");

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
