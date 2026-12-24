//! Finding boot loaders on a volume without manual stanzas, following
//! RefindPlus `Main/scan.c`: `ScanEfiFiles` (what to look at, in which
//! order), `ScanLoaderDir` (one directory), `ShouldScan` (`dont_scan_dirs`)
//! and `AddLoaderEntry` (titles and OS types). Mac loaders are not looked
//! for; Linux kernels without an `.efi` name come in a later slice.

use crate::linux::Release;
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::config::SubEntry;

/// One directory entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Modification time, any monotonic encoding: newer is larger.
    pub modified: u64,
}

/// Read access to one volume. Paths have no leading backslash and use `\`
/// between parts; the root directory is `""`.
pub trait Files {
    /// The entries of `dir`, empty when it doesn't exist.
    fn list(&mut self, dir: &str) -> Vec<FileEntry>;
    /// The whole file.
    fn read(&mut self, path: &str) -> Option<Vec<u8>>;
    /// The first `len` bytes (to check a program's header), without reading
    /// the rest: an initrd named `.efi` can be 45 MB.
    fn head(&mut self, path: &str, len: usize) -> Option<Vec<u8>>;
}

/// The user's scanning settings, added to RefindPlus's built-in lists.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Rules {
    /// `scan_all_linux_kernels`: kernels without `.efi` are loaders too.
    pub scan_all_linux_kernels: bool,
    /// `fold_linux_kernels`: older kernels in a directory become submenu
    /// entries of the newest.
    pub fold_linux_kernels: bool,
    /// `dont_scan_dirs`: `dir` or `volume:dir`.
    pub dont_scan_dirs: Vec<String>,
    /// `dont_scan_files`: `name`, `dir\name` or `volume:dir\name`.
    pub dont_scan_files: Vec<String>,
    /// `also_scan_dirs`: always scanned (RefindPlus: only when nothing else
    /// was found on the volume).
    pub also_scan_dirs: Vec<String>,
    /// `linux_prefixes`: kernel file name prefixes.
    pub linux_prefixes: Vec<String>,
}

impl Default for Rules {
    /// RefindPlus's defaults: both Linux settings on, no extra lists.
    fn default() -> Self {
        Self {
            scan_all_linux_kernels: true,
            fold_linux_kernels: true,
            dont_scan_dirs: Vec::new(),
            dont_scan_files: Vec::new(),
            also_scan_dirs: Vec::new(),
            linux_prefixes: Vec::new(),
        }
    }
}

/// The volume being scanned.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    /// What `volume:` prefixes in `dont_scan_*` can call it: its label,
    /// partition name and partition GUID.
    pub names: &'a [&'a str],
    /// Chasm's own directory (`EFI\refind`) when this is Chasm's volume.
    pub self_dir: Option<&'a str>,
}

/// A loader found on a volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// EFI path, e.g. `\EFI\Microsoft\Boot\bootmgfw.efi`.
    pub loader: String,
    /// RefindPlus's loader title (before "Load ... from <volume>").
    pub title: String,
    /// `W` Windows, `L` Linux, `G` GRUB, `S` systemd-boot, `O` `OpenCore`,
    /// `C` Clover, `E` ELILO.
    pub ostype: Option<char>,
    /// Theme icon names to try, best first (without `.png`).
    pub icons: Vec<String>,
    /// The command line (Linux kernels: options and `initrd=`).
    pub options: Option<String>,
    /// Submenu entries (Linux kernels: `refind_linux.conf` lines and
    /// folded older kernels).
    pub submenus: Vec<SubEntry>,
    /// Boot Loader Interface ID (BLS entries: the file name).
    pub id: Option<String>,
    /// A BLS entry's version, its title in a submenu once another
    /// generation is promoted over it.
    pub version: Option<String>,
    /// A BLS entry's boot counter.
    pub tries: Option<crate::bls::Tries>,
}

