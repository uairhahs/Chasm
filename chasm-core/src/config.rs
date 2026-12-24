//! `config.conf` parsing.

use crate::layout::RowOffsets;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Loads an included file by its path relative to the config's directory.
pub type IncludeLoader<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

/// Settings and menu entries read from `config.conf` and its includes.
#[allow(
    clippy::struct_excessive_bools,
    reason = "mirrors the config file's flags"
)]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Config {
    /// Seconds before the default entry boots; `None` when not set.
    pub timeout: Option<u32>,
    /// `timeout -1` (any negative value): start the default straight away
    /// without showing the menu (RefindPlus's `DirectBoot`).
    pub direct_boot: bool,
    /// When the countdown runs out, shut down instead of starting.
    pub shutdown_after_timeout: bool,
    /// Manual boot entries (`menuentry` stanzas), in file order.
    pub entries: Vec<MenuEntry>,
    /// PNG font strip, relative to the config's directory or absolute.
    pub font: Option<String>,
    /// Selection highlight behind the big (OS) icons.
    pub selection_big: Option<String>,
    /// Selection highlight behind the small (tool) icons.
    pub selection_small: Option<String>,
    /// `default_selection` entries in priority order; `+` is the last-booted entry.
    pub default_selection: Vec<String>,
    pub enable_mouse: bool,
    /// Screen mode; `None` means the largest, as in RefindPlus.
    pub resolution: Option<Resolution>,
    /// Read absolute pointers (touchscreens); turns `enable_mouse` off.
    pub enable_touch: bool,
    /// Pointer size in pixels; values under 16 are ignored, as in RefindPlus.
    pub mouse_size: Option<u32>,
    /// `row_icons_move`, `row_icons_tune`, `row_tools_tune`.
    pub rows: RowOffsets,
    /// Pointer speed, clamped to 1..=32.
    pub mouse_speed: Option<u32>,
    /// The tools row, in order, without repeats.
    pub showtools: Vec<Tool>,
    /// Background colour behind the banner.
    pub screen_rgb: Option<[u8; 3]>,
    /// Background image.
    pub banner: Option<String>,
    pub banner_scale: BannerScale,
    /// Directory icons are looked up in.
    pub icons_dir: Option<String>,
    /// `hideui hints`: no key hints under the menu.
    pub hide_hints: bool,
    pub decline_help_text: bool,
    /// Keep chasm's variables in NVRAM instead of files under `EFI/refind/vars`.
    pub use_nvram: bool,
    /// Tokens that had no effect, each once, lower-cased, in file order.
    pub ignored: Vec<(String, Ignored)>,
    /// Which loaders start through the firmware (`BootNext` and a reset).
    pub sync_trust: SyncTrust,
    /// A `sync_trust` line was read (the first one starts from none).
    sync_trust_read: bool,
    /// `sync_trust none` was read: later `sync_trust` lines are ignored.
    sync_trust_none: bool,
    /// `scanfor`: where entries come from, in menu order.
    pub scanfor: Vec<ScanFor>,
    /// `dont_scan_volumes`: volumes (label, partition name or GUID) not scanned.
    pub dont_scan_volumes: Vec<String>,
    /// `dont_scan_dirs`: `dir` or `volume:dir`.
    pub dont_scan_dirs: Vec<String>,
    /// `dont_scan_files`: `name`, `dir\name` or `volume:dir\name`.
    pub dont_scan_files: Vec<String>,
    /// `also_scan_dirs`: more directories to look in for loaders.
    pub also_scan_dirs: Vec<String>,
    /// `linux_prefixes`: kernel file name prefixes.
    pub linux_prefixes: Vec<String>,
    /// `scan_all_linux_kernels` (default on): kernels without `.efi` too.
    pub scan_all_linux_kernels: bool,
    /// `fold_linux_kernels` (default on): older kernels in a directory
    /// become submenu entries of the newest.
    pub fold_linux_kernels: bool,
}

/// One `scanfor` source. RefindPlus reads each word's first letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanFor {
    /// `manual`: the `menuentry` stanzas.
    Manual,
    /// `internal`: loaders on internal disks.
    Internal,
    /// `external`: loaders on USB, `FireWire` and Fibre Channel disks.
    External,
    /// `optical`: loaders on CDs and DVDs.
    Optical,
}

