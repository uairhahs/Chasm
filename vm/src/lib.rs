//! QEMU + OVMF harness for chasm's end-to-end tests.
//!
//! Each test builds a FAT ESP image (mtools), boots it headless with KVM,
//! reads the serial console, and can inject input through QMP.
#![allow(
    clippy::missing_panics_doc,
    reason = "test harness: panicking is how it fails"
)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Workspace root (the repository root).
fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Build an EFI binary of this workspace and return its path.
///
/// # Panics
/// If the build fails.
#[must_use]
pub fn efi(package: &str) -> PathBuf {
    // Build each package once per test process, one build at a time, so no
    // test copies a binary while another test's build is replacing it.
    static BUILT: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut built = BUILT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = workspace().join(format!("target/x86_64-unknown-uefi/release/{package}.efi"));
    if built.iter().any(|p| p == package) {
        return path;
    }
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "--release",
            "--target",
            "x86_64-unknown-uefi",
            "-p",
            package,
        ])
        .current_dir(workspace())
        .status()
        .expect("run cargo");
    assert!(status.success(), "building {package} failed");
    built.push(package.to_owned());
    path
}

/// edk2's USB pointer drivers (`UsbMouseDxe.efi`, `UsbMouseAbsolutePointerDxe.efi`),
/// built from source with Nix (`vm/drivers.nix`). OVMF has no mouse driver.
///
/// # Panics
/// If `nix-build` is missing or fails.
#[must_use]
pub fn usb_pointer_drivers() -> PathBuf {
    let out = Command::new("nix-build")
        .arg(workspace().join("vm/drivers.nix"))
        .args(["-I", "nixpkgs=flake:nixpkgs", "--no-out-link"])
        .output()
        .expect("nix-build (the USB pointer drivers are built with Nix)");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
}

/// rEFInd's ext4 driver, from the nixpkgs the flake pins (`vm-refind`).
///
/// # Panics
/// If `nix` is missing or fails.
#[must_use]
pub fn ext4_driver() -> PathBuf {
    flake_package(".#vm-refind").join("share/refind/drivers_x64/ext4_x64.efi")
}

/// Give the VMs booted in `scratch` a second disk: ext4, labelled `label`,
/// holding `file` at `path`.
///
/// # Panics
/// If `mkfs.ext4` is missing or fails.
pub fn ext4_disk(scratch: &Scratch, label: &str, path: &str, file: &Path) {
    let staged = scratch.path().join("ext4");
    let target = staged.join(path);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::copy(file, target).unwrap();
    // Without the features newer than rEFInd's driver.
    run(Command::new("mkfs.ext4")
        .args(["-q", "-O", "^64bit,^metadata_csum", "-L", label, "-d"])
        .arg(&staged)
        .arg(scratch.path().join("data.img"))
        .arg("32M"));
}

/// Stock RefindPlus, the release Chasm forked from (`vm/refindplus.nix`,
/// fetched and pinned with Nix), for the differential tests.
///
/// # Panics
/// If `nix-build` is missing or fails.
#[must_use]
pub fn refindplus() -> PathBuf {
    static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let out = Command::new("nix-build")
            .arg(workspace().join("vm/refindplus.nix"))
            .args(["-I", "nixpkgs=flake:nixpkgs", "--no-out-link"])
            .output()
            .expect("nix-build (stock RefindPlus is fetched with Nix)");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        PathBuf::from(String::from_utf8(out.stdout).unwrap().trim()).join("refindplus_x64.efi")
    })
    .clone()
}

/// Firmware from the QEMU package: OVMF code (plain or Secure Boot) and a vars template.
fn firmware(file: &str) -> PathBuf {
    // Another QEMU's share/qemu, to try its edk2 builds with this QEMU.
    if let Some(dir) = std::env::var_os("CHASM_VM_FIRMWARE_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join(file);
    }
    let qemu = which("qemu-system-x86_64");
    let share = qemu.parent().unwrap().parent().unwrap().join("share/qemu");
    share.join(file)
}

fn which(program: &str) -> PathBuf {
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(program))
                .find(|p| p.exists())
        })
        .unwrap_or_else(|| panic!("{program} not on PATH"))
        .canonicalize()
        .unwrap()
}

/// A scratch directory for one test, removed on drop.
pub struct Scratch(PathBuf);