const FALLBACK_DIR: &str = "EFI\\BOOT";
const FALLBACK_NAME: &str = "bootx64.efi";
const LINUX_DIR: &str = "EFI\\Linux";
const WINDOWS_DIR: &str = "EFI\\Microsoft\\Boot";

/// RefindPlus `TOOL_LOCATIONS`: never scanned for loaders.
const TOOL_DIRS: [&str; 2] = ["EFI\\tools", "EFI\\BOOT\\tools"];

/// RefindPlus `DONT_SCAN_FILES` and the tool lists merged into it (x64).
const SKIP_FILES: &[&str] = &[
    // DONT_SCAN_FILES
    "shim.efi",
    "shimx64.efi",
    "shim-fedora.efi",
    "shim-centos.efi",
    "PreLoader.efi",
    "fb.efi",
    "fbx64.efi",
    // SP_FILES
    "refind_x64_REL.efi",
    "refind_x64_DBG.efi",
    "refind_x64_NPT.efi",
    "x64_RefindPlus_REL.efi",
    "x64_RefindPlus_DBG.efi",
    "x64_RefindPlus_NPT.efi",
    "REL-OpenCore.efi",
    "DBG-OpenCore.efi",
    "BOOTx64-REL.efi",
    "BOOTx64-DBG.efi",
    "BOOTx64-NPT.efi",
    // MOK_FILES
    "MokManager.efi",
    "HashTool.efi",
    "HashTool-signed.efi",
    "KeyTool.efi",
    "KeyTool-signed.efi",
    "mm.efi",
    "mm_x64.efi",
    "mmx64.efi",
    // SHELL_FILES
    "shell.efi",
    "shell_x64.efi",
    "shellx64.efi",
    "x64_shell.efi",
    // GDISK_FILES
    "gdisk.efi",
    "gdisk_x64.efi",
    "gdiskx64.efi",
    "x64_gdisk.efi",
    // GPTSYNC_FILES
    "gptsync.efi",
    "gptsync_x64.efi",
    "gptsyncx64.efi",
    "x64_gptsync.efi",
    // NETBOOT_FILES
    "ipxe.efi",
    "ipxe_x64.efi",
    "ipxex64.efi",
    "x64_ipxe.efi",
    // FWUPDATE_FILES
    "fwup.efi",
    "fwup_x64",
    "fwupx64.efi",
    // NVRAMCLEAN_FILES
    "CleanNvram.efi",
    "CleanNvramx64.efi",
    "CleanNvram_x64.efi",
    "x64_CleanNvram.efi",
];

/// RefindPlus `MEMTEST_FILES` (x64).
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

/// RefindPlus `SKIPNAME_PATTERNS` (x64): other architectures.
const OTHER_ARCHES: [&str; 3] = ["ia32", "aa64", "mips"];

/// RefindPlus `LINUX_PREFIXES` (x64).
const LINUX_PREFIXES: [&str; 3] = ["vmlinuz", "kernel", "bzImage"];

/// Where a volume's kernels may be, tried when nothing else was found on it:
/// `boot`, and the same in the usual names for a btrfs root subvolume.
const BOOT_DIRS: [&str; 4] = ["boot", "@\\boot", "root\\boot", "@root\\boot"];

/// RefindPlus `MAIN_LINUX_DISTROS`, and the ones 0.14.2.AG added icons for.
const DISTROS: [&str; 20] = [
    "Arch",
    "Bazzite",
    "CachyOS",
    "Debian",
    "Deepin",
    "Elementary",
    "EndeavourOS",
    "Fedora",
    "Gentoo",
    "LinuxMint",
    "Manjaro",
    "Omarchy",
    "OpenSUSE",
    "Pop",
    "Redhat",
    "Slackware",
    "SteamOS",
    "SUSE",
    "Ubuntu",
    "Zorin",
];

