//! Linux kernels found by scanning: their initrd, command line and
//! submenu entries, following RefindPlus `Main/linux.c` (`FindInitrd`,
//! `GetMainLinuxOptions`, `AddInitrdToOptions`, `AddKernelToSubmenu`) and
//! `GenerateSubScreen` in `Main/scan.c`.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::config::{SubEntry, tokenize};
use crate::scan::Files;

/// RefindPlus `LINUX_OPTIONS_FILENAMES`, in the order it tries them.
const OPTIONS_FILES: [&str; 4] = [
    "refindplus_linux.conf",
    "refindplus-linux.conf",
    "refind_linux.conf",
    "refind-linux.conf",
];

/// RefindPlus `KERNEL_VERSION`.
const VERSION_TAG: &str = "%v";

/// RefindPlus `FindNumbers`: from the first digit to the last one, or
/// `None` without digits (or with a single digit at the very start).
#[must_use]
pub fn find_numbers(s: &str) -> Option<&str> {
    let first = s.find(|c: char| c.is_ascii_digit())?;
    let last = s.rfind(|c: char| c.is_ascii_digit())?;
    (last > 0).then(|| &s[first..=last])
}

/// The directory part of `path` (no leading or trailing backslash).
fn dir_of(path: &str) -> &str {
    let path = path.trim_start_matches('\\');
    path.rfind('\\').map_or("", |i| &path[..i])
}

fn base_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// RefindPlus `FindInitrd`: an `init*` or `booster*` file next to the
/// kernel whose version (`find_numbers`) is the kernel's (or neither has
/// one). With several, the one sharing the most characters after the
/// version wins, then the shortest. Returned as `\dir\name`.
pub fn find_initrd(files: &mut dyn Files, kernel: &str) -> Option<String> {
    let dir = dir_of(kernel);
    let kernel_path = format!("\\{}", kernel.trim_start_matches('\\'));
    let version = find_numbers(base_name(kernel));
    let prefix = if dir.is_empty() {
        "\\".to_owned()
    } else {
        format!("\\{dir}\\")
    };
    let candidates: Vec<String> = files
        .list(dir)
        .into_iter()
        .filter(|e| {
            let lower = e.name.to_ascii_lowercase();
            !e.dir && (lower.starts_with("init") || lower.starts_with("booster"))
        })
        .filter(|e| {
            let theirs = find_numbers(&e.name);
            match (version, theirs) {
                (Some(v), Some(t)) => v.eq_ignore_ascii_case(t),
                (None, None) => true,
                _ => false,
            }
        })
        .map(|e| format!("{prefix}{}", e.name))
        .collect();
    let after = |s: &str| -> Option<String> {
        let v = version?;
        s.find(v).map(|i| s[i..].to_owned())
    };
    let kernel_tail = after(&kernel_path);
    let mut best: Option<(usize, &String)> = None;
    for c in &candidates {
        let shared = match (&kernel_tail, after(c)) {
            (Some(k), Some(t)) => k.chars().zip(t.chars()).take_while(|(a, b)| a == b).count(),
            _ => 0,
        };
        let better = best.is_none_or(|(n, b)| shared > n || (shared == n && c.len() < b.len()));
        if better {
            best = Some((shared, c));
        }
    }
    best.map(|(_, c)| c.clone())
}

/// RefindPlus `AddInitrdToOptions`: `%v` becomes the initrd's version;
/// otherwise `initrd=<path>` is appended unless the options name one.
#[must_use]
pub fn add_initrd(options: Option<&str>, initrd: Option<&str>) -> Option<String> {
    let Some(initrd) = initrd else {
        return options.map(ToOwned::to_owned);
    };
    match options {
        Some(o) if o.contains(VERSION_TAG) => {
            Some(o.replace(VERSION_TAG, find_numbers(initrd).unwrap_or("")))
        }
        Some(o) if o.contains("initrd=") => Some(o.to_owned()),
        Some(o) => Some(format!("{o} initrd={initrd}")),
        None => Some(format!("initrd={initrd}")),
    }
}

/// The lines of the kernel's options file (`refind_linux.conf` and its
/// other names), each split into tokens; `None` when there is none.
pub fn options_file(files: &mut dyn Files, kernel: &str) -> Option<Vec<Vec<String>>> {
    let dir = dir_of(kernel);
    OPTIONS_FILES.iter().find_map(|name| {
        let path = if dir.is_empty() {
            (*name).to_owned()
        } else {
            format!("{dir}\\{name}")
        };
        let bytes = files.read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        Some(
            text.lines()
                .map(tokenize)
                .filter(|t| !t.is_empty())
                .collect(),
        )
    })
}

