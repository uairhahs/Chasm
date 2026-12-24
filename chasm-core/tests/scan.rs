//! Seam: scanning a volume for boot loaders. Files in (an in-memory tree),
//! menu entries out. Behaviour follows RefindPlus `Main/scan.c`
//! (`ScanEfiFiles`, `ScanLoaderDir`, `ShouldScan`, `AddLoaderEntry`) for
//! `.efi` loaders; Linux kernels without `.efi` come in a later slice.

use std::collections::BTreeMap;

use chasm_core::scan::{FileEntry, Files, Found, Place, Rules, menu_title, scan};

/// An x64 PE image header: "MZ", `e_lfanew` at 0x3c pointing at "PE\0\0",
/// then the machine type 0x8664.
fn pe(extra: u8) -> Vec<u8> {
    let mut b = vec![0u8; 256];
    b[0] = b'M';
    b[1] = b'Z';
    b[0x3c] = 0x80;
    b[0x80..0x84].copy_from_slice(b"PE\0\0");
    b[0x84] = 0x64;
    b[0x85] = 0x86;
    b[255] = extra;
    b
}

#[derive(Default)]
struct Tree {
    /// Path ("EFI\\BOOT\\bootx64.efi") -> (contents, modified).
    files: BTreeMap<String, (Vec<u8>, u64)>,
    /// Files read whole.
    read: Vec<String>,
}

impl Tree {
    fn add(mut self, path: &str, contents: Vec<u8>, modified: u64) -> Self {
        self.files.insert(path.to_owned(), (contents, modified));
        self
    }
    fn efi(self, path: &str) -> Self {
        self.add(path, pe(0), 0)
    }
}

impl Files for Tree {
    fn list(&mut self, dir: &str) -> Vec<FileEntry> {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}\\")
        };
        let mut seen: Vec<FileEntry> = Vec::new();
        for (path, (contents, modified)) in &self.files {
            let Some(rest) = path
                .to_ascii_lowercase()
                .strip_prefix(&prefix.to_ascii_lowercase())
                .map(|_| &path[prefix.len()..])
            else {
                continue;
            };
            let (name, dir) = match rest.split_once('\\') {
                Some((d, _)) => (d, true),
                None => (rest, false),
            };
            if !seen.iter().any(|e| e.name == name) {
                seen.push(FileEntry {
                    name: name.to_owned(),
                    dir,
                    size: contents.len() as u64,
                    modified: *modified,
                });
            }
        }
        seen
    }

    fn head(&mut self, path: &str, len: usize) -> Option<Vec<u8>> {
        let (contents, _) = self
            .files
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(path))?
            .1;
        Some(contents[..len.min(contents.len())].to_vec())
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.read.push(path.to_owned());
        self.files
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(path))
            .map(|(_, (c, _))| c.clone())
    }
}

fn here<'a>() -> Place<'a> {
    Place {
        names: &["ESP"],
        self_dir: None,
    }
}

fn loaders(found: &[Found]) -> Vec<&str> {
    found.iter().map(|f| f.loader.as_str()).collect()
}

#[test]
fn windows_comes_first_and_is_titled_as_windows() {
    let mut t = Tree::default()
        .efi("EFI\\ubuntu\\grubx64.efi")
        .efi("EFI\\Microsoft\\Boot\\bootmgfw.efi");
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(found[0].loader, "\\EFI\\Microsoft\\Boot\\bootmgfw.efi");
    assert_eq!(found[0].title, "Instance: Windows (UEFI)");
    assert_eq!(found[0].ostype, Some('W'));
}

#[test]
fn each_efi_directory_is_scanned_for_loaders() {
    let mut t = Tree::default()
        .efi("EFI\\ubuntu\\grubx64.efi")
        .efi("EFI\\systemd\\systemd-bootx64.efi");
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(
        loaders(&found),
        [
            "\\EFI\\systemd\\systemd-bootx64.efi",
            "\\EFI\\ubuntu\\grubx64.efi"
        ]
    );
    assert_eq!(found[1].title, "Instance: Linux via Grub - Ubuntu");
}