impl Scratch {
    /// # Panics
    /// If the directory cannot be created.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let dir = workspace()
            .join("target/vm")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if std::env::var_os("CHASM_VM_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Files to put on the ESP, by their path on it (`EFI/BOOT/BOOTX64.EFI`).
#[derive(Default)]
pub struct Esp {
    files: Vec<(String, Vec<u8>)>,
    /// Partition GUID when the ESP is a GPT disk rather than a bare FAT
    /// image (real machines have GPT; the firmware then reports a GUID).
    gpt: Option<String>,
    /// Chasm's BIOS boot code installed, for a BIOS machine (`Esp::bios`).
    bios: bool,
    /// A finished disk image to use as it is (`Esp::disk_image`).
    disk_image: Option<PathBuf>,
    /// Formatted with 4096-byte sectors (`Esp::big_sectors`).
    big_sectors: bool,
}

impl Esp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy of the finished disk image `path`, without other files.
    #[must_use]
    pub fn disk_image(path: &Path) -> Self {
        Self {
            disk_image: Some(path.to_owned()),
            ..Self::default()
        }
    }

    /// Add a file.
    #[must_use]
    pub fn file(mut self, path: &str, contents: impl Into<Vec<u8>>) -> Self {
        self.files
            .push((path.trim_start_matches('/').to_owned(), contents.into()));
        self
    }

    /// Add a file copied from the host.
    ///
    /// # Panics
    /// If the file cannot be read.
    #[must_use]
    pub fn copy(self, path: &str, from: &Path) -> Self {
        let bytes = std::fs::read(from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
        self.file(path, bytes)
    }

    /// Format the ESP with 4096-byte sectors.
    #[must_use]
    pub fn big_sectors(mut self) -> Self {
        self.big_sectors = true;
        self
    }

    /// Write a 64 MiB FAT image holding the files.
    /// Make the ESP a GPT disk whose one partition (an EFI System
    /// Partition) has `part_guid`, as on a real machine.
    #[must_use]
    pub fn gpt(mut self, part_guid: &str) -> Self {
        self.gpt = Some(part_guid.to_owned());
        self
    }

    /// Make the ESP bootable on a machine with only a legacy BIOS, as
    /// `boot.loader.chasm.bios` does on a GPT disk: Chasm's stage 1 as the
    /// MBR's boot code, stage 2 (OpenDuet) in a BIOS boot partition after
    /// the ESP. The ESP is FAT16, which OpenDuet's own FAT driver reads.
    /// OpenDuet then starts `\EFI\OC\OpenCore.efi`.
    #[must_use]
    pub fn bios(mut self) -> Self {
        self.bios = true;
        if self.gpt.is_none() {
            self.gpt = Some("5e1f2d3c-4b5a-4968-8776-a5b4c3d2e1f0".to_owned());
        }
        self
    }

    fn image(&self, scratch: &Scratch) -> PathBuf {
        let img = scratch.path().join("esp.img");
        if let Some(image) = &self.disk_image {
            std::fs::write(&img, std::fs::read(image).unwrap()).unwrap();
            return img;
        }
        match &self.gpt {
            None => self.fat(&img, &scratch.path().join("staged"), None),
            Some(guid) => {
                let fat = scratch.path().join("esp.fat");
                self.fat(&fat, &scratch.path().join("staged"), None);
                gpt_disk_with(
                    &fat,
                    &img,
                    guid,
                    ESP_TYPE,
                    "EFI system partition",
                    self.bios,
                );
                if self.bios {
                    install_bios(&img);
                }
            }
        }
        img
    }

    /// Write a second disk, `data.img` in `scratch` (attached by `Vm::boot`):
    /// GPT with one partition holding these files as FAT, so the firmware
    /// reports a partition GUID, name and filesystem label for it.
    ///
    /// # Panics
    /// If the disk tools fail.
    pub fn data_disk(&self, scratch: &Scratch, part_guid: &str, part_name: &str, label: &str) {
        let fat = scratch.path().join("data.fat");
        self.fat(&fat, &scratch.path().join("staged-data"), Some(label));
        gpt_disk(
            &fat,
            &scratch.path().join("data.img"),
            part_guid,
            BASIC_DATA_TYPE,
            part_name,
        );
    }

    fn fat(&self, img: &Path, staged: &Path, label: Option<&str>) {
        let _ = std::fs::remove_file(img);
        run(Command::new("truncate").args(["-s", "64M"]).arg(img));
        let mut mformat = Command::new("mformat");
        mformat.arg("-i").arg(img);
        if self.big_sectors {
            // Too few clusters for FAT32.
            mformat.args(["-M", "4096", "-c", "1"]);
        } else if !self.bios {
            mformat.arg("-F");
        }
        if let Some(label) = label {
            mformat.args(["-v", label]);
        }
        run(mformat.arg("::"));
        let mut dirs = std::collections::BTreeSet::new();
        for (path, contents) in &self.files {
            let mut parent = Path::new(path).parent();
            while let Some(p) = parent.filter(|p| !p.as_os_str().is_empty()) {
                dirs.insert(p.to_path_buf());
                parent = p.parent();
            }
            let host = staged.join(path);
            std::fs::create_dir_all(host.parent().unwrap()).unwrap();
            std::fs::write(&host, contents).unwrap();
        }
        for dir in &dirs {
            run(Command::new("mmd")
                .arg("-i")
                .arg(img)
                .arg(format!("::/{}", dir.display())));
        }
        for (path, _) in &self.files {
            run(Command::new("mcopy")
                .arg("-i")
                .arg(img)
                .arg(staged.join(path))
                .arg(format!("::/{path}")));
        }
    }
}

/// Chasm's BIOS boot code (`nix/bios.nix`, built with Nix): `stage1.bin`
/// and `stage2.bin`.
///
/// # Panics
/// If `nix-build` is missing or fails.
#[must_use]
pub fn bios_files() -> PathBuf {
    static BIOS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BIOS.get_or_init(|| {
        let out = Command::new("nix-build")
            .arg(workspace().join("nix/bios.nix"))
            .args(["-I", "nixpkgs=flake:nixpkgs", "--no-out-link"])
            .output()
            .expect("nix-build (the BIOS boot code is built with Nix)");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
    })
    .clone()
}

/// First sector of the BIOS boot partition `gpt_disk` adds after the ESP.
const BIOS_BOOT_LBA: u64 = 65 * (1 << 20) / 512;

/// Write stage 2 into the disk's BIOS boot partition and stage 1, pointing
/// at it, over the first 440 bytes of the MBR (as install-chasm does).
fn install_bios(disk: &Path) {
    let files = bios_files();
    let stage2 = std::fs::read(files.join("stage2.bin")).unwrap();
    let mut stage1 = std::fs::read(files.join("stage1.bin")).unwrap();
    assert_eq!(stage1.len(), 440);
    stage1[0x10..0x18].copy_from_slice(&BIOS_BOOT_LBA.to_le_bytes());
    let sectors = u16::try_from(stage2.len().div_ceil(512)).unwrap();
    stage1[0x18..0x1a].copy_from_slice(&sectors.to_le_bytes());
    patch(disk, BIOS_BOOT_LBA * 512, &stage2);
    patch(disk, 0, &stage1);
}

/// Overwrite `bytes` at `offset` in `file`.
fn patch(file: &Path, offset: u64, bytes: &[u8]) {
    use std::io::Seek;
    let mut out = std::fs::OpenOptions::new().write(true).open(file).unwrap();
    out.seek(std::io::SeekFrom::Start(offset)).unwrap();
    out.write_all(bytes).unwrap();
}

fn run(cmd: &mut Command) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Read a file from a FAT image (mtools).
///
/// # Panics
/// If mtools fails for a reason other than a missing file.
#[must_use]
pub fn read_from_image(img: &Path, path: &str) -> Option<Vec<u8>> {
    // A bare FAT image, or a GPT disk with its partition at 1 MiB.
    [img.display().to_string(), format!("{}@@1M", img.display())]
        .into_iter()
        .find_map(|image| {
            let out = Command::new("mtype")
                .arg("-i")
                .arg(image)
                .arg(format!("::/{path}"))
                .output()
                .unwrap();
            out.status.success().then_some(out.stdout)
        })
}

const ESP_TYPE: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
const BASIC_DATA_TYPE: &str = "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7";

/// Write `disk`: GPT with one 64 MiB partition (`part_type`, `part_guid`,
/// `part_name`) at 1 MiB holding the FAT image `fat`.
fn gpt_disk(fat: &Path, disk: &Path, part_guid: &str, part_type: &str, part_name: &str) {
    gpt_disk_with(fat, disk, part_guid, part_type, part_name, false);
}

/// `gpt_disk`, and with `bios_boot` a 1 MiB BIOS boot partition after the
/// FAT one (at `BIOS_BOOT_LBA`), as GRUB and Chasm's stage 2 use.
fn gpt_disk_with(
    fat: &Path,
    disk: &Path,
    part_guid: &str,
    part_type: &str,
    part_name: &str,
    bios_boot: bool,
) {
    use std::io::{Seek, SeekFrom, Write};
    const MIB: u64 = 1 << 20;
    let _ = std::fs::remove_file(disk);
    run(Command::new("truncate")
        .args(["-s", if bios_boot { "67M" } else { "66M" }])
        .arg(disk));
    let mut script = format!(
        // A fixed disk GUID: the GPT header is measured into PCR 5.
        "label: gpt\nlabel-id: 6B1C2E5A-7F31-4C8B-9D2E-0A4B5C6D7E8F\nstart=2048, size={}, type={part_type}, uuid={part_guid}, name=\"{part_name}\"\n",
        64 * MIB / 512
    );
    if bios_boot {
        let _ = writeln!(
            script,
            "start={BIOS_BOOT_LBA}, size=2048, type=21686148-6449-6E6F-744E-656564454649, name=\"BIOS boot partition\""
        );
    }
    let mut sfdisk = Command::new("sfdisk")
        .args(["--quiet", "--no-reread", "--no-tell-kernel"])
        .arg(disk)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("sfdisk");
    sfdisk
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    assert!(sfdisk.wait().unwrap().success(), "sfdisk failed");
    let mut out = std::fs::OpenOptions::new().write(true).open(disk).unwrap();
    out.seek(SeekFrom::Start(MIB)).unwrap();
    out.write_all(&std::fs::read(fat).unwrap()).unwrap();
}

/// What the VM's disks are attached to.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Bus {
    #[default]
    Virtio,
    Nvme,
    Sata,
    Usb,
}

impl Bus {
    fn device(self) -> &'static str {
        match self {
            Self::Virtio => "virtio-blk-pci",
            Self::Nvme => "nvme,serial=chasm",
            Self::Sata => "ide-hd",
            Self::Usb => "usb-storage,bus=xhci.0",
        }
    }
}

