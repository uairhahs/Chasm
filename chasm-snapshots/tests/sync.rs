//! Seam: a sync against a real directory tree standing in for `/` (the
//! snapshots) and the ESP.

#![allow(clippy::cast_possible_truncation)] // fake PE images are tiny

use std::fs;
use std::path::{Path, PathBuf};

use chasm_snapshots::sync::{Conf, sync};

struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("chasm-snapshots-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Root(p)
    }
    fn file(&self, path: &str, contents: &[u8]) -> &Self {
        let p = self.0.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contents).unwrap();
        self
    }
    fn snapshot(&self, num: u32, kvers: &[&str]) -> &Self {
        self.file(
            &format!("snapshots/{num}/info.xml"),
            format!("<snapshot><num>{num}</num><date>2026-12-{num:02} 10:00:00</date><description>s{num}</description></snapshot>").as_bytes(),
        );
        for k in kvers {
            self.file(
                &format!("snapshots/{num}/snapshot/usr/lib/modules/{k}/pkgbase"),
                b"linux-cachyos\n",
            );
        }
        self
    }
    fn conf(&self) -> Conf {
        Conf {
            esp: self.0.join("esp"),
            snapshots_dir: self.0.join("snapshots"),
            subvol_prefix: "@/.snapshots".into(),
            title: "CachyOS".into(),
            sort_key: "cachyos".into(),
            config: "root".into(),
            min_free_percent: 10,
        }
    }
    fn exists(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A UKI-shaped file with a `.uname` section.
fn uki(kver: &str) -> Vec<u8> {
    let mut img = vec![0u8; 0x200];
    img[..2].copy_from_slice(b"MZ");
    img[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    img[0x80..0x84].copy_from_slice(b"PE\0\0");
    img[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
    img[0x94..0x96].copy_from_slice(&0xf0u16.to_le_bytes());
    let table = 0x84 + 20 + 0xf0;
    let off = img.len();
    img.extend_from_slice(kver.as_bytes());
    img[table..table + 6].copy_from_slice(b".uname");
    img[table + 8..table + 12].copy_from_slice(&(kver.len() as u32).to_le_bytes());
    img[table + 16..table + 20].copy_from_slice(&(kver.len() as u32).to_le_bytes());
    img[table + 20..table + 24].copy_from_slice(&(off as u32).to_le_bytes());
    img
}

fn plenty(_: &Path, _: u64) -> bool {
    true
}

#[test]
fn a_sync_keeps_the_uki_and_writes_the_entry() {
    let r = Root::new("basic");
    r.file("esp/EFI/Linux/cachyos.efi", &uki("6.18.2-2-cachyos"))
        .snapshot(12, &["6.18.2-2-cachyos"]);
    let report = sync(&r.conf(), &plenty).unwrap();
    assert!(r.exists("esp/EFI/Linux/chasm-kept/6.18.2-2-cachyos.efi"));
    let entry =
        fs::read_to_string(r.0.join("esp/loader/entries/chasm-snapshot-root-12.conf")).unwrap();
    assert!(
        entry.contains("chasm-root-subvol @/.snapshots/12/snapshot\n"),
        "{entry}"
    );
    assert_eq!(report.entries, 1);
}

#[test]
fn a_deleted_snapshot_takes_its_entry_and_kept_uki_with_it() {
    let r = Root::new("prune");
    r.file("esp/EFI/Linux/cachyos.efi", &uki("6.18.2-2-cachyos"))
        .snapshot(12, &["6.18.2-2-cachyos"]);
    sync(&r.conf(), &plenty).unwrap();
    fs::remove_dir_all(r.0.join("snapshots/12")).unwrap();
    sync(&r.conf(), &plenty).unwrap();
    assert!(!r.exists("esp/loader/entries/chasm-snapshot-root-12.conf"));
    assert!(!r.exists("esp/EFI/Linux/chasm-kept/6.18.2-2-cachyos.efi"));
}

#[test]
fn a_snapshot_still_boots_after_its_kernel_is_replaced() {
    let r = Root::new("upgrade");
    r.file("esp/EFI/Linux/cachyos.efi", &uki("6.18.1-1-cachyos"))
        .snapshot(12, &["6.18.1-1-cachyos"]);
    sync(&r.conf(), &plenty).unwrap();
    // The kernel upgrade replaces the UKI; the snapshot keeps its copy.
    r.file("esp/EFI/Linux/cachyos.efi", &uki("6.18.2-2-cachyos"))
        .snapshot(13, &["6.18.2-2-cachyos"]);
    sync(&r.conf(), &plenty).unwrap();
    assert!(r.exists("esp/EFI/Linux/chasm-kept/6.18.1-1-cachyos.efi"));
    assert!(r.exists("esp/EFI/Linux/chasm-kept/6.18.2-2-cachyos.efi"));
    assert!(r.exists("esp/loader/entries/chasm-snapshot-root-12.conf"));
}

#[test]
fn without_room_on_the_esp_nothing_is_copied_and_no_entry_points_at_nothing() {
    let r = Root::new("full");
    r.file("esp/EFI/Linux/cachyos.efi", &uki("6.18.2-2-cachyos"))
        .snapshot(12, &["6.18.2-2-cachyos"]);
    let report = sync(&r.conf(), &|_, _| false).unwrap();
    assert!(!r.exists("esp/EFI/Linux/chasm-kept/6.18.2-2-cachyos.efi"));
    assert!(!r.exists("esp/loader/entries/chasm-snapshot-root-12.conf"));
    assert_eq!(report.no_room, ["6.18.2-2-cachyos"]);
}

#[test]
fn a_kernel_without_pkgbase_is_not_an_installed_kernel() {
    // Kept-module copies (no pkgbase) and stray directories are ignored.
    let r = Root::new("pkgbase");
    r.file("esp/EFI/Linux/cachyos.efi", &uki("6.18.2-2-cachyos"))
        .file(
            "snapshots/12/info.xml",
            b"<snapshot><num>12</num><date>2026-12-12 10:00:00</date></snapshot>",
        )
        .file(
            "snapshots/12/snapshot/usr/lib/modules/6.18.2-2-cachyos/modules.dep",
            b"",
        );
    let report = sync(&r.conf(), &plenty).unwrap();
    assert_eq!(report.entries, 0);
    assert_eq!(report.skipped, [12]);
}

#[test]
fn the_config_file_overrides_defaults() {
    let c = Conf::parse(
        "# Chasm snapshots\nesp = /efi\ntitle = CachyOS\nsort_key=cachyos\nmin_free_percent = 20\n",
    );
    assert_eq!(c.esp, PathBuf::from("/efi"));
    assert_eq!(c.sort_key, "cachyos");
    assert_eq!(c.min_free_percent, 20);
    assert_eq!(c.snapshots_dir, PathBuf::from("/.snapshots"));
    assert_eq!(c.subvol_prefix, "@/.snapshots");
    assert_eq!(c.config, "root");
    let d = Conf::parse("");
    assert_eq!((d.esp, d.title.as_str()), (PathBuf::from("/boot"), "Linux"));
}