/// Every loader on one volume, in RefindPlus's order: Windows, the root
/// directory, `EFI\Linux`, each other `EFI\<dir>` and `also_scan_dirs`; then,
/// only if nothing else was found, `BOOT_DIRS` and `EFI\BOOT\bootx64.efi`.
pub fn scan(files: &mut dyn Files, rules: &Rules, place: &Place) -> Vec<Found> {
    let mut s = Scanner {
        files,
        rules,
        place,
        found: Vec::new(),
        claimed: Vec::new(),
        scanned: Vec::new(),
        fallback: true,
        release_read: false,
        release: None,
    };
    s.windows();
    // Chasm extension: Boot Loader Specification Type #1 entries.
    let (bls, claimed) = crate::bls::found(s.files);
    if !bls.is_empty() {
        s.fallback = false;
    }
    s.found.extend(bls);
    s.claimed = claimed;
    if s.dir("") {
        s.fallback = false;
    }
    s.linux_dir();
    for entry in s.files.list("EFI") {
        let skip = !entry.dir
            || entry.name.starts_with('.')
            || entry.name.eq_ignore_ascii_case("tools")
            || entry.name.eq_ignore_ascii_case("Linux");
        if !skip && s.dir(&format!("EFI\\{}", entry.name)) {
            s.fallback = false;
        }
    }
    for dir in &rules.also_scan_dirs {
        let (volume, dir) = split_volume(dir);
        if volume.is_some_and(|v| !s.named(v)) {
            continue;
        }
        let dir = clean(dir);
        if !dir.is_empty() && s.dir(&dir) {
            s.fallback = false;
        }
    }
    for dir in BOOT_DIRS {
        if s.fallback && s.dir(dir) {
            s.fallback = false;
        }
    }
    if s.fallback {
        let path = format!("{FALLBACK_DIR}\\{FALLBACK_NAME}");
        if s.should_scan(FALLBACK_DIR)
            && s.exists(FALLBACK_DIR, FALLBACK_NAME)
            && !s.skipped_file(FALLBACK_DIR, "BOOTx64.efi")
        {
            s.add(&path, Some("UEFI Fallback File"));
        }
    }
    s.found
}

struct Scanner<'a> {
    files: &'a mut dyn Files,
    rules: &'a Rules,
    place: &'a Place<'a>,
    found: Vec<Found>,
    /// Programs `loader\\entries` already starts (left out of plain scanning).
    claimed: Vec<String>,
    /// Directories `dir` has been through, so none is listed twice.
    scanned: Vec<String>,
    /// Nothing found yet that makes the fallback loader redundant.
    fallback: bool,
    /// `os-release` has been read (into `release`).
    release_read: bool,
    /// The volume's distribution from `os-release`.
    release: Option<Release>,
}

