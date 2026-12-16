//! The initramfs half (`SNAPSHOTS.md`): a systemd generator that,
//! when Chasm handed over a snapshot in a volatile `ChasmRootSubvol`
//! variable, replaces `sysroot.mount` with the snapshot mounted read-only
//! under a writable overlay in RAM.

/// `ChasmRootSubvol` in efivarfs.
pub const VARIABLE: &str =
    "/sys/firmware/efi/efivars/ChasmRootSubvol-566b7a8d-3efe-4971-b945-33f954bd69d8";

const NON_VOLATILE: u32 = 0x1;

/// An efivarfs variable's contents (4 attribute bytes, then the value),
/// or `None` if it doesn't exist.
///
/// Some firmware (Insyde, seen on a Legion Go 2) lists only a few
/// variables to Linux, so efivarfs has no file for most of them, Chasm's
/// included. Opening the missing file read-write creates an in-memory
/// entry (nothing is written to the firmware), and reading through that
/// descriptor asks the firmware for the variable by name.
#[must_use]
pub fn read_variable(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path)
                .ok()?;
            let mut data = Vec::new();
            file.read_to_end(&mut data).ok()?;
            data
        }
        Err(_) => return None,
    };
    // Attributes and at least one byte of value.
    (data.len() > 4).then_some(data)
}

/// Where the dracut module installs this program in the initramfs.
pub const EXE: &str = "/usr/bin/chasm-snapshots";

/// The overlay's directories, made by `chasm-snapshots mkdirs`.
pub const OVERLAY_DIRS: [&str; 2] = ["/run/chasm/rw/upper", "/run/chasm/rw/work"];

/// The device `root=` names, as a path.
fn root_device(cmdline: &str) -> Option<String> {
    let spec = cmdline
        .split_whitespace()
        .filter_map(|w| w.strip_prefix("root="))
        .next_back()?;
    let (dir, id) = if let Some(id) = spec.strip_prefix("UUID=") {
        ("by-uuid", id)
    } else if let Some(id) = spec.strip_prefix("PARTUUID=") {
        ("by-partuuid", id)
    } else if let Some(id) = spec.strip_prefix("LABEL=") {
        ("by-label", id)
    } else if spec.starts_with('/') {
        return Some(spec.to_owned());
    } else {
        return None;
    };
    Some(format!("/dev/disk/{dir}/{id}"))
}

/// `rootflags=` without its subvolume choice.
fn other_rootflags(cmdline: &str) -> Vec<String> {
    cmdline
        .split_whitespace()
        .filter_map(|w| w.strip_prefix("rootflags="))
        .flat_map(|f| f.split(','))
        .filter(|f| !f.is_empty() && !f.starts_with("subvol=") && !f.starts_with("subvolid="))
        .map(str::to_owned)
        .collect()
}

/// A subvolume path that can't add mount options or unit lines.
fn safe(subvol: &str) -> bool {
    !subvol.is_empty()
        && subvol
            .chars()
            .all(|c| c.is_ascii_graphic() && c != ',' && c != '\\')
}

/// The units to write to the generator's early directory, or `None` to
/// leave the boot alone. `var`: the variable's efivarfs contents.
#[must_use]
pub fn units(var: Option<&[u8]>, cmdline: &str) -> Option<Vec<(String, String)>> {
    let var = var?;
    let attrs = u32::from_le_bytes(var.get(..4)?.try_into().ok()?);
    if attrs & NON_VOLATILE != 0 {
        return None;
    }
    let subvol = core::str::from_utf8(&var[4..]).ok()?;
    if !safe(subvol) {
        return None;
    }
    let device = root_device(cmdline)?;
    let mut options = vec![String::from("ro"), format!("subvol={subvol}")];
    options.extend(other_rootflags(cmdline));
    let lower = format!(
        "[Unit]\nDescription=Snapshot {subvol} (read-only, from Chasm)\nDefaultDependencies=no\n\
         Before=sysroot.mount\n\n\
         [Mount]\nWhat={device}\nWhere=/run/chasm/lower\nType=btrfs\nOptions={}\n",
        options.join(",")
    );
    let rw = "[Unit]\nDescription=RAM for changes to the snapshot\nDefaultDependencies=no\n\
              Before=sysroot.mount\n\n\
              [Mount]\nWhat=tmpfs\nWhere=/run/chasm/rw\nType=tmpfs\nOptions=mode=0755,size=50%\n"
        .to_owned();
    let dirs = format!(
        "[Unit]\nDescription=Overlay directories for the snapshot\nDefaultDependencies=no\n\
         Requires=run-chasm-rw.mount\nAfter=run-chasm-rw.mount\nBefore=sysroot.mount\n\n\
         [Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart={EXE} mkdirs\n"
    );
    let sysroot = "[Unit]\nDescription=Snapshot from Chasm, writable in RAM\nDefaultDependencies=no\n\
                   Requires=run-chasm-lower.mount chasm-overlay-dirs.service\n\
                   After=run-chasm-lower.mount chasm-overlay-dirs.service\n\
                   Before=initrd-root-fs.target\n\n\
                   [Mount]\nWhat=overlay\nWhere=/sysroot\nType=overlay\n\
                   Options=lowerdir=/run/chasm/lower,upperdir=/run/chasm/rw/upper,workdir=/run/chasm/rw/work\n"
        .to_owned();
    Some(vec![
        ("run-chasm-lower.mount".to_owned(), lower),
        ("run-chasm-rw.mount".to_owned(), rw),
        ("chasm-overlay-dirs.service".to_owned(), dirs),
        ("sysroot.mount".to_owned(), sysroot),
    ])
}