#[test]
fn shim_mok_tools_memtest_and_other_architectures_are_skipped() {
    let mut t = Tree::default()
        .efi("EFI\\fedora\\shimx64.efi")
        .efi("EFI\\fedora\\mmx64.efi")
        .efi("EFI\\fedora\\fbx64.efi")
        .efi("EFI\\fedora\\grubia32.efi")
        .efi("EFI\\fedora\\grubx64.efi")
        .efi("EFI\\tools\\shellx64.efi")
        .efi("EFI\\memtest86\\memtest86.efi")
        .efi("EFI\\fedora\\gdisk_x64.efi");
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(loaders(&found), ["\\EFI\\fedora\\grubx64.efi"]);
}

#[test]
fn files_that_are_not_x64_programs_are_skipped() {
    let mut t = Tree::default()
        .add("EFI\\junk\\notes.efi", b"hello".to_vec(), 0)
        .efi("EFI\\real\\loader.efi");
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(loaders(&found), ["\\EFI\\real\\loader.efi"]);
}

/// The end of a name was looked at by cutting it at a byte, which panics
/// inside a character.
#[test]
fn names_in_any_script_can_be_scanned() {
    let mut tree = Tree::default();
    for name in ["ҩя", "é.é", "日本語", "ブート.efi", "𝄞x"] {
        tree = tree.efi(&format!("EFI\\{name}\\{name}"));
    }
    let found = scan(&mut tree, &Rules::default(), &here());
    assert_eq!(loaders(&found), [r"\EFI\ブート.efi\ブート.efi"]);
}

#[test]
fn newer_loaders_in_a_directory_come_first() {
    let mut t =
        Tree::default()
            .add("EFI\\arch\\old.efi", pe(1), 10)
            .add("EFI\\arch\\new.efi", pe(2), 20);
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(
        loaders(&found),
        ["\\EFI\\arch\\new.efi", "\\EFI\\arch\\old.efi"]
    );
}

#[test]
fn ukis_in_efi_linux_are_linux_entries() {
    let mut t = Tree::default().efi("EFI\\Linux\\cachyos-linux.efi");
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(loaders(&found), ["\\EFI\\Linux\\cachyos-linux.efi"]);
    assert_eq!(found[0].title, "Instance: Linux via UKI - CachyOS");
    assert_eq!(found[0].ostype, Some('L'));
    assert_eq!(found[0].icons[0], "os_cachyos");
}

#[test]
fn a_signed_counterpart_replaces_the_unsigned_file() {
    let mut t = Tree::default()
        .efi("EFI\\Linux\\arch.efi")
        .efi("EFI\\Linux\\arch.efi.signed");
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(loaders(&found), ["\\EFI\\Linux\\arch.efi.signed"]);
}

#[test]
fn the_fallback_loader_shows_only_when_nothing_else_was_found() {
    let mut alone = Tree::default().efi("EFI\\BOOT\\bootx64.efi");
    let found = scan(&mut alone, &Rules::default(), &here());
    assert_eq!(loaders(&found), ["\\EFI\\BOOT\\bootx64.efi"]);
    assert_eq!(found[0].title, "UEFI Fallback File");

    let mut with_other = Tree::default()
        .efi("EFI\\BOOT\\bootx64.efi")
        .efi("EFI\\ubuntu\\grubx64.efi");
    let found = scan(&mut with_other, &Rules::default(), &here());
    assert_eq!(loaders(&found), ["\\EFI\\ubuntu\\grubx64.efi"]);
}

#[test]
fn chasms_own_directory_is_not_scanned() {
    let mut t = Tree::default()
        .efi("EFI\\refind\\chasm_x64.efi")
        .efi("EFI\\refind\\refindplus_x64.efi")
        .efi("EFI\\ubuntu\\grubx64.efi");
    let place = Place {
        names: &["ESP"],
        self_dir: Some("EFI\\refind"),
    };
    let found = scan(&mut t, &Rules::default(), &place);
    assert_eq!(loaders(&found), ["\\EFI\\ubuntu\\grubx64.efi"]);
}

