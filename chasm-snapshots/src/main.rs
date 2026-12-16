//! `chasm-snapshots`: keeps the ESP in step with snapper so Chasm can boot
//! btrfs snapshots, and mounts a snapshot Chasm handed over in the
//! initramfs (`SNAPSHOTS.md`).
//!
//! - `chasm-snapshots sync [CONF]`: snapper plugin and pacman hook
//!   (default config `/etc/chasm-snapshots.conf`).
//! - `chasm-snapshots generator NORMAL EARLY LATE`: systemd generator in
//!   the initramfs.
//! - `chasm-snapshots mkdirs`: makes the overlay's directories.

use std::path::Path;
use std::process::{Command, ExitCode};

use chasm_snapshots::generator::{self, OVERLAY_DIRS};
use chasm_snapshots::sync::{Conf, sync};

/// Whether `bytes` more fit on the file system at `path` with
/// `min_percent` of it still free (from `df`).
fn room(path: &Path, bytes: u64, min_percent: u8) -> bool {
    let Ok(out) = Command::new("df")
        .args(["-B1", "--output=size,avail"])
        .arg(path)
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(line) = text.lines().nth(1) else {
        return false;
    };
    let nums: Vec<u64> = line
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let [size, avail] = nums[..] else {
        return false;
    };
    avail.saturating_sub(bytes) >= size / 100 * u64::from(min_percent)
}

fn run_sync(conf_path: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(conf_path).unwrap_or_default();
    let conf = Conf::parse(&text);
    let min = conf.min_free_percent;
    let report = sync(&conf, &|p, b| room(p, b, min)).map_err(|e| e.to_string())?;
    println!(
        "chasm-snapshots: {} entries; kept {:?}; removed {:?}",
        report.entries, report.copied, report.removed
    );
    if !report.skipped.is_empty() {
        println!(
            "chasm-snapshots: no kernel for snapshots {:?} (taken before their kernel was kept)",
            report.skipped
        );
    }
    if !report.no_room.is_empty() {
        eprintln!(
            "chasm-snapshots: not enough room on the ESP to keep {:?}; their snapshots aren't listed",
            report.no_room
        );
    }
    Ok(())
}

fn run_generator(early: &str) -> Result<(), String> {
    let var = generator::read_variable(Path::new(generator::VARIABLE));
    let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let Some(units) = generator::units(var.as_deref(), &cmdline) else {
        return Ok(());
    };
    let early = Path::new(early);
    for (name, text) in &units {
        std::fs::write(early.join(name), text).map_err(|e| format!("{name}: {e}"))?;
    }
    let wants = early.join("initrd-root-fs.target.requires");
    std::fs::create_dir_all(&wants).map_err(|e| e.to_string())?;
    let link = wants.join("sysroot.mount");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink("../sysroot.mount", link).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().collect();
    // Installed as a systemd generator: started by that name, with the
    // normal, early and late directories.
    if args
        .first()
        .is_some_and(|a| a.ends_with("chasm-snapshots-generator"))
    {
        args.insert(1, "generator".to_owned());
    }
    let result = match args.get(1).map(String::as_str) {
        Some("sync") => run_sync(
            args.get(2)
                .map_or("/etc/chasm-snapshots.conf", String::as_str),
        ),
        // systemd passes the normal, early and late directories.
        Some("generator") => args
            .get(3)
            .map_or(Err("generator: no early directory".to_owned()), |d| {
                run_generator(d)
            }),
        Some("mkdirs") => OVERLAY_DIRS
            .iter()
            .try_for_each(std::fs::create_dir_all)
            .map_err(|e| e.to_string()),
        _ => Err(
            "usage: chasm-snapshots sync [CONF] | generator NORMAL EARLY LATE | mkdirs".to_owned(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("chasm-snapshots: {e}");
            ExitCode::FAILURE
        }
    }
}