/// RefindPlus's default `scanfor` (`"ieom"`, Main/main.c).
pub const DEFAULT_SCANFOR: [ScanFor; 4] = [
    ScanFor::Internal,
    ScanFor::External,
    ScanFor::Optical,
    ScanFor::Manual,
];

/// `sync_trust`: which kinds of loader chasm starts by setting `BootNext`
/// and resetting, so the firmware starts them itself (RefindPlus's names).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct SyncTrust {
    pub macos: bool,
    pub linux: bool,
    pub windows: bool,
    pub opencore: bool,
    pub clover: bool,
    /// `similar`: any other loader.
    pub others: bool,
    /// Ask before rebooting (not supported yet; read so it isn't lost).
    pub verify: bool,
}

impl SyncTrust {
    /// chasm's default when the config has no `sync_trust` line: Windows
    /// only, so Windows' measured boot looks native (RefindPlus: none).
    #[must_use]
    pub fn chasm_default() -> Self {
        Self {
            windows: true,
            ..Self::default()
        }
    }

    /// Whether `entry` starts through the firmware, deciding its kind in
    /// RefindPlus's order: macOS, Windows, Linux, Clover, `OpenCore`, other.
    #[must_use]
    pub fn applies_to(&self, entry: &MenuEntry) -> bool {
        let title = entry.title.to_ascii_lowercase();
        if entry.ostype == Some('M') {
            self.macos
        } else if crate::bootnext::is_windows(entry) {
            self.windows
        } else if crate::bootnext::is_linux(entry) {
            self.linux
        } else if entry.ostype == Some('C') {
            self.clover
        } else if title.contains("opencore") {
            self.opencore
        } else {
            self.others
        }
    }

    fn read(&mut self, flags: &[String]) {
        for flag in flags.iter().map(|f| f.to_ascii_lowercase()) {
            match flag.as_str() {
                "every" => {
                    *self = Self {
                        macos: true,
                        linux: true,
                        windows: true,
                        opencore: true,
                        clover: true,
                        others: true,
                        verify: self.verify,
                    };
                }
                "macos" => self.macos = true,
                "linux" => self.linux = true,
                "windows" => self.windows = true,
                "opencore" => self.opencore = true,
                "clover" => self.clover = true,
                "similar" => self.others = true,
                "verify" => self.verify = true,
                _ => {}
            }
        }
    }
}

/// Why a config token had no effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ignored {
    /// RefindPlus reads it; chasm doesn't yet (`COMPATIBILITY.md`).
    NotYet,
    /// Mac-only or legacy-BIOS: accepted, does nothing on a UEFI PC.
    NoEffect,
    /// Not a RefindPlus token.
    Unknown,
    /// A RefindPlus token where RefindPlus doesn't read it: a stanza setting
    /// in the main file, or `add_options` outside a `submenuentry`.
    Misplaced,
}

