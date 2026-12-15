//! Seam: config parsing, `menuentry` bodies beyond the laptop's own: what a
//! stanza passes to its loader, `disabled`, and `submenuentry`. Expected
//! values follow RefindPlus's docs (`config.conf-sample`) and, where its
//! parser agrees, `Main/config.c` (`InitializeStanza`, `AddSubmenu`).

use chasm_core::config::{self, Config, Ignored};

fn parse(text: &str) -> Config {
    config::parse(text, &mut |_| None)
}

/// The sample config's Arch stanza, enabled.
const ARCH: &str = r#"
menuentry "Arch Linux" {
    ostype Linux
    volume   "Arch Linux"
    loader   /boot/vmlinuz-linux
    initrd   /boot/initramfs-linux.img
    options  "root=PARTUUID=5028fa50 rw add_efi_memmap"
    submenuentry "Boot using fallback initramfs" {
        initrd /boot/initramfs-linux-fallback.img
    }
    submenuentry "Boot to terminal" {
        add_options "systemd.unit=multi-user.target"
    }
}
"#;

#[test]
fn options_and_initrd_become_the_loaders_command_line() {
    let config = parse(ARCH);
    let boot = config.entries[0].boot();
    assert_eq!(boot.loader.as_deref(), Some(r"\boot\vmlinuz-linux"));
    assert_eq!(
        boot.options.as_deref(),
        Some(r"root=PARTUUID=5028fa50 rw add_efi_memmap initrd=\boot\initramfs-linux.img")
    );
}

#[test]
fn an_initrd_alone_is_the_whole_command_line() {
    let config = parse("menuentry m {\n loader \\k.efi\n initrd \\i.img\n}\n");
    assert_eq!(
        config.entries[0].boot().options.as_deref(),
        Some(r"initrd=\i.img")
    );
}

#[test]
fn no_options_and_no_initrd_pass_nothing() {
    let config = parse("menuentry m {\n loader \\k.efi\n}\n");
    assert_eq!(config.entries[0].boot().options, None);
}

#[test]
fn the_last_options_and_initrd_lines_win() {
    let config = parse(
        "menuentry m {\n loader \\k.efi\n options a\n options b\n initrd \\1\n initrd \\2\n}\n",
    );
    assert_eq!(
        config.entries[0].boot().options.as_deref(),
        Some(r"b initrd=\2")
    );
}

#[test]
fn disabled_entries_are_left_out() {
    let config = parse(
        "menuentry off {\n disabled\n loader \\a.efi\n}\nmenuentry on {\n loader \\b.efi\n}\n",
    );
    let titles: Vec<_> = config.entries.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["on"]);
}

#[test]
fn disabled_inside_a_submenu_disables_the_whole_entry_as_in_refindplus() {
    let config = parse("menuentry m {\n loader \\a.efi\n submenuentry s {\n disabled\n }\n}\n");
    assert!(config.entries.is_empty(), "{:?}", config.entries);
}

#[test]
fn submenus_are_read_in_order() {
    let config = parse(ARCH);
    let titles: Vec<_> = config.entries[0]
        .submenus
        .iter()
        .map(|s| s.title.as_str())
        .collect();
    assert_eq!(
        titles,
        ["Boot using fallback initramfs", "Boot to terminal"]
    );
}

/// RefindPlus copies the entry before its `options` are stored, so its
/// submenus lose them (the sample's fallback entry would boot without
/// `root=`). chasm follows the docs: submenus start from the whole entry.
#[test]
fn a_submenu_keeps_the_entrys_options_and_swaps_the_initrd() {
    let config = parse(ARCH);
    let boot = config.entries[0].submenu_boot(0);
    assert_eq!(boot.loader.as_deref(), Some(r"\boot\vmlinuz-linux"));
    assert_eq!(
        boot.options.as_deref(),
        Some(r"root=PARTUUID=5028fa50 rw add_efi_memmap initrd=\boot\initramfs-linux-fallback.img")
    );
}

#[test]
fn add_options_appends_to_the_entrys_options() {
    let config = parse(ARCH);
    let boot = config.entries[0].submenu_boot(1);
    assert_eq!(
        boot.options.as_deref(),
        Some(
            r"root=PARTUUID=5028fa50 rw add_efi_memmap systemd.unit=multi-user.target initrd=\boot\initramfs-linux.img"
        )
    );
}

#[test]
fn a_submenus_own_options_and_loader_replace_the_entrys() {
    let config = parse(
        "menuentry m {\n loader \\a.efi\n options x\n submenuentry s {\n loader \\b.efi\n options y\n add_options z\n }\n}\n",
    );
    let boot = config.entries[0].submenu_boot(0);
    assert_eq!(boot.loader.as_deref(), Some(r"\b.efi"));
    assert_eq!(boot.options.as_deref(), Some("y z"));
}

#[test]
fn a_submenu_after_the_options_line_or_before_it_gets_the_same_options() {
    let before = parse("menuentry m {\n loader \\a.efi\n submenuentry s {\n }\n options x\n}\n");
    let after = parse("menuentry m {\n loader \\a.efi\n options x\n submenuentry s {\n }\n}\n");
    assert_eq!(
        before.entries[0].submenu_boot(0),
        after.entries[0].submenu_boot(0)
    );
    assert_eq!(
        after.entries[0].submenu_boot(0).options.as_deref(),
        Some("x")
    );
}

#[test]
fn a_submenu_can_name_its_own_volume() {
    let config = parse(
        "menuentry m {\n volume A\n loader \\a.efi\n submenuentry s {\n volume B\n }\n submenuentry t {\n }\n}\n",
    );
    let entry = &config.entries[0];
    assert_eq!(entry.submenu_boot(0).volume, ["B"]);
    assert_eq!(entry.submenu_boot(1).volume, ["A"]);
}

#[test]
fn graphics_is_read_for_entries_and_submenus() {
    let config = parse(
        "menuentry m {\n loader \\a.efi\n graphics on\n submenuentry s {\n graphics off\n }\n submenuentry t {\n }\n}\n",
    );
    let entry = &config.entries[0];
    assert_eq!(entry.graphics, Some(true));
    assert_eq!(entry.submenu_boot(0).graphics, Some(false));
    assert_eq!(entry.submenu_boot(1).graphics, Some(true));
}

#[test]
fn add_options_outside_a_submenu_is_reported_misplaced() {
    let config = parse("menuentry m {\n loader \\a.efi\n add_options x\n}\n");
    assert_eq!(
        config.ignored,
        [("add_options".to_owned(), Ignored::Misplaced)]
    );
    assert_eq!(config.entries[0].boot().options, None);
}

#[test]
fn stanza_fields_chasm_applies_are_not_reported() {
    let config = parse("menuentry m {\n loader \\a.efi\n options x\n initrd \\i\n disabled\n}\n");
    assert!(config.ignored.is_empty(), "{:?}", config.ignored);
}
