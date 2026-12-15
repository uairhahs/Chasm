//! Seam: starting a loader through the firmware (`BootNext`). Firmware boot
//! entries (`Boot####`, UEFI spec 3.1.3 `EFI_LOAD_OPTION`) in, the number to
//! put in `BootNext` out. Built byte by byte here so the tests don't share
//! the code they check.

use chasm_core::bootnext::{self, LoadOption};
use chasm_core::config::{self, Config, SyncTrust};

/// GUID text as the firmware shows it, and its mixed-endian bytes.
const GUID: &str = "cc8ced51-1a2b-4c3d-8e9f-001122334455";
const GUID_BYTES: [u8; 16] = [
    0x51, 0xed, 0x8c, 0xcc, 0x2b, 0x1a, 0x3d, 0x4c, 0x8e, 0x9f, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55,
];

fn node(kind: u8, sub: u8, data: &[u8]) -> Vec<u8> {
    let len = u16::try_from(4 + data.len()).unwrap();
    let mut n = vec![kind, sub];
    n.extend(len.to_le_bytes());
    n.extend(data);
    n
}

fn hd(signature: [u8; 16], gpt: bool) -> Vec<u8> {
    let mut d = Vec::new();
    d.extend(1u32.to_le_bytes()); // partition number
    d.extend(2048u64.to_le_bytes()); // start
    d.extend(204_800u64.to_le_bytes()); // size
    d.extend(signature);
    d.push(2); // GPT
    d.push(if gpt { 2 } else { 1 }); // signature type: 2 = GUID, 1 = MBR
    node(4, 1, &d)
}

fn file(path: &str) -> Vec<u8> {
    let mut d: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
    d.extend([0, 0]);
    node(4, 4, &d)
}

fn end() -> Vec<u8> {
    node(0x7f, 0xff, &[])
}

/// An `EFI_LOAD_OPTION` as Windows' installer writes one.
fn load_option(description: &str, path: &[u8], optional: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(1u32.to_le_bytes()); // LOAD_OPTION_ACTIVE
    b.extend(u16::try_from(path.len()).unwrap().to_le_bytes());
    b.extend(description.encode_utf16().flat_map(u16::to_le_bytes));
    b.extend([0, 0]);
    b.extend(path);
    b.extend(optional);
    b
}

fn windows_path() -> Vec<u8> {
    [
        hd(GUID_BYTES, true),
        file(r"\EFI\Microsoft\Boot\bootmgfw.efi"),
        end(),
    ]
    .concat()
}

#[test]
fn a_windows_boot_entry_is_read() {
    let bytes = load_option("Windows Boot Manager", &windows_path(), b"WINDOWS\0");
    let option = LoadOption::decode(&bytes).unwrap();
    assert_eq!(option.attributes, 1);
    assert_eq!(option.description, "Windows Boot Manager");
    assert_eq!(option.device_path, windows_path());
    assert_eq!(option.optional_data, b"WINDOWS\0");
    assert_eq!(option.partition_guid().as_deref(), Some(GUID));
    assert_eq!(
        option.file_path().as_deref(),
        Some(r"\EFI\Microsoft\Boot\bootmgfw.efi")
    );
}

#[test]
fn encoding_gives_back_the_same_bytes() {
    let bytes = load_option("Windows Boot Manager", &windows_path(), b"WINDOWS\0");
    assert_eq!(LoadOption::decode(&bytes).unwrap().encode(), bytes);
}

#[test]
fn truncated_or_inconsistent_entries_are_refused() {
    let bytes = load_option("Windows Boot Manager", &windows_path(), &[]);
    for cut in [0, 3, 6, 10, bytes.len() - 1] {
        assert!(LoadOption::decode(&bytes[..cut]).is_none(), "cut at {cut}");
    }
    let mut bad = bytes.clone();
    bad[4] = 0xff; // device path longer than the entry
    assert!(LoadOption::decode(&bad).is_none());
}

#[test]
fn a_long_form_path_with_the_disk_before_the_partition_is_understood() {
    let pci = node(1, 1, &[0, 0x1f]);
    let path = [
        node(2, 1, &[0; 8]),
        pci,
        hd(GUID_BYTES, true),
        file(r"\EFI\x.efi"),
        end(),
    ]
    .concat();
    let option = LoadOption::decode(&load_option("x", &path, &[])).unwrap();
    assert_eq!(option.partition_guid().as_deref(), Some(GUID));
    assert_eq!(option.file_path().as_deref(), Some(r"\EFI\x.efi"));
}

#[test]
fn an_mbr_partition_has_no_guid() {
    let path = [hd(GUID_BYTES, false), file(r"\a.efi"), end()].concat();
    let option = LoadOption::decode(&load_option("x", &path, &[])).unwrap();
    assert_eq!(option.partition_guid(), None);
}