#[test]
fn dont_scan_dirs_and_files_are_honoured() {
    let mut t = Tree::default()
        .efi("EFI\\ubuntu\\grubx64.efi")
        .efi("EFI\\arch\\grubx64.efi")
        .efi("EFI\\gentoo\\loader.efi");
    let rules = Rules {
        dont_scan_dirs: vec!["EFI\\ubuntu".into()],
        dont_scan_files: vec!["EFI\\arch\\grubx64.efi".into()],
        ..Rules::default()
    };
    let found = scan(&mut t, &rules, &here());
    assert_eq!(loaders(&found), ["\\EFI\\gentoo\\loader.efi"]);
}

#[test]
fn a_volume_prefix_limits_a_dont_scan_entry_to_that_volume() {
    let rules = Rules {
        dont_scan_dirs: vec!["OTHER:EFI\\ubuntu".into()],
        ..Rules::default()
    };
    let mut t = Tree::default().efi("EFI\\ubuntu\\grubx64.efi");
    assert_eq!(
        scan(&mut t, &rules, &here()).len(),
        1,
        "on ESP it still scans"
    );
}

#[test]
fn titles_name_the_volume_as_refindplus_does() {
    assert_eq!(
        menu_title("Instance: Windows (UEFI)", "ESP", true),
        "Load Instance: Windows (UEFI) from ESP"
    );
    assert_eq!(
        menu_title("Instance: Linux via UKI - Arch", "ESP", true),
        "Load Instance: Linux via UKI - Arch on ESP"
    );
    assert_eq!(
        menu_title("UEFI Fallback File", "EFI System Partition", true),
        "Load UEFI Fallback File from EFI System Partition"
    );
    assert_eq!(
        menu_title("Instance: Windows (UEFI)", "Windows", false),
        "Load Instance: Windows (UEFI) from Volume:- Windows"
    );
}

mod kernels {
    use super::*;

    const OPTIONS: &str = "\"Boot with standard options\"  \"root=UUID=abc rw quiet\"\n\"Boot to single-user mode\"    \"root=UUID=abc rw single\"\n";

    fn arch() -> Tree {
        Tree::default()
            .add("boot\\vmlinuz-linux", pe(1), 20)
            .add("boot\\initramfs-linux.img", b"x".to_vec(), 20)
            .add("boot\\initramfs-linux-fallback.img", b"x".to_vec(), 20)
            .add("boot\\refind_linux.conf", OPTIONS.into(), 20)
            .add(
                "etc\\os-release",
                b"NAME=\"Arch Linux\"\nID=arch\n".to_vec(),
                0,
            )
    }

    #[test]
    fn a_kernel_in_boot_is_found_with_its_initrd_and_options() {
        let found = scan(&mut arch(), &Rules::default(), &here());
        assert_eq!(loaders(&found), ["\\boot\\vmlinuz-linux"]);
        let k = &found[0];
        assert_eq!(k.ostype, Some('L'));
        assert_eq!(k.title, "Instance: Linux via Stub - Arch");
        assert_eq!(
            k.options.as_deref(),
            Some("root=UUID=abc rw quiet initrd=\\boot\\initramfs-linux.img")
        );
        assert_eq!(k.icons[0], "os_arch");
    }

    #[test]
    fn the_other_lines_of_refind_linux_conf_are_submenu_entries() {
        let found = scan(&mut arch(), &Rules::default(), &here());
        let subs = &found[0].submenus;
        assert_eq!(subs.len(), 1, "{subs:?}");
        assert_eq!(
            subs[0].title,
            "Boot To Single-user Mode : Current Default Kernel"
        );
        assert_eq!(
            subs[0].options.as_deref(),
            Some("root=UUID=abc rw single initrd=\\boot\\initramfs-linux.img")
        );
    }

