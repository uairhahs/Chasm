//! Not a check: boots the laptop's real config and theme at the laptop's resolution and
//! saves a screenshot for a person to look at.
//!   cargo test -p chasm-vm --test preview -- --ignored
//! Output: target/vm/preview-laptop.ppm

use std::path::{Path, PathBuf};
use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

fn home(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap()).join(rel)
}

/// Add every file under `dir` to the ESP below `at`.
fn add_tree(mut esp: Esp, dir: &Path, at: &str) -> Esp {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = format!("{at}/{}", entry.file_name().to_string_lossy());
        esp = if path.is_dir() {
            add_tree(esp, &path, &name)
        } else {
            esp.copy(&name, &path)
        };
    }
    esp
}

#[test]
#[ignore = "produces a screenshot for review"]
fn preview_laptop() {
    let config = std::fs::read_to_string(home(
        "Projects/arch-uki/hosts/laptop/esp/EFI/refind/config.conf",
    ))
    .unwrap();
    let theme = home("Projects/rEFInd-rectilinear/rectilinear");
    let scratch = Scratch::new("preview");
    // chasm runs as \EFI\BOOT\BOOTX64.EFI, so the theme goes next to it for the
    // relative paths and under \EFI\refind for the absolute icon paths.
    let mut esp = Esp::new().copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm")).file(
        "EFI/BOOT/config.conf",
        format!("{config}\ntimeout 0\nresolution 3200 2000\n"),
    );
    esp = add_tree(esp, &theme, "EFI/BOOT/themes/rectilinear");
    esp = add_tree(esp, &theme, "EFI/refind/themes/rectilinear");
    esp = esp.copy(
        "EFI/refind/themes/rectilinear/icons/os_cachy_previous.png",
        &home("Projects/arch-uki/hosts/laptop/esp/EFI/refind/themes/rectilinear/icons/os_cachy_previous.png"),
    );
    let options = Options {
        resolution: Some((3200, 2000)),
        ..Options::default()
    };
    let mut vm = Vm::boot(&scratch, &esp, options);
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(60))
            .is_some(),
        "{}",
        vm.serial()
    );
    std::thread::sleep(Duration::from_secs(3));
    let shot = scratch.path().join("screen.ppm");
    let _ = vm.screenshot(&scratch);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/vm/preview-laptop.ppm");
    std::fs::copy(&shot, &out).unwrap();
    eprintln!(
        "{}\nsaved {}",
        vm.serial()
            .lines()
            .filter(|l| l.contains("chasm"))
            .collect::<Vec<_>>()
            .join("\n"),
        out.display()
    );
}

#[test]
#[ignore = "exploration: mouse on the laptop's config, screenshots for review"]
fn explore_laptop_mouse() {
    let config = std::fs::read_to_string(home(
        "Projects/arch-uki/hosts/laptop/esp/EFI/refind/config.conf",
    ))
    .unwrap();
    let theme = home("Projects/rEFInd-rectilinear/rectilinear");
    let scratch = Scratch::new("explore-mouse");
    let mut esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file(
            "EFI/BOOT/config.conf",
            format!("{config}\nresolution 3200 2000\n"),
        )
        .copy(
            "EFI/BOOT/drivers_x64/UsbMouseDxe.efi",
            &chasm_vm::usb_pointer_drivers().join("UsbMouseDxe.efi"),
        );
    esp = add_tree(esp, &theme, "EFI/BOOT/themes/rectilinear");
    esp = add_tree(esp, &theme, "EFI/refind/themes/rectilinear");
    esp = esp.copy(
        "EFI/refind/themes/rectilinear/icons/os_cachy_previous.png",
        &home("Projects/arch-uki/hosts/laptop/esp/EFI/refind/themes/rectilinear/icons/os_cachy_previous.png"),
    );
    let options = Options {
        resolution: Some((3200, 2000)),
        usb_mouse: true,
        ..Options::default()
    };
    let mut vm = Vm::boot(&scratch, &esp, options);
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(60))
            .is_some(),
        "{}",
        vm.serial()
    );
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/vm");
    let snap = |vm: &mut Vm, name: &str| {
        std::thread::sleep(Duration::from_millis(800));
        let _ = vm.screenshot(&scratch);
        std::fs::copy(
            scratch.path().join("screen.ppm"),
            out.join(format!("explore-{name}.ppm")),
        )
        .unwrap();
    };
    let rel =
        |axis: &str, v: i32| format!(r#"{{"type":"rel","data":{{"axis":"{axis}","value":{v}}}}}"#);
    snap(&mut vm, "0-menu");
    // Nudge so the pointer shows (it starts at the centre, over the entries).
    vm.input(&[&rel("x", 5)]);
    snap(&mut vm, "1-on-icons");
    for _ in 0..20 {
        vm.input(&[&rel("y", -20)]);
        std::thread::sleep(Duration::from_millis(30));
    }
    snap(&mut vm, "2-off-icons");
    for _ in 0..20 {
        vm.input(&[&rel("x", 20)]);
        std::thread::sleep(Duration::from_millis(30));
    }
    snap(&mut vm, "3-moved-further");
    for _ in 0..20 {
        vm.input(&[&rel("y", 20)]);
        std::thread::sleep(Duration::from_millis(30));
    }
    snap(&mut vm, "4-back-down");
    eprintln!("{}", vm.serial());
}