fn options(entries: &[(u16, Vec<u8>)]) -> Vec<(u16, LoadOption)> {
    entries
        .iter()
        .map(|(n, path)| {
            (
                *n,
                LoadOption::decode(&load_option("x", path, &[])).unwrap(),
            )
        })
        .collect()
}

#[test]
fn the_existing_entry_for_the_loader_is_found_ignoring_case_and_slashes() {
    let other = [
        hd(GUID_BYTES, true),
        file(r"\EFI\refind\chasm_x64.efi"),
        end(),
    ]
    .concat();
    let list = options(&[(0x0002, other), (0x0000, windows_path())]);
    let upper = GUID.to_ascii_uppercase();
    assert_eq!(
        bootnext::find_entry(&list, &upper, "/efi/microsoft/boot/BOOTMGFW.EFI"),
        Some(0x0000)
    );
}

#[test]
fn an_entry_on_another_partition_is_not_used() {
    let list = options(&[(0x0000, windows_path())]);
    assert_eq!(
        bootnext::find_entry(
            &list,
            "00000000-0000-0000-0000-000000000000",
            r"\EFI\Microsoft\Boot\bootmgfw.efi"
        ),
        None
    );
}

#[test]
fn a_new_entry_takes_the_lowest_free_number() {
    assert_eq!(bootnext::free_number(&[0, 1, 3]), Some(2));
    assert_eq!(bootnext::free_number(&[]), Some(0));
    let all: Vec<u16> = (0..=u16::MAX).collect();
    assert_eq!(bootnext::free_number(&all), None);
}

#[test]
fn variable_names_are_four_upper_case_hex_digits() {
    assert_eq!(bootnext::var_name(0x2a), "Boot002A");
    assert_eq!(bootnext::parse_var_name("Boot002A"), Some(0x2a));
    assert_eq!(bootnext::parse_var_name("Boot002a"), Some(0x2a));
    assert_eq!(bootnext::parse_var_name("BootOrder"), None);
    assert_eq!(bootnext::parse_var_name("Boot02A"), None);
}

#[test]
fn a_new_entry_is_active_and_described_like_the_menu_entry() {
    let option = LoadOption::new("Windows 11", windows_path());
    let decoded = LoadOption::decode(&option.encode()).unwrap();
    assert_eq!(decoded.attributes, 1);
    assert_eq!(decoded.description, "Windows 11");
    assert_eq!(decoded.device_path, windows_path());
    assert_eq!(decoded.optional_data, b"");
}

fn parse(text: &str) -> Config {
    config::parse(text, &mut |_| None)
}

fn entry(text: &str) -> config::MenuEntry {
    parse(text).entries.remove(0)
}

#[test]
fn without_a_sync_trust_line_chasm_reboots_into_windows_only() {
    let trust = parse("").sync_trust;
    assert_eq!(
        trust,
        SyncTrust {
            windows: true,
            ..SyncTrust::default()
        }
    );
}

#[test]
fn sync_trust_flags_combine_and_none_wins() {
    assert_eq!(
        parse("sync_trust linux verify\n").sync_trust,
        SyncTrust {
            linux: true,
            verify: true,
            ..SyncTrust::default()
        }
    );
    assert_eq!(
        parse("sync_trust windows\nsync_trust linux\n").sync_trust,
        SyncTrust {
            windows: true,
            linux: true,
            ..SyncTrust::default()
        }
    );
    assert_eq!(
        parse("sync_trust windows none linux\n").sync_trust,
        SyncTrust::default()
    );
    assert_eq!(
        parse("sync_trust none\nsync_trust windows\n").sync_trust,
        SyncTrust::default()
    );
    let every = parse("sync_trust every\n").sync_trust;
    assert!(every.windows && every.linux && every.others && every.macos);
}

#[test]
fn sync_trust_is_applied_and_no_longer_reported() {
    assert_eq!(parse("sync_trust windows\n").ignored, []);
}

#[test]
fn windows_entries_are_recognised_as_refindplus_does() {
    let by_ostype = entry("menuentry A {\n ostype Windows\n loader \\x.efi\n}\n");
    let by_title = entry("menuentry \"My windows\" {\n loader \\x.efi\n}\n");
    let by_loader = entry("menuentry A {\n loader \\EFI\\Microsoft\\Boot\\BootMgFw.efi\n}\n");
    let linux = entry("menuentry Arch {\n ostype Linux\n loader \\vmlinuz\n}\n");
    assert!(bootnext::is_windows(&by_ostype));
    assert!(bootnext::is_windows(&by_title));
    assert!(bootnext::is_windows(&by_loader));
    assert!(!bootnext::is_windows(&linux));
}