    #[test]
    fn the_initrd_with_the_same_version_and_the_closest_name_is_chosen() {
        let mut t = Tree::default()
            .add("boot\\vmlinuz-6.1.4-arch1-1", pe(1), 20)
            .add(
                "boot\\initramfs-6.1.4-arch1-1-fallback.img",
                b"x".to_vec(),
                20,
            )
            .add("boot\\initramfs-6.1.4-arch1-1.img", b"x".to_vec(), 20)
            .add("boot\\initramfs-6.0.2-arch1-1.img", b"x".to_vec(), 20);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(
            found[0].options.as_deref(),
            Some("initrd=\\boot\\initramfs-6.1.4-arch1-1.img")
        );
    }

    #[test]
    fn older_kernels_fold_into_the_newest_ones_submenu() {
        let mut t = Tree::default()
            .add("boot\\vmlinuz-6.1.0", pe(1), 10)
            .add("boot\\vmlinuz-6.2.0", pe(2), 20)
            .add("boot\\initrd.img-6.1.0", b"x".to_vec(), 10)
            .add("boot\\initrd.img-6.2.0", b"x".to_vec(), 20)
            .add("boot\\refind_linux.conf", "\"Standard\" \"ro\"\n".into(), 0);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(loaders(&found), ["\\boot\\vmlinuz-6.2.0"]);
        let subs = &found[0].submenus;
        assert_eq!(subs.len(), 1, "{subs:?}");
        assert_eq!(subs[0].title, "Standard : vmlinuz-6.1.0");
        assert_eq!(subs[0].loader.as_deref(), Some("\\boot\\vmlinuz-6.1.0"));
        assert_eq!(
            subs[0].options.as_deref(),
            Some("ro initrd=\\boot\\initrd.img-6.1.0")
        );
    }

    #[test]
    fn without_folding_each_kernel_is_an_entry() {
        let mut t = Tree::default().add("boot\\vmlinuz-6.1.0", pe(1), 10).add(
            "boot\\vmlinuz-6.2.0",
            pe(2),
            20,
        );
        let rules = Rules {
            fold_linux_kernels: false,
            ..Rules::default()
        };
        let found = scan(&mut t, &rules, &here());
        assert_eq!(
            loaders(&found),
            ["\\boot\\vmlinuz-6.2.0", "\\boot\\vmlinuz-6.1.0"]
        );
    }

    #[test]
    fn scan_all_linux_kernels_off_skips_kernels_without_efi() {
        let rules = Rules {
            scan_all_linux_kernels: false,
            ..Rules::default()
        };
        assert_eq!(scan(&mut arch(), &rules, &here()), Vec::new());
    }

    #[test]
    fn percent_v_in_options_is_the_kernel_version_and_no_initrd_is_added() {
        let mut t = Tree::default()
            .add("boot\\vmlinuz-6.2.0", pe(2), 20)
            .add("boot\\initrd.img-6.2.0", b"x".to_vec(), 20)
            .add(
                "boot\\refind_linux.conf",
                "\"Standard\" \"ro initrd=\\boot\\custom-%v.img\"\n".into(),
                0,
            );
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(
            found[0].options.as_deref(),
            Some("ro initrd=\\boot\\custom-6.2.0.img")
        );
    }
}

/// Boot Loader Specification Type #1 entries (`loader/entries/*.conf`), as
/// NixOS and systemd-boot write them: a Chasm extension, RefindPlus has
/// none.
mod bls {
    use super::*;

    fn entry(generation: u32, date: &str) -> Vec<u8> {
        format!(
            "title NixOS\nversion Generation {generation} NixOS Xantusia 26.11, Linux Kernel 6.12.{generation}, built on {date}\nlinux /EFI/nixos/k{generation}-bzImage.efi\ninitrd /EFI/nixos/i{generation}-initrd.efi\noptions init=/nix/store/s{generation}/init root=fstab\noptions loglevel=4\nmachine-id 0123456789abcdef0123456789abcdef\nsort-key nixos\n"
        )
        .into_bytes()
    }

