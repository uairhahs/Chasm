//! Disk scanning on the firmware: volumes as `scan::Files`, and the menu
//! entries `scanfor` asks for, in its order.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use chasm_core::config::{Config, MenuEntry, ScanFor};
use chasm_core::scan::{self, FileEntry, Files, Place, Rules};
use uefi::CString16;
use uefi::boot;
use uefi::proto::media::file::{Directory, File, FileAttribute, FileInfo, FileMode};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::runtime::Time;

use crate::clock;
use crate::disks::{self, Kind};
use crate::files::{bytes_read, read_all, read_up_to};

/// A volume opened by its own `SimpleFileSystem` (any but Chasm's own).
/// The protocol stays open while its root directory is in use.
struct Raw(
    Directory,
    #[allow(dead_code)] boot::ScopedProtocol<SimpleFileSystem>,
);

impl Raw {
    fn open(&mut self, path: &str) -> Option<uefi::proto::media::file::FileHandle> {
        let name = CString16::try_from(path).ok()?;
        self.0
            .open(&name, FileMode::Read, FileAttribute::empty())
            .ok()
    }
}

impl Files for Raw {
    fn list(&mut self, dir: &str) -> Vec<FileEntry> {
        if dir.is_empty() {
            let _ = self.0.reset_entry_readout();
            let mut out = Vec::new();
            while let Ok(Some(info)) = self.0.read_entry_boxed() {
                if let Some(e) = entry(&info) {
                    out.push(e);
                }
            }
            return out;
        }
        match self
            .open(dir)
            .and_then(uefi::proto::media::file::FileHandle::into_directory)
        {
            Some(d) => list_dir(d),
            None => Vec::new(),
        }
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut file = self.open(path)?.into_regular_file()?;
        read_all(&mut file).ok()
    }

    fn head(&mut self, path: &str, len: usize) -> Option<Vec<u8>> {
        let mut file = self.open(path)?.into_regular_file()?;
        read_up_to(&mut file, len).ok()
    }
}

fn list_dir(mut d: Directory) -> Vec<FileEntry> {
    let mut out = Vec::new();
    while let Ok(Some(info)) = d.read_entry_boxed() {
        if let Some(e) = entry(&info) {
            out.push(e);
        }
    }
    out
}

fn entry(info: &FileInfo) -> Option<FileEntry> {
    let name = info.file_name().to_string();
    (name != "." && name != "..").then(|| FileEntry {
        name,
        dir: info.is_directory(),
        size: info.file_size(),
        modified: stamp(info.modification_time()),
    })
}

/// A file time as one number that grows with time.
pub fn stamp(t: &Time) -> u64 {
    (u64::from(t.year()) << 40)
        | (u64::from(t.month()) << 32)
        | (u64::from(t.day()) << 24)
        | (u64::from(t.hour()) << 16)
        | (u64::from(t.minute()) << 8)
        | u64::from(t.second())
}

/// Chasm's own volume, through the file system it already has open.
struct Own<'a>(&'a mut crate::files::Files);

impl Files for Own<'_> {
    fn list(&mut self, dir: &str) -> Vec<FileEntry> {
        let path = if dir.is_empty() {
            "\\".to_string()
        } else {
            format!("\\{dir}")
        };
        let Ok(name) = CString16::try_from(path.as_str()) else {
            return Vec::new();
        };
        let Ok(iter) = self.0.read_dir(name.as_ref()) else {
            return Vec::new();
        };
        iter.filter_map(Result::ok)
            .filter_map(|info| entry(&info))
            .collect()
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.0.read(&format!("\\{path}")).ok()
    }

    fn head(&mut self, path: &str, len: usize) -> Option<Vec<u8>> {
        self.0.head(&format!("\\{path}"), len).ok()
    }
}

/// The menu: manual entries and scanned loaders in `scanfor` order.
/// `own_dir` is Chasm's directory on its own volume (not scanned).
pub fn entries(
    fs: &mut crate::files::Files,
    config: &Config,
    own_dir: &str,
    notes: &mut Vec<String>,
) -> Vec<MenuEntry> {
    if config.scanfor.iter().all(|s| *s == ScanFor::Manual) {
        return entries_on(&[], fs, config, own_dir, notes);
    }
    let began = clock::ticks();
    // A firmware on a fast start-up path may leave disks unconnected.
    crate::pci::connect_storage_controllers(notes);
    let connected = clock::ticks();
    let disks = disks::list();
    let listed = clock::ticks();
    let read = bytes_read();
    let entries = entries_on(&disks, fs, config, own_dir, notes);
    if let (Some(a), Some(b), Some(c), Some(d)) = (began, connected, listed, clock::ticks()) {
        let ms = |from: u64, to: u64| {
            let us = to.saturating_sub(from).checked_div(clock::ticks_per_us());
            clock::ms(us.unwrap_or(0))
        };
        notes.push(format!(
            "scan: controllers {}, volumes {}, loaders {} ({} KiB read)",
            ms(a, b),
            ms(b, c),
            ms(c, d),
            (bytes_read() - read) / 1024
        ));
    }
    entries
}