impl Scanner<'_> {
    fn windows(&mut self) {
        if !self.should_scan(WINDOWS_DIR) {
            return;
        }
        let backup = self.exists(WINDOWS_DIR, "bkpbootmgfw.efi")
            && !self.skipped_file(WINDOWS_DIR, "bkpbootmgfw.efi");
        if backup {
            let path = format!("{WINDOWS_DIR}\\bkpbootmgfw.efi");
            self.add(&path, Some("Instance: Windows (UEFI) | BRBackup"));
            self.not_fallback_if_same(&path);
        }
        if self.exists(WINDOWS_DIR, "bootmgfw.efi")
            && !self.skipped_file(WINDOWS_DIR, "bootmgfw.efi")
        {
            let path = format!("{WINDOWS_DIR}\\bootmgfw.efi");
            let title = if backup {
                "Instance: Windows (UEFI) | Possibly GRUB"
            } else {
                "Instance: Windows (UEFI)"
            };
            self.add(&path, Some(title));
            self.not_fallback_if_same(&path);
        }
    }

    /// `EFI\Linux`: unified kernel images (RefindPlus `BLS2_PATH`). A
    /// `.efi` with a `.efi.signed` next to it gives way to the signed one.
    fn linux_dir(&mut self) {
        let entries = self.files.list(LINUX_DIR);
        for entry in &entries {
            if entry.dir {
                continue;
            }
            let lower = entry.name.to_ascii_lowercase();
            let signed = format!("{}.signed", entry.name);
            let show = if has_suffix(&lower, ".efi") {
                !entries.iter().any(|e| e.name.eq_ignore_ascii_case(&signed))
            } else {
                has_suffix(&lower, ".efi.signed")
            };
            if show {
                self.fallback = false;
                self.add(&format!("{LINUX_DIR}\\{}", entry.name), None);
            }
        }
    }

    /// RefindPlus `ScanLoaderDir` for `.efi` files: `true` if any loader
    /// was found.
    fn dir(&mut self, path: &str) -> bool {
        if !self.should_scan(path) || TOOL_DIRS.iter().any(|t| t.eq_ignore_ascii_case(path)) {
            return false;
        }
        let key = path.to_ascii_lowercase();
        if self.scanned.contains(&key) {
            return false;
        }
        self.scanned.push(key);
        let mut loaders: Vec<FileEntry> = Vec::new();
        let entries = self.files.list(path);
        for entry in &entries {
            let kernel_name = self.rules.scan_all_linux_kernels && self.kernel_name(&entry.name);
            if entry.dir || !(has_suffix(&entry.name.to_ascii_lowercase(), ".efi") || kernel_name) {
                continue;
            }
            let full = join(path, &entry.name);
            let is_fallback = entry.name.eq_ignore_ascii_case(FALLBACK_NAME);
            let lower = entry.name.to_ascii_lowercase();
            let signed = format!("{}.signed", entry.name);
            let skip = entry.name.starts_with('.')
                || (is_fallback && path.eq_ignore_ascii_case(FALLBACK_DIR))
                || (!is_fallback && in_list(&entry.name, MEMTEST_FILES))
                || in_list(&entry.name, SKIP_FILES)
                || self.skipped_file(path, &entry.name)
                || OTHER_ARCHES.iter().any(|a| lower.contains(a))
                || lower.starts_with("efi_shell-")
                || entries.iter().any(|e| e.name.eq_ignore_ascii_case(&signed))
                || self.claimed.iter().any(|c| c.eq_ignore_ascii_case(&full))
                || self.already_found(&full)
                || !self.valid_loader(&full);
            if !skip {
                loaders.push(entry.clone());
            }
        }
        // Newest first (RefindPlus `AddLoaderListEntry`).
        loaders.sort_by_key(|e| core::cmp::Reverse(e.modified));
        // RefindPlus `ScanLoaderDir`: with `fold_linux_kernels`, kernels
        // after the first (newest) join its submenu.
        let mut first_kernel: Option<(usize, String)> = None;
        for entry in &loaders {
            let full = join(path, &entry.name);
            self.not_fallback_if_same(&full);
            let linux = self.linux_path(&full);
            if linux
                && self.rules.fold_linux_kernels
                && let Some((i, main)) = &first_kernel
            {
                let subs = crate::linux::folded_kernel(self.files, main, &full);
                self.found[*i].submenus.extend(subs);
                continue;
            }
            self.add(&full, None);
            if linux && first_kernel.is_none() {
                first_kernel = Some((self.found.len() - 1, full));
            }
        }
        !loaders.is_empty()
    }

    /// `path` is an entry already: `windows` and `linux_dir` look in
    /// directories that `also_scan_dirs` can name too.
    fn already_found(&self, path: &str) -> bool {
        self.found
            .iter()
            .any(|f| f.loader.trim_start_matches('\\').eq_ignore_ascii_case(path))
    }

    /// RefindPlus `ShouldScan`: not Chasm's own directory, not memtest, not
    /// in `dont_scan_dirs` (optionally for a named volume only).
    fn should_scan(&self, path: &str) -> bool {
        if self
            .place
            .self_dir
            .is_some_and(|own| clean(own).eq_ignore_ascii_case(path))
        {
            return false;
        }
        if path.to_ascii_lowercase().contains("\\memtest") {
            return false;
        }
        !self.rules.dont_scan_dirs.iter().any(|entry| {
            let (volume, dir) = split_volume(entry);
            clean(dir).eq_ignore_ascii_case(path) && volume.is_none_or(|v| self.named(v))
        })
    }

    /// `dont_scan_files` names `name` in `dir`: as a bare name, as
    /// `dir\name`, or as `volume:dir\name` for this volume.
    fn skipped_file(&self, dir: &str, name: &str) -> bool {
        let full = join(dir, name);
        self.rules.dont_scan_files.iter().any(|entry| {
            let (volume, path) = split_volume(entry);
            let path = clean(path);
            let matches = path.eq_ignore_ascii_case(name) || path.eq_ignore_ascii_case(&full);
            matches && volume.is_none_or(|v| self.named(v))
        })
    }

    fn named(&self, volume: &str) -> bool {
        self.place
            .names
            .iter()
            .any(|n| n.eq_ignore_ascii_case(volume))
    }

    fn exists(&mut self, dir: &str, name: &str) -> bool {
        self.files
            .list(dir)
            .iter()
            .any(|e| !e.dir && e.name.eq_ignore_ascii_case(name))
    }

    /// The size of the file at `path`, as its directory lists it.
    fn size(&mut self, path: &str) -> Option<u64> {
        let (dir, name) = path.rsplit_once('\\').unwrap_or(("", path));
        let entries = self.files.list(dir);
        let file = entries
            .iter()
            .find(|e| !e.dir && e.name.eq_ignore_ascii_case(name))?;
        Some(file.size)
    }

    /// RefindPlus `IsValidLoader`: a PE image for x64.
    fn valid_loader(&mut self, path: &str) -> bool {
        self.files.head(path, 4096).is_some_and(|b| is_x64_pe(&b))
    }

    /// RefindPlus `DuplicatesFallback`: a loader identical to
    /// `EFI\BOOT\bootx64.efi` makes the fallback entry redundant.
    fn not_fallback_if_same(&mut self, path: &str) {
        if path.eq_ignore_ascii_case(&format!("{FALLBACK_DIR}\\{FALLBACK_NAME}")) {
            return;
        }
        let fallback = join(FALLBACK_DIR, FALLBACK_NAME);
        // Reading both is slow, and pointless if their sizes differ.
        if self.size(path) != self.size(&fallback) {
            return;
        }
        if let (Some(a), Some(b)) = (self.files.read(path), self.files.read(&fallback))
            && a == b
        {
            self.fallback = false;
        }
    }

    /// A file name starting with a Linux kernel prefix (RefindPlus
    /// `LinuxMatchPatterns`: `vmlinuz*`, `kernel*`, `bzImage*`).
    fn kernel_name(&self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        self.prefixes()
            .any(|p| lower.starts_with(&p.to_ascii_lowercase()))
    }

    /// RefindPlus `IsListItemSubstringIn (FullName, LinuxPrefixes)`.
    fn linux_path(&self, path: &str) -> bool {
        let lower = path.to_ascii_lowercase();
        self.prefixes()
            .any(|p| lower.contains(&p.to_ascii_lowercase()))
    }

    fn prefixes(&self) -> impl Iterator<Item = &str> {
        LINUX_PREFIXES
            .iter()
            .copied()
            .chain(self.rules.linux_prefixes.iter().map(String::as_str))
    }

    fn release(&mut self) -> Option<Release> {
        if !self.release_read {
            self.release_read = true;
            self.release = crate::linux::release(self.files);
        }
        self.release.clone()
    }

    fn add(&mut self, path: &str, title: Option<&str>) {
        let mut options = None;
        let mut submenus = Vec::new();
        let (title, ostype, icons) = if let Some(t) = title {
            let ostype = t.starts_with("Instance: Windows").then_some('W');
            let icons = if ostype == Some('W') {
                windows_icons()
            } else {
                alloc::vec!["os_unknown".to_owned()]
            };
            (t.to_owned(), ostype, icons)
        } else {
            let stub = is_stub(path, &self.rules.linux_prefixes);
            let release = if stub { self.release() } else { None };
            let d = describe(
                path,
                &self.rules.linux_prefixes,
                release.as_ref(),
                self.rules.fold_linux_kernels,
            );
            if stub {
                (options, submenus) =
                    crate::linux::kernel_details(self.files, path, self.rules.fold_linux_kernels);
            }
            d
        };
        self.found.push(Found {
            loader: format!("\\{path}"),
            title,
            ostype,
            icons,
            options,
            submenus,
            id: None,
            version: None,
            tries: None,
        });
    }
}