    fn nixos() -> Tree {
        Tree::default()
            .add(
                "loader\\entries\\nixos-generation-9.conf",
                entry(9, "2026-12-01"),
                0,
            )
            .add(
                "loader\\entries\\nixos-generation-10.conf",
                entry(10, "2026-12-08"),
                0,
            )
            .add(
                "loader\\entries\\nixos-generation-8.conf",
                entry(8, "2026-11-20"),
                0,
            )
            .efi("EFI\\nixos\\k8-bzImage.efi")
            .efi("EFI\\nixos\\k9-bzImage.efi")
            .efi("EFI\\nixos\\k10-bzImage.efi")
            .add("EFI\\nixos\\i10-initrd.efi", b"initrd".to_vec(), 0)
    }

    #[test]
    fn the_newest_generation_is_the_entry_with_its_kernel_initrd_and_options() {
        let found = scan(&mut nixos(), &Rules::default(), &here());
        assert_eq!(
            loaders(&found),
            ["\\EFI\\nixos\\k10-bzImage.efi"],
            "{found:#?}"
        );
        let e = &found[0];
        assert_eq!(e.title, "NixOS");
        assert_eq!(e.ostype, Some('L'));
        assert_eq!(e.icons, ["os_nixos", "os_linux"]);
        assert_eq!(
            e.options.as_deref(),
            Some(
                "init=/nix/store/s10/init root=fstab loglevel=4 initrd=\\EFI\\nixos\\i10-initrd.efi"
            )
        );
    }

    #[test]
    fn older_generations_are_submenu_entries_newest_first() {
        let found = scan(&mut nixos(), &Rules::default(), &here());
        let subs: Vec<(&str, Option<&str>)> = found[0]
            .submenus
            .iter()
            .map(|s| (s.title.as_str(), s.loader.as_deref()))
            .collect();
        assert_eq!(
            subs,
            [
                (
                    "Generation 9 NixOS Xantusia 26.11, Linux Kernel 6.12.9, built on 2026-12-01",
                    Some("\\EFI\\nixos\\k9-bzImage.efi")
                ),
                (
                    "Generation 8 NixOS Xantusia 26.11, Linux Kernel 6.12.8, built on 2026-11-20",
                    Some("\\EFI\\nixos\\k8-bzImage.efi")
                ),
            ]
        );
        assert_eq!(
            found[0].submenus[1].options.as_deref(),
            Some(
                "init=/nix/store/s8/init root=fstab loglevel=4 initrd=\\EFI\\nixos\\i8-initrd.efi"
            )
        );
    }

    #[test]
    fn versions_compare_as_numbers() {
        // "Generation 10" is newer than "Generation 9".
        let found = scan(&mut nixos(), &Rules::default(), &here());
        assert!(found[0].loader.contains("k10"));
    }

    #[test]
    fn different_titles_or_sort_keys_are_separate_entries() {
        let mut t = nixos().add(
            "loader\\entries\\nixos-generation-10-specialisation-gaming.conf",
            String::from_utf8(entry(10, "2026-12-08"))
                .unwrap()
                .replace("title NixOS", "title NixOS (gaming)")
                .into_bytes(),
            0,
        );
        let found = scan(&mut t, &Rules::default(), &here());
        let titles: Vec<&str> = found.iter().map(|f| f.title.as_str()).collect();
        // Same sort key and version: the spec then orders by file name,
        // newest version first (systemd-boot shows the same order).
        assert_eq!(titles, ["NixOS (gaming)", "NixOS"]);
    }

    #[test]
    fn an_efi_entry_starts_that_program() {
        let mut t = Tree::default()
            .add(
                "loader\\entries\\memtest.conf",
                b"title Memtest86+\nefi /EFI/memtest/memtest.efi\n".to_vec(),
                0,
            )
            .efi("EFI\\memtest\\memtest.efi");
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(loaders(&found), ["\\EFI\\memtest\\memtest.efi"]);
        assert_eq!(found[0].title, "Memtest86+");
        assert_eq!(found[0].options, None);
    }

