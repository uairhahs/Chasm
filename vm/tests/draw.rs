//! Seam: VM end-to-end, drawing. chasm paints the menu through GOP; the test
//! checks QEMU screenshots at points the (host-tested) layout predicts.

use std::time::{Duration, Instant};

use chasm_core::layout::layout;
use chasm_vm::{Esp, Options, Scratch, Screen, Vm, efi, png_solid, read_from_image};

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

/// Whether all of a frame on `BG` is on screen: it gets there top to bottom,
/// so its last lines have to be there too.
fn whole(s: &Screen) -> bool {
    s.pixel(2, 2) == BG && s.pixel(s.width - 3, s.height - 3) == BG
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
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{CONFIG}"))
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
    let shot = screen_until(&mut vm, &scratch, whole);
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

#[test]
fn moving_the_pointer_leaves_exactly_one_pointer_on_screen() {
    one_pointer("draw-pointer", "", false);
}

/// Whoever looks at the second screen uses the mouse there.
#[test]
fn the_pointer_is_on_the_second_screen_too() {
    one_pointer("draw-pointer-second", "resolution 1024 768\n", true);
}

/// Move the mouse and count the pointers on the first or the `second`
/// screen, which shows the first at its own size.
fn one_pointer(name: &str, top: &str, second: bool) {
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];
    let scratch = Scratch::new(name);
    let config = "timeout 0\nenable_mouse\nicons_dir /EFI/icons\nscreen_rgb 21 18 23\nmenuentry A {\n    loader /x.efi\n}\n";
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            format!("scanfor manual\n{top}{config}"),
        )
        .file("EFI/icons/mouse.png", png_solid(16, 16, MAGENTA))
        .copy(
            "EFI/BOOT/drivers_x64/UsbMouseDxe.efi",
            &chasm_vm::usb_pointer_drivers().join("UsbMouseDxe.efi"),
        );
    let mut vm = Vm::boot(
        &scratch,
        &esp,
        Options {
            usb_mouse: true,
            second_screen: second,
            ..Options::default()
        },
    );
    let line = vm
        .wait_for("chasm: menu", Duration::from_secs(30))
        .unwrap_or_else(|| vm.serial());
    assert!(line.contains("1 pointer devices"), "{line}");
    let rel =
        |axis: &str, v: i32| format!(r#"{{"type":"rel","data":{{"axis":"{axis}","value":{v}}}}}"#);
    let magenta = |s: &Screen| {
        (0..s.height)
            .flat_map(|y| (0..s.width).map(move |x| (x, y)))
            .filter(|&(x, y)| s.pixel(x, y) == [255, 0, 255])
            .count()
    };
    // Chasm ignores pointer input for its first 300 ms of menu and shows
    // the pointer only after 40 px of movement; on a slow host both moves
    // of a fixed pair can fall in that window. Move until it shows.
    let shoot = |vm: &mut Vm| {
        if second {
            vm.second_screenshot(&scratch)
        } else {
            vm.screenshot(&scratch)
        }
    };
    let start = std::time::Instant::now();
    let mut step = 40;
    let shown = loop {
        vm.input(&[&rel("x", step), &rel("y", step)]);
        std::thread::sleep(Duration::from_millis(300));
        if let Some(shot) = shoot(&mut vm)
            && magenta(&shot) > 0
        {
            break shot;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the pointer never showed"
        );
        step = -step;
    };
    let size = if second {
        (1024, 768)
    } else {
        (
            i32::try_from(shown.width).unwrap(),
            i32::try_from(shown.height).unwrap(),
        )
    };
    let pointer = (layout(size, 1, 0, None).pointer.pow(2)) as usize;
    // Moving again must leave exactly one pointer: none left behind.
    vm.input(&[&rel("x", -90), &rel("y", -90)]);
    let start = Instant::now();
    let mut count = 0;
    while count != pointer && start.elapsed() < Duration::from_secs(20) {
        count = shoot(&mut vm).map_or(0, |s| magenta(&s));
    }
    assert_eq!(count, pointer);
}