/// A Linux kernel started through its EFI stub: a path naming a kernel
/// prefix that isn't a UKI in `EFI\\Linux` or a GRUB, ELILO or systemd-boot
/// loader.
fn is_stub(path: &str, extra_prefixes: &[String]) -> bool {
    let lower = path.to_ascii_lowercase();
    let has = |s: &str| lower.contains(&s.to_ascii_lowercase());
    let uki = lower.starts_with(&format!("{}\\", LINUX_DIR.to_ascii_lowercase()));
    !uki && !has("\\Elilo")
        && !has("\\Grub")
        && !has("\\SystemD")
        && !has("\\GummiBoot")
        && LINUX_PREFIXES
            .iter()
            .copied()
            .chain(extra_prefixes.iter().map(String::as_str))
            .any(has)
}

/// A kernel's title: "Instance: Linux via Stub - <distribution>", plus
/// " ::: <version>" when kernels are not folded. The distribution comes
/// from `os-release`, else `.fc` (Fedora), `.el` (`RedHat`), else a known
/// name in the path (RefindPlus `GuessLinuxDistribution`); with none, the
/// path.
fn describe_stub(
    path: &str,
    extra_prefixes: &[String],
    release: Option<&Release>,
    fold: bool,
) -> (String, Option<char>, Vec<String>) {
    let lower = path.to_ascii_lowercase();
    let guessed = release.map(|r| r.name.clone()).or_else(|| {
        if lower.contains(".fc") {
            Some("Fedora".to_owned())
        } else if lower.contains(".el") {
            Some("RedHat".to_owned())
        } else {
            DISTROS
                .iter()
                .find(|d| lower.contains(&d.to_ascii_lowercase()))
                .map(|d| (*d).to_owned())
        }
    });
    let Some(name) = guessed else {
        return (
            path.to_owned(),
            Some('L'),
            alloc::vec!["os_linux".to_owned()],
        );
    };
    let (show, mut icons) = distro_look(&name);
    // The distribution's own icon, else that of the one it is based on.
    for like in release.iter().flat_map(|r| &r.like) {
        icons.push(format!("os_{}", like.to_ascii_lowercase()));
    }
    icons.push("os_linux".to_owned());
    let title = if fold {
        format!("Instance: Linux via Stub - {show}")
    } else {
        let kern = file_name(path);
        let kern = kern.strip_suffix(".signed").unwrap_or(kern);
        let mut tmp = kern;
        for p in LINUX_PREFIXES
            .iter()
            .copied()
            .chain(extra_prefixes.iter().map(String::as_str))
        {
            if let Some(rest) = kern.strip_prefix(&format!("{p}-")) {
                tmp = if rest.contains('-') { rest } else { kern };
                if let Some(after) = tmp.strip_prefix("linux-")
                    && after.contains('-')
                {
                    tmp = after;
                }
                break;
            }
        }
        format!("Instance: Linux via Stub - {show} ::: {tmp}")
    };
    (title, Some('L'), icons)
}