    #[test]
    fn entries_for_other_architectures_are_skipped() {
        let mut t = Tree::default().add(
            "loader\\entries\\arm.conf",
            b"title Arm\narchitecture aa64\nlinux /vmlinuz\n".to_vec(),
            0,
        );
        assert_eq!(scan(&mut t, &Rules::default(), &here()), Vec::new());
    }

    #[test]
    fn an_entry_without_a_title_is_named_after_its_file() {
        let mut t = Tree::default()
            .add(
                "loader\\entries\\arch.conf",
                b"linux /vmlinuz-linux\n".to_vec(),
                0,
            )
            .efi("vmlinuz-linux");
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(found[0].title, "arch");
        assert_eq!(found[0].loader, "\\vmlinuz-linux");
    }
}

mod bls_ids {
    use super::*;

    #[test]
    fn entries_and_older_generations_carry_their_file_names_as_ids() {
        let entry = |g: u32| {
            format!("title NixOS\nversion Generation {g}\nlinux /k{g}.efi\nsort-key nixos\n")
                .into_bytes()
        };
        let mut t = Tree::default()
            .add("loader\\entries\\nixos-generation-1.conf", entry(1), 0)
            .add("loader\\entries\\nixos-generation-2.conf", entry(2), 0);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(found[0].id.as_deref(), Some("nixos-generation-2.conf"));
        assert_eq!(
            found[0].submenus[0].id.as_deref(),
            Some("nixos-generation-1.conf")
        );
    }
}

mod snapshots {
    use super::*;
    use chasm_core::bls;

    fn snapshot(n: u32, kver: &str) -> Vec<u8> {
        format!(
            "title CachyOS\nversion Snapshot {n}\nsort-key cachyos\nefi /EFI/Linux/chasm-kept/{kver}.efi\nchasm-root-subvol @/.snapshots/{n}/snapshot\n"
        )
        .into_bytes()
    }

    fn tree() -> Tree {
        Tree::default()
            .add("loader\\entries\\chasm-snapshot-root-41.conf", snapshot(41, "6.18.1"), 0)
            .add("loader\\entries\\chasm-snapshot-root-42.conf", snapshot(42, "6.18.2"), 0)
            .add(
                "loader\\entries\\chasm-snapshot-home-7.conf",
                b"title Home\nversion Snapshot 7\nsort-key home\nefi /x.efi\nchasm-root-subvol @home/.snapshots/7/snapshot\n".to_vec(),
                0,
            )
    }

    #[test]
    fn the_root_subvolume_key_is_read() {
        let e = bls::parse(
            "s",
            "efi /a.efi\nchasm-root-subvol @/.snapshots/3/snapshot\n",
        );
        assert_eq!(e.root_subvol.as_deref(), Some("@/.snapshots/3/snapshot"));
    }

    #[test]
    fn snapshot_entries_are_not_menu_entries_of_their_own() {
        let found = scan(&mut tree(), &Rules::default(), &here());
        assert!(
            found.iter().all(|f| !f.title.contains("CachyOS")),
            "{found:?}"
        );
    }

    #[test]
    fn snapshots_for_a_sort_key_are_submenu_entries_newest_first() {
        let subs = bls::snapshots(&mut tree(), "cachyos");
        let shown: Vec<(&str, Option<&str>, Option<&str>)> = subs
            .iter()
            .map(|s| {
                (
                    s.title.as_str(),
                    s.loader.as_deref(),
                    s.root_subvol.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "Snapshot 42",
                    Some("\\EFI\\Linux\\chasm-kept\\6.18.2.efi"),
                    Some("@/.snapshots/42/snapshot")
                ),
                (
                    "Snapshot 41",
                    Some("\\EFI\\Linux\\chasm-kept\\6.18.1.efi"),
                    Some("@/.snapshots/41/snapshot")
                ),
            ]
        );
        assert_eq!(subs[0].id.as_deref(), Some("chasm-snapshot-root-42.conf"));
    }
}

/// Automatic boot assessment: a `+LEFT[-DONE]` counter in an entry's file
/// name (systemd's `AUTOMATIC_BOOT_ASSESSMENT`).
mod boot_counting {
    use super::*;
    use chasm_core::bls::{self, Tries};