/// Two entries with icons; `bravo_loader` is Bravo's loader, chosen by a
/// 1 s countdown.
fn start_config(alpha_loader: &str, bravo_loader: &str, default: &str) -> String {
    format!(
        "timeout 1\nscreen_rgb 21 18 23\ndefault_selection {default}\n\
         menuentry Alpha {{\n    icon /EFI/icons/red.png\n    loader {alpha_loader}\n}}\n\
         menuentry Bravo {{\n    icon /EFI/icons/green.png\n    loader {bravo_loader}\n}}\n"
    )
}

fn start_esp(config: &str) -> Esp {
    let payload = efi("chasm-payload");
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{config}"))
        .file("EFI/icons/red.png", png_solid(128, 128, RED))
        .file("EFI/icons/green.png", png_solid(128, 128, GREEN))
        .copy("EFI/payload/slow.efi", &payload)
}

fn icon_centres(shot: &Screen) -> ((u32, u32), (u32, u32)) {
    let size = (
        i32::try_from(shot.width).unwrap(),
        i32::try_from(shot.height).unwrap(),
    );
    let l = layout(size, 2, 0, None);
    (centre(l.entries[0]), centre(l.entries[1]))
}

#[test]
fn the_screen_is_black_when_the_chosen_loader_runs() {
    // chasm shows the start screen while the loader loads, then fades to
    // black before starting it, so a graphics hand-over shows black.
    let scratch = Scratch::new("draw-starting");
    let config = start_config("/EFI/payload/missing.efi", "/EFI/payload/slow.efi", "Bravo");
    let mut vm = Vm::boot(&scratch, &start_esp(&config), Options::default());
    assert!(
        vm.wait_for("chasm-payload started", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    let shot = vm.screenshot(&scratch).expect("screenshot");
    let ((ax, ay), (bx, by)) = icon_centres(&shot);
    for (x, y, what) in [
        (2, 2, "corner"),
        (ax, ay, "Alpha's tile"),
        (bx, by, "Bravo's tile"),
        (shot.width / 2, by, "centre"),
    ] {
        assert_eq!(shot.pixel(x, y), [0, 0, 0], "{what}");
    }
}

#[test]
fn a_failed_start_returns_to_the_whole_menu() {
    let scratch = Scratch::new("draw-start-failed");
    let config = start_config("/EFI/payload/missing.efi", "/EFI/payload/slow.efi", "Alpha");
    let mut vm = Vm::boot(&scratch, &start_esp(&config), Options::default());
    assert!(
        vm.wait_for("missing.efi", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    let shot = screen_until(&mut vm, &scratch, |s| {
        let ((ax, ay), (bx, by)) = icon_centres(s);
        s.pixel(ax, ay) == [200, 0, 0] && s.pixel(bx, by) == [0, 200, 0]
    });
    let ((ax, ay), (bx, by)) = icon_centres(&shot);
    assert_eq!(shot.pixel(ax, ay), [200, 0, 0], "Alpha's icon is back");
    assert_eq!(shot.pixel(bx, by), [0, 200, 0], "Bravo's icon is back");
}

#[test]
fn f10_saves_what_is_on_screen_as_a_png() {
    let scratch = Scratch::new("draw-screenshot");
    let config = CONFIG.replace("timeout 0", "timeout 30");
    let payload = efi("chasm-payload");
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{config}"))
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
    let shot = screen_until(&mut vm, &scratch, whole);
    vm.key("f10");
    // Saved: the camera notice shows in the top-right corner (lower left of
    // its body, as the host test checks).
    let size = (
        i32::try_from(shot.width).unwrap(),
        i32::try_from(shot.height).unwrap(),
    );
    let notice = chasm_core::render::notice_area(shot.width, &layout(size, 2, 0, None));
    let body = (
        u32::try_from(notice.x + 6).unwrap(),
        u32::try_from(notice.y + notice.h * 3 / 4).unwrap(),
    );
    let with_notice = screen_until(&mut vm, &scratch, |s| {
        s.pixel(body.0, body.1) == [255, 255, 255]
    });
    assert_eq!(
        with_notice.pixel(body.0, body.1),
        [255, 255, 255],
        "camera notice"
    );
    assert!(
        !vm.serial().contains("saved screenshot"),
        "no console text over the menu"
    );
    vm.key("ret");
    assert!(
        vm.wait_for("chasm-payload started", Duration::from_secs(20))
            .is_some()
    );
    vm.wait_exit(Duration::from_secs(10));
    let png = chasm_vm::read_from_image(
        &scratch.path().join("esp.img"),
        "EFI/BOOT/screenshot_001.png",
    )
    .expect("screenshot on the ESP");
    let saved = chasm_core::render::Image::decode_png(&png).expect("a valid PNG");
    assert_eq!((saved.width(), saved.height()), (shot.width, shot.height));
    let at = |x: u32, y: u32| {
        let [r, g, b, _] = saved.pixel(x, y);
        [r, g, b]
    };
    let ((ax, ay), (bx, by)) = icon_centres(&shot);
    assert_eq!(at(2, 2), BG, "background");
    assert_eq!(at(ax, ay), [200, 0, 0], "Alpha's icon");
    assert_eq!(at(bx, by), shot.pixel(bx, by), "Bravo's tile as on screen");
}

/// A laptop with a dock, or a machine with two graphics cards: someone may
/// be looking at either screen.
#[test]
fn the_menu_is_on_a_smaller_second_screen() {
    let (first, second) = two_screens("smaller", "");
    assert!(second.width < first.width, "the copy was not shrunk");
}

/// The copy is then the first screen's picture, pixel for pixel.
#[test]
fn the_menu_is_on_a_bigger_second_screen() {
    let (first, second) = two_screens("bigger", "resolution 1024 768\n");
    assert!(second.width > first.width, "the copy has no room");
    let left = (second.width - first.width) / 2;
    let top = (second.height - first.height) / 2;
    for y in 0..first.height {
        for x in 0..first.width {
            assert_eq!(
                second.pixel(x + left, y + top),
                first.pixel(x, y),
                "at {x}, {y}"
            );
        }
    }
}

/// Both screens after the selection moved from Bravo to Alpha.
fn two_screens(name: &str, config: &str) -> (Screen, Screen) {
    let scratch = Scratch::new(&format!("draw-two-screens-{name}"));
    let esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            format!("scanfor manual\n{config}{CONFIG}"),
        )
        .copy("EFI/payload/a.efi", &efi("chasm-payload"));
    let options = Options {
        second_screen: true,
        ..Options::default()
    };
    let mut vm = Vm::boot(&scratch, &esp, options);
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(30))
            .is_some(),
        "{}",
        vm.serial()
    );
    std::thread::sleep(Duration::from_secs(2));
    let first = vm.screenshot(&scratch).expect("first screen");
    let second = vm.second_screenshot(&scratch).expect("second screen");
    let shown = |s: &Screen| (s.width, s.height, s.pixel(s.width / 2, s.height / 5) == BG);
    assert!(
        shown(&first).2 && shown(&second).2,
        "first {:?}, second {:?}\n{}",
        shown(&first),
        shown(&second),
        vm.serial()
    );
    // A change shows on both, and the copy is the first screen's picture.
    vm.key("left");
    std::thread::sleep(Duration::from_secs(1));
    let moved = vm.screenshot(&scratch).expect("first screen");
    let copy = vm.second_screenshot(&scratch).expect("second screen");
    let changed = (0..moved.height)
        .flat_map(|y| (0..moved.width).map(move |x| (x, y)))
        .filter(|&(x, y)| moved.pixel(x, y) != first.pixel(x, y))
        .count();
    assert!(changed > 0, "the selection didn't move");
    assert!(copy.pixel(2, 2) == BG || copy.width > moved.width);
    let differs = |s: &Screen| {
        (0..s.height).any(|y| (0..s.width).any(|x| s.pixel(x, y) != second.pixel(x, y)))
    };
    assert!(differs(&copy), "the copy didn't change");
    vm.key("ret");
    vm.wait_exit(Duration::from_secs(20));
    let log = read_from_image(&scratch.path().join("esp.img"), "EFI/BOOT/chasm.log")
        .map_or_else(String::new, |b| String::from_utf8_lossy(&b).into_owned());
    eprintln!("{name}: {log}");
    (moved, copy)
}
