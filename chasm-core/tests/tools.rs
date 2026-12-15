//! Seam: tools. Where each tool's binary is searched for, and what the
//! firmware tool writes; values from RefindPlus's global.h and scan.h.

use chasm_core::config::Tool;
use chasm_core::tools::{self, Action};

#[test]
fn the_shell_is_searched_for_in_the_tools_folders_in_refindplus_order() {
    let paths = tools::candidates(Tool::Shell);
    assert_eq!(
        paths.first().map(String::as_str),
        Some(r"\EFI\tools\shell.efi")
    );
    assert_eq!(
        paths.get(1).map(String::as_str),
        Some(r"\EFI\tools\shell_x64.efi")
    );
    assert_eq!(
        paths.last().map(String::as_str),
        Some(r"\EFI\BOOT\tools\x64_shell.efi")
    );
    assert_eq!(paths.len(), 2 * 4);
}

#[test]
fn gdisk_uses_its_own_names() {
    assert!(tools::candidates(Tool::Gdisk).contains(&r"\EFI\tools\gdiskx64.efi".to_owned()));
}

#[test]
fn memtest_is_searched_for_in_its_twelve_folders() {
    let paths = tools::candidates(Tool::Memtest);
    assert_eq!(
        paths.first().map(String::as_str),
        Some(r"\EFI\tools\memtest\bootx64.efi")
    );
    assert!(paths.contains(&r"\EFI\memtest86+\memtest86p_x64.efi".to_owned()));
    assert_eq!(paths.len(), 12 * 13);
}

#[test]
fn built_in_tools_need_no_binary() {
    for tool in [Tool::Reboot, Tool::Shutdown, Tool::Firmware, Tool::Exit] {
        assert!(tools::candidates(tool).is_empty(), "{tool:?}");
    }
}

#[test]
fn each_tool_maps_to_its_action() {
    assert_eq!(tools::action(Tool::Reboot), Action::Reboot);
    assert_eq!(tools::action(Tool::Shutdown), Action::Shutdown);
    assert_eq!(tools::action(Tool::Firmware), Action::Firmware);
    assert_eq!(tools::action(Tool::Exit), Action::Exit);
    assert_eq!(tools::action(Tool::About), Action::About);
    assert_eq!(tools::action(Tool::Shell), Action::Launch);
}

#[test]
fn booting_to_firmware_adds_the_flag_and_keeps_the_others() {
    // EFI_OS_INDICATIONS_BOOT_TO_FW_UI is bit 0 (UEFI 2.10, 8.5.4).
    assert_eq!(tools::os_indications_for_firmware(None), 1);
    assert_eq!(tools::os_indications_for_firmware(Some(0x40)), 0x41);
}

#[test]
fn firmware_is_offered_only_when_supported() {
    assert!(tools::firmware_supported(Some(0x1)));
    assert!(!tools::firmware_supported(Some(0x40)));
    assert!(!tools::firmware_supported(None));
}

#[test]
fn tools_have_refindplus_titles() {
    use chasm_core::config::Tool;
    // RefindPlus Main/scan.h LABEL_*, with chasm's own name for About/Exit.
    assert_eq!(Tool::Shell.title(), "UEFI Shell");
    assert_eq!(Tool::Gdisk.title(), "GDisk Tool");
    assert_eq!(Tool::Memtest.title(), "MemTest Tool");
    assert_eq!(Tool::Reboot.title(), "System Restart");
    assert_eq!(Tool::Shutdown.title(), "System Shutdown");
    assert_eq!(Tool::Firmware.title(), "Firmware Reboot");
    assert_eq!(Tool::About.title(), "About Chasm");
    assert_eq!(Tool::Exit.title(), "Exit Chasm");
}