/// Whose edk2 firmware the VM runs.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Firmware {
    /// The build that comes with QEMU.
    #[default]
    Qemu,
    /// From May 2022 (the flake's `vm-firmware-old`).
    Old,
    /// The current one (the flake's `vm-firmware-new`).
    New,
}

impl Firmware {
    /// The code and variable store files.
    fn files(self, secure_boot: bool) -> (PathBuf, PathBuf) {
        let package = match self {
            Self::Qemu => {
                let code = if secure_boot {
                    "edk2-x86_64-secure-code.fd"
                } else {
                    "edk2-x86_64-code.fd"
                };
                return (firmware(code), firmware("edk2-i386-vars.fd"));
            }
            Self::Old => ".#vm-firmware-old",
            Self::New => ".#vm-firmware-new",
        };
        assert!(!secure_boot, "only QEMU's firmware has a Secure Boot build");
        let fv = flake_package(package).join("FV");
        (fv.join("OVMF_CODE.fd"), fv.join("OVMF_VARS.fd"))
    }
}

/// Build one of the flake's packages.
///
/// # Panics
/// If `nix` is missing or the build fails.
#[must_use]
pub fn flake_package(name: &str) -> PathBuf {
    let out = Command::new("nix")
        .args(["build", "--no-link", "--print-out-paths", name])
        .current_dir(workspace())
        .output()
        .expect("nix");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
}

