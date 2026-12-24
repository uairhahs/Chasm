//! Scanning a disk: any files, with any contents, in the places Chasm looks.
#![no_main]

use std::collections::BTreeMap;

use arbitrary::Arbitrary;
use chasm_core::scan::{self, FileEntry, Files, Place, Rules};
use chasm_core::{bls, linux};
use libfuzzer_sys::fuzz_target;

const DIRS: &[&str] = &[
    "",
    "EFI",
    "EFI\\BOOT",
    "EFI\\Microsoft\\Boot",
    "EFI\\Linux",
    "EFI\\chasm",
    "EFI\\arch",
    "boot",
    "loader",
    "loader\\entries",
    "etc",
];
const NAMES: &[&str] = &[
    "bootx64.efi",
    "bootmgfw.efi",
    "grubx64.efi",
    "vmlinuz-linux",
    "vmlinuz-6.12.1-arch1-1",
    "bzImage",
    "initramfs-linux.img",
    "initrd.img-6.12.1-arch1-1",
    "refind_linux.conf",
    "arch+3-1.conf",
    "arch.conf",
    "loader.conf",
    "os-release",
    "fstab",
];

#[derive(Arbitrary, Debug)]
struct Input<'a> {
    files: Vec<(u8, u8, Option<&'a str>, &'a [u8], u8)>,
    words: Vec<String>,
    all: bool,
    fold: bool,
}

struct Disk(BTreeMap<String, (Vec<u8>, u64)>);

impl Files for Disk {
    fn list(&mut self, dir: &str) -> Vec<FileEntry> {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{}\\", dir.to_lowercase())
        };
        let mut out: Vec<FileEntry> = Vec::new();
        for (path, (contents, modified)) in &self.0 {
            let Some(rest) = path.strip_prefix(&prefix) else {
                continue;
            };
            let (name, dir) = rest
                .split_once('\\')
                .map_or((rest, false), |(d, _)| (d, true));
            if !name.is_empty() && !out.iter().any(|e| e.name == name) {
                out.push(FileEntry {
                    name: name.into(),
                    dir,
                    size: contents.len() as u64,
                    modified: *modified,
                });
            }
        }
        out
    }

    fn head(&mut self, path: &str, len: usize) -> Option<Vec<u8>> {
        self.read(path).map(|mut bytes| {
            bytes.truncate(len);
            bytes
        })
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.0.get(&path.to_lowercase()).map(|(c, _)| c.clone())
    }
}

fuzz_target!(|input: Input| {
    let mut disk = BTreeMap::new();
    for (dir, name, own_name, contents, modified) in input.files {
        let dir = DIRS[usize::from(dir) % DIRS.len()];
        let name = own_name.unwrap_or(NAMES[usize::from(name) % NAMES.len()]);
        let path = format!("{dir}\\{name}").to_lowercase();
        disk.insert(
            path.trim_start_matches('\\').into(),
            (contents.to_vec(), modified.into()),
        );
    }
    let mut disk = Disk(disk);
    let mut words = input.words.into_iter();
    let mut some = || words.by_ref().take(3).collect::<Vec<_>>();
    let rules = Rules {
        scan_all_linux_kernels: input.all,
        fold_linux_kernels: input.fold,
        dont_scan_dirs: some(),
        dont_scan_files: some(),
        also_scan_dirs: some(),
        linux_prefixes: some(),
    };
    let place = Place {
        names: &["ESP", "EFI system partition"],
        self_dir: Some("EFI\\chasm"),
    };
    let _ = scan::scan(&mut disk, &rules, &place);
    let _ = bls::found(&mut disk);
    let _ = bls::snapshots(&mut disk, "arch");
    let _ = linux::release_name(&mut disk);
});