    fn entry(g: u32) -> Vec<u8> {
        format!("title NixOS\nversion Generation {g}\nlinux /k{g}.efi\nsort-key nixos\n")
            .into_bytes()
    }

    #[test]
    fn the_counter_is_read_from_the_file_name_and_left_out_of_the_id() {
        let mut t =
            Tree::default().add("loader\\entries\\nixos-generation-4+2-1.conf", entry(4), 0);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(found[0].id.as_deref(), Some("nixos-generation-4.conf"));
        assert_eq!(
            found[0].tries,
            Some(Tries {
                file: "nixos-generation-4+2-1.conf".into(),
                left: 2,
                done: 1,
            })
        );
    }

    #[test]
    fn a_counter_without_tries_done_has_done_none() {
        let mut t = Tree::default().add("loader\\entries\\a+3.conf", entry(1), 0);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(found[0].id.as_deref(), Some("a.conf"));
        assert_eq!(
            found[0].tries.as_ref().map(|t| (t.left, t.done)),
            Some((3, 0))
        );
    }

    #[test]
    fn names_that_only_look_like_counters_are_plain_ids() {
        for name in [
            "a+.conf",
            "a+x.conf",
            "a+1-.conf",
            "a-1.conf",
            "a+1-2-3.conf",
        ] {
            let mut t = Tree::default().add(&format!("loader\\entries\\{name}"), entry(1), 0);
            let found = scan(&mut t, &Rules::default(), &here());
            assert_eq!(found[0].id.as_deref(), Some(name), "{name}");
            assert_eq!(found[0].tries, None, "{name}");
        }
    }

    #[test]
    fn an_entry_without_a_counter_has_no_tries() {
        let mut t = Tree::default().add("loader\\entries\\nixos-generation-4.conf", entry(4), 0);
        assert_eq!(scan(&mut t, &Rules::default(), &here())[0].tries, None);
    }

    #[test]
    fn a_generation_with_no_tries_left_gives_way_to_the_newest_good_one() {
        let mut t = Tree::default()
            .add("loader\\entries\\nixos-generation-3.conf", entry(3), 0)
            .add("loader\\entries\\nixos-generation-4.conf", entry(4), 0)
            .add("loader\\entries\\nixos-generation-5+0-3.conf", entry(5), 0);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].loader, "\\k4.efi");
        let subs: Vec<Option<&str>> = found[0].submenus.iter().map(|s| s.id.as_deref()).collect();
        assert_eq!(
            subs,
            [
                Some("nixos-generation-3.conf"),
                Some("nixos-generation-5.conf")
            ]
        );
        assert_eq!(found[0].submenus[1].tries.as_ref().map(|t| t.left), Some(0));
    }

    #[test]
    fn an_entry_still_being_tried_keeps_its_place() {
        let mut t = Tree::default()
            .add("loader\\entries\\nixos-generation-4.conf", entry(4), 0)
            .add("loader\\entries\\nixos-generation-5+1-2.conf", entry(5), 0);
        let found = scan(&mut t, &Rules::default(), &here());
        assert_eq!(found[0].loader, "\\k5.efi");
    }

    #[test]
    fn starting_counts_a_try_down_and_a_done_up() {
        let t = |file: &str, left, done| Tries {
            file: file.into(),
            left,
            done,
        };
        assert_eq!(t("a+3.conf", 3, 0).next_name(), "a+2-1.conf");
        assert_eq!(t("a+2-1.conf", 2, 1).next_name(), "a+1-2.conf");
        // With none left it stays at zero, as systemd-boot does.
        assert_eq!(t("a+0-3.conf", 0, 3).next_name(), "a+0-4.conf");
        assert_eq!(
            t("x+1.conf", 1, 0).count_path(),
            "\\loader\\entries\\x+0-1.conf"
        );
        assert_eq!(bls::split_counter("x+1-0"), ("x", Some((1, 0))));
    }
}