/// How to start the VM.
// Independent switches for one VM; a bool each reads best at call sites.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Attach a USB mouse (relative pointer).
    pub usb_mouse: bool,
    /// Attach a USB tablet (absolute pointer).
    pub usb_tablet: bool,
    /// What the disks are attached to.
    pub bus: Bus,
    /// Whose firmware to boot.
    pub firmware: Firmware,
    /// Memory in MiB; 0 is the usual 512.
    pub memory: u32,
    /// The disks have 4096-byte sectors; pair it with `Esp::big_sectors`.
    pub big_sectors: bool,
    /// Boot with Secure Boot firmware.
    pub secure_boot: bool,
    /// Screen resolution offered to the firmware (EDID); QEMU's default otherwise.
    pub resolution: Option<(u32, u32)>,
    /// No graphics adapter at all: only the serial console.
    pub no_graphics: bool,
    /// A second graphics adapter with a screen of its own.
    pub second_screen: bool,
    /// Let a firmware reset restart the VM (NVRAM kept) instead of ending QEMU.
    pub allow_reset: bool,
    /// Keep the NVRAM (`vars.fd`) a previous boot in the same scratch left.
    pub keep_vars: bool,
    /// Attach a software TPM 2.0 (swtpm, built with Nix); its state stays
    /// in `scratch` across `reboot`.
    pub tpm: bool,
    /// Give QEMU no boot order. With one, OVMF deletes every `Boot####`
    /// entry QEMU doesn't list at each start, which real firmware doesn't.
    pub keep_boot_entries: bool,
    /// A machine with only a legacy BIOS (QEMU's SeaBIOS, i440FX, as on a
    /// VPS) instead of OVMF; pair it with `Esp::bios`.
    pub bios: bool,
}

/// A running VM.
pub struct Vm {
    child: Child,
    serial: Arc<Mutex<String>>,
    qmp: Option<UnixStream>,
    tpm: Option<Child>,
    /// The ESP image, for reading what chasm wrote.
    pub esp: PathBuf,
}

impl Vm {
    /// Boot `esp` in a fresh VM.
    ///
    /// # Panics
    /// If QEMU cannot be started.
    #[must_use]
    pub fn boot(scratch: &Scratch, esp: &Esp, options: Options) -> Self {
        esp.image(scratch);
        Self::reboot(scratch, options)
    }

