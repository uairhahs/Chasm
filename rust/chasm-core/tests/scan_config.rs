//! Seam: the scanning settings in config.conf (RefindPlus `ReadConfig`:
//! `scanfor`, `dont_scan_*`, `also_scan_dirs`, `linux_prefixes`).

use chasm_core::config::{Config, ScanFor, parse};

fn conf(text: &str) -> Config {
    parse(text, &mut |_| None)
}

#[test]
fn scanfor_defaults_to_internal_external_optical_manual() {
    assert_eq!(
        conf("").scanfor,
        [
            ScanFor::Internal,
            ScanFor::External,
            ScanFor::Optical,
            ScanFor::Manual
        ]
    );
}

#[test]
fn scanfor_keeps_the_users_order_by_first_letter() {
    assert_eq!(
        conf("scanfor manual,external").scanfor,
        [ScanFor::Manual, ScanFor::External]
    );
    assert_eq!(
        conf("scanfor Ext Man").scanfor,
        [ScanFor::External, ScanFor::Manual]
    );
}

#[test]
fn scanfor_kinds_chasm_cannot_scan_are_reported() {
    let c = conf("scanfor manual,netboot,hdbios");
    assert_eq!(c.scanfor, [ScanFor::Manual]);
    assert!(c.ignored.iter().any(|(t, _)| t == "scanfor netboot"));
    assert!(c.ignored.iter().any(|(t, _)| t == "scanfor hdbios"));
}

#[test]
fn dont_scan_lists_replace_unless_they_start_with_plus() {
    let c = conf("dont_scan_dirs EFI/ubuntu,EFI\\arch\ndont_scan_files grubx64.efi");
    assert_eq!(c.dont_scan_dirs, ["EFI\\ubuntu", "EFI\\arch"]);
    assert_eq!(c.dont_scan_files, ["grubx64.efi"]);
    let c = conf("dont_scan_dirs EFI\\a\ndont_scan_dirs + EFI\\b\ndon't_scan_dirs EFI\\c");
    assert_eq!(c.dont_scan_dirs, ["EFI\\c"]);
    let c = conf("dont_scan_dirs EFI\\a\ndont_scan_dirs + EFI\\b");
    assert_eq!(c.dont_scan_dirs, ["EFI\\a", "EFI\\b"]);
}

#[test]
fn dont_scan_volumes_defaults_to_lrs_esp_and_is_replaced() {
    assert_eq!(conf("").dont_scan_volumes, ["LRS_ESP"]);
    assert_eq!(
        conf("dont_scan_volumes \"Recovery\",WinRE").dont_scan_volumes,
        ["Recovery", "WinRE"]
    );
}

#[test]
fn also_scan_dirs_and_linux_prefixes_are_read() {
    let c = conf("also_scan_dirs boot,ESP2:EFI/linux\nlinux_prefixes vmlinuz,linux");
    assert_eq!(c.also_scan_dirs, ["boot", "ESP2:EFI\\linux"]);
    assert_eq!(c.linux_prefixes, ["vmlinuz", "linux"]);
}

#[test]
fn scanning_settings_are_no_longer_reported_as_ignored() {
    let c = conf(
        "scanfor manual\ndont_scan_dirs EFI\\x\ndont_scan_files a.efi\ndont_scan_volumes V\nalso_scan_dirs boot\nlinux_prefixes vmlinuz",
    );
    assert!(c.ignored.is_empty(), "{:?}", c.ignored);
}

#[test]
fn linux_kernel_settings_default_on_and_can_be_turned_off() {
    let c = conf("");
    assert!(c.scan_all_linux_kernels && c.fold_linux_kernels);
    let c = conf("scan_all_linux_kernels false\nfold_linux_kernels off");
    assert!(!c.scan_all_linux_kernels && !c.fold_linux_kernels);
    assert!(c.ignored.is_empty(), "{:?}", c.ignored);
}

#[test]
fn a_menuentry_can_ask_for_its_snapshots() {
    let c = chasm_core::config::parse(
        "menuentry \"CachyOS\" {\n    loader /EFI/Linux/cachyos.efi\n    snapshots cachyos\n}\n",
        &mut |_| None,
    );
    assert_eq!(c.entries[0].snapshots.as_deref(), Some("cachyos"));
    assert!(
        c.ignored.iter().all(|(t, _)| t != "snapshots"),
        "{:?}",
        c.ignored
    );
}
