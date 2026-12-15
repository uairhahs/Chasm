//! What to change on the ESP, decided from what snapper and the ESP hold.

/// Where entries go and how they look.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The entries' `title` (the OS entry's title).
    pub title: String,
    /// The entries' `sort-key`; the menuentry's `snapshots` names it.
    pub sort_key: String,
    /// The snapper config (`root`): part of the entry file names.
    pub config: String,
}

/// One snapper snapshot.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub num: u32,
    pub date: String,
    pub description: String,
    /// The subvolume, relative to the btrfs top level.
    pub subvol: String,
    /// Kernel versions in its `/usr/lib/modules` that are installed kernels.
    pub kvers: Vec<String>,
}

/// The changes, in the order to make them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Plan {
    /// UKIs to keep: (path on the ESP, kernel version).
    pub copy: Vec<(String, String)>,
    /// Kept kernel versions no snapshot needs any more.
    pub remove_kept: Vec<String>,
    /// Entry files to write: (file name, contents).
    pub entries: Vec<(String, String)>,
    /// Entry files of this config whose snapshot is gone.
    pub remove_entries: Vec<String>,
    /// Snapshots with no UKI for any of their kernels.
    pub skipped: Vec<u32>,
}

/// Kept UKIs live here on the ESP.
pub const KEPT_DIR: &str = "EFI/Linux/chasm-kept";

/// `6.18.2-2-cachyos` before `6.18.10-1-cachyos`: digit runs compare as
/// numbers.
fn kver_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> Vec<Result<u64, String>> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut digits = false;
        for c in s.chars() {
            if !cur.is_empty() && c.is_ascii_digit() != digits {
                out.push(if digits {
                    Ok(cur.parse().unwrap_or(0))
                } else {
                    Err(cur.clone())
                });
                cur.clear();
            }
            digits = c.is_ascii_digit();
            cur.push(c);
        }
        if !cur.is_empty() {
            out.push(if digits {
                Ok(cur.parse().unwrap_or(0))
            } else {
                Err(cur)
            });
        }
        out
    };
    split(a).cmp(&split(b))
}

/// Decide the changes. `ukis`: (path, kernel version) of the UKIs on the
/// ESP; `kept`: kernel versions already in [`KEPT_DIR`]; `existing`: file
/// names in `loader/entries`.
#[must_use]
pub fn plan(
    settings: &Settings,
    snapshots: &[Snapshot],
    ukis: &[(String, String)],
    kept: &[String],
    existing: &[String],
) -> Plan {
    let mut p = Plan::default();
    let mut needed: Vec<String> = Vec::new();
    let prefix = format!("chasm-snapshot-{}-", settings.config);
    let mut wanted_entries = Vec::new();
    for s in snapshots {
        let mut kvers: Vec<&String> = s
            .kvers
            .iter()
            .filter(|k| kept.contains(k) || ukis.iter().any(|(_, u)| u == *k))
            .collect();
        kvers.sort_by(|a, b| kver_cmp(b, a));
        let Some(kver) = kvers.first() else {
            p.skipped.push(s.num);
            continue;
        };
        if !kept.contains(kver)
            && !needed.contains(kver)
            && let Some((path, _)) = ukis.iter().find(|(_, u)| u == *kver)
        {
            p.copy.push((path.clone(), (*kver).clone()));
        }
        if !needed.contains(kver) {
            needed.push((*kver).clone());
        }
        let date: String = s.date.chars().take(16).collect();
        let mut version = format!("Snapshot {}, {date}", s.num);
        if !s.description.is_empty() {
            version.push_str(", ");
            version.push_str(&s.description);
        }
        let name = format!("{prefix}{}.conf", s.num);
        let text = format!(
            "title {}\nversion {version}\nsort-key {}\nefi /{KEPT_DIR}/{kver}.efi\nchasm-root-subvol {}\n",
            settings.title, settings.sort_key, s.subvol
        );
        wanted_entries.push(name.clone());
        p.entries.push((name, text));
    }
    p.remove_kept = kept
        .iter()
        .filter(|k| !needed.contains(k))
        .cloned()
        .collect();
    p.remove_entries = existing
        .iter()
        .filter(|e| {
            e.strip_prefix(&prefix)
                .and_then(|r| r.strip_suffix(".conf"))
                .is_some_and(|n| n.parse::<u32>().is_ok())
                && !wanted_entries.contains(e)
        })
        .cloned()
        .collect();
    p
}
