use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Obstacle, field};
use crate::firmware::{ATTRIBUTES, Firmware, GLOBAL};
use crate::{Error, Esp, Partition, Result, error};

const EFIVARS: &str = "/sys/firmware/efi/efivars";
const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

/// Firmware variables through efivarfs.
pub struct Variables(PathBuf);

impl Variables {
    /// # Errors
    /// If Linux wasn't started by UEFI firmware.
    pub fn open() -> Result<Self> {
        if !Path::new(EFIVARS)
            .join(format!("BootOrder-{GLOBAL}"))
            .exists()
            && std::fs::read_dir(EFIVARS).map_or(true, |mut d| d.next().is_none())
        {
            return error("this system wasn't started through UEFI (no efivarfs)");
        }
        Ok(Self(EFIVARS.into()))
    }

    fn path(&self, name: &str, vendor: &str) -> PathBuf {
        self.0.join(format!("{name}-{vendor}"))
    }
}

impl Firmware for Variables {
    fn get(&self, name: &str, vendor: &str) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.path(name, vendor)) {
            // The first four bytes are the attributes.
            Ok(bytes) => Ok(bytes.get(4..).map(<[u8]>::to_vec)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => error(format!("reading {name}: {e}")),
        }
    }

    fn set(&mut self, name: &str, data: &[u8]) -> Result<()> {
        // efivarfs wants attributes and data in one write.
        let mut bytes = ATTRIBUTES.to_le_bytes().to_vec();
        bytes.extend(data);
        std::fs::write(self.path(name, GLOBAL), bytes)
            .map_err(|e| Error(format!("writing {name}: {e}")))
    }

    fn delete(&mut self, name: &str) -> Result<()> {
        std::fs::remove_file(self.path(name, GLOBAL))
            .map_err(|e| Error(format!("deleting {name}: {e}")))
    }
}

/// The mounted ESP: the one at `mount`, or the only one.
///
/// # Errors
/// If there is none, or several to choose from.
pub fn find_esp(mount: Option<&Path>) -> Result<Esp> {
    // systemd mounts the ESP when something looks at it.
    for path in ["/efi", "/boot", "/boot/efi"] {
        let _ = std::fs::read_dir(path);
    }
    let out = Command::new("lsblk")
        .args(["-nPpo", "PATH,PARTTYPE,PARTUUID,MOUNTPOINT"])
        .output()
        .map_err(|e| Error(format!("lsblk: {e}")))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut found: Vec<(&str, &str, &str)> = text
        .lines()
        .filter(|l| field(l, "PARTTYPE").is_some_and(|t| t.eq_ignore_ascii_case(ESP_TYPE)))
        .filter_map(|l| {
            Some((
                field(l, "PATH")?,
                field(l, "PARTUUID")?,
                field(l, "MOUNTPOINT").filter(|m| !m.is_empty())?,
            ))
        })
        .collect();
    if let Some(mount) = mount {
        found.retain(|(_, _, m)| Path::new(m) == mount);
    }
    let [(device, guid, root)] = found[..] else {
        if found.is_empty() {
            return error("no mounted EFI system partition found; mount it first");
        }
        let mounts: Vec<&str> = found.iter().map(|f| f.2).collect();
        return error(format!(
            "several EFI system partitions are mounted ({}); name one with --esp",
            mounts.join(", ")
        ));
    };
    let device = std::fs::canonicalize(device).map_err(|e| Error(format!("{device}: {e}")))?;
    let name = device.file_name().unwrap_or_default();
    let sys = Path::new("/sys/class/block").join(name);
    let number = |path: PathBuf| -> Result<u64> {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .ok_or_else(|| Error(format!("reading {}", path.display())))
    };
    // sysfs counts in 512 bytes whatever the disk's sectors are.
    let disk = std::fs::canonicalize(&sys).map_err(|e| Error(e.to_string()))?;
    let sector = number(disk.join("../queue/logical_block_size"))?.max(512) / 512;
    Ok(Esp {
        root: root.into(),
        partition: Partition {
            number: u32::try_from(number(sys.join("partition"))?)
                .map_err(|e| Error(e.to_string()))?,
            start: number(sys.join("start"))? / sector,
            size: number(sys.join("size"))? / sector,
            guid: guid.into(),
        },
    })
}

/// What stands in the way of installing here.
#[must_use]
pub fn obstacles() -> Vec<Obstacle> {
    let mut found = Vec::new();
    if Path::new("/etc/NIXOS").exists() {
        found.push(Obstacle::Managed(
            "this is NixOS: install Chasm with the boot.loader.chasm module instead".into(),
        ));
    }
    for list in [
        "/var/lib/sbctl/files.json",
        "/usr/share/secureboot/files.json",
    ] {
        if std::fs::read_to_string(list).is_ok_and(|t| t.contains("chasm_x64.efi")) {
            found.push(Obstacle::Managed(format!(
                "sbctl signs Chasm here from its own copy (see {list}) and would put that build \
                 back: update that copy and run sbctl sign-all instead"
            )));
        }
    }
    found
}