#[test]
fn which_entries_go_through_the_firmware() {
    let windows = entry("menuentry Windows {\n loader \\EFI\\Microsoft\\Boot\\bootmgfw.efi\n}\n");
    let linux = entry("menuentry Arch {\n ostype Linux\n loader \\vmlinuz\n}\n");
    let other = entry("menuentry Tool {\n loader \\EFI\\tools\\x.efi\n}\n");
    let default = SyncTrust::chasm_default();
    assert!(default.applies_to(&windows));
    assert!(!default.applies_to(&linux) && !default.applies_to(&other));
    let none = SyncTrust::default();
    assert!(!none.applies_to(&windows));
    let all = parse("sync_trust linux similar\n").sync_trust;
    assert!(all.applies_to(&linux) && all.applies_to(&other) && !all.applies_to(&windows));
}

/// Chasm finds its own directory from its loaded image's file path. Read
/// from the nodes themselves, not through the firmware's `DevicePathToText`:
/// OpenDuet (BIOS machines) doesn't provide that protocol.
#[test]
fn file_path_text_reads_a_loaded_image_path_without_the_firmware() {
    let path = [file(r"\EFI\OC\OpenCore.efi"), end()].concat();
    assert_eq!(
        bootnext::file_path_text(&path).as_deref(),
        Some(r"\EFI\OC\OpenCore.efi")
    );
}

#[test]
fn file_path_text_joins_split_file_path_nodes() {
    let path = [file(r"\EFI\chasm"), file("chasm_x64.efi"), end()].concat();
    assert_eq!(
        bootnext::file_path_text(&path).as_deref(),
        Some(r"\EFI\chasm\chasm_x64.efi")
    );
}

#[test]
fn file_path_text_is_none_without_a_file_path_node() {
    assert_eq!(
        bootnext::file_path_text(&[hd(GUID_BYTES, true), end()].concat()),
        None
    );
}

// Making Chasm the firmware's default (`make_default` tool): its own entry
// first in `BootOrder`, everything else kept in order.

fn chasm_path() -> Vec<u8> {
    [
        hd(GUID_BYTES, true),
        file(r"\EFI\chasm\chasm_x64.efi"),
        end(),
    ]
    .concat()
}

#[test]
fn boot_order_is_read_and_written_as_little_endian_numbers() {
    let bytes = [0x01, 0x00, 0x00, 0x00, 0x0a, 0x30];
    assert_eq!(bootnext::parse_order(&bytes), [0x0001, 0x0000, 0x300a]);
    assert_eq!(bootnext::encode_order(&[0x0001, 0x0000, 0x300a]), bytes);
    // A stray odd byte is not a number.
    assert_eq!(bootnext::parse_order(&[0x02, 0x00, 0x07]), [0x0002]);
}

#[test]
fn putting_an_entry_first_keeps_the_others_in_order() {
    assert_eq!(bootnext::put_first(&[1, 0, 3], 3), [3, 1, 0]);
    assert_eq!(bootnext::put_first(&[1, 0], 7), [7, 1, 0]);
    assert_eq!(bootnext::put_first(&[], 7), [7]);
    assert_eq!(bootnext::put_first(&[7, 1], 7), [7, 1]);
    // A number listed twice is listed once, first.
    assert_eq!(bootnext::put_first(&[1, 7, 0, 7], 7), [7, 1, 0]);
}

#[test]
fn chasm_s_own_entry_is_found_by_its_exact_device_path_without_a_gpt_guid() {
    let mbr = [hd(GUID_BYTES, false), file(r"\EFI\BOOT\BOOTX64.EFI"), end()].concat();
    let list = options(&[(0x0004, windows_path()), (0x0005, mbr.clone())]);
    assert_eq!(
        bootnext::find_own(&list, &mbr, None, r"\EFI\BOOT\BOOTX64.EFI"),
        Some(0x0005)
    );
}

#[test]
fn chasm_s_own_entry_is_found_by_partition_and_file_when_the_path_differs() {
    // The firmware's entry in short form, Chasm's path in long form.
    let long = [node(2, 1, &[0; 8]), chasm_path()].concat();
    let list = options(&[(0x0003, chasm_path())]);
    assert_eq!(
        bootnext::find_own(&list, &long, Some(GUID), r"\efi\CHASM\chasm_x64.efi"),
        Some(0x0003)
    );
    assert_eq!(
        bootnext::find_own(&list, &long, Some(GUID), r"\EFI\refind\refind_x64.efi"),
        None
    );
}

#[test]
fn an_inactive_entry_is_activated_and_otherwise_unchanged() {
    let mut bytes = load_option("Chasm", &chasm_path(), b"opt");
    bytes[0] = 0;
    let option = LoadOption::decode(&bytes).unwrap();
    assert!(!option.is_active());
    let active = option.activated();
    assert!(active.is_active());
    assert_eq!(active.encode(), load_option("Chasm", &chasm_path(), b"opt"));
}