impl Ignored {
    /// Classify a token chasm doesn't apply.
    #[must_use]
    pub fn of(token: &str) -> Self {
        match token {
            // Mac-only
            "active_csr" | "csr_dynamic" | "csr_normalise" | "normalise_csr" | "csr_values"
            | "disable_apfs_load" | "decline_apfs_load" | "decline_apfsload"
            | "disable_apfs_sync" | "decline_apfs_sync" | "decline_apfssync"
            | "disable_check_amfi" | "disable_amfi" | "disable_check_compat"
            | "disable_compat_check" | "disable_nvram_paniclog" | "disable_nvram_protect"
            | "decline_nvram_protect" | "decline_nvramprotect" | "nvram_protect_ex"
            | "nvram_variable_limit" | "disable_set_applefb" | "disable_provide_fb"
            | "decline_apple_fb" | "decline_applefb" | "disable_pass_gop_thru"
            | "pass_uga_through" | "uga_pass_through" | "prefer_uga"
            | "disable_set_consolegop" | "provide_console_gop" | "disable_reload_gop"
            | "decline_reload_gop" | "decline_reloadgop" | "disable_rescan_dxe"
            | "set_boot_args" | "persist_boot_args" | "spoof_osx_version" | "sync_nvram"
            | "supply_uefi" | "enable_and_lock_vmx" | "force_trim"
            | "trim_force"
            // Legacy BIOS (CSM)
            | "uefi_deep_legacy_scan" | "disable_legacy_sync" => Self::NoEffect,
            // Main file
            "use_graphics_for" | "log_level"
            | "also_scan_tool_dirs" | "dont_scan_tools" | "dont_scan_firmware" | "scan_driver_dirs"
            | "don't_scan_tools" | "don't_scan_firmware"
            | "small_icon_size" | "big_icon_size" | "screensaver" | "textonly" | "textmode"
            | "transient_boot" | "ignore_previous_boot" | "hidden_icons_ignore"
            | "ignore_hidden_icons" | "hidden_icons_external" | "external_hidden_icons"
            | "hidden_icons_prefer" | "prefer_hidden_icons" | "renderer_text"
            | "text_renderer" | "decline_help_icon" | "decline_help_size" | "follow_symlinks"
            | "disable_exitlogo_image" | "disable_bootlogo_image" | "disable_bootlogo"
            | "disable_exitlogo_scale" | "disable_bootlogo_scale" | "disable_exitlogo_clear"
            | "disable_bootlogo_clear" | "supply_nvme" | "enable_esp_filter"
            | "disable_esp_filter" | "disable_espfilter" | "scale_ui" | "renderer_direct_gop"
            | "direct_gop_renderer" | "continue_on_warning" | "decouple_key_f10"
            | "scan_delay" | "ransom_drives"
            | "windows_recovery_files" | "write_systemd_vars"
            | "extra_kernel_version_strings" | "badram_tag_list" | "badram_fix_list"
            | "badram_tag_mode" | "badram_fix_type" | "badram_tag_type" | "badram_tag_wide"
            | "badram_tag_qwik"
            | "badram_fix_wide" | "max_snapshots" | "max_tags" | "support_gzipped_loaders"
            | "unicode_collation" | "mitigate_primed_buffer"
            // menuentry bodies
            | "graphics" | "firmware_bootnum" => Self::NotYet,
            "options" | "initrd" | "disabled" | "add_options" | "submenuentry" => Self::Misplaced,
            _ => Self::Unknown,
        }
    }
}

impl Config {
    /// One `chasm.log` line per ignored token.
    pub fn ignored_lines(&self) -> impl Iterator<Item = String> + '_ {
        self.ignored.iter().map(|(token, why)| {
            let why = match why {
                Ignored::NotYet => "is not supported by Chasm yet",
                Ignored::NoEffect => "has no effect on a UEFI PC (Mac or legacy BIOS only)",
                Ignored::Unknown => "is not a RefindPlus setting",
                Ignored::Misplaced => "is ignored where it appears (stanza-only setting)",
            };
            format!("config: {token} {why}")
        })
    }
}

/// Record `token` in `ignored` unless it is already there.
fn note(ignored: &mut Vec<(String, Ignored)>, token: &str) {
    note_as(ignored, token, Ignored::of(&token.to_ascii_lowercase()));
}

fn note_as(ignored: &mut Vec<(String, Ignored)>, token: &str, why: Ignored) {
    let token = token.to_ascii_lowercase();
    if !ignored.iter().any(|(t, _)| *t == token) {
        ignored.push((token, why));
    }
}

/// How the banner image is sized.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BannerScale {
    #[default]
    NoScale,
    FillScreen,
}

/// The `resolution` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// The mode with the largest width + height.
    Max,
    /// The mode with exactly this width and height.
    Size(u32, u32),
    /// GOP mode number.
    Mode(u32),
}

fn resolution(tokens: &[String]) -> Option<Resolution> {
    let first = tokens.get(1)?;
    if first.eq_ignore_ascii_case("max") {
        return Some(Resolution::Max);
    }
    let width = first.parse().ok()?;
    match tokens.get(2).and_then(|h| h.parse().ok()) {
        Some(height) => Some(Resolution::Size(width, height)),
        None => Some(Resolution::Mode(width)),
    }
}

/// Entries the tools row can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Shell,
    Gdisk,
    Memtest,
    Reboot,
    Shutdown,
    Firmware,
    About,
    /// Chasm's own: put Chasm first in the firmware's `BootOrder`.
    MakeDefault,
    Exit,
}

