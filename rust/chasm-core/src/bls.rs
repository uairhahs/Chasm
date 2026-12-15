//! Boot Loader Specification Type #1 entries (`loader/entries/*.conf`),
//! as systemd-boot and NixOS write them. A Chasm extension: RefindPlus
//! reads only Type #2 (unified kernel images in `EFI\Linux`).
//!
//! Each group of entries with the same sort key, machine ID and title
//! (one NixOS system, say) becomes one menu entry for its newest version,
//! with the older versions (NixOS generations) in its submenu.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::config::SubEntry;
use crate::scan::{Files, Found};

const ENTRIES_DIR: &str = "loader\\entries";

/// One `.conf` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// The file name without `.conf`.
    pub id: String,
    pub title: Option<String>,
    pub version: Option<String>,
    pub machine_id: Option<String>,
    pub sort_key: Option<String>,
    /// Kernel path (`/EFI/nixos/...-bzImage.efi`).
    pub linux: Option<String>,
    /// An EFI program to start instead of a kernel.
    pub efi: Option<String>,
    pub initrd: Vec<String>,
    /// `options` lines, in order.
    pub options: Vec<String>,
    pub architecture: Option<String>,
    /// `chasm-root-subvol` (a Chasm extension): a btrfs snapshot this
    /// entry boots (`rust/SNAPSHOTS.md`).
    pub root_subvol: Option<String>,
}

/// Read one entry: `key value` lines, `#` comments; repeated `initrd` and
/// `options` lines add up, other keys keep the last value.
#[must_use]
pub fn parse(id: &str, text: &str) -> Entry {
    let mut e = Entry {
        id: id.to_owned(),
        ..Entry::default()
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once(|c: char| c.is_ascii_whitespace())
            .map_or((line, ""), |(k, v)| (k, v.trim()));
        let value = value.to_owned();
        match key {
            "title" => e.title = Some(value),
            "version" => e.version = Some(value),
            "machine-id" => e.machine_id = Some(value),
            "sort-key" => e.sort_key = Some(value),
            "linux" => e.linux = Some(value),
            "efi" => e.efi = Some(value),
            "initrd" => e.initrd.push(value),
            "options" => e.options.push(value),
            "architecture" => e.architecture = Some(value),
            "chasm-root-subvol" => e.root_subvol = Some(value),
            _ => {}
        }
    }
    e
}

/// Version order as the UAPI version format: runs of digits compare as
/// numbers and sort after runs of letters; other characters separate.
#[must_use]
pub fn version_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        a = skip_separators(a);
        b = skip_separators(b);
        match (a.is_empty(), b.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let (sa, ra) = segment(a);
        let (sb, rb) = segment(b);
        let order = match (sa[0].is_ascii_digit(), sb[0].is_ascii_digit()) {
            (true, true) => {
                let na = trim_zeros(sa);
                let nb = trim_zeros(sb);
                na.len().cmp(&nb.len()).then_with(|| na.cmp(nb))
            }
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => sa.cmp(sb),
        };
        if order != Ordering::Equal {
            return order;
        }
        a = ra;
        b = rb;
    }
}

fn skip_separators(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|c| !c.is_ascii_alphanumeric()).count();
    &s[n..]
}

fn segment(s: &[u8]) -> (&[u8], &[u8]) {
    let digit = s[0].is_ascii_digit();
    let n = s
        .iter()
        .take_while(|c| {
            if digit {
                c.is_ascii_digit()
            } else {
                c.is_ascii_alphabetic()
            }
        })
        .count();
    s.split_at(n)
}

fn trim_zeros(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&c| c == b'0').count();
    &s[n..]
}

