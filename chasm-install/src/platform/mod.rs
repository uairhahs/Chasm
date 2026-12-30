//! Finding the ESP and reaching the firmware variables on this system.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{Variables, find_esp, obstacles};
#[cfg(windows)]
pub use windows::{Variables, find_esp, obstacles};

/// Something about this machine that installing would run into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Obstacle {
    /// Something else manages Chasm here; installing would fight it.
    Managed(String),
    /// Drive encryption that may ask for its recovery key afterwards.
    Encryption(String),
}

/// The text of `key="value"` in a line of them.
#[cfg(any(target_os = "linux", windows))]
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let start = format!("{key}=\"");
    let at = if line.starts_with(&start) {
        start.len()
    } else {
        line.find(&format!(" {start}"))? + 1 + start.len()
    };
    line[at..].split('"').next()
}
