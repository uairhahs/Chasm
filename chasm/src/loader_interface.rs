//! systemd's Boot Loader Interface on the firmware: publish what Chasm is
//! and offers, read what the running OS asked for (`bootctl`,
//! `systemctl reboot --boot-loader-entry=`), and record what was started.
//! The decisions themselves are in `chasm_core::bli`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use chasm_core::bli::{self, Timeout};
use chasm_core::menu::Item;
use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::{CString16, guid, system};

const VENDOR: VariableVendor = VariableVendor(guid!("4a67b082-0a4c-41cf-b6c7-440b29bb8c4f"));

/// What the OS asked for.
#[derive(Debug, Default)]
pub struct Requests {
    /// `LoaderEntryOneShot` (read and removed).
    pub oneshot: Option<String>,
    /// `LoaderEntryDefault`.
    pub default: Option<String>,
    /// `LoaderConfigTimeoutOneShot` (read and removed), else
    /// `LoaderConfigTimeout`.
    pub timeout: Option<Timeout>,
}

fn name(s: &str) -> Option<CString16> {
    CString16::try_from(s).ok()
}

fn get(var: &str) -> Option<String> {
    let name = name(var)?;
    let (data, _) = runtime::get_variable_boxed(&name, &VENDOR).ok()?;
    bli::decode(&data)
}

fn take(var: &str) -> Option<String> {
    let value = get(var);
    if value.is_some()
        && let Some(n) = name(var)
    {
        let _ = runtime::delete_variable(&n, &VENDOR);
    }
    value
}

/// Set a volatile variable (gone at the next reset), as systemd-boot does
/// for what it reports.
fn set(var: &str, data: &[u8]) {
    if let Some(n) = name(var) {
        let attrs = VariableAttributes::BOOTSERVICE_ACCESS | VariableAttributes::RUNTIME_ACCESS;
        let _ = runtime::set_variable(&n, &VENDOR, attrs, data);
    }
}

pub fn read_requests() -> Requests {
    let timeout_oneshot = take("LoaderConfigTimeoutOneShot");
    Requests {
        oneshot: take("LoaderEntryOneShot"),
        default: get("LoaderEntryDefault"),
        timeout: timeout_oneshot
            .or_else(|| get("LoaderConfigTimeout"))
            .and_then(|t| Timeout::parse(&t)),
    }
}

/// `LoaderInfo`, `LoaderFirmwareInfo`, `LoaderFirmwareType`,
/// `LoaderFeatures`, `LoaderEntries` and `LoaderDevicePartUUID`.
pub fn publish(ids: &[(String, Item)], own_partition: Option<&str>) {
    set(
        "LoaderInfo",
        &bli::encode(&format!("Chasm {}", env!("CARGO_PKG_VERSION"))),
    );
    set(
        "LoaderFirmwareInfo",
        &bli::encode(&format!(
            "{} {}.{:02}",
            system::firmware_vendor(),
            system::firmware_revision() >> 16,
            system::firmware_revision() & 0xffff
        )),
    );
    set(
        "LoaderFirmwareType",
        &bli::encode(&format!("UEFI {}", system::uefi_revision())),
    );
    set("LoaderFeatures", &bli::FEATURES.to_le_bytes());
    set("LoaderEntries", &bli::entries_value(ids));
    if let Some(guid) = own_partition {
        set(
            "LoaderDevicePartUUID",
            &bli::encode(&guid.to_ascii_uppercase()),
        );
    }
}

/// `LoaderEntrySelected`: the ID of what is being started.
pub fn selected(ids: &[(String, Item)], item: Item) {
    if let Some((id, _)) = ids.iter().find(|(_, i)| *i == item) {
        set("LoaderEntrySelected", &bli::encode(id));
    }
}

/// `LoaderTimeInitUSec` or `LoaderTimeExecUSec`: `ticks` (a counter
/// reading) as microseconds since reset. Left unset without a counter.
pub fn time(var: &str, ticks: Option<u64>) {
    if let Some(value) = ticks.and_then(|t| bli::time_usec(t, crate::clock::ticks_per_us())) {
        set(var, &value);
    }
}

/// `LoaderBootCountPath`: where the started entry's file is now that a
/// try was counted (`\loader\entries\x+2-1.conf`).
pub fn boot_count_path(path: &str) {
    set("LoaderBootCountPath", &bli::encode(path));
}

/// A line for chasm.log describing the requests that were honoured.
pub fn describe(r: &Requests) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(o) = &r.oneshot {
        out.push(format!("LoaderEntryOneShot {o}"));
    }
    if let Some(d) = &r.default {
        out.push(format!("LoaderEntryDefault {d}"));
    }
    if let Some(t) = r.timeout {
        out.push(format!("LoaderConfigTimeout {t:?}"));
    }
    out.iter().map(ToString::to_string).collect()
}