impl Tool {
    /// The title shown when the tool is selected (RefindPlus `LABEL_*`).
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Shell => "UEFI Shell",
            Self::Gdisk => "GDisk Tool",
            Self::Memtest => "MemTest Tool",
            Self::Reboot => "System Restart",
            Self::Shutdown => "System Shutdown",
            Self::Firmware => "Firmware Reboot",
            Self::About => "About Chasm",
            Self::MakeDefault => "Make Chasm the Default",
            Self::Exit => "Exit Chasm",
        }
    }

    /// The icon RefindPlus uses for this tool, without directory or extension.
    #[must_use]
    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Shell => "tool_shell",
            Self::Gdisk => "tool_part",
            Self::Memtest => "tool_memtest",
            Self::Reboot => "func_reset",
            Self::Shutdown => "func_shutdown",
            Self::Firmware => "func_firmware",
            Self::About => "func_about",
            Self::MakeDefault => "func_bootorder",
            Self::Exit => "func_exit",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "shell" => Self::Shell,
            "gdisk" => Self::Gdisk,
            "memtest" => Self::Memtest,
            "reboot" => Self::Reboot,
            "shutdown" => Self::Shutdown,
            "firmware" => Self::Firmware,
            "about" => Self::About,
            "make_default" => Self::MakeDefault,
            "exit" => Self::Exit,
            _ => return None,
        })
    }
}

/// One `menuentry "Title" { ... }` stanza.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub title: String,
    /// EFI path of the binary to start, e.g. `\EFI\Linux\cachyos.efi`.
    pub loader: Option<String>,
    /// EFI path of the entry's icon.
    pub icon: Option<String>,
    /// Arguments of the `volume` line, unresolved.
    pub volume: Vec<String>,
    /// First letter of `ostype`, upper-cased (`L` for Linux, `W` for Windows).
    pub ostype: Option<char>,
    /// `options`: the loader's command line (the last line wins).
    pub options: Option<String>,
    /// `initrd`: passed as `initrd=<path>` after the options (the last line wins).
    pub initrd: Option<String>,
    /// `graphics on|off`; `None` when not set.
    pub graphics: Option<bool>,
    /// `submenuentry` blocks, in file order.
    pub submenus: Vec<SubEntry>,
    /// Theme icon names to try, best first, when `icon` is unset (scanned
    /// loaders; e.g. `os_win11`).
    pub icon_names: Vec<String>,
    /// The Boot Loader Interface ID (a BLS entry's file name).
    pub id: Option<String>,
    /// What tells it apart from its submenu entries (a BLS entry's version).
    pub version: Option<String>,
    /// `snapshots <sort-key>`: list those snapshot entries in the submenu.
    pub snapshots: Option<String>,
    /// A BLS entry's boot counter, counted down when it starts.
    pub tries: Option<crate::bls::Tries>,
}

/// One `submenuentry "Title" { ... }` inside a `menuentry`. Unset fields
/// come from the entry.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SubEntry {
    pub title: String,
    /// The Boot Loader Interface ID (a BLS entry's file name).
    pub id: Option<String>,
    pub loader: Option<String>,
    pub initrd: Option<String>,
    /// Replaces the entry's options.
    pub options: Option<String>,
    /// Appended to the options, in order.
    pub add_options: Vec<String>,
    pub graphics: Option<bool>,
    pub volume: Vec<String>,
    /// A btrfs snapshot to boot (handed over in `ChasmRootSubvol`).
    pub root_subvol: Option<String>,
    /// A BLS entry's boot counter, counted down when it starts.
    pub tries: Option<crate::bls::Tries>,
}

/// What starting an entry or submenu entry needs.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Boot {
    pub loader: Option<String>,
    /// The command line, as RefindPlus builds it: options, then `initrd=`.
    pub options: Option<String>,
    pub volume: Vec<String>,
    pub graphics: Option<bool>,
}

impl MenuEntry {
    /// How to start the entry itself.
    #[must_use]
    pub fn boot(&self) -> Boot {
        Boot {
            loader: self.loader.clone(),
            options: command_line(self.options.as_deref(), &[], self.initrd.as_deref()),
            volume: self.volume.clone(),
            graphics: self.graphics,
        }
    }