/// [`entries`], given the volumes to scan.
fn entries_on(
    disks: &[disks::Disk],
    fs: &mut crate::files::Files,
    config: &Config,
    own_dir: &str,
    notes: &mut Vec<String>,
) -> Vec<MenuEntry> {
    let rules = rules(config);
    let own = crate::firmware_boot::own_volume();
    let mut out = Vec::new();
    let mut manual_done = false;
    for source in &config.scanfor {
        let kind = match source {
            ScanFor::Manual => {
                if !manual_done {
                    let manual = config.entries.iter();
                    out.extend(manual.map(|e| with_snapshots(fs, e.clone(), notes)));
                    manual_done = true;
                }
                continue;
            }
            ScanFor::Internal => Kind::Internal,
            ScanFor::External => Kind::External,
            ScanFor::Optical => Kind::Optical,
        };
        for disk in disks.iter().filter(|d| d.kind == kind) {
            let v = &disk.volume;
            let names: Vec<&str> = [&v.fs_label, &v.part_name, &v.part_guid]
                .into_iter()
                .filter_map(|s| s.as_deref())
                .collect();
            let skipped = config
                .dont_scan_volumes
                .iter()
                .any(|d| names.iter().any(|n| n.eq_ignore_ascii_case(d)));
            if skipped {
                continue;
            }
            let is_own = Some(disk.handle) == own;
            let place = Place {
                names: &names,
                self_dir: is_own.then_some(own_dir.trim_start_matches('\\')),
            };
            let found: Vec<scan::Found> = if is_own {
                scan::scan(&mut Own(fs), &rules, &place)
            } else {
                let Some(mut raw) = open_root(disk.handle) else {
                    notes.push(format!("scan: cannot open {names:?}"));
                    continue;
                };
                scan::scan(&mut raw, &rules, &place)
            };
            notes.push(format!(
                "scan: {:?} {:?}{}: {} loaders",
                kind,
                names,
                if is_own { " (Chasm's own)" } else { "" },
                found.len()
            ));
            // Chasm's own volume cannot be opened again to read its label.
            let label = v.fs_label.clone();
            let volume_name = scan::volume_name(label.as_deref(), disk.esp, v.part_name.as_deref());
            // Name the volume so starting finds it again: none for Chasm's
            // own (starting uses its own volume then), else the partition
            // GUID, the label or the partition name.
            let spec: Vec<String> = if is_own {
                Vec::new()
            } else if let Some(s) = v
                .part_guid
                .clone()
                .or_else(|| label.clone())
                .or_else(|| v.part_name.clone())
            {
                vec![s]
            } else {
                notes.push(format!(
                    "scan: a volume with no GUID, label or name was skipped ({} loaders)",
                    found.len()
                ));
                continue;
            };
            for f in found {
                out.push(MenuEntry {
                    title: scan::menu_title(&f.title, &volume_name, disk.esp),
                    loader: Some(f.loader),
                    volume: spec.clone(),
                    ostype: f.ostype,
                    icon_names: f.icons,
                    options: f.options,
                    submenus: f.submenus,
                    id: f.id,
                    version: f.version,
                    tries: f.tries,
                    ..MenuEntry::default()
                });
            }
        }
    }
    out
}

/// A menuentry with `snapshots <sort-key>` gets the snapshot entries with
/// that sort key on its own volume as submenu entries
/// (`SNAPSHOTS.md`).
fn with_snapshots(
    fs: &mut crate::files::Files,
    mut entry: MenuEntry,
    notes: &mut Vec<String>,
) -> MenuEntry {
    let Some(key) = entry.snapshots.clone() else {
        return entry;
    };
    let subs = if entry.volume.is_empty() {
        chasm_core::bls::snapshots(&mut Own(fs), &key)
    } else {
        let disks = disks::list();
        let infos: Vec<_> = disks.iter().map(|d| d.volume.clone()).collect();
        let picked = chasm_core::volumes::pick_volume(&entry.volume, &infos);
        if let Some(mut raw) = picked.and_then(|d| open_root(disks[d].handle)) {
            chasm_core::bls::snapshots(&mut raw, &key)
        } else {
            notes.push(format!(
                "snapshots {key}: volume {:?} not found",
                entry.volume
            ));
            Vec::new()
        }
    };
    notes.push(format!(
        "snapshots {key}: {} for {:?}",
        subs.len(),
        entry.title
    ));
    entry.submenus.extend(subs);
    entry
}

fn rules(config: &Config) -> Rules {
    Rules {
        dont_scan_dirs: config.dont_scan_dirs.clone(),
        dont_scan_files: config.dont_scan_files.clone(),
        also_scan_dirs: config.also_scan_dirs.clone(),
        linux_prefixes: config.linux_prefixes.clone(),
        scan_all_linux_kernels: config.scan_all_linux_kernels,
        fold_linux_kernels: config.fold_linux_kernels,
    }
}

fn open_root(handle: uefi::Handle) -> Option<Raw> {
    let mut sfs = crate::shared::open::<SimpleFileSystem>(handle).ok()?;
    let root = sfs.open_volume().ok()?;
    Some(Raw(root, sfs))
}
