//! Automatic boot assessment in the VM: an entry with a boot counter in its
//! file name has a try counted each time it starts, and once it has none
//! left the default gives way to the generation before it.

use std::time::Duration;

use chasm_vm::{Esp, Options, Scratch, Vm, efi, read_from_image};

/// Generations 9 and 10 on Chasm's own ESP, 10 with `counter` in its file
/// name; loader.conf names 10 as the default, as the NixOS module does.
fn esp(counter: &str) -> Esp {
    let entry = |generation: u32| {
        format!(
            "title NixOS\nversion Generation {generation}\nlinux /EFI/nixos/kernel-{generation}.efi\nsort-key nixos\n"
        )
    };
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", "timeout 20\nscanfor internal\n")
        .file(
            "loader/loader.conf",
            "timeout 1\ndefault nixos-generation-10.conf\n",
        )
        .file("loader/entries/nixos-generation-9.conf", entry(9))
        .file(
            &format!("loader/entries/nixos-generation-10{counter}.conf"),
            entry(10),
        )
        .copy("EFI/nixos/kernel-9.efi", &efi("chasm-payload"))
        .copy("EFI/nixos/kernel-10.efi", &efi("chasm-payload"))
}

fn started(vm: &Vm) -> String {
    vm.wait_for("chasm-payload started:", Duration::from_secs(15))
        .unwrap_or_else(|| panic!("nothing started\n{}", vm.serial()))
}

fn entry_exists(vm: &Vm, name: &str) -> bool {
    read_from_image(&vm.esp, &format!("loader/entries/{name}")).is_some()
}

#[test]
fn starting_a_counted_entry_counts_a_try_and_reports_where_its_file_went() {
    let scratch = Scratch::new("count-try");
    let mut vm = Vm::boot(&scratch, &esp("+3"), Options::default());
    assert!(
        started(&vm).contains(r"\EFI\nixos\kernel-10.efi"),
        "{}",
        vm.serial()
    );
    let path = vm.wait_for("chasm-payload LoaderBootCountPath:", Duration::from_secs(5));
    assert_eq!(
        path.as_deref().map(str::trim),
        Some(r"chasm-payload LoaderBootCountPath: \loader\entries\nixos-generation-10+2-1.conf"),
        "{}",
        vm.serial()
    );
    let selected = vm.wait_for("chasm-payload LoaderEntrySelected:", Duration::from_secs(5));
    assert_eq!(
        selected.as_deref().map(str::trim),
        Some("chasm-payload LoaderEntrySelected: nixos-generation-10.conf")
    );
    vm.wait_exit(Duration::from_secs(10));
    assert!(entry_exists(&vm, "nixos-generation-10+2-1.conf"));
    assert!(!entry_exists(&vm, "nixos-generation-10+3.conf"));
    // An entry without a counter is left as it is.
    assert!(entry_exists(&vm, "nixos-generation-9.conf"));
}

#[test]
fn a_generation_that_used_its_last_try_gives_way_to_the_one_before() {
    let scratch = Scratch::new("count-rollback");
    let mut vm = Vm::boot(&scratch, &esp("+1"), Options::default());
    assert!(
        started(&vm).contains(r"\EFI\nixos\kernel-10.efi"),
        "{}",
        vm.serial()
    );
    vm.wait_exit(Duration::from_secs(10));
    assert!(entry_exists(&vm, "nixos-generation-10+0-1.conf"));
    // It never got blessed: the next start picks generation 9.
    let vm = Vm::reboot(&scratch, Options::default());
    assert!(
        started(&vm).contains(r"\EFI\nixos\kernel-9.efi"),
        "{}",
        vm.serial()
    );
    let path = vm.wait_for("chasm-payload LoaderBootCountPath:", Duration::from_secs(3));
    assert_eq!(path, None, "generation 9 has no counter\n{}", vm.serial());
}