/// The Boot Loader Specification's order: entries with a sort key first,
/// by sort key, then machine ID, then version newest first; then the rest
/// by file name, newest version first.
fn spec_order(a: &Entry, b: &Entry) -> Ordering {
    match (&a.sort_key, &b.sort_key) {
        (Some(ka), Some(kb)) => ka
            .cmp(kb)
            .then_with(|| a.machine_id.cmp(&b.machine_id))
            .then_with(|| {
                version_cmp(
                    b.version.as_deref().unwrap_or(""),
                    a.version.as_deref().unwrap_or(""),
                )
            })
            .then_with(|| version_cmp(&b.id, &a.id)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => version_cmp(&b.id, &a.id),
    }
}

/// `/EFI/nixos/x.efi` as a path on the volume: `EFI\nixos\x.efi`.
fn volume_path(p: &str) -> String {
    p.replace('/', "\\").trim_start_matches('\\').to_owned()
}

/// The entries in `loader\entries` that can start on x64, in spec order.
pub fn entries(files: &mut dyn Files) -> Vec<Entry> {
    let mut out: Vec<Entry> = files
        .list(ENTRIES_DIR)
        .into_iter()
        .filter(|f| !f.dir)
        .filter_map(|f| {
            let id = f.name.strip_suffix(".conf")?.to_owned();
            let bytes = files.read(&format!("{ENTRIES_DIR}\\{}", f.name))?;
            Some(parse(&id, &String::from_utf8_lossy(&bytes)))
        })
        .filter(|e| e.linux.is_some() || e.efi.is_some())
        .filter(|e| {
            e.architecture
                .as_deref()
                .is_none_or(|a| a.eq_ignore_ascii_case("x64"))
        })
        .collect();
    out.sort_by(spec_order);
    out
}

/// What starting `e` needs: its program and command line (the `options`
/// lines, then `initrd=` for each initrd, as systemd-boot passes them).
fn boot(e: &Entry) -> (String, Option<String>) {
    let program = e.linux.as_deref().or(e.efi.as_deref()).unwrap_or("");
    let mut parts: Vec<String> = e.options.clone();
    parts.extend(
        e.initrd
            .iter()
            .map(|i| format!("initrd=\\{}", volume_path(i))),
    );
    let options = (!parts.is_empty()).then(|| parts.join(" "));
    (format!("\\{}", volume_path(program)), options)
}

/// Menu entries for the volume's BLS entries, and the volume paths of the
/// programs they start (so plain scanning leaves those out).
pub fn found(files: &mut dyn Files) -> (Vec<Found>, Vec<String>) {
    // Snapshot entries only appear under their menuentry's `snapshots`.
    let all: Vec<Entry> = entries(files)
        .into_iter()
        .filter(|e| e.root_subvol.is_none())
        .collect();
    let mut claimed = Vec::new();
    let mut out: Vec<Found> = Vec::new();
    let mut keys: Vec<(Option<String>, Option<String>, String)> = Vec::new();
    for e in &all {
        let title = e.title.clone().unwrap_or_else(|| e.id.clone());
        let key = (e.sort_key.clone(), e.machine_id.clone(), title.clone());
        let (loader, options) = boot(e);
        claimed.push(loader.trim_start_matches('\\').to_owned());
        if let Some(i) = keys.iter().position(|k| *k == key) {
            out[i].submenus.push(SubEntry {
                title: e.version.clone().unwrap_or_else(|| e.id.clone()),
                id: Some(format!("{}.conf", e.id)),
                loader: Some(loader),
                options,
                ..SubEntry::default()
            });
            continue;
        }
        keys.push(key);
        let first_word = e
            .sort_key
            .clone()
            .unwrap_or_else(|| title.split_whitespace().next().unwrap_or("").to_owned())
            .to_ascii_lowercase();
        let linux = e.linux.is_some();
        let mut icons = Vec::new();
        if !first_word.is_empty() {
            icons.push(format!("os_{first_word}"));
        }
        icons.push(if linux { "os_linux" } else { "os_unknown" }.to_owned());
        out.push(Found {
            loader,
            title,
            ostype: linux.then_some('L'),
            icons,
            options,
            submenus: Vec::new(),
            id: Some(format!("{}.conf", e.id)),
            version: Some(e.version.clone().unwrap_or_else(|| e.id.clone())),
        });
    }
    (out, claimed)
}

/// Snapshot entries (with `chasm-root-subvol`) whose sort key is
/// `sort_key`, newest first, as submenu entries of the menuentry that asks
/// for them with `snapshots <sort-key>`.
pub fn snapshots(files: &mut dyn Files, sort_key: &str) -> Vec<SubEntry> {
    entries(files)
        .into_iter()
        .filter(|e| e.root_subvol.is_some() && e.sort_key.as_deref() == Some(sort_key))
        .map(|e| {
            let (loader, options) = boot(&e);
            SubEntry {
                title: e.version.clone().unwrap_or_else(|| e.id.clone()),
                id: Some(format!("{}.conf", e.id)),
                loader: Some(loader),
                options,
                root_subvol: e.root_subvol,
                ..SubEntry::default()
            }
        })
        .collect()
}
