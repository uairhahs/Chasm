//! The tools row: where tool binaries are searched for and what built-in
//! tools do. Search lists are RefindPlus's (`Main/global.h`, `Main/scan.h`, x64).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::config::Tool;

/// What choosing a tool does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Start the first binary found among `candidates`.
    Launch,
    Reboot,
    Shutdown,
    /// Set the boot-to-firmware flag, then reboot.
    Firmware,
    /// Return to the firmware's boot manager.
    Exit,
    /// Show the About screen.
    About,
    /// Put Chasm first in the firmware's boot order, then show the result.
    MakeDefault,
    /// Not supported by chasm; never shown.
    Unsupported,
}

const TOOL_LOCATIONS: &[&str] = &[r"EFI\tools", r"EFI\BOOT\tools"];
const MEMTEST_LOCATIONS: &[&str] = &[
    r"EFI\tools\memtest",
    r"EFI\tools\memtest86",
    r"EFI\tools\memtest86+",
    r"EFI\tools\memtest86p",
    r"EFI\memtest",
    r"EFI\memtest86",
    r"EFI\memtest86+",
    r"EFI\memtest86p",
    r"EFI\BOOT\tools\memtest",
    r"EFI\BOOT\tools\memtest86",
    r"EFI\BOOT\tools\memtest86+",
    r"EFI\BOOT\tools\memtest86p",
];
const SHELL_FILES: &[&str] = &[
    "shell.efi",
    "shell_x64.efi",
    "shellx64.efi",
    "x64_shell.efi",
];
const GDISK_FILES: &[&str] = &[
    "gdisk.efi",
    "gdisk_x64.efi",
    "gdiskx64.efi",
    "x64_gdisk.efi",
];
const MEMTEST_FILES: &[&str] = &[
    "bootx64.efi",
    "memtest.efi",
    "memtest86p.efi",
    "memtest86.efi",
    "memtestx64.efi",
    "memtest86px64.efi",
    "memtest86x64.efi",
    "memtest_x64.efi",
    "memtest86p_x64.efi",
    "memtest86_x64.efi",
    "x64_memtest.efi",
    "x64_memtest86p.efi",
    "x64_memtest86.efi",
];

/// Absolute paths (on chasm's volume) to try for `tool`, in order; empty for
/// tools that need no binary.
#[must_use]
pub fn candidates(tool: Tool) -> Vec<String> {
    let (dirs, files) = match tool {
        Tool::Shell => (TOOL_LOCATIONS, SHELL_FILES),
        Tool::Gdisk => (TOOL_LOCATIONS, GDISK_FILES),
        Tool::Memtest => (MEMTEST_LOCATIONS, MEMTEST_FILES),
        _ => return Vec::new(),
    };
    dirs.iter()
        .flat_map(|d| files.iter().map(move |f| format!("\\{d}\\{f}")))
        .collect()
}

#[must_use]
pub fn action(tool: Tool) -> Action {
    match tool {
        Tool::Shell | Tool::Gdisk | Tool::Memtest => Action::Launch,
        Tool::Reboot => Action::Reboot,
        Tool::Shutdown => Action::Shutdown,
        Tool::Firmware => Action::Firmware,
        Tool::Exit => Action::Exit,
        Tool::About => Action::About,
        Tool::MakeDefault => Action::MakeDefault,
    }
}

/// `EFI_OS_INDICATIONS_BOOT_TO_FW_UI`.
const BOOT_TO_FW_UI: u64 = 1;

/// The `OsIndications` value that asks for the firmware's setup on next boot.
#[must_use]
pub fn os_indications_for_firmware(current: Option<u64>) -> u64 {
    current.unwrap_or(0) | BOOT_TO_FW_UI
}

/// Whether `OsIndicationsSupported` allows booting to the firmware's setup.
#[must_use]
pub fn firmware_supported(supported: Option<u64>) -> bool {
    supported.is_some_and(|s| s & BOOT_TO_FW_UI != 0)
}
