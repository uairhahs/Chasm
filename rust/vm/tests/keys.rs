//! Seam: VM end-to-end, submenus and the keys beyond arrows and Enter,
//! typed on the VM's keyboard.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi};

const STARTED: &str = "chasm-payload started:";
const OPTIONS: &str = "chasm-payload options:";

const CONFIG: &str = r#"
timeout 5
menuentry Alpha {
    loader /EFI/payload/a.efi
    options "root=PARTUUID=5028fa50 quiet"
    submenuentry "Single user" {
        add_options "single"
    }
    submenuentry "Bravo's loader" {
        loader /EFI/payload/b.efi
    }
}
menuentry Bravo {
    loader /EFI/payload/b.efi
}
"#;

fn esp(config: &str) -> Esp {
    let payload = efi("chasm-payload");
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", format!("scanfor manual\n{config}"))
        .copy("EFI/payload/a.efi", &payload)
        .copy("EFI/payload/b.efi", &payload)
}

/// Boot, wait for the menu, type `keys`, and return the started payload's
/// path and the options it was given.
fn type_keys(name: &str, keys: &[&str]) -> (String, String) {
    let scratch = Scratch::new(name);
    let mut vm = Vm::boot(&scratch, &esp(CONFIG), Options::default());
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(60))
            .is_some(),
        "{}",
        vm.serial()
    );
    for key in keys {
        vm.key(key);
        std::thread::sleep(Duration::from_millis(150));
    }
    let started = vm.wait_for(STARTED, Duration::from_secs(10));
    let options = vm.wait_for(OPTIONS, Duration::from_secs(5));
    vm.wait_exit(Duration::from_secs(10));
    let serial = vm.serial();
    (
        started.unwrap_or_else(|| panic!("nothing started:\n{serial}")),
        options.unwrap_or_default(),
    )
}

#[test]
fn tab_opens_the_submenu_and_its_entry_adds_options() {
    let (started, options) = type_keys("keys-submenu", &["tab", "down", "ret"]);
    assert!(started.contains(r"\EFI\payload\a.efi"), "{started}");
    assert!(
        options.contains("root=PARTUUID=5028fa50 quiet single"),
        "{options}"
    );
}

#[test]
fn a_submenu_entry_can_use_another_loader() {
    let (started, _) = type_keys("keys-submenu-loader", &["tab", "down", "down", "ret"]);
    assert!(started.contains(r"\EFI\payload\b.efi"), "{started}");
}

#[test]
fn return_to_main_menu_goes_back_to_the_entry() {
    // End selects "Return to Main Menu"; Enter on it closes the submenu;
    // Enter again starts Alpha with its own options only.
    let (started, options) = type_keys("keys-submenu-return", &["tab", "end", "ret", "ret"]);
    assert!(started.contains(r"\EFI\payload\a.efi"), "{started}");
    assert!(
        options.contains("quiet") && !options.contains("single"),
        "{options}"
    );
}

#[test]
fn a_digit_starts_that_entry() {
    let (started, _) = type_keys("keys-digit", &["2"]);
    assert!(started.contains(r"\EFI\payload\b.efi"), "{started}");
}

#[test]
fn space_goes_back_and_does_not_start_anything() {
    let scratch = Scratch::new("keys-space");
    let config = CONFIG.replace("timeout 5", "timeout 1");
    let mut vm = Vm::boot(&scratch, &esp(&config), Options::default());
    assert!(
        vm.wait_for("chasm: menu", Duration::from_secs(60))
            .is_some()
    );
    vm.key("spc");
    assert_eq!(
        vm.wait_for(STARTED, Duration::from_secs(4)),
        None,
        "Space started something or the countdown kept running:\n{}",
        vm.serial()
    );
}