    /// Boot again from the ESP image a previous `boot` in `scratch` wrote,
    /// keeping whatever was written to it.
    ///
    /// # Panics
    /// If QEMU cannot be started.
    #[must_use]
    pub fn reboot(scratch: &Scratch, options: Options) -> Self {
        let img = scratch.path().join("esp.img");
        let qmp_path = scratch.path().join("qmp.sock");
        let mut cmd = Command::new("qemu-system-x86_64");
        if options.bios {
            // QEMU's own firmware is SeaBIOS: no flash drives to give it.
            cmd.args(["-machine", "pc"]);
        } else {
            let vars = nvram(scratch, options);
            let (code, _) = options.firmware.files(options.secure_boot);
            cmd.args(["-machine", "q35,smm=on,i8042=off"])
                .arg("-drive")
                .arg(format!(
                    "if=pflash,format=raw,unit=0,readonly=on,file={}",
                    code.display()
                ))
                .arg("-drive")
                .arg(format!(
                    "if=pflash,format=raw,unit=1,file={}",
                    vars.display()
                ));
        }
        let memory = if options.memory == 0 {
            512
        } else {
            options.memory
        };
        // Numbers that must never get into a log.
        cmd.args(["-smbios", "type=1,serial=SERIAL-NUMBER"])
            .args(["-uuid", "5ec2e700-0000-4000-8000-000000000001"]);
        cmd.args(["-accel", "kvm", "-display", "none", "-m"])
            .arg(memory.to_string())
            // Before the disks, which may be on it.
            .args(["-device", "qemu-xhci,id=xhci"])
            .arg("-drive")
            .arg(format!("if=none,id=esp,format=raw,file={}", img.display()))
            .arg("-device")
            .arg(disk_device(options, "esp", !options.keep_boot_entries));
        let data = scratch.path().join("data.img");
        if data.exists() {
            cmd.arg("-drive")
                .arg(format!(
                    "if=none,id=data,format=raw,file={}",
                    data.display()
                ))
                .arg("-device")
                .arg(disk_device(options, "data", false));
        }
        cmd.args(["-device", "usb-kbd,bus=xhci.0"])
            .args(["-nic", "none", "-serial", "stdio"])
            .arg("-qmp")
            .arg(format!("unix:{},server=on,wait=off", qmp_path.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        // Only the Secure Boot firmware is built for SMM; given an SMM-only
        // flash, the other one silently keeps its variables in RAM instead.
        if options.secure_boot {
            cmd.args(["-global", "driver=cfi.pflash01,property=secure,value=on"]);
        }
        if !options.allow_reset {
            cmd.arg("-no-reboot");
        }
        if options.usb_mouse {
            cmd.args(["-device", "usb-mouse,bus=xhci.0"]);
        }
        graphics(&mut cmd, options);
        if options.usb_tablet {
            cmd.args(["-device", "usb-tablet,bus=xhci.0"]);
        }
        // The firmware's own debug log, for a boot that hangs before it
        // prints anything on the serial console.
        cmd.arg("-debugcon")
            .arg(format!(
                "file:{}",
                scratch.path().join("firmware.log").display()
            ))
            .args(["-global", "isa-debugcon.iobase=0x402"]);
        let tpm = options.tpm.then(|| software_tpm(scratch, &mut cmd));
        let mut child = cmd.spawn().expect("start qemu");
        let serial = Arc::new(Mutex::new(String::new()));
        let mut out = child.stdout.take().unwrap();
        let sink = Arc::clone(&serial);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        });
        let qmp = connect_qmp(&qmp_path);
        Self {
            child,
            serial,
            qmp,
            tpm,
            esp: img,
        }
    }

    /// Wait up to `timeout` for `needle` on the serial console; return the
    /// line containing it.
    #[must_use]
    pub fn wait_for(&self, needle: &str, timeout: Duration) -> Option<String> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            // Only complete lines: the serial reader may be mid-line.
            let serial = self.serial.lock().unwrap();
            let complete = serial.rfind('\n').map_or("", |end| &serial[..end]);
            if let Some(line) = complete.lines().find(|l| l.contains(needle)) {
                return Some(line.trim_end().to_owned());
            }
            drop(serial);
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Everything the serial console printed so far.
    #[must_use]
    pub fn serial(&self) -> String {
        self.serial.lock().unwrap().clone()
    }

    /// Send a QMP command (JSON object text) and return the reply line, or
    /// an empty string if the VM has already gone (e.g. powered off).
    ///
    /// # Panics
    /// If QMP never connected.
    pub fn qmp(&mut self, command: &str) -> String {
        let stream = self.qmp.as_mut().expect("QMP connected");
        let send = stream
            .write_all(command.as_bytes())
            .and_then(|()| stream.write_all(b"\n"));
        let Ok(clone) = send.and_then(|()| stream.try_clone()) else {
            return String::new();
        };
        let mut reader = BufReader::new(clone);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return String::new(),
                Ok(_) if line.contains("\"return\"") || line.contains("\"error\"") => return line,
                Ok(_) => {}
            }
        }
    }

    /// Press and release a key (QEMU key name, e.g. `ret`, `right`).
    pub fn key(&mut self, key: &str) {
        let mut cmd = String::new();
        write!(
            cmd,
            r#"{{"execute":"send-key","arguments":{{"keys":[{{"type":"qcode","data":"{key}"}}]}}}}"#
        )
        .unwrap();
        self.qmp(&cmd);
    }

    /// Input events in QMP `input-send-event` form, e.g.
    /// `{"type":"rel","data":{"axis":"x","value":10}}`.
    pub fn input(&mut self, events: &[&str]) {
        let cmd = format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{}]}}}}"#,
            events.join(",")
        );
        self.qmp(&cmd);
    }

    /// Wait for the VM to exit; kill it after `timeout`. True if it exited
    /// by itself.
    pub fn wait_exit(&mut self, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        false
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(tpm) = &mut self.tpm {
            let _ = tpm.kill();
            let _ = tpm.wait();
        }
    }
}