/// How to show the distribution `name`, and its icon.
fn distro_look(name: &str) -> (String, Vec<String>) {
    let lower = name.to_ascii_lowercase();
    let (show, icon) = match lower.as_str() {
        "linuxmint" => ("Mint", "mint"),
        "mx" => ("MX Linux", "mx"),
        "pop" => ("Pop!_OS", "pop"),
        "steamos" => ("SteamOS", "steamos"),
        "zorin" => ("Zorin OS", "zorin"),
        l if l.contains("opensuse") => ("OpenSUSE", "opensuse"),
        l => (name, l),
    };
    (show.to_owned(), alloc::vec![format!("os_{icon}")])
}

/// RefindPlus `AddLoaderEntry` for a loader found by scanning (no title
/// given): its title, OS type and icons, from its path.
fn describe(
    path: &str,
    extra_prefixes: &[String],
    release: Option<&Release>,
    fold: bool,
) -> (String, Option<char>, Vec<String>) {
    let lower = path.to_ascii_lowercase();
    let has = |s: &str| lower.contains(&s.to_ascii_lowercase());
    let uki = lower.starts_with(&format!("{}\\", LINUX_DIR.to_ascii_lowercase()));
    let elilo = !uki && has("\\Elilo");
    let grub = !uki && !elilo && has("\\Grub");
    let sdboot = !uki && !elilo && !grub && (has("\\SystemD") || has("\\GummiBoot"));
    let stub = is_stub(path, extra_prefixes);
    if stub {
        return describe_stub(path, extra_prefixes, release, fold);
    }
    let ostype = if uki || stub {
        Some('L')
    } else if elilo {
        Some('E')
    } else if grub {
        Some('G')
    } else if sdboot {
        Some('S')
    } else {
        None
    };
    // A distribution's name as a path component (`\ubuntu\`), or in a
    // kernel image's file name (RefindPlus guesses from more places).
    let distro = DISTROS.iter().find(|d| {
        let d = d.to_ascii_lowercase();
        (!stub && lower.contains(&format!("\\{d}")))
            || (uki && file_name(&lower).contains(d.as_str()))
    });
    if let Some(distro) = distro {
        let (show, mut icons) = distro_look(distro);
        icons.push("os_linux".to_owned());
        let via = if stub {
            " via Stub"
        } else if uki {
            " via UKI"
        } else if grub {
            " via Grub"
        } else if sdboot {
            " via SDBoot"
        } else if elilo {
            " via Elilo"
        } else {
            ""
        };
        return (
            format!("Instance: Linux{via} - {show}"),
            ostype.or(Some('L')),
            icons,
        );
    }
    let name = file_name(path);
    let (title, ostype, icon) = if name.eq_ignore_ascii_case("bootx64.efi") {
        let dir = path.rsplit('\\').nth(1).unwrap_or("");
        (
            format!("BOOTx64.efi File in '{dir}' Dir"),
            ostype,
            "os_unknown",
        )
    } else if name.eq_ignore_ascii_case("bootmgfw.efi") {
        (
            format!("Instance: Windows (UEFI) - {path}"),
            Some('W'),
            "os_win8",
        )
    } else if name.to_ascii_lowercase().contains("grub") {
        (format!("Instance: Grub - {path}"), Some('G'), "os_grub")
    } else if name.to_ascii_lowercase().contains("systemd") {
        (
            format!("Instance: SDBoot - {path}"),
            Some('S'),
            "os_systemd",
        )
    } else if name.eq_ignore_ascii_case("OpenCore.efi") {
        (
            format!("Instance: OpenCore - {path}"),
            Some('O'),
            "os_opencore",
        )
    } else if name.eq_ignore_ascii_case("Clover.efi") {
        (format!("Instance: Clover - {path}"), Some('C'), "os_clover")
    } else if uki || stub {
        (path.to_owned(), ostype, "os_linux")
    } else {
        (path.to_owned(), ostype, "os_unknown")
    };
    let mut icons = alloc::vec![icon.to_owned()];
    if ostype == Some('W') {
        icons = windows_icons();
    }
    (title, ostype, icons)
}