#[test]
fn a_loader_is_read_whole_only_if_it_could_be_the_fallback() {
    let mut other = pe(0);
    other.push(0);
    let mut t = Tree::default()
        .efi("EFI\\BOOT\\bootx64.efi")
        .efi("EFI\\systemd\\systemd-bootx64.efi")
        .add("EFI\\ubuntu\\grubx64.efi", other, 0);
    let found = scan(&mut t, &Rules::default(), &here());
    assert_eq!(found.len(), 2);
    let whole = |name: &str| t.read.iter().any(|p| p.ends_with(name));
    assert!(whole("systemd-bootx64.efi"), "{:?}", t.read);
    assert!(!whole("grubx64.efi"), "{:?}", t.read);
}

#[test]
fn also_scan_dirs_are_scanned_even_when_other_loaders_were_found() {
    let mut t = Tree::default()
        .efi("EFI\\ubuntu\\grubx64.efi")
        .efi("custom\\tool.efi")
        .efi("boot\\other.efi");
    let rules = Rules {
        also_scan_dirs: vec!["custom".into(), "OTHER:boot".into()],
        ..Rules::default()
    };
    // `boot` is only a guess, and named for another volume: left alone.
    assert_eq!(
        loaders(&scan(&mut t, &rules, &here())),
        ["\\EFI\\ubuntu\\grubx64.efi", "\\custom\\tool.efi"]
    );
}

#[test]
fn a_directory_that_was_scanned_already_adds_nothing_twice() {
    let mut t = Tree::default()
        .efi("EFI\\ubuntu\\grubx64.efi")
        .efi("EFI\\Linux\\arch.efi")
        .efi("EFI\\Microsoft\\Boot\\bootmgfw.efi");
    let plain = scan(&mut t, &Rules::default(), &here());
    let rules = Rules {
        also_scan_dirs: vec![
            "efi/UBUNTU".into(),
            "EFI\\Linux".into(),
            "EFI\\Microsoft\\Boot".into(),
        ],
        ..Rules::default()
    };
    assert_eq!(loaders(&scan(&mut t, &rules, &here())), loaders(&plain));
    assert_eq!(plain.len(), 3);
}

#[test]
fn kernels_are_found_in_the_usual_btrfs_root_subvolumes() {
    for dir in ["boot", "@\\boot", "root\\boot", "@root\\boot"] {
        let path = format!("{dir}\\vmlinuz-linux");
        let mut t = Tree::default().add(&path, pe(1), 1);
        assert_eq!(
            loaders(&scan(&mut t, &Rules::default(), &here())),
            [format!("\\{path}")]
        );
    }
}

#[test]
fn derivatives_have_their_own_name_and_icon_then_their_bases() {
    let kernel = |files: &[(&str, &str)]| {
        let mut t = Tree::default().add("boot\\vmlinuz-6.1", pe(1), 1);
        for (path, text) in files {
            t = t.add(path, text.as_bytes().to_vec(), 0);
        }
        let found = scan(&mut t, &Rules::default(), &here()).remove(0);
        (found.title, found.icons)
    };
    let (title, icons) = kernel(&[("etc\\os-release", "ID=pop\nID_LIKE=\"ubuntu debian\"\n")]);
    assert_eq!(title, "Instance: Linux via Stub - Pop!_OS");
    assert_eq!(icons, ["os_pop", "os_ubuntu", "os_debian", "os_linux"]);
    // MX Linux says ID=debian.
    let (title, icons) = kernel(&[
        ("etc\\os-release", "ID=debian\n"),
        ("etc\\mx-version", "MX-23\n"),
    ]);
    assert_eq!(title, "Instance: Linux via Stub - MX Linux");
    assert_eq!(icons, ["os_mx", "os_debian", "os_linux"]);
    let (title, icons) = kernel(&[("etc\\os-release", "ID=debian\n")]);
    assert_eq!(title, "Instance: Linux via Stub - Debian");
    assert_eq!(icons, ["os_debian", "os_linux"]);
}