/// Start swtpm for a VM in `scratch` and point `qemu` at it.
fn software_tpm(scratch: &Scratch, qemu: &mut Command) -> Child {
    static SWTPM: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let swtpm = SWTPM.get_or_init(|| {
        let out = Command::new("nix-build")
            .args([
                "<nixpkgs>",
                "-A",
                "swtpm",
                "-I",
                "nixpkgs=flake:nixpkgs",
                "--no-out-link",
            ])
            .output()
            .expect("nix-build (swtpm is built with Nix)");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        PathBuf::from(String::from_utf8(out.stdout).unwrap().trim()).join("bin/swtpm")
    });
    let state = scratch.path().join("tpm");
    std::fs::create_dir_all(&state).unwrap();
    let socket = scratch.path().join("swtpm.sock");
    let _ = std::fs::remove_file(&socket);
    let child = Command::new(swtpm)
        .args(["socket", "--tpm2"])
        .arg("--tpmstate")
        .arg(format!("dir={}", state.display()))
        .arg("--ctrl")
        .arg(format!("type=unixio,path={}", socket.display()))
        .arg("--log")
        .arg(format!(
            "level=20,file={}",
            scratch.path().join("swtpm.log").display()
        ))
        .stdout(Stdio::null())
        .spawn()
        .expect("start swtpm");
    let start = Instant::now();
    while !socket.exists() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    qemu.arg("-chardev")
        .arg(format!("socket,id=chrtpm,path={}", socket.display()))
        .args(["-tpmdev", "emulator,id=tpm0,chardev=chrtpm"])
        .args(["-device", "tpm-tis,tpmdev=tpm0"]);
    child
}

fn connect_qmp(path: &Path) -> Option<UnixStream> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Ok(mut stream) = UnixStream::connect(path) {
            let mut reader = BufReader::new(stream.try_clone().ok()?);
            let mut greeting = String::new();
            reader.read_line(&mut greeting).ok()?;
            stream
                .write_all(b"{\"execute\":\"qmp_capabilities\"}\n")
                .ok()?;
            let mut reply = String::new();
            reader.read_line(&mut reply).ok()?;
            return Some(stream);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

/// A PNG of one solid RGBA colour (stored, uncompressed deflate blocks).
#[must_use]
pub fn png_solid(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        let start = out.len();
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let row: Vec<u8> = std::iter::once(0) // filter: none
        .chain((0..width).flat_map(|_| rgba))
        .collect();
    let raw = row.repeat(height as usize);
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = u16::try_from(block.len()).unwrap();
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, *b"IHDR", &ihdr);
    chunk(&mut out, *b"IDAT", &zlib);
    chunk(&mut out, *b"IEND", &[]);
    out
}

/// A screenshot: width, height and RGB pixels.
#[derive(Clone, PartialEq, Eq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    rgb: Vec<u8>,
}

impl Screen {
    /// The RGB colour at (`x`, `y`).
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 3) as usize;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
}

impl Vm {
    /// Take a screenshot (QMP `screendump`, PPM).
    #[must_use]
    pub fn screenshot(&mut self, scratch: &Scratch) -> Option<Screen> {
        self.screendump(scratch, "")
    }