fn windows_icons() -> Vec<String> {
    ["os_win11", "os_win8", "os_win"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// The menu title RefindPlus shows for a scanned loader: "Load <title>",
/// joined to the volume's name as `SetVolJoin`, `SetVolKind`, `SetVolFlag`
/// and `SetVolType` do. `fat` is a FAT (or exFAT) volume.
#[must_use]
pub fn menu_title(title: &str, volume: &str, fat: bool) -> String {
    let t = title.to_ascii_lowercase();
    let v = volume.to_ascii_lowercase();
    let join = if t.contains(" via stub") {
        " | "
    } else if t.ends_with("' dir") || t.contains(" via ") {
        " on "
    } else {
        " from "
    };
    let kind = if fat
        || v == "efi"
        || v == "esp"
        || v.contains("volume")
        || v.contains("partition")
        || v.contains("xbootldr")
        || t.ends_with("' dir")
        || t.contains(" via ")
        || !t.contains("instance:")
    {
        ""
    } else {
        "Volume:- "
    };
    let linux_partition = if v.contains("linux") {
        " Partition"
    } else {
        " Linux Partition"
    };
    let kind_of = if v.contains("partition") || v.contains("volume") || v == "esp" {
        ""
    } else if v == "efi" {
        " System Partition"
    } else if t.contains(" via stub") {
        linux_partition
    } else if t.contains("instance:") || t.contains("(legacy") {
        ""
    } else if ["vmlinuz-", "bzimage-", "kernel-", "image-"]
        .iter()
        .any(|k| t.contains(k))
        || v.contains("xbootldr")
    {
        linux_partition
    } else if fat {
        " Partition"
    } else {
        ""
    };
    format!("Load {title}{join}{kind}{volume}{kind_of}")
}

/// RefindPlus `GetVolumeName`, the parts a PC needs: the file system label,
/// "EFI System Partition" for an ESP, the GPT partition name, otherwise a
/// generic name.
#[must_use]
pub fn volume_name(label: Option<&str>, esp: bool, part_name: Option<&str>) -> String {
    match (label.filter(|l| !l.is_empty()), esp, part_name) {
        (Some(l), _, _) => l.to_owned(),
        (None, true, _) => "EFI System Partition".to_owned(),
        (None, false, Some(p)) if !p.is_empty() => p.to_owned(),
        _ => "Unnamed Volume".to_owned(),
    }
}

/// `MZ` with a PE header whose machine is x64 (0x8664).
fn is_x64_pe(b: &[u8]) -> bool {
    if b.len() < 0x40 || &b[..2] != b"MZ" {
        return false;
    }
    let at = u32::from_le_bytes([b[0x3c], b[0x3d], b[0x3e], b[0x3f]]) as usize;
    b.get(at..at + 6)
        .is_some_and(|h| &h[..4] == b"PE\0\0" && h[4] == 0x64 && h[5] == 0x86)
}

/// Split `volume:path`; a path alone has no volume. RefindPlus
/// `SplitVolumeAndFilename`.
fn split_volume(s: &str) -> (Option<&str>, &str) {
    match s.split_once(':') {
        Some((v, p)) if !v.is_empty() => (Some(v), p),
        _ => (None, s),
    }
}

/// Backslashes, no leading or trailing separator.
fn clean(path: &str) -> String {
    path.replace('/', "\\").trim_matches('\\').to_owned()
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}\\{name}")
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

fn in_list(name: &str, list: &[&str]) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// `name` (already lower-case) ends with `suffix`.
fn has_suffix(name: &str, suffix: &str) -> bool {
    // As bytes: cutting the text could cut a character in two.
    let (name, suffix) = (name.as_bytes(), suffix.as_bytes());
    name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}