/// RefindPlus `CapitalisedCase`, simplified: each space-separated word
/// starts with a capital.
#[must_use]
pub fn capitalised(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or_else(String::new, |f| {
                let mut out: String = f.to_uppercase().collect();
                out.push_str(c.as_str());
                out
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A kernel's command line and the submenu entries its options file
/// gives (`GetMainLinuxOptions` and the Linux part of `GenerateSubScreen`).
pub fn kernel_details(
    files: &mut dyn Files,
    kernel: &str,
    fold: bool,
) -> (Option<String>, Vec<SubEntry>) {
    let initrd = find_initrd(files, kernel);
    let lines = options_file(files, kernel).unwrap_or_default();
    let kernel_version = find_numbers(kernel).unwrap_or("");
    let initrd_version = initrd.as_deref().and_then(find_numbers).unwrap_or("");
    let first = lines.first().and_then(|l| l.get(1)).map(|o| {
        if initrd.is_some() {
            o.replace(VERSION_TAG, initrd_version)
        } else {
            o.clone()
        }
    });
    let options = add_initrd(first.as_deref(), initrd.as_deref());
    let tag = if fold {
        " : Current Default Kernel"
    } else {
        ""
    };
    let submenus = lines
        .iter()
        .skip(1)
        .map(|line| SubEntry {
            title: capitalised(&format!("{}{tag}", line[0])),
            options: add_initrd(
                line.get(1)
                    .map(|o| o.replace(VERSION_TAG, kernel_version))
                    .as_deref(),
                initrd.as_deref(),
            ),
            ..SubEntry::default()
        })
        .collect();
    (options, submenus)
}

/// RefindPlus `AddKernelToSubmenu`: one submenu entry per line (with
/// options) of the main kernel's options file, starting `other`.
pub fn folded_kernel(files: &mut dyn Files, main: &str, other: &str) -> Vec<SubEntry> {
    let Some(lines) = options_file(files, main) else {
        return Vec::new();
    };
    let initrd = find_initrd(files, other);
    let version = find_numbers(other).unwrap_or("");
    let loader = format!("\\{}", other.trim_start_matches('\\'));
    lines
        .iter()
        .filter(|l| l.len() >= 2)
        .map(|line| SubEntry {
            title: format!("{} : {}", capitalised(&line[0]), base_name(other)),
            loader: Some(loader.clone()),
            options: add_initrd(
                Some(&line[1].replace(VERSION_TAG, version)),
                initrd.as_deref(),
            ),
            ..SubEntry::default()
        })
        .collect()
}

/// RefindPlus `ParseReleaseFile`: the distribution named by `ID`,
/// `DISTRIB_ID`, `NAME` or `ID_LIKE` in `etc\os-release` (or
/// `usr\lib\os-release`, then `etc\lsb-release`), first letter capitalised,
/// and what it is based on. MX Linux calls itself Debian there; its
/// `etc\mx-version` tells them apart.
pub fn release(files: &mut dyn Files) -> Option<Release> {
    let file = [
        "etc\\os-release",
        "usr\\lib\\os-release",
        "etc\\lsb-release",
    ]
    .iter()
    .find_map(|p| files.read(p))?;
    let text = String::from_utf8_lossy(&file);
    let lines: Vec<Vec<String>> = text.lines().map(tokenize).collect();
    let value = |key: &str| {
        lines
            .iter()
            .find(|l| l.len() > 1 && l[0].eq_ignore_ascii_case(key))
            .map(|l| l[1].as_str())
    };
    // `ID_LIKE` lists the closest first: "ubuntu debian".
    let mut like: Vec<String> = value("ID_LIKE")
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(ToOwned::to_owned)
        .collect();
    let name = ["ID", "DISTRIB_ID", "NAME"]
        .iter()
        .find_map(|key| value(key))
        .or_else(|| like.first().map(String::as_str))?;
    if name.eq_ignore_ascii_case("debian") && files.read("etc\\mx-version").is_some() {
        like.insert(0, "debian".to_owned());
        return Some(Release {
            name: "MX".to_owned(),
            like,
        });
    }
    let mut c = name.chars();
    let name = c.next().map_or_else(String::new, |f| {
        let mut out: String = f.to_uppercase().collect();
        out.push_str(c.as_str());
        out
    });
    Some(Release { name, like })
}

/// A volume's Linux distribution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub name: String,
    /// What it is based on (`ID_LIKE`), closest first.
    pub like: Vec<String>,
}
