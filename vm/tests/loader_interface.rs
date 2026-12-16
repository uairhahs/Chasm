//! systemd's Boot Loader Interface in the VM: the variables `bootctl` and
//! `systemctl reboot --boot-loader-entry=` set are honoured, and what Chasm
//! reports is readable by what it starts.

use std::time::Duration;

use chasm_vm::{Esp, LOADER, Options, Scratch, Vm, efi, preset_guid_vars, utf16};

/// Two NixOS generations on Chasm's own ESP; menu with a long countdown.
fn nixos_esp() -> Esp {
    let entry = |generation: u32| {
        format!(
            "title NixOS\nversion Generation {generation}\nlinux /EFI/nixos/kernel-{generation}.efi\noptions init=/nix/store/s{generation}/init\nsort-key nixos\n"
        )
    };
    Esp::new()
        .copy("EFI/BOOT/BOOTX64.EFI", &efi("chasm"))
        .file("EFI/BOOT/config.conf", "timeout 20\nscanfor internal\n")
        .file("loader/entries/nixos-generation-9.conf", entry(9))
        .file("loader/entries/nixos-generation-10.conf", entry(10))
        .copy("EFI/nixos/kernel-9.efi", &efi("chasm-payload"))
        .copy("EFI/nixos/kernel-10.efi", &efi("chasm-payload"))
}

fn options() -> Options {
    Options {
        keep_vars: true,
        ..Options::default()
    }
}

#[test]
fn a_one_shot_entry_starts_straight_away_and_is_reported_as_selected() {
    let scratch = Scratch::new("bli-oneshot");
    preset_guid_vars(
        &scratch,
        false,
        &[(
            LOADER,
            "LoaderEntryOneShot",
            utf16("nixos-generation-9.conf"),
        )],
    );
    let vm = Vm::boot(&scratch, &nixos_esp(), options());
    // Well inside the 20 s countdown: no menu wait.
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(12));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\nixos\kernel-9.efi")),
        "{}",
        vm.serial()
    );
    let selected = vm.wait_for("chasm-payload LoaderEntrySelected:", Duration::from_secs(5));
    assert_eq!(
        selected.as_deref().map(str::trim),
        Some("chasm-payload LoaderEntrySelected: nixos-generation-9.conf")
    );
    let info = vm.wait_for("chasm-payload LoaderInfo:", Duration::from_secs(5));
    assert!(
        info.is_some_and(|l| l.contains("Chasm ")),
        "{}",
        vm.serial()
    );
}

#[test]
fn a_default_entry_and_timeout_set_by_the_os_are_used() {
    let scratch = Scratch::new("bli-default");
    preset_guid_vars(
        &scratch,
        false,
        &[
            (LOADER, "LoaderEntryDefault", utf16("nixos-generation-9*")),
            (LOADER, "LoaderConfigTimeout", utf16("1")),
        ],
    );
    let vm = Vm::boot(&scratch, &nixos_esp(), options());
    // The OS's 1 s timeout replaces config.conf's 20 s.
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(12));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\nixos\kernel-9.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn without_requests_the_newest_generation_is_selected() {
    let scratch = Scratch::new("bli-none");
    preset_guid_vars(
        &scratch,
        false,
        &[(LOADER, "LoaderConfigTimeout", utf16("1"))],
    );
    let vm = Vm::boot(&scratch, &nixos_esp(), options());
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(12));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\nixos\kernel-10.efi")),
        "{}",
        vm.serial()
    );
    let selected = vm.wait_for("chasm-payload LoaderEntrySelected:", Duration::from_secs(5));
    assert_eq!(
        selected.as_deref().map(str::trim),
        Some("chasm-payload LoaderEntrySelected: nixos-generation-10.conf")
    );
}

#[test]
fn loader_conf_names_the_default_and_its_timeout() {
    let scratch = Scratch::new("bli-loader-conf");
    let esp = nixos_esp().file(
        "loader/loader.conf",
        "timeout 1\ndefault nixos-generation-9.conf\n",
    );
    let vm = Vm::boot(&scratch, &esp, Options::default());
    let started = vm.wait_for("chasm-payload started:", Duration::from_secs(12));
    assert!(
        started.is_some_and(|l| l.contains(r"\EFI\nixos\kernel-9.efi")),
        "{}",
        vm.serial()
    );
}

#[test]
fn boot_loader_times_are_reported_for_systemd_analyze() {
    let scratch = Scratch::new("bli-times");
    preset_guid_vars(
        &scratch,
        false,
        &[(
            LOADER,
            "LoaderEntryOneShot",
            utf16("nixos-generation-10.conf"),
        )],
    );
    let vm = Vm::boot(&scratch, &nixos_esp(), options());
    let usec = |name: &str| -> u64 {
        let prefix = format!("chasm-payload {name}: ");
        let line = vm
            .wait_for(&prefix, Duration::from_secs(12))
            .unwrap_or_else(|| panic!("no {name}:\n{}", vm.serial()));
        let value = line.trim().strip_prefix(&prefix).unwrap_or_default();
        value
            .parse()
            .unwrap_or_else(|_| panic!("{name} is not a number: {value:?}"))
    };
    let init = usec("LoaderTimeInitUSec");
    let exec = usec("LoaderTimeExecUSec");
    // Microseconds since reset: the firmware took some time before Chasm,
    // and Chasm some before the loader, but not minutes.
    assert!(init > 0, "init {init}");
    assert!(exec > init, "init {init}, exec {exec}");
    assert!(exec < 120_000_000, "exec {exec}");
}
