//! systemd's Boot Loader Interface: the `Loader*` EFI variables (vendor
//! `4a67b082-0a4c-41cf-b6c7-440b29bb8c4f`) through which `bootctl`,
//! `systemctl reboot --boot-loader-entry=` and NixOS talk to the boot
//! manager. A Chasm extension: RefindPlus has none.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use crate::config::{MenuEntry, Tool};
use crate::menu::Item;

/// `LoaderFeatures` bits Chasm honours: `CONFIG_TIMEOUT` (1),
/// `CONFIG_TIMEOUT_ONE_SHOT` (2), `ENTRY_DEFAULT` (4), `ENTRY_ONESHOT` (8),
/// `BOOT_COUNTING` (16).
pub const FEATURES: u64 = 0b1_1111;

/// Every item with an ID, in menu order: an entry's own `id` (a Boot
/// Loader Specification entry's file name), `auto-windows` for the first
/// Windows Boot Manager without one, submenu entries' IDs, and the tools
/// systemd-boot names (`auto-efi-shell`, `auto-reboot-to-firmware-setup`,
/// `auto-reboot`, `auto-poweroff`).
#[must_use]
pub fn ids(entries: &[MenuEntry], tools: &[Tool]) -> Vec<(String, Item)> {
    let mut out: Vec<(String, Item)> = Vec::new();
    let mut windows = false;
    for (i, e) in entries.iter().enumerate() {
        let is_windows = e
            .loader
            .as_deref()
            .is_some_and(|l| l.to_ascii_lowercase().ends_with("\\bootmgfw.efi"));
        match &e.id {
            Some(id) => out.push((id.clone(), Item::Entry(i))),
            None if is_windows && !windows => {
                windows = true;
                out.push(("auto-windows".to_owned(), Item::Entry(i)));
            }
            None => {}
        }
        for (s, sub) in e.submenus.iter().enumerate() {
            if let Some(id) = &sub.id {
                out.push((id.clone(), Item::Sub(i, s)));
            }
        }
    }
    for (t, tool) in tools.iter().enumerate() {
        let id = match tool {
            Tool::Shell => "auto-efi-shell",
            Tool::Firmware => "auto-reboot-to-firmware-setup",
            Tool::Reboot => "auto-reboot",
            Tool::Shutdown => "auto-poweroff",
            _ => continue,
        };
        out.push((id.to_owned(), Item::Tool(t)));
    }
    out
}

/// The first item whose ID matches `wanted`, which may use `*` and `?` as
/// `bootctl set-default` patterns do.
#[must_use]
pub fn find(ids: &[(String, Item)], wanted: &str) -> Option<Item> {
    ids.iter()
        .find(|(id, _)| glob(wanted.as_bytes(), id.as_bytes()))
        .map(|(_, item)| *item)
}

/// On a mismatch only the last `*` takes one more character, so this ends in
/// at most `pattern` times `text` steps.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    // After the last `*`, and how far the text it covers goes.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                p += 1;
                star = Some((p, t));
            }
            Some(&c) if c == b'?' || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => {
                let Some((after, covered)) = star else {
                    return false;
                };
                star = Some((after, covered + 1));
                (p, t) = (after, covered + 1);
            }
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

/// A default (`loader.conf`, `LoaderEntryDefault`) that names a submenu
/// entry with no boot tries left gives way to its menu entry, the newest
/// one that still has tries (bad entries sort last). NixOS names the
/// current generation as the default, and a generation that failed to
/// boot must not keep being chosen. A one-shot request is not passed
/// through here: asking for one entry once is honoured.
#[must_use]
pub fn usable_default(entries: &[MenuEntry], item: Item) -> Item {
    match item {
        Item::Sub(e, s)
            if entries
                .get(e)
                .and_then(|m| m.submenus.get(s))
                .and_then(|sub| sub.tries.as_ref())
                .is_some_and(crate::bls::Tries::bad) =>
        {
            Item::Entry(e)
        }
        other => other,
    }
}

/// Make `entry` start its submenu entry `s` (an older generation named by
/// `LoaderEntryDefault`), moving what it started into that submenu slot,
/// so the submenu still lists every generation.
pub fn promote(entry: &mut MenuEntry, s: usize) {
    let Some(sub) = entry.submenus.get_mut(s) else {
        return;
    };
    core::mem::swap(&mut entry.loader, &mut sub.loader);
    core::mem::swap(&mut entry.options, &mut sub.options);
    core::mem::swap(&mut entry.initrd, &mut sub.initrd);
    core::mem::swap(&mut entry.id, &mut sub.id);
    core::mem::swap(&mut entry.tries, &mut sub.tries);
    let older = core::mem::take(&mut sub.title);
    sub.title = entry.version.replace(older).unwrap_or_default();
}

/// `LoaderEntries`: each ID in UTF-16 followed by a NUL.
#[must_use]
pub fn entries_value(ids: &[(String, Item)]) -> Vec<u8> {
    ids.iter().flat_map(|(id, _)| encode(id)).collect()
}

/// A string variable's value: UTF-16, little-endian, NUL-terminated.
#[must_use]
pub fn encode(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// `LoaderTimeInitUSec` / `LoaderTimeExecUSec`: microseconds since the CPU
/// was reset, from a timestamp counter reading and its calibrated rate, in
/// decimal (what `systemd-analyze` shows as firmware and loader time).
/// `None` without a calibrated counter.
#[must_use]
pub fn time_usec(ticks: u64, ticks_per_us: u64) -> Option<Vec<u8>> {
    use alloc::string::ToString;
    (ticks_per_us > 0).then(|| encode(&(ticks / ticks_per_us).to_string()))
}

/// A string variable's value, with or without its terminating NUL.
#[must_use]
pub fn decode(raw: &[u8]) -> Option<String> {
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16(&units).ok()
}

/// What systemd-boot's `loader/loader.conf` says that Chasm uses.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoaderConf {
    /// `default`: an entry ID or glob (`@saved` and friends are left out).
    pub default: Option<String>,
    /// `timeout`.
    pub timeout: Option<Timeout>,
}

/// Parse `loader/loader.conf` (other keys are systemd-boot's own).
#[must_use]
pub fn loader_conf(text: &str) -> LoaderConf {
    let mut out = LoaderConf::default();
    for line in text.lines() {
        let line = line.trim();
        let (key, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let value = value.trim();
        match key {
            "default" if !value.is_empty() && !value.starts_with('@') => {
                out.default = Some(value.to_owned());
            }
            "timeout" => out.timeout = Timeout::parse(value),
            _ => {}
        }
    }
    out
}

/// `LoaderConfigTimeout` and `LoaderConfigTimeoutOneShot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timeout {
    Seconds(u32),
    /// `0`, `menu-hidden`, `menu-disabled`: start the default straight away.
    Hidden,
    /// `menu-force`: show the menu without a countdown.
    Wait,
}

impl Timeout {
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "menu-hidden" | "menu-disabled" | "0" => Some(Self::Hidden),
            "menu-force" => Some(Self::Wait),
            n => n.parse().ok().map(Self::Seconds),
        }
    }

    /// Chasm's `(timeout, direct_boot)` for this value. As in RefindPlus,
    /// timeout 0 waits and direct boot starts without the menu.
    #[must_use]
    pub fn settings(self) -> (Option<u32>, bool) {
        match self {
            Self::Seconds(n) => (Some(n), false),
            Self::Hidden => (Some(0), true),
            Self::Wait => (Some(0), false),
        }
    }
}
