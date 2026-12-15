//! Not checks: boot a real config and theme at 3200x2000 and save screenshots
//! for a person to look at. Paths come from the environment:
//! - `CHASM_PREVIEW_CONFIG`: the `config.conf` to boot
//! - `CHASM_PREVIEW_THEME`: the theme directory (installed as `themes/rectilinear`)
//! - `CHASM_PREVIEW_REFIND` (optional): a directory laid over `\EFI\refind` (extra icons)
//!
//! Run: `cargo test -p chasm-vm --test preview -- --ignored`
//! Output: `target/vm/preview.ppm`, `target/vm/explore-*.ppm`

use std::path::{Path, PathBuf};
use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

fn var(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("set {name}")))
}

/// The real config and theme on an ESP, chasm as `\EFI\BOOT\BOOTX64.EFI`:
/// the theme goes next to it for relative paths and under `\EFI\refind`
/// for absolute icon paths. `extra` is appended to the config.
fn real_esp(extra: &str) -> Esp {
    let config = std::fs::read_to_string(var("CHASM_PREVIEW_CONFIG")).unwrap();
    let theme = var("CHASM_PREVIEW_THEME");
    let mut esp = Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("{config}\n{extra}"));
    esp = add_tree(esp, &theme, "EFI/BOOT/themes/rectilinear");
    esp = add_tree(esp, &theme, "EFI/refind/themes/rectilinear");
    if let Ok(refind) = std::env::var("CHASM_PREVIEW_REFIND") {
        esp = add_tree(esp, Path::new(&refind), "EFI/refind");
    }
    esp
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
fn preview() {
    let scratch = Scratch::new("preview");
    let esp = real_esp("timeout 0\nresolution 3200 2000\n");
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
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/vm/preview.ppm");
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
#[ignore = "exploration: mouse on a real config, screenshots for review"]
fn explore_mouse() {
    let scratch = Scratch::new("explore-mouse");
    let esp = real_esp("resolution 3200 2000\n").copy(
        "EFI/BOOT/drivers_x64/UsbMouseDxe.efi",
        &chasm_vm::usb_pointer_drivers().join("UsbMouseDxe.efi"),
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

#[test]
#[ignore = "produces a screenshot of a submenu for review"]
fn preview_submenu() {
    let scratch = Scratch::new("preview-submenu");
    let extra = r#"
timeout 0
resolution 3200 2000
default_selection "Arch Linux"
menuentry "Arch Linux" {
    icon /EFI/refind/themes/rectilinear/icons/os_arch.png
    loader /EFI/Linux/arch.efi
    submenuentry "Fallback initramfs" {
        add_options "rd.emergency"
    }
    submenuentry "Single user" {
        add_options "single"
    }
}
"#;
    let options = Options {
        resolution: Some((3200, 2000)),
        ..Options::default()
    };
    let mut vm = Vm::boot(&scratch, &real_esp(extra), options);
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(60))
            .is_some(),
        "{}",
        vm.serial()
    );
    std::thread::sleep(Duration::from_secs(2));
    vm.key("tab");
    vm.key("down");
    std::thread::sleep(Duration::from_secs(2));
    let _ = vm.screenshot(&scratch);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/vm/preview-submenu.ppm");
    std::fs::copy(scratch.path().join("screen.ppm"), &out).unwrap();
    eprintln!("saved {}", out.display());
}