    /// A screenshot of the `second_screen`.
    pub fn second_screenshot(&mut self, scratch: &Scratch) -> Option<Screen> {
        self.screendump(scratch, r#","device":"second""#)
    }

    fn screendump(&mut self, scratch: &Scratch, device: &str) -> Option<Screen> {
        let file = scratch.path().join("screen.ppm");
        let _ = std::fs::remove_file(&file);
        self.qmp(&format!(
            r#"{{"execute":"screendump","arguments":{{"filename":"{}"{device}}}}}"#,
            file.display()
        ));
        let bytes = std::fs::read(&file).ok()?;
        // "P6\n<w> <h>\n255\n" then RGB.
        let mut fields = Vec::new();
        let mut pos = 0;
        while fields.len() < 4 {
            while bytes.get(pos)?.is_ascii_whitespace() {
                pos += 1;
            }
            let start = pos;
            while !bytes.get(pos)?.is_ascii_whitespace() {
                pos += 1;
            }
            fields.push(String::from_utf8_lossy(&bytes[start..pos]).into_owned());
        }
        let (width, height) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
        Some(Screen {
            width,
            height,
            rgb: bytes[pos + 1..].to_vec(),
        })
    }
}

/// Replace (or add) a file in a FAT image (mtools).
///
/// # Panics
/// If mtools fails.
pub fn write_to_image(img: &Path, path: &str, from: &Path) {
    run(Command::new("mcopy")
        .arg("-o")
        .arg("-i")
        .arg(img)
        .arg(from)
        .arg(format!("::/{path}")));
}

/// virt-firmware's `crypt-r` dependency does not build on Python 3.13.
const VIRT_FIRMWARE: [&str; 5] = [
    "--python",
    "3.12",
    "--from",
    "virt-firmware==26.12",
    "virt-fw-vars",
];

/// The test Secure Boot key and certificate (made once per test process):
/// `(key, cert)`. Throwaway; never use it outside the VM.
///
/// # Panics
/// If openssl fails.
#[must_use]
pub fn test_key() -> (PathBuf, PathBuf) {
    key_pair("db", "chasm VM test key")
}

/// A second db key and certificate, standing in for an OS vendor's key
/// (Windows Boot Manager is signed by Microsoft, not by the machine owner).
/// Throwaway; never use it outside the VM.
#[must_use]
pub fn vendor_key() -> (PathBuf, PathBuf) {
    key_pair("vendor", "chasm VM vendor key")
}

/// A key that only shim trusts (built into it as its vendor certificate),
/// standing in for a Machine Owner Key: `(key, cert)`. It is kept between
/// runs in `target/vm/mok` so the shim built with it stays in the Nix
/// store. Throwaway; never use it outside the VM.
///
/// # Panics
/// If openssl fails.
#[must_use]
pub fn mok_key() -> (PathBuf, PathBuf) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = workspace().join("target/vm/mok");
    let (key, cert, der) = (
        dir.join("mok.key"),
        dir.join("mok.crt"),
        dir.join("mok.der"),
    );
    if !der.exists() {
        std::fs::create_dir_all(&dir).unwrap();
        run(Command::new("openssl")
            .args([
                "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "3650",
            ])
            .args(["-subj", "/CN=chasm VM MOK/"])
            .arg("-keyout")
            .arg(&key)
            .arg("-out")
            .arg(&cert));
        run(Command::new("openssl")
            .args(["x509", "-outform", "DER", "-in"])
            .arg(&cert)
            .arg("-out")
            .arg(&der));
    }
    (key, cert)
}

/// `file` signed with [`mok_key`], as `mok-<name>`.
///
/// # Panics
/// If sbsign fails.
#[must_use]
pub fn signed_by_mok(file: &Path) -> PathBuf {
    sign_with(file, &mok_key(), "mok-")
}

/// shim (`vm/shim.nix`) with [`mok_key`] as its vendor certificate,
/// signed with the test key the firmware trusts.
///
/// # Panics
/// If `nix-build` or sbsign fails.
#[must_use]
pub fn shim() -> PathBuf {
    static SHIM: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    SHIM.get_or_init(|| {
        let (_, cert) = mok_key();
        let der = cert.with_extension("der");
        let out = Command::new("nix-build")
            .arg(workspace().join("vm/shim.nix"))
            .args([
                "-I",
                "nixpkgs=flake:nixpkgs",
                "--no-out-link",
                "--arg",
                "vendorCert",
            ])
            .arg(&der)
            .output()
            .expect("nix-build (shim is built with Nix)");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let dir = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim()).join("share/shim");
        signed(&dir.join("shimx64.efi"))
    })
    .clone()
}

fn key_pair(name: &str, common_name: &str) -> (PathBuf, PathBuf) {
    static MADE: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut made = MADE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = workspace().join(format!("target/vm/sb-key-{}", std::process::id()));
    let (key, cert) = (
        dir.join(format!("{name}.key")),
        dir.join(format!("{name}.crt")),
    );
    if !made.iter().any(|m| m == name) {
        std::fs::create_dir_all(&dir).unwrap();
        run(Command::new("openssl")
            .args([
                "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
            ])
            .args(["-subj", &format!("/CN={common_name}/")])
            .arg("-keyout")
            .arg(&key)
            .arg("-out")
            .arg(&cert));
        made.push(name.to_owned());
    }
    (key, cert)
}

/// Copy of `file` signed with the test key (signed once per test process).
///
/// # Panics
/// If sbsign fails.
#[must_use]
pub fn signed(file: &Path) -> PathBuf {
    sign_with(file, &test_key(), "")
}

/// `file` signed with [`vendor_key`], as `vendor-<name>`.
///
/// # Panics
/// If sbsign fails.
#[must_use]
pub fn signed_by_vendor(file: &Path) -> PathBuf {
    sign_with(file, &vendor_key(), "vendor-")
}

fn sign_with(file: &Path, (key, cert): &(PathBuf, PathBuf), prefix: &str) -> PathBuf {
    static DONE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let mut done = DONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let name = format!("{prefix}{}", file.file_name().unwrap().to_string_lossy());
    let out = key.with_file_name(name);
    if done.contains(&out) {
        return out;
    }
    done.push(out.clone());
    run(Command::new("sbsign")
        .arg("--key")
        .arg(key)
        .arg("--cert")
        .arg(cert)
        .arg("--output")
        .arg(&out)
        .arg(file));
    out
}

