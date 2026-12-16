//! Read snapper's snapshots and the ESP, then apply a [`Plan`]: copies
//! first, then entries for snapshots whose UKI is in place, then removals.
//! Every file is written under a temporary name and renamed into place.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::info;
use crate::pe;
use crate::plan::{KEPT_DIR, Settings, Snapshot, plan};

/// `/etc/chasm-snapshots.conf`.
#[derive(Debug, Clone)]
pub struct Conf {
    /// The ESP's mount point.
    pub esp: PathBuf,
    /// snapper's snapshot directory (`/.snapshots`).
    pub snapshots_dir: PathBuf,
    /// The snapshot directory as a subvolume path from the btrfs top level
    /// (`@/.snapshots`).
    pub subvol_prefix: String,
    pub title: String,
    pub sort_key: String,
    /// The snapper config name (`root`).
    pub config: String,
    /// Copy no UKI that would leave less than this much of the ESP free.
    pub min_free_percent: u8,
}

impl Conf {
    /// Read `key = value` lines (`#` comments); unknown keys are ignored.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut c = Conf {
            esp: PathBuf::from("/boot"),
            snapshots_dir: PathBuf::from("/.snapshots"),
            subvol_prefix: "@/.snapshots".into(),
            title: "Linux".into(),
            sort_key: "linux".into(),
            config: "root".into(),
            min_free_percent: 10,
        };
        for line in text.lines() {
            let line = line.trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if line.starts_with('#') {
                continue;
            }
            let value = value.trim().to_owned();
            match key.trim() {
                "esp" => c.esp = value.into(),
                "snapshots_dir" => c.snapshots_dir = value.into(),
                "subvol_prefix" => c.subvol_prefix = value,
                "title" => c.title = value,
                "sort_key" => c.sort_key = value,
                "config" => c.config = value,
                "min_free_percent" => c.min_free_percent = value.parse().unwrap_or(10),
                _ => {}
            }
        }
        c
    }
}

/// What a sync did.
#[derive(Debug, Default)]
pub struct Report {
    pub entries: usize,
    pub copied: Vec<String>,
    pub removed: Vec<String>,
    /// Snapshots with no UKI for their kernel.
    pub skipped: Vec<u32>,
    /// Kernel versions not kept for lack of room on the ESP.
    pub no_room: Vec<String>,
}

fn names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |d| {
            d.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        },
    )
}

/// Installed kernels in a snapshot: `/usr/lib/modules/*` with `pkgbase`.
fn kvers(snapshot: &Path) -> Vec<String> {
    let modules = snapshot.join("usr/lib/modules");
    names(&modules)
        .into_iter()
        .filter(|k| modules.join(k).join("pkgbase").exists())
        .collect()
}

fn snapshots(conf: &Conf) -> Vec<Snapshot> {
    let mut out: Vec<Snapshot> = names(&conf.snapshots_dir)
        .into_iter()
        .filter_map(|n| {
            let dir = conf.snapshots_dir.join(&n);
            let i = info::parse(&fs::read_to_string(dir.join("info.xml")).ok()?)?;
            Some(Snapshot {
                num: i.num,
                date: i.date,
                description: i.description,
                subvol: format!("{}/{}/snapshot", conf.subvol_prefix, i.num),
                kvers: kvers(&dir.join("snapshot")),
            })
        })
        .collect();
    out.sort_by_key(|s| s.num);
    out
}

/// (path relative to the ESP, kernel version) of each UKI in `EFI/Linux`,
/// in the order to prefer them when several have one kernel version:
/// UKIs named as a fallback last (after a same-version rebuild the
/// fallback is the older build, and FAT keeps times only to 2 s, so the
/// two often carry the same time), then newest first, then by name.
fn ukis(esp: &Path) -> Vec<(String, String)> {
    let dir = esp.join("EFI/Linux");
    let mut found: Vec<(std::time::SystemTime, String, String)> = names(&dir)
        .into_iter()
        .filter(|n| n.to_ascii_lowercase().ends_with(".efi"))
        .filter_map(|n| {
            let path = dir.join(&n);
            let kver = pe::uname(&fs::read(&path).ok()?)?;
            let modified = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
            Some((modified, format!("EFI/Linux/{n}"), kver))
        })
        .collect();
    let fallback = |path: &str| path.to_ascii_lowercase().contains("fallback");
    found.sort_by(|a, b| {
        fallback(&a.1)
            .cmp(&fallback(&b.1))
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    found
        .into_iter()
        .map(|(_, path, kver)| (path, kver))
        .collect()
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("chasm-tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

/// Sync the ESP with snapper. `room(esp, bytes)` says whether `bytes` more
/// fit on the ESP while leaving `min_free_percent` free.
///
/// # Errors
/// If a file can't be written or removed.
pub fn sync(conf: &Conf, room: &dyn Fn(&Path, u64) -> bool) -> std::io::Result<Report> {
    let settings = Settings {
        title: conf.title.clone(),
        sort_key: conf.sort_key.clone(),
        config: conf.config.clone(),
    };
    let kept_dir = conf.esp.join(KEPT_DIR);
    let entries_dir = conf.esp.join("loader/entries");
    let kept: Vec<String> = names(&kept_dir)
        .into_iter()
        .filter_map(|n| n.strip_suffix(".efi").map(str::to_owned))
        .collect();
    let installed = ukis(&conf.esp);
    let mut p = plan(
        &settings,
        &snapshots(conf),
        &installed,
        &kept,
        &names(&entries_dir),
    );
    // A kept kernel that is still needed and was rebuilt since it was kept
    // (same version, other contents: the initramfs module installed or
    // upgraded, DKMS, ...) is copied again, or snapshot boots would run the
    // old initramfs.
    for kver in kept.iter().filter(|k| !p.remove_kept.contains(k)) {
        let Some((path, _)) = installed.iter().find(|(_, k)| k == kver) else {
            continue;
        };
        let current = fs::read(kept_dir.join(format!("{kver}.efi"))).ok();
        if current.as_deref() != fs::read(conf.esp.join(path)).ok().as_deref() {
            p.copy.push((path.clone(), kver.clone()));
        }
    }
    let mut report = Report {
        skipped: p.skipped.clone(),
        ..Report::default()
    };
    for (path, kver) in &p.copy {
        let data = fs::read(conf.esp.join(path))?;
        if room(&conf.esp, data.len() as u64) {
            write_atomic(&kept_dir.join(format!("{kver}.efi")), &data)?;
            report.copied.push(kver.clone());
        } else {
            report.no_room.push(kver.clone());
        }
    }
    for (name, text) in &p.entries {
        let target = text
            .lines()
            .find_map(|l| l.strip_prefix("efi /"))
            .map(|t| conf.esp.join(t));
        if target.is_some_and(|t| t.exists()) {
            write_atomic(&entries_dir.join(name), text.as_bytes())?;
            report.entries += 1;
        } else {
            let _ = fs::remove_file(entries_dir.join(name));
        }
    }
    for name in &p.remove_entries {
        fs::remove_file(entries_dir.join(name))?;
        report.removed.push(name.clone());
    }
    for kver in &p.remove_kept {
        fs::remove_file(kept_dir.join(format!("{kver}.efi")))?;
        report.removed.push(format!("{KEPT_DIR}/{kver}.efi"));
    }
    Ok(report)
}