    /// How to start submenu entry `i`. As RefindPlus's docs describe (its
    /// parser differs: submenus lose the entry's `options`), a submenu
    /// starts from the whole entry and replaces or adds to it.
    ///
    /// # Panics
    /// When `i` is not a submenu index.
    #[must_use]
    pub fn submenu_boot(&self, i: usize) -> Boot {
        let sub = &self.submenus[i];
        let options = sub.options.as_deref().or(self.options.as_deref());
        let initrd = sub.initrd.as_deref().or(self.initrd.as_deref());
        Boot {
            loader: sub.loader.clone().or_else(|| self.loader.clone()),
            options: command_line(options, &sub.add_options, initrd),
            volume: if sub.volume.is_empty() {
                self.volume.clone()
            } else {
                sub.volume.clone()
            },
            graphics: sub.graphics.or(self.graphics),
        }
    }
}

/// `options`, each of `add`, then `initrd=<path>`, space-separated.
fn command_line(options: Option<&str>, add: &[String], initrd: Option<&str>) -> Option<String> {
    let initrd = initrd.map(|i| format!("initrd={i}"));
    let parts: Vec<&str> = options
        .into_iter()
        .chain(add.iter().map(String::as_str))
        .chain(initrd.as_deref())
        .filter(|p| !p.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Parse `text`; `include` returns the contents of a file named by an
/// `include` directive (path relative to the config's directory), or `None`.
pub fn parse(text: &str, include: IncludeLoader) -> Config {
    let mut config = Config {
        sync_trust: SyncTrust::chasm_default(),
        scanfor: DEFAULT_SCANFOR.to_vec(),
        dont_scan_volumes: alloc::vec!["LRS_ESP".into()],
        scan_all_linux_kernels: true,
        fold_linux_kernels: true,
        ..Config::default()
    };
    read(&mut config, text, Some(include));
    if config.enable_touch {
        config.enable_mouse = false;
    }
    config
}

/// Apply `text` to `config`. `include` is `None` inside an included file:
/// RefindPlus only follows `include` from the main config.
fn read(config: &mut Config, text: &str, mut include: Option<IncludeLoader>) {
    let mut lines = text.lines().map(tokenize).filter(|t| !t.is_empty());
    while let Some(tokens) = lines.next() {
        let value = tokens.get(1).cloned();
        match tokens[0].to_ascii_lowercase().as_str() {
            "timeout" => {
                let secs: Option<i64> = value.and_then(|v| v.parse().ok());
                config.direct_boot = secs.is_some_and(|s| s < 0);
                config.timeout = secs.map(|s| u32::try_from(s).unwrap_or(0));
            }
            "shutdown_after_timeout" => config.shutdown_after_timeout = boolean(&tokens),
            "font" => config.font = value,
            "default_selection" => config.default_selection = list(&tokens[1..]),
            "selection_big" => config.selection_big = value,
            "selection_small" => config.selection_small = value,
            "enable_mouse" => config.enable_mouse = boolean(&tokens),
            "enable_touch" => config.enable_touch = boolean(&tokens),
            "resolution" => config.resolution = resolution(&tokens),
            "use_nvram" => config.use_nvram = boolean(&tokens),
            "decline_help_text" | "decline_text_help" | "decline_texthelp" => {
                config.decline_help_text = boolean(&tokens);
            }
            "row_icons_move" | "icon_row_move" => {
                signed(value.as_deref(), &mut config.rows.icons_move);
            }
            "row_icons_tune" | "icon_row_tune" => {
                signed(value.as_deref(), &mut config.rows.icons_tune);
            }
            "row_tools_tune" => signed(value.as_deref(), &mut config.rows.tools_tune),
            "mouse_size" => {
                if let Some(n) = number(value.as_deref()).filter(|&n| n >= 16) {
                    config.mouse_size = Some(n);
                }
            }
            "mouse_speed" => {
                if let Some(n) = number(value.as_deref()) {
                    config.mouse_speed = Some(n.clamp(1, 32));
                }
            }
            "showtools" => {
                config.showtools.clear();
                for tool in list(&tokens[1..]).iter().filter_map(|t| Tool::from_name(t)) {
                    if !config.showtools.contains(&tool) {
                        config.showtools.push(tool);
                    }
                }
            }
            "screen_rgb" if tokens.len() == 4 => {
                let rgb: Option<Vec<u8>> = tokens[1..].iter().map(|t| t.parse().ok()).collect();
                if let Some(rgb) = rgb {
                    config.screen_rgb = Some([rgb[0], rgb[1], rgb[2]]);
                }
            }
            "banner" => config.banner = value,
            "banner_scale" => {
                config.banner_scale = match value.as_deref().map(str::to_ascii_lowercase).as_deref()
                {
                    Some("fillscreen") => BannerScale::FillScreen,
                    _ => BannerScale::NoScale,
                };
            }
            "icons_dir" => config.icons_dir = value,
            "hideui" => {
                config.hide_hints = list(&tokens[1..])
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case("hints"));
            }
            "include" if tokens.len() == 2 => {
                if let Some(load) = include.as_deref_mut()
                    && let Some(text) = load(&tokens[1])
                {
                    read(config, &text, None);
                }
            }
            "sync_trust" => read_sync_trust(config, &tokens[1..]),
            "scanfor" => read_scanfor(config, &tokens[1..]),
            "dont_scan_volumes" | "don't_scan_volumes" => {
                config.dont_scan_volumes = list(&tokens[1..]);
            }
            "dont_scan_dirs" | "don't_scan_dirs" => strings(&tokens, &mut config.dont_scan_dirs),
            "dont_scan_files" | "don't_scan_files" => strings(&tokens, &mut config.dont_scan_files),
            "also_scan_dirs" => strings(&tokens, &mut config.also_scan_dirs),
            "linux_prefixes" => strings(&tokens, &mut config.linux_prefixes),
            "scan_all_linux_kernels" => config.scan_all_linux_kernels = boolean(&tokens),
            "fold_linux_kernels" => config.fold_linux_kernels = boolean(&tokens),
            // RefindPlus ignores these when malformed.
            "screen_rgb" | "include" => {}
            "menuentry" => {
                if let Some(entry) = read_stanza(value, &mut lines, &mut config.ignored) {
                    config.entries.push(entry);
                }
            }
            other => note(&mut config.ignored, other),
        }
    }
}

/// `sync_trust`: the first line replaces the defaults, later ones add to it,
/// and `none` anywhere wins.
fn read_sync_trust(config: &mut Config, words: &[String]) {
    if config.sync_trust_none {
        return;
    }
    if !config.sync_trust_read {
        config.sync_trust_read = true;
        config.sync_trust = SyncTrust::default();
    }
    if words.iter().any(|f| f.eq_ignore_ascii_case("none")) {
        config.sync_trust_none = true;
        config.sync_trust = SyncTrust::default();
    } else {
        config.sync_trust.read(words);
    }
}

/// `scanfor`: the first letter of each word, in order (RefindPlus).
fn read_scanfor(config: &mut Config, words: &[String]) {
    config.scanfor.clear();
    for word in list(words) {
        let letter = word.chars().next().map(|c| c.to_ascii_lowercase());
        let kind = match letter {
            Some('m') => ScanFor::Manual,
            Some('i') => ScanFor::Internal,
            Some('e') => ScanFor::External,
            Some('o') => ScanFor::Optical,
            _ => {
                // h, b, c are legacy BIOS; n (netboot) and f (firmware)
                // are not supported yet.
                let why = if matches!(letter, Some('h' | 'b' | 'c')) {
                    Ignored::NoEffect
                } else {
                    Ignored::NotYet
                };
                let token = format!("scanfor {}", word.to_ascii_lowercase());
                if !config.ignored.iter().any(|(t, _)| *t == token) {
                    config.ignored.push((token, why));
                }
                continue;
            }
        };
        if !config.scanfor.contains(&kind) {
            config.scanfor.push(kind);
        }
    }
}

/// RefindPlus booleans: a bare keyword is true; `false`, `off` and `0` are false.
fn boolean(tokens: &[String]) -> bool {
    !tokens.get(1).is_some_and(|v| {
        ["false", "off", "0"]
            .iter()
            .any(|f| v.eq_ignore_ascii_case(f))
    })
}

/// A number with an optional sign. Anything else leaves `target` alone.
fn signed(value: Option<&str>, target: &mut i32) {
    if let Some(n) = value.and_then(|v| v.parse().ok()) {
        *target = n;
    }
}

fn number(value: Option<&str>) -> Option<u32> {
    value.and_then(|v| v.parse().ok())
}

/// RefindPlus `HandleStrings`: a list of paths that replaces `target`, or
/// adds to it when the first item is `+`. Slashes become backslashes.
fn strings(tokens: &[String], target: &mut Vec<String>) {
    let add = tokens.len() > 2 && tokens[1] == "+";
    if !add {
        target.clear();
    }
    let from = if add { 2 } else { 1 };
    target.extend(
        list(&tokens[from..])
            .into_iter()
            .map(|p| p.replace('/', "\\")),
    );
}

/// A comma-separated list, whether quoted (one token) or not (one token per item).
fn list(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .flat_map(|t| t.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// Read the body of a `menuentry` up to its closing `}`; `None` when it
/// is `disabled` anywhere, submenus included (as RefindPlus's `GetIsDisabled`).
fn read_stanza(
    title: Option<String>,
    lines: &mut impl Iterator<Item = Vec<String>>,
    ignored: &mut Vec<(String, Ignored)>,
) -> Option<MenuEntry> {
    let mut entry = MenuEntry {
        title: title.unwrap_or_default(),
        ..MenuEntry::default()
    };
    let mut disabled = false;
    while let Some(tokens) = lines.next() {
        if tokens[0] == "}" {
            break;
        }
        let value = tokens.get(1).cloned();
        match tokens[0].to_ascii_lowercase().as_str() {
            "loader" => entry.loader = value,
            "icon" => entry.icon = value,
            "volume" => entry.volume = tokens[1..].to_vec(),
            "options" => entry.options = value,
            "initrd" => entry.initrd = value,
            "disabled" => disabled = true,
            "snapshots" => entry.snapshots = value,
            "graphics" => {
                note(ignored, "graphics");
                entry.graphics = Some(boolean(&tokens));
            }
            "ostype" => {
                entry.ostype = value
                    .and_then(|v| v.chars().next())
                    .map(|c| c.to_ascii_uppercase());
            }
            "submenuentry" => {
                let sub = read_submenu(value, lines, ignored, &mut disabled);
                entry.submenus.push(sub);
            }
            "add_options" => note_as(ignored, "add_options", Ignored::Misplaced),
            other => note(ignored, other),
        }
    }
    (!disabled).then_some(entry)
}

/// Read a `submenuentry` body up to its closing `}`.
fn read_submenu(
    title: Option<String>,
    lines: &mut impl Iterator<Item = Vec<String>>,
    ignored: &mut Vec<(String, Ignored)>,
    disabled: &mut bool,
) -> SubEntry {
    let mut sub = SubEntry {
        title: title.unwrap_or_default(),
        ..SubEntry::default()
    };
    for tokens in lines.by_ref() {
        if tokens[0] == "}" {
            break;
        }
        let value = tokens.get(1).cloned();
        match tokens[0].to_ascii_lowercase().as_str() {
            "loader" => sub.loader = value,
            "initrd" => sub.initrd = value,
            "options" => sub.options = value,
            "add_options" => sub.add_options.extend(value),
            "volume" => sub.volume = tokens[1..].to_vec(),
            "disabled" => *disabled = true,
            "graphics" => sub.graphics = Some(boolean(&tokens)),
            other => note(ignored, other),
        }
    }
    sub
}

/// Split one line the way RefindPlus's `ReadTokenLine` does: tokens are
/// separated by space, tab, `=` and `,`; `#` starts a comment; `"` toggles
/// quoting and `""` is a literal quote; unquoted `/` becomes `\`.
pub(crate) fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    loop {
        while !quoted && matches!(chars.peek(), Some(' ' | '\t' | '=' | ',')) {
            chars.next();
        }
        match chars.peek() {
            None | Some('#') => break,
            Some('"') => {
                quoted = !quoted;
                chars.next();
            }
            Some(_) => {}
        }
        let mut token = String::new();
        while let Some(&c) = chars.peek() {
            if c == '"' {
                chars.next();
                if chars.peek() == Some(&'"') {
                    chars.next();
                    token.push('"');
                    continue;
                }
                quoted = !quoted;
                break;
            }
            if !quoted && matches!(c, ' ' | '\t' | '=' | '#' | ',') {
                break;
            }
            token.push(if c == '/' && !quoted { '\\' } else { c });
            chars.next();
        }
        tokens.push(token);
    }
    tokens
}