/// Enroll the test certificate as PK, KEK and db and turn Secure Boot on.
fn enroll(vars: &Path) {
    const OWNER: &str = "a0baa8a3-041d-48a8-bc87-c36d121b5e3d";
    let (_, cert) = test_key();
    let template = firmware("edk2-i386-vars.fd");
    let mut cmd = Command::new("uvx");
    cmd.args(VIRT_FIRMWARE)
        .arg("-i")
        .arg(&template)
        .arg("-o")
        .arg(vars);
    for flag in ["--set-pk", "--add-kek", "--add-db"] {
        cmd.arg(flag).arg(OWNER).arg(&cert);
    }
    cmd.arg("--add-db").arg(OWNER).arg(vendor_key().1);
    run(cmd.args(["--secure-boot", "--no-microsoft"]));
}

/// The disk on the drive `id`, as a `-device`.
fn disk_device(options: Options, id: &str, first: bool) -> String {
    let mut device = format!("{},drive={id}", options.bus.device());
    if first {
        device.push_str(",bootindex=0");
    }
    if options.big_sectors {
        device.push_str(",logical_block_size=4096,physical_block_size=4096");
    }
    device
}

/// The VM's graphics adapter: QEMU's own, one of a given size, or none.
fn graphics(cmd: &mut Command, options: Options) {
    if options.no_graphics || options.resolution.is_some() {
        cmd.args(["-vga", "none"]);
    }
    if options.second_screen {
        cmd.args(["-device", "secondary-vga,id=second"]);
    }
    if let Some((w, h)) = options.resolution {
        cmd.arg("-device")
            .arg(format!("VGA,edid=on,xres={w},yres={h},vgamem_mb=64"));
    }
}

/// The VM's NVRAM, `vars.fd` in `scratch`: fresh from the template (with
/// the test Secure Boot keys enrolled when asked) unless `keep_vars`.
fn nvram(scratch: &Scratch, options: Options) -> PathBuf {
    let vars = scratch.path().join("vars.fd");
    if !(options.keep_vars && vars.exists()) {
        let (_, template) = options.firmware.files(options.secure_boot);
        std::fs::copy(template, &vars).unwrap();
        // Copied from the read-only Nix store: make it writable for the firmware.
        let mut perms = std::fs::metadata(&vars).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o644);
        std::fs::set_permissions(&vars, perms).unwrap();
        if options.secure_boot {
            enroll(&vars);
        }
    }
    vars
}

/// UEFI's global variable GUID (`EFI_GLOBAL_VARIABLE`).
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";

/// Prepare `vars.fd` in `scratch` holding `variables` (global GUID,
/// non-volatile, boot and runtime access) before the first boot; boot with
/// `keep_vars` to use it.
///
/// # Panics
/// If virt-fw-vars fails.
pub fn preset_vars(scratch: &Scratch, variables: &[(&str, Vec<u8>)]) {
    preset_vars_with(scratch, false, variables);
}

/// [`preset_vars`], on top of the test Secure Boot keys when `secure_boot`.
///
/// # Panics
/// If virt-fw-vars fails.
pub fn preset_vars_with(scratch: &Scratch, secure_boot: bool, variables: &[(&str, Vec<u8>)]) {
    let vars: Vec<(&str, &str, Vec<u8>)> = variables
        .iter()
        .map(|(n, d)| (GLOBAL, *n, d.clone()))
        .collect();
    preset_guid_vars(scratch, secure_boot, &vars);
}

/// systemd's Boot Loader Interface vendor GUID (`Loader*` variables).
pub const LOADER: &str = "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";

/// A string as a `Loader*` variable holds it: UTF-16LE, NUL-terminated.
#[must_use]
pub fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// [`preset_vars_with`] for variables under any vendor GUID: `(guid, name,
/// data)`.
///
/// # Panics
/// If virt-fw-vars fails.
pub fn preset_guid_vars(scratch: &Scratch, secure_boot: bool, variables: &[(&str, &str, Vec<u8>)]) {
    use std::fmt::Write as _;
    let entries: Vec<String> = variables
        .iter()
        .map(|(guid, name, data)| {
            let hex = data.iter().fold(String::new(), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            });
            format!(r#"{{"name":"{name}","guid":"{guid}","attr":7,"data":"{hex}"}}"#)
        })
        .collect();
    let json = scratch.path().join("preset.json");
    std::fs::write(
        &json,
        format!(r#"{{"version":2,"variables":[{}]}}"#, entries.join(",")),
    )
    .unwrap();
    let vars = scratch.path().join("vars.fd");
    let base = scratch.path().join("vars-base.fd");
    if secure_boot {
        enroll(&base);
    } else {
        std::fs::copy(firmware("edk2-i386-vars.fd"), &base).unwrap();
    }
    let mut cmd = Command::new("uvx");
    cmd.args(VIRT_FIRMWARE)
        .arg("-i")
        .arg(&base)
        .arg("-o")
        .arg(&vars)
        .arg("--set-json")
        .arg(&json);
    run(&mut cmd);
}
